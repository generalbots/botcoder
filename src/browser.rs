//! Browser actions through a user-configured driver process.
//!
//! The CLI never bundles a browser. The driver speaks one JSON object per line.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

#[derive(Debug, Clone)]
pub struct BrowserConfig {
    pub command: String,
    pub args: Vec<String>,
    pub timeout_ms: u64,
    pub screenshot_dir: String,
    pub allowed_hosts: Vec<String>,
}

impl BrowserConfig {
    pub fn load() -> Option<Self> {
        let path = crate::config::config_dir().join("browser.json");
        let value = crate::config::read_json(&path)?;
        Self::from_value(&value)
    }

    pub fn from_value(value: &Value) -> Option<Self> {
        let driver = value.get("driver")?;
        let command = driver.get("command")?.as_str()?.trim().to_string();
        if command.is_empty() {
            return None;
        }
        Some(Self {
            command,
            args: driver
                .get("args")
                .and_then(|value| value.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(ToString::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            timeout_ms: driver
                .get("timeout_ms")
                .and_then(|value| value.as_u64())
                .unwrap_or(20_000)
                .clamp(1_000, 120_000),
            screenshot_dir: value
                .get("screenshot_dir")
                .and_then(|value| value.as_str())
                .unwrap_or(".vibe/screenshots")
                .to_string(),
            allowed_hosts: value
                .get("allowed_hosts")
                .and_then(|value| value.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(ToString::to_string))
                        .collect()
                })
                .unwrap_or_else(|| vec!["localhost".to_string(), "127.0.0.1".to_string()]),
        })
    }

    pub fn host_allowed(&self, url: &str) -> bool {
        let host = host_of(url);
        self.allowed_hosts
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(&host))
    }
}

pub struct Browser {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
    timeout: Duration,
    config: BrowserConfig,
    root: PathBuf,
}

impl Browser {
    pub async fn start(root: &Path, config: BrowserConfig) -> Result<Self, String> {
        let mut child = Command::new(&config.command)
            .args(&config.args)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("cannot start browser driver: {error}"))?;
        let stdin = child.stdin.take().ok_or_else(|| "no stdin".to_string())?;
        let stdout = child.stdout.take().ok_or_else(|| "no stdout".to_string())?;
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 1,
            timeout: Duration::from_millis(config.timeout_ms),
            config,
            root: root.to_path_buf(),
        })
    }

    pub async fn open(&mut self, url: &str) -> Result<String, String> {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err("only http and https URLs are allowed".to_string());
        }
        if !self.config.host_allowed(url) {
            return Err(format!("host not allowed: {}", host_of(url)));
        }
        self.request("open", json!({"url": url})).await
    }

    pub async fn click(&mut self, selector: &str) -> Result<String, String> {
        self.request("click", json!({"selector": selector})).await
    }

    pub async fn type_text(&mut self, selector: &str, text: &str) -> Result<String, String> {
        self.request("type", json!({"selector": selector, "text": text}))
            .await
    }

    pub async fn text(&mut self, selector: &str) -> Result<String, String> {
        let result = self.request("text", json!({"selector": selector})).await?;
        Ok(cap_chars(&result, 8_000))
    }

    pub async fn screenshot(&mut self, requested: Option<&str>) -> Result<String, String> {
        let directory = self.config.screenshot_dir.trim_start_matches("./");
        let base = self.root.join(directory);
        let path = match requested {
            Some(path) => crate::tools::resolve_public(&base, path)?,
            None => base.join(format!("shot-{}.png", self.next_id)),
        };
        if !path.starts_with(&base) {
            return Err("screenshot path escapes the screenshot directory".to_string());
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        self.request("screenshot", json!({"path": path.display().to_string()}))
            .await
    }

    async fn request(&mut self, action: &str, params: Value) -> Result<String, String> {
        let id = self.next_id;
        self.next_id += 1;
        let mut message = params;
        message["id"] = json!(id);
        message["action"] = json!(action);
        let mut line = serde_json::to_string(&message).map_err(|error| error.to_string())?;
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|error| error.to_string())?;

        let timeout = self.timeout;
        let read = async {
            loop {
                let mut line = String::new();
                let bytes = self
                    .stdout
                    .read_line(&mut line)
                    .await
                    .map_err(|error| error.to_string())?;
                if bytes == 0 {
                    return Err("browser driver closed stdout".to_string());
                }
                let Ok(reply) = serde_json::from_str::<Value>(line.trim()) else {
                    continue;
                };
                if reply.get("id").and_then(|value| value.as_i64()) != Some(id) {
                    continue;
                }
                if reply.get("ok").and_then(|value| value.as_bool()) == Some(true) {
                    return Ok(match reply.get("result") {
                        Some(Value::String(text)) => text.clone(),
                        Some(value) => value.to_string(),
                        None => String::new(),
                    });
                }
                return Err(reply
                    .get("error")
                    .and_then(|value| value.as_str())
                    .unwrap_or("browser action failed")
                    .to_string());
            }
        };
        tokio::time::timeout(timeout, read)
            .await
            .map_err(|_| "browser action timed out".to_string())?
    }

    pub async fn close(mut self) {
        let _ = self.request("close", json!({})).await;
        let _ = self.child.kill().await;
    }
}

pub fn host_of(url: &str) -> String {
    let after = url.split("://").nth(1).unwrap_or("");
    after
        .split('/')
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn cap_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_string()
    } else {
        text.chars().take(limit).collect::<String>() + "…"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> BrowserConfig {
        BrowserConfig {
            command: "echo".to_string(),
            args: vec![],
            timeout_ms: 2000,
            screenshot_dir: ".vibe/screenshots".to_string(),
            allowed_hosts: vec!["localhost".to_string(), "127.0.0.1".to_string()],
        }
    }

    #[test]
    fn parses_host() {
        assert_eq!(host_of("http://localhost:3000/x"), "localhost");
        assert_eq!(host_of("https://user@example.com/a"), "example.com");
    }

    #[test]
    fn rejects_disallowed_host() {
        assert!(!config().host_allowed("https://example.com"));
        assert!(config().host_allowed("http://localhost:3000"));
    }

    #[test]
    fn missing_driver_disables_browser() {
        assert!(BrowserConfig::from_value(&serde_json::json!({})).is_none());
    }

    #[test]
    fn screenshot_relative_paths_are_confined() {
        let base = std::env::temp_dir().join("vibe-browser-confine");
        std::fs::create_dir_all(&base).unwrap();
        assert!(crate::tools::resolve_public(&base, "../escape.png").is_err());
        assert!(crate::tools::resolve_public(&base, "ok.png").is_ok());
    }
}

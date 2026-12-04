//! Language Server Protocol diagnostics.
//!
//! A short-lived client per diagnostics request: spawn the configured server,
//! initialize, open the file, collect published diagnostics for a short window,
//! then shut it down. Stateless and crash-isolated.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub extensions: Vec<String>,
    pub root_markers: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct LspConfig {
    pub servers: Vec<ServerConfig>,
}

impl LspConfig {
    pub fn from_raw(raw: &Value) -> Self {
        let servers = raw
            .get("lsp")
            .and_then(|value| value.get("servers"))
            .and_then(|value| value.as_object())
            .map(|map| {
                map.iter()
                    .filter_map(|(name, value)| {
                        let command = value.get("command")?.as_str()?.to_string();
                        Some(ServerConfig {
                            name: name.clone(),
                            command,
                            args: string_array(value.get("args")),
                            extensions: string_array(value.get("extensions")),
                            root_markers: string_array(value.get("root_markers")),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self { servers }
    }

    pub fn for_path(&self, path: &str) -> Option<&ServerConfig> {
        let extension = Path::new(path)
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| format!(".{}", value.to_ascii_lowercase()))?;
        self.servers
            .iter()
            .find(|server| server.extensions.iter().any(|item| item == &extension))
    }
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub path: String,
    pub line: u32,
    pub column: u32,
    pub severity: &'static str,
    pub message: String,
}

impl Diagnostic {
    pub fn format(&self) -> String {
        format!(
            "{}:{}:{} {}: {}",
            self.path, self.line, self.column, self.severity, self.message
        )
    }
}

/// Find the workspace root by walking up until a marker exists.
pub fn find_root(start: &Path, markers: &[String], fallback: &Path) -> PathBuf {
    if markers.is_empty() {
        return fallback.to_path_buf();
    }
    let mut current = if start.is_dir() {
        start.to_path_buf()
    } else {
        start.parent().unwrap_or(start).to_path_buf()
    };
    loop {
        if markers.iter().any(|marker| current.join(marker).exists()) {
            return current;
        }
        match current.parent() {
            Some(parent) => current = parent.to_path_buf(),
            None => return fallback.to_path_buf(),
        }
    }
}

struct Client {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
}

impl Client {
    async fn start(config: &ServerConfig, root: &Path) -> Result<Self, String> {
        let mut child = Command::new(&config.command)
            .args(&config.args)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("cannot start {}: {error}", config.name))?;
        let stdin = child.stdin.take().ok_or_else(|| "no stdin".to_string())?;
        let stdout = child.stdout.take().ok_or_else(|| "no stdout".to_string())?;
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 1,
        })
    }

    async fn send(&mut self, message: &Value) -> Result<(), String> {
        let body = serde_json::to_string(message).map_err(|error| error.to_string())?;
        let frame = format!("Content-Length: {}\r\n\r\n{}", body.len(), body);
        self.stdin
            .write_all(frame.as_bytes())
            .await
            .map_err(|error| error.to_string())?;
        self.stdin.flush().await.map_err(|error| error.to_string())
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        loop {
            let message = self.read().await?;
            if message.get("id").and_then(|value| value.as_i64()) == Some(id) {
                if let Some(error) = message.get("error") {
                    return Err(format!("LSP error: {error}"));
                }
                return Ok(message.get("result").cloned().unwrap_or(Value::Null));
            }
        }
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        self.send(&json!({"jsonrpc":"2.0","method":method,"params":params}))
            .await
    }

    async fn read(&mut self) -> Result<Value, String> {
        let mut length: Option<usize> = None;
        loop {
            let mut line = String::new();
            let read = self
                .stdout
                .read_line(&mut line)
                .await
                .map_err(|error| error.to_string())?;
            if read == 0 {
                return Err("language server closed stdout".to_string());
            }
            let trimmed = line.trim_end();
            if trimmed.is_empty() {
                break;
            }
            if let Some(value) = trimmed.strip_prefix("Content-Length:") {
                length = value.trim().parse().ok();
            }
        }
        let length = length.ok_or_else(|| "missing Content-Length".to_string())?;
        let mut buffer = vec![0u8; length];
        self.stdout
            .read_exact(&mut buffer)
            .await
            .map_err(|error| error.to_string())?;
        serde_json::from_slice(&buffer).map_err(|error| error.to_string())
    }

    async fn shutdown(mut self) {
        let _ = self.request("shutdown", Value::Null).await;
        let _ = self.notify("exit", Value::Null).await;
        let _ = self.child.kill().await;
    }
}

/// Collect diagnostics for one file. Returns an empty list when no server is
/// configured for the extension.
pub async fn diagnostics(
    root: &Path,
    config: &LspConfig,
    relative: &str,
) -> Result<Vec<Diagnostic>, String> {
    let Some(server) = config.for_path(relative) else {
        return Ok(Vec::new());
    };
    let path = crate::tools::resolve_public(root, relative)?;
    let text = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
    let workspace = find_root(&path, &server.root_markers, root);

    let mut client = Client::start(server, &workspace).await?;
    let uri = path_to_uri(&path);

    client
        .request(
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": path_to_uri(&workspace),
                "capabilities": {
                    "textDocument": { "publishDiagnostics": {} }
                }
            }),
        )
        .await?;
    client.notify("initialized", json!({})).await?;
    client
        .notify(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": language_id(relative),
                    "version": 1,
                    "text": text,
                }
            }),
        )
        .await?;

    let mut collected = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, client.read()).await {
            Ok(Ok(message)) => {
                if message.get("method").and_then(|value| value.as_str())
                    == Some("textDocument/publishDiagnostics")
                {
                    if let Some(params) = message.get("params") {
                        let matches = params
                            .get("uri")
                            .and_then(|value| value.as_str())
                            .map(|value| value == uri)
                            .unwrap_or(false);
                        if matches {
                            collected = parse_diagnostics(params, relative);
                            break;
                        }
                    }
                }
            }
            _ => break,
        }
    }

    client.shutdown().await;
    Ok(collected)
}

fn parse_diagnostics(params: &Value, relative: &str) -> Vec<Diagnostic> {
    params
        .get("diagnostics")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .take(50)
                .filter_map(|item| {
                    let start = item.get("range")?.get("start")?;
                    Some(Diagnostic {
                        path: relative.to_string(),
                        line: start.get("line")?.as_u64().unwrap_or(0) as u32 + 1,
                        column: start.get("character")?.as_u64().unwrap_or(0) as u32 + 1,
                        severity: severity(item.get("severity")),
                        message: item.get("message")?.as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn severity(value: Option<&Value>) -> &'static str {
    match value.and_then(|value| value.as_u64()) {
        Some(1) => "error",
        Some(2) => "warning",
        Some(3) => "info",
        Some(4) => "hint",
        _ => "diagnostic",
    }
}

fn language_id(relative: &str) -> &'static str {
    match Path::new(relative)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
    {
        "rs" => "rust",
        "ts" => "typescript",
        "tsx" => "typescriptreact",
        "js" => "javascript",
        "py" => "python",
        "go" => "go",
        _ => "plaintext",
    }
}

fn path_to_uri(path: &Path) -> String {
    let display = path.display().to_string();
    let encoded = display.replace(' ', "%20");
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> LspConfig {
        LspConfig {
            servers: vec![ServerConfig {
                name: "rust".to_string(),
                command: "rust-analyzer".to_string(),
                args: vec![],
                extensions: vec![".rs".to_string()],
                root_markers: vec!["Cargo.toml".to_string()],
            }],
        }
    }

    #[test]
    fn routes_extension_to_server() {
        assert!(config().for_path("src/main.rs").is_some());
        assert!(config().for_path("src/main.ts").is_none());
    }

    #[test]
    fn finds_root_marker() {
        let root = std::env::temp_dir().join(format!("vibe-lsp-{}", std::process::id()));
        let nested = root.join("a/b");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(root.join("Cargo.toml"), "").unwrap();
        let found = find_root(&nested, &["Cargo.toml".to_string()], &root);
        assert_eq!(found, root);
    }

    #[test]
    fn parses_diagnostics_and_severity() {
        let params = serde_json::json!({
            "diagnostics": [{
                "range": {"start": {"line": 2, "character": 4}},
                "severity": 1,
                "message": "cannot find value"
            }]
        });
        let parsed = parse_diagnostics(&params, "src/main.rs");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].line, 3);
        assert_eq!(parsed[0].severity, "error");
        assert!(parsed[0].format().contains("src/main.rs:3:5"));
    }

    #[test]
    fn caps_diagnostics() {
        let items: Vec<Value> = (0..80)
            .map(|index| {
                serde_json::json!({
                    "range": {"start": {"line": index, "character": 0}},
                    "severity": 2,
                    "message": "m"
                })
            })
            .collect();
        let params = serde_json::json!({"diagnostics": items});
        assert_eq!(parse_diagnostics(&params, "a.rs").len(), 50);
    }

    #[test]
    fn uri_encoding_handles_spaces() {
        assert!(path_to_uri(Path::new("/tmp/a b")).contains("%20"));
    }
}

//! External-process plugins speaking JSON-RPC over stdio.

use crate::llm::ToolDef;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

#[derive(Debug, Clone)]
pub struct PluginConfigEntry {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct PluginConfig {
    pub plugins: Vec<PluginConfigEntry>,
}

impl PluginConfig {
    pub fn load() -> Self {
        let path = crate::config::config_dir().join("plugins.json");
        let Some(value) = crate::config::read_json(&path) else {
            return Self::default();
        };
        Self::from_value(&value)
    }

    pub fn from_value(value: &Value) -> Self {
        let plugins = value
            .get("plugins")
            .and_then(|value| value.as_object())
            .map(|map| {
                map.iter()
                    .filter_map(|(name, entry)| {
                        let command = entry.get("command")?.as_str()?.to_string();
                        Some(PluginConfigEntry {
                            name: name.clone(),
                            command,
                            args: string_array(entry.get("args")),
                            env: entry
                                .get("env")
                                .and_then(|value| value.as_object())
                                .map(|map| {
                                    map.iter()
                                        .filter_map(|(key, value)| {
                                            Some((
                                                key.clone(),
                                                crate::config::expand_env(value.as_str()?),
                                            ))
                                        })
                                        .collect()
                                })
                                .unwrap_or_default(),
                            timeout_ms: entry
                                .get("timeout_ms")
                                .and_then(|value| value.as_u64())
                                .unwrap_or(10_000)
                                .clamp(1_000, 60_000),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self { plugins }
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

#[derive(Debug, Clone)]
struct Manifest {
    tools: Vec<ManifestTool>,
    hooks: Vec<String>,
}

#[derive(Debug, Clone)]
struct ManifestTool {
    name: String,
    description: String,
    parameters: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginStatus {
    Ready,
    Disabled,
    Error,
}

impl PluginStatus {
    pub fn label(self) -> &'static str {
        match self {
            PluginStatus::Ready => "ready",
            PluginStatus::Disabled => "disabled",
            PluginStatus::Error => "error",
        }
    }
}

struct PluginProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
    timeout: Duration,
    manifest: Manifest,
    logs: Arc<Mutex<VecDeque<String>>>,
    stderr_task: JoinHandle<()>,
}

pub struct PluginRegistry {
    root: PathBuf,
    config: PluginConfig,
    processes: Mutex<HashMap<String, PluginProcess>>,
    statuses: Mutex<HashMap<String, PluginStatus>>,
    restarts: Mutex<HashMap<String, u32>>,
    warnings: Mutex<Vec<String>>,
}

impl PluginRegistry {
    pub fn new(root: &Path, config: PluginConfig) -> Self {
        Self {
            root: root.to_path_buf(),
            config,
            processes: Mutex::new(HashMap::new()),
            statuses: Mutex::new(HashMap::new()),
            restarts: Mutex::new(HashMap::new()),
            warnings: Mutex::new(Vec::new()),
        }
    }

    pub async fn warnings(&self) -> Vec<String> {
        self.warnings.lock().await.clone()
    }

    async fn warn(&self, message: String) {
        self.warnings.lock().await.push(message);
    }

    pub async fn tools(&self) -> Vec<ToolDef> {
        let mut output = Vec::new();
        for entry in &self.config.plugins {
            if let Err(error) = self.ensure(entry).await {
                self.warn(format!("{}: {error}", entry.name)).await;
                continue;
            }
            let processes = self.processes.lock().await;
            if let Some(process) = processes.get(&entry.name) {
                for tool in &process.manifest.tools {
                    output.push(ToolDef {
                        name: format!("plugin__{}__{}", entry.name, tool.name),
                        description: format!("[{}] {}", entry.name, tool.description),
                        parameters: tool.parameters.clone(),
                    });
                }
            }
        }
        output
    }

    pub async fn describe(&self) -> Vec<(String, PluginStatus)> {
        let mut output = Vec::new();
        for entry in &self.config.plugins {
            let current = self.statuses.lock().await.get(&entry.name).copied();
            if current == Some(PluginStatus::Disabled) {
                output.push((entry.name.clone(), PluginStatus::Disabled));
                continue;
            }
            if self.ensure(entry).await.is_err() {
                self.set_status(&entry.name, PluginStatus::Error).await;
            }
            let status = self
                .statuses
                .lock()
                .await
                .get(&entry.name)
                .copied()
                .unwrap_or(PluginStatus::Error);
            output.push((entry.name.clone(), status));
        }
        output
    }

    async fn set_status(&self, name: &str, status: PluginStatus) {
        self.statuses.lock().await.insert(name.to_string(), status);
    }

    async fn ensure(&self, entry: &PluginConfigEntry) -> Result<(), String> {
        let mut processes = self.processes.lock().await;
        if processes.contains_key(&entry.name) {
            return Ok(());
        }
        if self.statuses.lock().await.get(&entry.name).copied() == Some(PluginStatus::Disabled) {
            return Err("plugin is disabled for this session".to_string());
        }
        let process = PluginProcess::start(entry, &self.root).await?;
        processes.insert(entry.name.clone(), process);
        drop(processes);
        self.set_status(&entry.name, PluginStatus::Ready).await;
        Ok(())
    }

    pub async fn reload(&self, name: &str) -> Result<String, String> {
        let entry = self
            .config
            .plugins
            .iter()
            .find(|entry| entry.name == name)
            .ok_or_else(|| format!("unknown plugin `{name}`"))?;
        self.discard(name).await;
        self.restarts.lock().await.insert(name.to_string(), 0);
        self.ensure(entry).await?;
        Ok(format!("plugin {name} reloaded"))
    }

    async fn discard(&self, name: &str) {
        if let Some(mut process) = self.processes.lock().await.remove(name) {
            process.stderr_task.abort();
            let _ = process.child.kill().await;
        }
    }

    pub async fn call(&self, qualified: &str, arguments: &Value) -> Result<String, String> {
        let rest = qualified
            .strip_prefix("plugin__")
            .ok_or_else(|| format!("not a plugin tool: {qualified}"))?;
        let (plugin, tool) = rest
            .split_once("__")
            .ok_or_else(|| format!("not a plugin tool: {qualified}"))?;
        let entry = self
            .config
            .plugins
            .iter()
            .find(|entry| entry.name == plugin)
            .ok_or_else(|| format!("unknown plugin `{plugin}`"))?;
        self.ensure(entry).await?;

        let mut result = self.call_once(plugin, tool, arguments).await;
        if let Err(error) = &result {
            if is_transport_error(error) {
                self.discard(plugin).await;
                let attempts = {
                    let mut restarts = self.restarts.lock().await;
                    let attempts = restarts.entry(plugin.to_string()).or_insert(0);
                    *attempts += 1;
                    *attempts
                };
                if attempts <= 1 {
                    if self.ensure(entry).await.is_ok() {
                        result = self.call_once(plugin, tool, arguments).await;
                    }
                }
                if result.is_err() {
                    self.discard(plugin).await;
                    self.set_status(plugin, PluginStatus::Disabled).await;
                    self.warn(format!(
                        "{plugin}: disabled after repeated failure: {}",
                        result.as_ref().err().cloned().unwrap_or_default()
                    ))
                    .await;
                }
            }
        }
        result
    }

    async fn call_once(
        &self,
        plugin: &str,
        tool: &str,
        arguments: &Value,
    ) -> Result<String, String> {
        let mut processes = self.processes.lock().await;
        let process = processes
            .get_mut(plugin)
            .ok_or_else(|| "plugin not connected".to_string())?;
        let result = process
            .request("tools/call", json!({"tool": tool, "arguments": arguments}))
            .await?;
        if result
            .get("isError")
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
        {
            return Err(format!("plugin tool failed: {result}"));
        }
        Ok(result
            .get("content")
            .cloned()
            .unwrap_or(Value::String(result.to_string()))
            .to_string())
    }

    /// Fire a hook on every plugin that declared it. Failures are warnings.
    pub async fn notify_hook(&self, hook: &str, payload: &Value) {
        let mut processes = self.processes.lock().await;
        for (name, process) in processes.iter_mut() {
            if process.manifest.hooks.iter().any(|item| item == hook) {
                if let Err(error) = process
                    .notify(&format!("hook.{hook}"), payload.clone())
                    .await
                {
                    self.warnings
                        .lock()
                        .await
                        .push(format!("{name} hook {hook}: {error}"));
                }
            }
        }
    }

    pub async fn logs(&self, name: &str) -> Result<String, String> {
        let (pid, tail) = {
            let processes = self.processes.lock().await;
            let process = processes
                .get(name)
                .ok_or_else(|| format!("unknown plugin `{name}`"))?;
            let tail = process
                .logs
                .lock()
                .await
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            (process.child.id().unwrap_or(0), tail)
        };
        let status = self
            .statuses
            .lock()
            .await
            .get(name)
            .copied()
            .unwrap_or(PluginStatus::Error);
        if tail.is_empty() {
            Ok(format!("plugin {name} [{}] pid {pid}", status.label()))
        } else {
            Ok(format!(
                "plugin {name} [{}] pid {pid}\n{tail}",
                status.label()
            ))
        }
    }

    pub async fn shutdown(&self) {
        let mut processes = self.processes.lock().await;
        for (_, mut process) in processes.drain() {
            process.stderr_task.abort();
            let _ = process.child.kill().await;
        }
    }
}

impl PluginProcess {
    async fn start(entry: &PluginConfigEntry, root: &Path) -> Result<Self, String> {
        let mut child = Command::new(&entry.command)
            .args(&entry.args)
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .envs(entry.env.iter().map(|(key, value)| (key, value)))
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("cannot start: {error}"))?;
        let stdin = child.stdin.take().ok_or_else(|| "no stdin".to_string())?;
        let stdout = child.stdout.take().ok_or_else(|| "no stdout".to_string())?;
        let stderr = child.stderr.take().ok_or_else(|| "no stderr".to_string())?;
        let logs = Arc::new(Mutex::new(VecDeque::with_capacity(200)));
        let buffer = logs.clone();
        let stderr_task = tokio::spawn(async move {
            let mut reader = BufReader::new(stderr);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let mut buffer = buffer.lock().await;
                        if buffer.len() >= 200 {
                            buffer.pop_front();
                        }
                        buffer.push_back(line.trim_end().to_string());
                    }
                }
            }
        });
        let mut process = Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 1,
            timeout: Duration::from_millis(entry.timeout_ms),
            manifest: Manifest {
                tools: Vec::new(),
                hooks: Vec::new(),
            },
            logs,
            stderr_task,
        };

        let result = process.request("plugin.manifest", json!({})).await?;
        process.manifest = parse_manifest(&result)?;
        Ok(process)
    }

    async fn send(&mut self, message: &Value) -> Result<(), String> {
        let mut line = serde_json::to_string(message).map_err(|error| error.to_string())?;
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|error| error.to_string())?;
        self.stdin.flush().await.map_err(|error| error.to_string())
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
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
                    return Err("plugin closed stdout".to_string());
                }
                let Ok(message) = serde_json::from_str::<Value>(line.trim()) else {
                    continue;
                };
                if message.get("id").and_then(|value| value.as_i64()) == Some(id) {
                    if let Some(error) = message.get("error") {
                        return Err(format!("JSON-RPC error: {error}"));
                    }
                    return Ok(message.get("result").cloned().unwrap_or(Value::Null));
                }
            }
        };
        match tokio::time::timeout(timeout, read).await {
            Ok(result) => result,
            Err(_) => {
                let _ = self.child.start_kill();
                Err("plugin request timed out".to_string())
            }
        }
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        self.send(&json!({"jsonrpc":"2.0","method":method,"params":params}))
            .await
    }
}

fn is_transport_error(message: &str) -> bool {
    message.contains("timed out")
        || message.contains("closed stdout")
        || message.contains("plugin not connected")
        || message.contains("broken pipe")
        || message.contains("cannot start")
}

fn parse_manifest(value: &Value) -> Result<Manifest, String> {
    let mut tools: Vec<ManifestTool> = value
        .get("tools")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(ManifestTool {
                        name: item.get("name")?.as_str()?.to_string(),
                        description: item
                            .get("description")
                            .and_then(|value| value.as_str())
                            .unwrap_or("")
                            .to_string(),
                        parameters: item
                            .get("parameters")
                            .cloned()
                            .unwrap_or_else(|| json!({"type":"object"})),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let mut seen = HashSet::new();
    tools.retain(|tool| seen.insert(tool.name.clone()));
    let hooks = value
        .get("hooks")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    Ok(Manifest { tools, hooks })
}

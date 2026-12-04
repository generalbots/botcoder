//! Model Context Protocol client (stdio and HTTP transports).
//!
//! Servers are started lazily, tools are namespaced `<server>__<tool>`, and every
//! failure becomes a warning or a failed tool result.

use crate::llm::ToolDef;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;

const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
pub struct McpServerConfig {
    pub name: String,
    pub transport: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct McpConfig {
    pub servers: Vec<McpServerConfig>,
}

impl McpConfig {
    /// Load `.vibe/mcp.json`, falling back to a `mcp` section in the merged config.
    pub fn load(merged: &Value) -> Self {
        let path = crate::config::config_dir().join("mcp.json");
        if let Some(value) = crate::config::read_json(&path) {
            return Self::from_value(&value);
        }
        match merged.get("mcp") {
            Some(value) => Self::from_value(value),
            None => Self::default(),
        }
    }

    pub fn from_value(value: &Value) -> Self {
        let servers = value
            .get("servers")
            .and_then(|value| value.as_object())
            .map(|map| {
                map.iter()
                    .filter_map(|(name, entry)| {
                        let transport = entry
                            .get("transport")
                            .and_then(|value| value.as_str())
                            .unwrap_or("stdio")
                            .to_string();
                        Some(McpServerConfig {
                            name: name.clone(),
                            transport,
                            command: entry
                                .get("command")
                                .and_then(|value| value.as_str())
                                .map(crate::config::expand_env)
                                .unwrap_or_default(),
                            args: string_array(entry.get("args"))
                                .into_iter()
                                .map(|arg| crate::config::expand_env(&arg))
                                .collect(),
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
                            cwd: entry
                                .get("cwd")
                                .and_then(|value| value.as_str())
                                .unwrap_or(".")
                                .to_string(),
                            url: entry
                                .get("url")
                                .and_then(|value| value.as_str())
                                .map(crate::config::expand_env)
                                .unwrap_or_default(),
                            headers: entry
                                .get("headers")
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
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self { servers }
    }

    pub fn is_empty(&self) -> bool {
        self.servers.is_empty()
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

pub struct McpRegistry {
    root: PathBuf,
    config: McpConfig,
    connections: Mutex<HashMap<String, Connection>>,
    warnings: Mutex<Vec<String>>,
    client: reqwest::Client,
}

enum Connection {
    Stdio(StdioConnection),
    Http(HttpConnection),
}

struct StdioConnection {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
}

struct HttpConnection {
    url: String,
    headers: Vec<(String, String)>,
    next_id: i64,
}

impl McpRegistry {
    pub fn new(root: &Path, config: McpConfig) -> Self {
        Self {
            root: root.to_path_buf(),
            config,
            connections: Mutex::new(HashMap::new()),
            warnings: Mutex::new(Vec::new()),
            client: reqwest::Client::new(),
        }
    }

    pub fn config(&self) -> &McpConfig {
        &self.config
    }

    pub async fn warnings(&self) -> Vec<String> {
        self.warnings.lock().await.clone()
    }

    async fn warn(&self, message: String) {
        self.warnings.lock().await.push(message);
    }

    /// Connect all configured servers and return their tools, namespaced.
    pub async fn tools(&self) -> Vec<ToolDef> {
        let mut output = Vec::new();
        for server in &self.config.servers {
            if let Err(error) = self.ensure(server).await {
                self.warn(format!("{}: {error}", server.name)).await;
                continue;
            }
            match self.list(server).await {
                Ok(tools) => {
                    for tool in tools {
                        output.push(ToolDef {
                            name: format!("{}__{}", server.name, tool.name),
                            description: format!("[{}] {}", server.name, tool.description),
                            parameters: tool.parameters,
                        });
                    }
                }
                Err(error) => self.warn(format!("{}: {error}", server.name)).await,
            }
        }
        output
    }

    async fn ensure(&self, server: &McpServerConfig) -> Result<(), String> {
        let mut connections = self.connections.lock().await;
        if connections.contains_key(&server.name) {
            return Ok(());
        }
        let connection = match server.transport.as_str() {
            "http" | "https" => {
                Connection::Http(HttpConnection::connect(&self.client, server).await?)
            }
            _ => Connection::Stdio(StdioConnection::connect(server, &self.root).await?),
        };
        connections.insert(server.name.clone(), connection);
        Ok(())
    }

    async fn list(&self, server: &McpServerConfig) -> Result<Vec<RawTool>, String> {
        let mut connections = self.connections.lock().await;
        let connection = connections
            .get_mut(&server.name)
            .ok_or_else(|| "not connected".to_string())?;
        connection.list_tools().await
    }

    pub async fn call(&self, qualified: &str, arguments: &Value) -> Result<String, String> {
        let (server_name, tool) = qualified
            .split_once("__")
            .ok_or_else(|| format!("not an MCP tool: {qualified}"))?;
        let server = self
            .config
            .servers
            .iter()
            .find(|server| server.name == server_name)
            .ok_or_else(|| format!("unknown MCP server `{server_name}`"))?;
        self.ensure(server).await?;

        let mut connections = self.connections.lock().await;
        let connection = connections
            .get_mut(server_name)
            .ok_or_else(|| "not connected".to_string())?;
        connection.call(tool, arguments).await
    }

    pub async fn shutdown(&self) {
        let mut connections = self.connections.lock().await;
        for (_, connection) in connections.drain() {
            if let Connection::Stdio(mut stdio) = connection {
                let _ = stdio.request("shutdown", json!({})).await;
                let _ = stdio.child.kill().await;
            }
        }
    }
}

impl Connection {
    async fn list_tools(&mut self) -> Result<Vec<RawTool>, String> {
        let result = match self {
            Connection::Stdio(stdio) => stdio.request("tools/list", json!({})).await?,
            Connection::Http(http) => http.request("tools/list", json!({})).await?,
        };
        let tools = result
            .get("tools")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        Some(RawTool {
                            name: item.get("name")?.as_str()?.to_string(),
                            description: item
                                .get("description")
                                .and_then(|value| value.as_str())
                                .unwrap_or("")
                                .to_string(),
                            parameters: item
                                .get("inputSchema")
                                .cloned()
                                .unwrap_or_else(|| json!({"type":"object"})),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(tools)
    }

    async fn call(&mut self, tool: &str, arguments: &Value) -> Result<String, String> {
        let params = json!({"name": tool, "arguments": arguments});
        let result = match self {
            Connection::Stdio(stdio) => stdio.request("tools/call", params).await?,
            Connection::Http(http) => http.request("tools/call", params).await?,
        };
        if let Some(error) = result.get("isError").and_then(|value| value.as_bool()) {
            if error {
                return Err(format!("tool returned an error: {result}"));
            }
        }
        let content = result
            .get("content")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        if item.get("type").and_then(|value| value.as_str()) == Some("text") {
                            item.get("text")
                                .and_then(|value| value.as_str())
                                .unwrap_or("")
                                .to_string()
                        } else {
                            format!(
                                "[{}]",
                                item.get("type")
                                    .and_then(|value| value.as_str())
                                    .unwrap_or("content")
                            )
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_else(|| result.to_string());
        Ok(content)
    }
}

#[derive(Debug, Clone)]
struct RawTool {
    name: String,
    description: String,
    parameters: Value,
}

impl StdioConnection {
    async fn connect(server: &McpServerConfig, root: &Path) -> Result<Self, String> {
        if server.command.trim().is_empty() {
            return Err("stdio server has no command".to_string());
        }
        let cwd = if server.cwd == "." {
            root.to_path_buf()
        } else {
            root.join(&server.cwd)
        };
        let mut child = Command::new(&server.command)
            .args(&server.args)
            .envs(server.env.iter().map(|(key, value)| (key, value)))
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("cannot start: {error}"))?;
        let stdin = child.stdin.take().ok_or_else(|| "no stdin".to_string())?;
        let stdout = child.stdout.take().ok_or_else(|| "no stdout".to_string())?;
        let mut connection = Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 1,
        };

        let _ = connection
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2024-11-05",
                    "clientInfo": { "name": "vibe", "version": env!("CARGO_PKG_VERSION") },
                    "capabilities": {}
                }),
            )
            .await?;
        connection
            .notify("notifications/initialized", json!({}))
            .await?;
        Ok(connection)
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
        let read = async {
            loop {
                let mut line = String::new();
                let bytes = self
                    .stdout
                    .read_line(&mut line)
                    .await
                    .map_err(|error| error.to_string())?;
                if bytes == 0 {
                    return Err("server closed stdout".to_string());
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
        tokio::time::timeout(TIMEOUT, read)
            .await
            .map_err(|_| "request timed out".to_string())?
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        self.send(&json!({"jsonrpc":"2.0","method":method,"params":params}))
            .await
    }
}

impl HttpConnection {
    async fn connect(client: &reqwest::Client, server: &McpServerConfig) -> Result<Self, String> {
        if server.url.trim().is_empty() {
            return Err("http server has no url".to_string());
        }
        let connection = Self {
            url: server.url.clone(),
            headers: server.headers.clone(),
            next_id: 1,
        };
        let _ = client
            .post(&connection.url)
            .headers(connection.header_map())
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 0,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "clientInfo": { "name": "vibe", "version": env!("CARGO_PKG_VERSION") },
                    "capabilities": {}
                }
            }))
            .send()
            .await
            .map_err(|error| format!("cannot reach server: {error}"))?;
        Ok(connection)
    }

    fn header_map(&self) -> reqwest::header::HeaderMap {
        use reqwest::header::{HeaderName, HeaderValue};
        let mut map = reqwest::header::HeaderMap::new();
        for (name, value) in &self.headers {
            if let (Ok(name), Ok(value)) = (
                HeaderName::from_bytes(name.as_bytes()),
                HeaderValue::from_str(value),
            ) {
                map.insert(name, value);
            }
        }
        map
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let client = reqwest::Client::new();
        let response = client
            .post(&self.url)
            .headers(self.header_map())
            .json(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .send()
            .await
            .map_err(|error| format!("request failed: {error}"))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|error| format!("cannot read response: {error}"))?;
        if !status.is_success() {
            return Err(format!("server returned {status}"));
        }
        let value: Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(error) => {
                let fallback = text
                    .lines()
                    .filter_map(|line| line.trim().strip_prefix("data:"))
                    .filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok())
                    .next_back();
                fallback.ok_or_else(|| format!("invalid response: {error}"))?
            }
        };
        if let Some(error) = value.get("error") {
            return Err(format!("JSON-RPC error: {error}"));
        }
        Ok(value.get("result").cloned().unwrap_or(Value::Null))
    }
}

//! Tool definitions and execution.
//!
//! Every tool is rooted at the project directory, gated by the permission
//! engine, and snapshotted before writes. No tool panics on bad input.

use crate::approval::{Broker, Choice};
use crate::browser::{Browser, BrowserConfig};
use crate::config::Config;
use crate::format::FormatterSet;
use crate::git::Git;
use crate::llm::ToolDef;
use crate::lsp::LspConfig;
use crate::mcp::McpRegistry;
use crate::mode::Mode;
use crate::permissions::{Category, Decision, Engine};
use crate::plugins::PluginRegistry;
use crate::skills::SkillSet;
use crate::snapshot::SnapshotStore;
use crate::subagents::AgentSet;
use crate::testrunner::{self, TestCommand};
use crate::websearch::WebSearchClient;
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::process::Command;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);
const DEFAULT_READ_BYTES: u64 = 64 * 1024 * 1024;
const MAX_GREP_BYTES: u64 = 512 * 1024;
const MAX_LIST_ENTRIES: usize = 500;

#[derive(Debug, Clone)]
pub struct ToolResult {
    pub ok: bool,
    pub output: String,
}

impl ToolResult {
    pub fn ok(output: impl Into<String>) -> Self {
        Self {
            ok: true,
            output: output.into(),
        }
    }

    pub fn error(output: impl Into<String>) -> Self {
        Self {
            ok: false,
            output: output.into(),
        }
    }
}

/// Shared context handed to every tool invocation.
#[derive(Clone)]
pub struct ToolContext {
    pub root: PathBuf,
    pub mode: Mode,
    pub permissions: Engine,
    pub snapshots: Arc<Mutex<SnapshotStore>>,
    pub formatters: FormatterSet,
    pub skills: Option<Arc<SkillSet>>,
    pub web: Option<Arc<WebSearchClient>>,
    pub git: Option<Git>,
    pub test_command: Option<TestCommand>,
    pub lsp: Option<Arc<LspConfig>>,
    pub mcp: Option<Arc<McpRegistry>>,
    pub plugins: Option<Arc<PluginRegistry>>,
    pub agents: Option<Arc<AgentSet>>,
    pub config: Option<Config>,
    pub model: String,
    pub browser: Option<BrowserConfig>,
    pub browser_session: Arc<tokio::sync::Mutex<Option<Browser>>>,
    pub approvals: Option<Arc<Broker>>,
    pub audit_session: String,
    pub audit_turn: u32,
    pub raw: Value,
}

impl ToolContext {
    pub fn new(
        root: PathBuf,
        mode: Mode,
        permissions: Engine,
        snapshots: Arc<Mutex<SnapshotStore>>,
        formatters: FormatterSet,
    ) -> Self {
        Self {
            root,
            mode,
            permissions,
            snapshots,
            formatters,
            skills: None,
            web: None,
            git: None,
            test_command: None,
            lsp: None,
            mcp: None,
            plugins: None,
            agents: None,
            config: None,
            model: String::new(),
            browser: None,
            browser_session: Arc::new(tokio::sync::Mutex::new(None)),
            approvals: None,
            audit_session: "unknown".to_string(),
            audit_turn: 0,
            raw: Value::Null,
        }
    }

    pub fn with_skills(mut self, skills: Arc<SkillSet>) -> Self {
        self.skills = Some(skills);
        self
    }

    pub fn with_web(mut self, web: Arc<WebSearchClient>) -> Self {
        self.web = Some(web);
        self
    }

    pub fn with_git(mut self, git: Git) -> Self {
        self.git = Some(git);
        self
    }

    pub fn with_tests(mut self, command: TestCommand) -> Self {
        self.test_command = Some(command);
        self
    }

    pub fn with_lsp(mut self, lsp: Arc<LspConfig>) -> Self {
        self.lsp = Some(lsp);
        self
    }

    pub fn with_mcp(mut self, mcp: Arc<McpRegistry>) -> Self {
        self.mcp = Some(mcp);
        self
    }

    pub fn with_plugins(mut self, plugins: Arc<PluginRegistry>) -> Self {
        self.plugins = Some(plugins);
        self
    }

    pub fn with_raw(mut self, raw: Value) -> Self {
        self.raw = raw;
        self
    }

    pub fn with_agents(mut self, agents: Arc<AgentSet>) -> Self {
        self.agents = Some(agents);
        self
    }

    pub fn with_config(mut self, config: Config) -> Self {
        self.config = Some(config);
        self
    }

    pub fn with_model(mut self, model: &str) -> Self {
        self.model = model.to_string();
        self
    }

    pub fn with_browser(mut self, config: BrowserConfig) -> Self {
        self.browser = Some(config);
        self.browser_session = Arc::new(tokio::sync::Mutex::new(None));
        self
    }

    pub fn with_approvals(mut self, broker: Arc<Broker>) -> Self {
        self.approvals = Some(broker);
        self
    }

    pub fn with_audit(mut self, session: &str, turn: u32) -> Self {
        self.audit_session = session.to_string();
        self.audit_turn = turn;
        self
    }

    /// Static built-ins plus every runtime-provided tool.
    pub async fn available_definitions(&self) -> Vec<ToolDef> {
        let mut definitions = definitions();
        if self.skills.is_some() {
            definitions.push(ToolDef {
                name: "load_skill".to_string(),
                description: "Load the full instructions of a skill by name.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {"name": {"type": "string"}},
                    "required": ["name"]
                }),
            });
        }
        if self.web.is_some() {
            definitions.push(ToolDef {
                name: "web_search".to_string(),
                description: "Search the web and return ranked results.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "query": {"type": "string"},
                        "max_results": {"type": "integer"}
                    },
                    "required": ["query"]
                }),
            });
            definitions.push(ToolDef {
                name: "fetch_url".to_string(),
                description: "Fetch a web page and return readable text.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {"url": {"type": "string"}},
                    "required": ["url"]
                }),
            });
            definitions.push(ToolDef {
                name: "fetch".to_string(),
                description: "Alias of fetch_url.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {"url": {"type": "string"}},
                    "required": ["url"]
                }),
            });
        }
        if self.test_command.is_some() {
            definitions.push(ToolDef {
                name: "run_tests".to_string(),
                description: "Run the project's tests, optionally filtered.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "filter": {"type": "string"},
                        "path": {"type": "string"}
                    }
                }),
            });
        }
        if self.git.is_some() {
            for (name, description) in [
                ("git_status", "Show branch and changed files."),
                ("git_diff", "Show the current diff."),
                ("git_log", "Show recent commits."),
                ("git_stage", "Stage paths."),
                ("git_commit", "Commit staged changes."),
                ("git_branch", "Create and switch to a branch."),
                ("git_pr", "Run the configured PR command."),
            ] {
                definitions.push(ToolDef {
                    name: name.to_string(),
                    description: description.to_string(),
                    parameters: json!({"type": "object"}),
                });
            }
        }
        if self.lsp.is_some() {
            definitions.push(ToolDef {
                name: "diagnostics".to_string(),
                description: "Return language-server diagnostics for a file.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {"path": {"type": "string"}},
                    "required": ["path"]
                }),
            });
        }
        if self.browser.is_some() {
            definitions.push(ToolDef {
                name: "browser".to_string(),
                description:
                    "Drive a configured browser: open, click, type, text, screenshot, close."
                        .to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "action": {"type": "string"},
                        "url": {"type": "string"},
                        "selector": {"type": "string"},
                        "text": {"type": "string"},
                        "path": {"type": "string"}
                    },
                    "required": ["action"]
                }),
            });
        }
        if let Some(mcp) = &self.mcp {
            definitions.extend(mcp.tools().await);
        }
        if let Some(plugins) = &self.plugins {
            definitions.extend(plugins.tools().await);
        }
        if self.agents.is_some() && self.config.is_some() {
            definitions.push(ToolDef {
                name: "delegate".to_string(),
                description: "Delegate a self-contained task to a subagent.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "task": {"type": "string"},
                        "agent": {"type": "string"},
                        "max_steps": {"type": "integer"}
                    },
                    "required": ["task"]
                }),
            });
        }
        definitions
    }

    /// Check a permission, request approval when required, and append an audit line.
    pub async fn gate(&self, category: Category, subject: &str) -> Result<(), ToolResult> {
        let decision = self.permissions.check(category, subject);
        match decision {
            Decision::Allow => {
                self.audit(category, subject, "allow", "allow", true);
                Ok(())
            }
            Decision::Deny => {
                self.audit(category, subject, "deny", "deny", false);
                self.emit_json_event(category, subject);
                Err(ToolResult::error(format!(
                    "denied by policy: {} {}",
                    category.as_str(),
                    subject
                )))
            }
            Decision::Ask => match &self.approvals {
                Some(broker) => match broker.ask(category.as_str(), subject).await {
                    Choice::Deny => {
                        self.audit(category, subject, "ask", "deny", false);
                        Err(ToolResult::error(format!(
                            "denied by user: {} {}",
                            category.as_str(),
                            subject
                        )))
                    }
                    Choice::Once => {
                        self.audit(category, subject, "ask", "allow_once", true);
                        Ok(())
                    }
                    Choice::Always => {
                        self.audit(category, subject, "ask", "allow_always", true);
                        Ok(())
                    }
                },
                None => {
                    self.audit(category, subject, "ask", "deny", false);
                    self.emit_json_event(category, subject);
                    Err(ToolResult::error(format!(
                        "requires approval: {} {} (no interactive approver; use --yes or an allow rule)",
                        category.as_str(),
                        subject
                    )))
                }
            },
        }
    }

    fn audit(&self, category: Category, subject: &str, decision: &str, resolved: &str, ok: bool) {
        let entry = crate::permissions::AuditEntry {
            session: &self.audit_session,
            turn: self.audit_turn,
            tool: category.as_str(),
            summary: subject,
            decision,
            resolved,
            ok,
        };
        let _ = crate::permissions::append_audit_in(&self.root.join(".vibe"), &entry);
    }

    fn emit_json_event(&self, category: Category, subject: &str) {
        if !self.permissions.json_events() || std::io::IsTerminal::is_terminal(&std::io::stdout()) {
            return;
        }
        println!(
            "{}",
            json!({
                "event": "permission",
                "category": category.as_str(),
                "subject": subject,
                "decision": "deny",
            })
        );
    }

    fn snapshot_before(&self, relative: &str) {
        if let Ok(mut store) = self.snapshots.lock() {
            store.before(&self.root, relative);
        }
    }

    fn snapshot_after(&self, relative: &str) {
        if let Ok(mut store) = self.snapshots.lock() {
            store.after(&self.root, relative);
        }
    }
}

/// JSON-schema definitions advertised to models that support native tools.
pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "read_file".to_string(),
            description: "Read an entire UTF-8 text file relative to the project root. Reads are never truncated."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path relative to the project root." }
                },
                "required": ["path"]
            }),
        },
        ToolDef {
            name: "write_file".to_string(),
            description: "Create or overwrite a file with the given content.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["path", "content"]
            }),
        },
        ToolDef {
            name: "edit_file".to_string(),
            description: "Replace one exact, unique occurrence of `old` with `new`.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "old": { "type": "string" },
                    "new": { "type": "string" }
                },
                "required": ["path", "old", "new"]
            }),
        },
        ToolDef {
            name: "list_files".to_string(),
            description:
                "List files under a directory (recursive, ignores .git/target/node_modules)."
                    .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Directory relative to the project root. Defaults to '.'." }
                }
            }),
        },
        ToolDef {
            name: "list_directory".to_string(),
            description: "Alias of list_files: list files under a directory.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Directory relative to the project root. Defaults to '.'." }
                }
            }),
        },
        ToolDef {
            name: "find_path".to_string(),
            description: "Find files whose relative path matches a glob (`*`, `**`, `?`)."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Glob such as `src/**/*.rs`." },
                    "path": { "type": "string", "description": "Directory to search. Defaults to '.'." }
                },
                "required": ["pattern"]
            }),
        },
        ToolDef {
            name: "grep".to_string(),
            description: "Search file contents for a literal string and return matching lines."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string" },
                    "path": { "type": "string", "description": "Directory or file to search." },
                    "ignore_case": { "type": "boolean" },
                    "max_results": { "type": "integer" }
                },
                "required": ["pattern"]
            }),
        },
        ToolDef {
            name: "now".to_string(),
            description: "Return the current UTC time in RFC 3339 format.".to_string(),
            parameters: json!({"type": "object", "properties": {}}),
        },
        ToolDef {
            name: "thinking".to_string(),
            description: "Record a private reasoning note for the current task.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "thought": { "type": "string" } },
                "required": ["thought"]
            }),
        },
        ToolDef {
            name: "run_code".to_string(),
            description:
                "Run a short Python, Node.js or shell snippet offline and return its output."
                    .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "language": { "type": "string", "description": "python | node | sh" },
                    "code": { "type": "string" },
                    "timeout_secs": { "type": "integer" }
                },
                "required": ["language", "code"]
            }),
        },
        ToolDef {
            name: "open".to_string(),
            description: "Open a file or URL with the configured browser driver or the OS handler."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "target": { "type": "string" } },
                "required": ["target"]
            }),
        },
        ToolDef {
            name: "execute_command".to_string(),
            description:
                "Run a shell command in the project root and return stdout, stderr and exit code. Set background=true to start it detached."
                    .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string" },
                    "background": { "type": "boolean", "description": "Start detached and return the pid and log path." }
                },
                "required": ["command"]
            }),
        },
        ToolDef {
            name: "save_plan".to_string(),
            description: "Write the current plan to .vibe/plans/ (allowed in plan mode)."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "content": { "type": "string" } },
                "required": ["content"]
            }),
        },
    ]
}

/// Maximum number of read-only tools to run at once (1..=8).
pub fn parallel_limit(raw: &Value) -> usize {
    raw.get("parallel")
        .and_then(|value| value.get("max"))
        .and_then(|value| value.as_u64())
        .unwrap_or(4)
        .clamp(1, 8) as usize
}

/// Tools that only read state can run at the same time. Mutations stay ordered.
pub fn parallel_safe(name: &str) -> bool {
    matches!(
        name,
        "read_file"
            | "list_files"
            | "list_directory"
            | "find_path"
            | "grep"
            | "now"
            | "thinking"
            | "load_skill"
            | "web_search"
            | "fetch_url"
            | "fetch"
            | "diagnostics"
            | "git_status"
            | "git_diff"
            | "git_log"
    )
}

/// Execute a tool by name with already-parsed JSON arguments.
pub async fn execute(name: &str, arguments: &Value, context: &ToolContext) -> ToolResult {
    match name {
        "read_file" => read_file(arguments, context).await,
        "write_file" => write_file(arguments, context).await,
        "edit_file" => edit_file(arguments, context).await,
        "list_files" => list_files(arguments, context).await,
        "list_directory" => list_files(arguments, context).await,
        "find_path" => find_path(arguments, context).await,
        "grep" => grep(arguments, context).await,
        "now" => ToolResult::ok(crate::session::now_rfc3339()),
        "thinking" => thinking(arguments),
        "run_code" => run_code(arguments, context).await,
        "open" => open(arguments, context).await,
        "execute_command" => execute_command(arguments, context).await,
        "save_plan" => save_plan(arguments, context),
        "load_skill" => load_skill(arguments, context).await,
        "web_search" => web_search(arguments, context).await,
        "fetch_url" | "fetch" => fetch_url(arguments, context).await,
        "run_tests" => run_tests(arguments, context).await,
        "git_status" => git_status(context).await,
        "git_diff" => git_diff(arguments, context).await,
        "git_log" => git_log(arguments, context).await,
        "git_stage" => git_stage(arguments, context).await,
        "git_commit" => git_commit(arguments, context).await,
        "git_branch" => git_branch(arguments, context).await,
        "git_pr" => git_pr(context).await,
        "diagnostics" => diagnostics(arguments, context).await,
        "delegate" => delegate(arguments, context).await,
        "browser" => browser_action(arguments, context).await,
        other => {
            if other.starts_with("plugin__") {
                let Some(plugins) = &context.plugins else {
                    return ToolResult::error("plugin support is not configured".to_string());
                };
                if let Err(error) = context.gate(Category::Network, other).await {
                    return error;
                }
                return match plugins.call(other, arguments).await {
                    Ok(output) => ToolResult::ok(output),
                    Err(error) => ToolResult::error(error),
                };
            }
            if other.contains("__") {
                let Some(mcp) = &context.mcp else {
                    return ToolResult::error("MCP support is not configured".to_string());
                };
                if let Err(error) = context.gate(Category::Network, other).await {
                    return error;
                }
                return match mcp.call(other, arguments).await {
                    Ok(output) => ToolResult::ok(output),
                    Err(error) => ToolResult::error(error),
                };
            }
            ToolResult::error(format!("unknown tool `{other}`"))
        }
    }
}

async fn load_skill(arguments: &Value, context: &ToolContext) -> ToolResult {
    let name = match string_arg(arguments, "name") {
        Ok(name) => name,
        Err(error) => return error,
    };
    let Some(skills) = &context.skills else {
        return ToolResult::error("skills are not configured".to_string());
    };
    if let Err(error) = context.gate(Category::Read, name).await {
        return error;
    }
    match skills.load_body(name) {
        Ok(body) => ToolResult::ok(body),
        Err(error) => ToolResult::error(error),
    }
}

async fn web_search(arguments: &Value, context: &ToolContext) -> ToolResult {
    let query = match string_arg(arguments, "query") {
        Ok(query) => query,
        Err(error) => return error,
    };
    let Some(web) = &context.web else {
        return ToolResult::error("web search is not configured".to_string());
    };
    if let Err(error) = context.gate(Category::Network, query).await {
        return error;
    }
    let limit = arguments
        .get("max_results")
        .and_then(|value| value.as_u64())
        .unwrap_or(5) as usize;
    match web.search(query, limit).await {
        Ok(results) if results.is_empty() => ToolResult::ok("no results"),
        Ok(results) => {
            let text = results
                .iter()
                .enumerate()
                .map(|(index, result)| {
                    format!(
                        "{}. {}\n   {}\n   {}",
                        index + 1,
                        result.title,
                        result.url,
                        result.snippet
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            ToolResult::ok(text)
        }
        Err(error) => ToolResult::error(error),
    }
}

async fn fetch_url(arguments: &Value, context: &ToolContext) -> ToolResult {
    let url = match string_arg(arguments, "url") {
        Ok(url) => url,
        Err(error) => return error,
    };
    let Some(web) = &context.web else {
        return ToolResult::error("web search is not configured".to_string());
    };
    if let Err(error) = context.gate(Category::Network, url).await {
        return error;
    }
    match web.fetch_url(url).await {
        Ok(text) => ToolResult::ok(text),
        Err(error) => ToolResult::error(error),
    }
}

async fn run_tests(arguments: &Value, context: &ToolContext) -> ToolResult {
    let Some(command) = &context.test_command else {
        return ToolResult::error("no test command configured".to_string());
    };
    let mut command = command.clone();
    if let Some(filter) = arguments.get("filter").and_then(|value| value.as_str()) {
        command = testrunner::with_filter(&command, filter);
    }
    if let Err(error) = context.gate(Category::Shell, &command.label).await {
        return error;
    }
    let root = arguments
        .get("path")
        .and_then(|value| value.as_str())
        .map(|path| context.root.join(path))
        .unwrap_or_else(|| context.root.clone());
    let timeout = context
        .raw
        .get("test")
        .and_then(|value| value.get("timeout_secs"))
        .and_then(|value| value.as_u64())
        .unwrap_or(300);
    let outcome = testrunner::run(&root, &command, timeout).await;
    ToolResult {
        ok: outcome.ok,
        output: format!("{}\n{}", outcome.summary, outcome.output),
    }
}

async fn git_status(context: &ToolContext) -> ToolResult {
    let Some(git) = &context.git else {
        return ToolResult::error("git is not available".to_string());
    };
    if let Err(error) = context.gate(Category::Read, "git status").await {
        return error;
    }
    match git.status().await {
        Ok(output) => ToolResult::ok(output),
        Err(error) => ToolResult::error(error),
    }
}

async fn git_diff(arguments: &Value, context: &ToolContext) -> ToolResult {
    let Some(git) = &context.git else {
        return ToolResult::error("git is not available".to_string());
    };
    let path = arguments.get("path").and_then(|value| value.as_str());
    let staged = arguments
        .get("staged")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    if let Err(error) = context
        .gate(Category::Read, path.unwrap_or("git diff"))
        .await
    {
        return error;
    }
    match git.diff(path, staged).await {
        Ok(output) => ToolResult::ok(output),
        Err(error) => ToolResult::error(error),
    }
}

async fn git_log(arguments: &Value, context: &ToolContext) -> ToolResult {
    let Some(git) = &context.git else {
        return ToolResult::error("git is not available".to_string());
    };
    let count = arguments
        .get("count")
        .and_then(|value| value.as_u64())
        .unwrap_or(10) as usize;
    match git.log(count).await {
        Ok(output) => ToolResult::ok(output),
        Err(error) => ToolResult::error(error),
    }
}

async fn git_stage(arguments: &Value, context: &ToolContext) -> ToolResult {
    let Some(git) = &context.git else {
        return ToolResult::error("git is not available".to_string());
    };
    let paths: Vec<String> = arguments
        .get("paths")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    for path in &paths {
        if let Err(error) = context.gate(Category::Edit, path).await {
            return error;
        }
    }
    match git.stage(&paths).await {
        Ok(output) => ToolResult::ok(output),
        Err(error) => ToolResult::error(error),
    }
}

async fn git_commit(arguments: &Value, context: &ToolContext) -> ToolResult {
    let Some(git) = &context.git else {
        return ToolResult::error("git is not available".to_string());
    };
    let message = match string_arg(arguments, "message") {
        Ok(message) => message,
        Err(error) => return error,
    };
    if let Err(error) = context.gate(Category::Edit, "git commit").await {
        return error;
    }
    match git.commit(message).await {
        Ok(output) => ToolResult::ok(output),
        Err(error) => ToolResult::error(error),
    }
}

async fn git_branch(arguments: &Value, context: &ToolContext) -> ToolResult {
    let Some(git) = &context.git else {
        return ToolResult::error("git is not available".to_string());
    };
    let name = match string_arg(arguments, "name") {
        Ok(name) => name,
        Err(error) => return error,
    };
    if let Err(error) = context.gate(Category::Edit, name).await {
        return error;
    }
    match git.branch(name).await {
        Ok(output) => ToolResult::ok(output),
        Err(error) => ToolResult::error(error),
    }
}

async fn git_pr(context: &ToolContext) -> ToolResult {
    let Some(git) = &context.git else {
        return ToolResult::error("git is not available".to_string());
    };
    if let Err(error) = context.gate(Category::Network, "git pr").await {
        return error;
    }
    match git.pr(&context.raw).await {
        Ok(output) => ToolResult::ok(output),
        Err(error) => ToolResult::error(error),
    }
}

async fn diagnostics(arguments: &Value, context: &ToolContext) -> ToolResult {
    let path = match string_arg(arguments, "path") {
        Ok(path) => path,
        Err(error) => return error,
    };
    let Some(config) = &context.lsp else {
        return ToolResult::error("no language server configured".to_string());
    };
    if let Err(error) = context.gate(Category::Read, path).await {
        return error;
    }
    match crate::lsp::diagnostics(&context.root, config, path).await {
        Ok(items) if items.is_empty() => ToolResult::ok("no diagnostics".to_string()),
        Ok(items) => ToolResult::ok(
            items
                .iter()
                .take(50)
                .map(|item| item.format())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        Err(error) => ToolResult::error(error),
    }
}

async fn delegate(arguments: &Value, context: &ToolContext) -> ToolResult {
    let task = match string_arg(arguments, "task") {
        Ok(task) => task,
        Err(error) => return error,
    };
    let Some(agents) = &context.agents else {
        return ToolResult::error("subagents are not configured".to_string());
    };
    let definition = match arguments.get("agent").and_then(|value| value.as_str()) {
        Some(name) => match agents.get(name).cloned() {
            Some(definition) => definition,
            None => return ToolResult::error(format!("unknown agent `{name}`")),
        },
        None => match agents.first().cloned() {
            Some(definition) => definition,
            None => return ToolResult::error("no agent definitions found".to_string()),
        },
    };
    let Some(config) = &context.config else {
        return ToolResult::error("subagents require configuration".to_string());
    };

    let future = Box::pin(crate::subagents::run(
        config,
        &definition,
        task,
        "subagent",
        false,
        context.mode.is_plan(),
    ));
    match future.await {
        Ok(output) => ToolResult::ok(output),
        Err(error) => ToolResult::error(error),
    }
}

async fn browser_action(arguments: &Value, context: &ToolContext) -> ToolResult {
    let Some(config) = &context.browser else {
        return ToolResult::error("browser is not configured".to_string());
    };
    let action = arguments
        .get("action")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if !matches!(
        action,
        "open" | "click" | "type" | "text" | "screenshot" | "close"
    ) {
        return ToolResult::error(format!("unknown browser action `{action}`"));
    }
    if let Err(error) = context.gate(Category::Browser, action).await {
        return error;
    }

    let mut session = context.browser_session.lock().await;

    if action == "close" {
        return match session.take() {
            Some(browser) => {
                browser.close().await;
                ToolResult::ok("closed")
            }
            None => ToolResult::ok("already closed"),
        };
    }

    if session.is_none() {
        match Browser::start(&context.root, config.clone()).await {
            Ok(browser) => *session = Some(browser),
            Err(error) => return ToolResult::error(error),
        }
    }
    let browser = match session.as_mut() {
        Some(browser) => browser,
        None => return ToolResult::error("browser session is unavailable".to_string()),
    };

    let text_argument = |key: &str| arguments.get(key).and_then(|value| value.as_str());
    let result = match action {
        "open" => match text_argument("url") {
            Some(url) => browser.open(url).await,
            None => Err("missing `url`".to_string()),
        },
        "click" => match text_argument("selector") {
            Some(selector) => browser.click(selector).await,
            None => Err("missing `selector`".to_string()),
        },
        "type" => match (text_argument("selector"), text_argument("text")) {
            (Some(selector), Some(text)) => browser.type_text(selector, text).await,
            _ => Err("missing `selector` or `text`".to_string()),
        },
        "text" => match text_argument("selector") {
            Some(selector) => browser.text(selector).await,
            None => Err("missing `selector`".to_string()),
        },
        "screenshot" => browser.screenshot(text_argument("path")).await,
        _ => unreachable!(),
    };

    match result {
        Ok(output) => ToolResult::ok(output),
        Err(error) => ToolResult::error(error),
    }
}

fn string_arg<'a>(arguments: &'a Value, key: &str) -> Result<&'a str, ToolResult> {
    arguments
        .get(key)
        .and_then(|value| value.as_str())
        .ok_or_else(|| ToolResult::error(format!("missing string argument `{key}`")))
}

async fn read_file(arguments: &Value, context: &ToolContext) -> ToolResult {
    let path = match string_arg(arguments, "path").and_then(|raw| resolve(&context.root, raw)) {
        Ok(path) => path,
        Err(error) => return error,
    };
    let relative = relative(&context.root, &path);
    if let Err(error) = context.gate(Category::Read, &relative).await {
        return error;
    }

    let limit = context
        .raw
        .get("read")
        .and_then(|value| value.get("max_bytes"))
        .and_then(|value| value.as_u64())
        .unwrap_or(DEFAULT_READ_BYTES);

    match std::fs::metadata(&path) {
        Ok(meta) if meta.len() > limit => {
            return ToolResult::error(format!(
                "file is {} bytes, above read.max_bytes={limit}; reads are never truncated, so raise read.max_bytes or read a smaller file",
                meta.len()
            ))
        }
        Ok(_) => {}
        Err(error) => return ToolResult::error(format!("cannot stat {}: {error}", path.display())),
    }

    match std::fs::read_to_string(&path) {
        Ok(content) => ToolResult::ok(content),
        Err(error) => ToolResult::error(format!("cannot read {}: {error}", path.display())),
    }
}

async fn write_file(arguments: &Value, context: &ToolContext) -> ToolResult {
    let path = match string_arg(arguments, "path").and_then(|raw| resolve(&context.root, raw)) {
        Ok(path) => path,
        Err(error) => return error,
    };
    let content = match string_arg(arguments, "content") {
        Ok(content) => content,
        Err(error) => return error,
    };
    let relative = relative(&context.root, &path);
    if let Err(error) = context.gate(Category::Edit, &relative).await {
        return error;
    }

    context.snapshot_before(&relative);
    if let Some(parent) = path.parent() {
        if let Err(error) = std::fs::create_dir_all(parent) {
            return ToolResult::error(format!("cannot create {}: {error}", parent.display()));
        }
    }
    if let Err(error) = std::fs::write(&path, content) {
        return ToolResult::error(format!("cannot write {}: {error}", path.display()));
    }
    context.snapshot_after(&relative);

    let mut output = format!("wrote {} bytes to {}", content.len(), relative);
    append_format(&mut output, context, &relative);
    append_verify_after_edit(&mut output, context, &relative).await;
    append_diagnostics(&mut output, context, &relative).await;
    ToolResult::ok(output)
}

async fn edit_file(arguments: &Value, context: &ToolContext) -> ToolResult {
    let path = match string_arg(arguments, "path").and_then(|raw| resolve(&context.root, raw)) {
        Ok(path) => path,
        Err(error) => return error,
    };
    let old = match string_arg(arguments, "old") {
        Ok(old) => old,
        Err(error) => return error,
    };
    let new = match string_arg(arguments, "new") {
        Ok(new) => new,
        Err(error) => return error,
    };
    let relative = relative(&context.root, &path);
    if let Err(error) = context.gate(Category::Edit, &relative).await {
        return error;
    }

    let current = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) => return ToolResult::error(format!("cannot read {}: {error}", path.display())),
    };

    let matches = current.matches(old).count();
    if matches == 0 {
        return ToolResult::error(format!("`old` text not found in {relative}"));
    }
    if matches > 1 {
        return ToolResult::error(format!(
            "`old` text appears {matches} times in {relative}; include more context"
        ));
    }

    context.snapshot_before(&relative);
    let updated = current.replacen(old, new, 1);
    if let Err(error) = std::fs::write(&path, updated) {
        return ToolResult::error(format!("cannot write {}: {error}", path.display()));
    }
    context.snapshot_after(&relative);

    let mut output = format!("edited {relative}");
    append_format(&mut output, context, &relative);
    append_verify_after_edit(&mut output, context, &relative).await;
    append_diagnostics(&mut output, context, &relative).await;
    ToolResult::ok(output)
}

fn append_format(output: &mut String, context: &ToolContext, relative: &str) {
    if !context.formatters.is_enabled() {
        return;
    }
    let outcome = context.formatters.run(&context.root, relative);
    if outcome.ran {
        output.push('\n');
        output.push_str(&outcome.message);
    }
}

async fn append_verify_after_edit(output: &mut String, context: &ToolContext, relative: &str) {
    let verify = context
        .raw
        .get("verify")
        .and_then(|value| value.as_str())
        .unwrap_or("off");
    if verify != "after_edit" {
        return;
    }
    let Some(command) = &context.test_command else {
        return;
    };
    let filter = std::path::Path::new(relative)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty());
    let command = match filter {
        Some(filter) => testrunner::with_filter(command, filter),
        None => command.clone(),
    };
    if let Err(error) = context.gate(Category::Shell, &command.label).await {
        output.push_str(&format!("\nverification skipped: {}", error.output));
        return;
    }
    let timeout = context
        .raw
        .get("test")
        .and_then(|value| value.get("timeout_secs"))
        .and_then(|value| value.as_u64())
        .unwrap_or(300);
    let outcome = testrunner::run(&context.root, &command, timeout).await;
    output.push_str(&format!(
        "\nverification ({}): {}",
        command.label, outcome.summary
    ));
}

async fn append_diagnostics(output: &mut String, context: &ToolContext, relative: &str) {
    let Some(config) = &context.lsp else {
        return;
    };
    if config.for_path(relative).is_none() {
        return;
    }
    match crate::lsp::diagnostics(&context.root, config, relative).await {
        Ok(items) if !items.is_empty() => {
            output.push_str("\ndiagnostics:\n");
            for item in items {
                output.push_str(&item.format());
                output.push('\n');
            }
        }
        Ok(_) => {}
        Err(error) => {
            output.push_str(&format!("\ndiagnostics unavailable: {error}"));
        }
    }
}

async fn list_files(arguments: &Value, context: &ToolContext) -> ToolResult {
    let requested = arguments
        .get("path")
        .and_then(|value| value.as_str())
        .unwrap_or(".");
    let base = match resolve(&context.root, requested) {
        Ok(path) => path,
        Err(error) => return error,
    };
    let relative = relative(&context.root, &base);
    if let Err(error) = context.gate(Category::Read, &relative).await {
        return error;
    }

    let mut entries = Vec::new();
    walk(&base, &context.root, &mut entries, 0);
    if entries.is_empty() {
        return ToolResult::ok("(empty)");
    }
    ToolResult::ok(entries.join("\n"))
}

fn save_plan(arguments: &Value, context: &ToolContext) -> ToolResult {
    let content = match string_arg(arguments, "content") {
        Ok(content) => content,
        Err(error) => return error,
    };
    let dir = context.root.join(".vibe/plans");
    if let Err(error) = std::fs::create_dir_all(&dir) {
        return ToolResult::error(format!("cannot create plan directory: {error}"));
    }
    let name = crate::session::now_rfc3339().replace(':', "-");
    let path = dir.join(format!("{name}.md"));
    match std::fs::write(&path, content) {
        Ok(()) => ToolResult::ok(format!("plan saved to {}", path.display())),
        Err(error) => ToolResult::error(format!("cannot write plan: {error}")),
    }
}

fn walk(directory: &Path, root: &Path, entries: &mut Vec<String>, depth: usize) {
    if depth > 8 || entries.len() >= MAX_LIST_ENTRIES {
        return;
    }
    let Ok(reader) = std::fs::read_dir(directory) else {
        return;
    };
    let mut children: Vec<PathBuf> = reader.flatten().map(|entry| entry.path()).collect();
    children.sort();

    for child in children {
        if entries.len() >= MAX_LIST_ENTRIES {
            return;
        }
        let name = child
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        if matches!(
            name.as_str(),
            ".git" | "target" | "node_modules" | ".venv" | ".vibe"
        ) {
            continue;
        }
        if child.is_dir() {
            walk(&child, root, entries, depth + 1);
        } else {
            entries.push(relative(root, &child));
        }
    }
}

async fn find_path(arguments: &Value, context: &ToolContext) -> ToolResult {
    let pattern = match string_arg(arguments, "pattern") {
        Ok(pattern) => pattern,
        Err(error) => return error,
    };
    let requested = arguments
        .get("path")
        .and_then(|value| value.as_str())
        .unwrap_or(".");
    let base = match resolve(&context.root, requested) {
        Ok(path) => path,
        Err(error) => return error,
    };
    if let Err(error) = context.gate(Category::Read, &pattern).await {
        return error;
    }

    let mut entries = Vec::new();
    walk(&base, &context.root, &mut entries, 0);
    let mut matches: Vec<String> = entries
        .into_iter()
        .filter(|path| {
            crate::permissions::glob_match(&pattern, path)
                || (!pattern.contains('/')
                    && Path::new(path)
                        .file_name()
                        .map(|name| {
                            crate::permissions::glob_match(&pattern, &name.to_string_lossy())
                        })
                        .unwrap_or(false))
        })
        .collect();
    matches.sort();
    matches.dedup();
    if matches.is_empty() {
        ToolResult::ok("(no matches)")
    } else {
        ToolResult::ok(matches.join("\n"))
    }
}

async fn grep(arguments: &Value, context: &ToolContext) -> ToolResult {
    let pattern = match string_arg(arguments, "pattern") {
        Ok(pattern) => pattern,
        Err(error) => return error,
    };
    if pattern.is_empty() {
        return ToolResult::error("pattern is empty".to_string());
    }
    let requested = arguments
        .get("path")
        .and_then(|value| value.as_str())
        .unwrap_or(".");
    let base = match resolve(&context.root, requested) {
        Ok(path) => path,
        Err(error) => return error,
    };
    if let Err(error) = context.gate(Category::Read, &pattern).await {
        return error;
    }

    let ignore_case = arguments
        .get("ignore_case")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let limit = arguments
        .get("max_results")
        .and_then(|value| value.as_u64())
        .unwrap_or(50)
        .clamp(1, 200) as usize;
    let needle = if ignore_case {
        pattern.to_lowercase()
    } else {
        pattern.to_string()
    };

    let files = if base.is_file() {
        vec![base.clone()]
    } else {
        let mut entries = Vec::new();
        walk(&base, &context.root, &mut entries, 0);
        entries
            .into_iter()
            .map(|path| context.root.join(path))
            .collect()
    };

    let mut matches = Vec::new();
    'files: for file in files {
        let Ok(meta) = std::fs::metadata(&file) else {
            continue;
        };
        if meta.len() > MAX_GREP_BYTES {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let relative = relative(&context.root, &file);
        for (index, line) in text.lines().enumerate() {
            let haystack = if ignore_case {
                line.to_lowercase()
            } else {
                line.to_string()
            };
            if haystack.contains(&needle) {
                let trimmed: String = line.chars().take(300).collect();
                matches.push(format!("{relative}:{}:{trimmed}", index + 1));
                if matches.len() >= limit {
                    break 'files;
                }
            }
        }
    }

    if matches.is_empty() {
        ToolResult::ok("(no matches)")
    } else {
        ToolResult::ok(matches.join("\n"))
    }
}

fn thinking(arguments: &Value) -> ToolResult {
    let thought = match string_arg(arguments, "thought") {
        Ok(thought) => thought,
        Err(error) => return error,
    };
    ToolResult::ok(format!(
        "reasoning recorded ({} characters)",
        thought.chars().count()
    ))
}

async fn run_code(arguments: &Value, context: &ToolContext) -> ToolResult {
    let language = match string_arg(arguments, "language") {
        Ok(language) => language.to_ascii_lowercase(),
        Err(error) => return error,
    };
    let code = match string_arg(arguments, "code") {
        Ok(code) => code,
        Err(error) => return error,
    };
    let (program, extension) = match language.as_str() {
        "python" | "python3" => ("python3", "py"),
        "node" | "javascript" | "js" => ("node", "js"),
        "sh" | "bash" | "shell" => {
            #[cfg(windows)]
            {
                ("cmd", "bat")
            }
            #[cfg(not(windows))]
            {
                ("sh", "sh")
            }
        }
        other => {
            return ToolResult::error(format!(
                "unsupported language `{other}`; use python, node or sh"
            ))
        }
    };
    if let Err(error) = context
        .gate(Category::Shell, &format!("run_code {language}"))
        .await
    {
        return error;
    }

    let dir = context.root.join(".vibe/run");
    if let Err(error) = std::fs::create_dir_all(&dir) {
        return ToolResult::error(format!("cannot create run directory: {error}"));
    }
    let path = dir.join(format!("{}.{extension}", crate::session::new_id()));
    if let Err(error) = std::fs::write(&path, code) {
        return ToolResult::error(format!("cannot write snippet: {error}"));
    }

    let timeout = Duration::from_secs(
        arguments
            .get("timeout_secs")
            .and_then(|value| value.as_u64())
            .unwrap_or(60)
            .clamp(5, 600),
    );
    let mut process = Command::new(program);
    #[cfg(windows)]
    if program == "cmd" {
        process.arg("/C");
    }
    let child = process
        .arg(&path)
        .current_dir(&context.root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    let child = match child {
        Ok(child) => child,
        Err(error) => {
            let _ = std::fs::remove_file(&path);
            return ToolResult::error(format!("cannot run {program}: {error}"));
        }
    };

    let outcome = match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(output)) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let code = output.status.code().unwrap_or(-1);
            ToolResult {
                ok: output.status.success(),
                output: format!(
                    "stdout:\n{}\nstderr:\n{}\nexit_code: {code}",
                    stdout.trim_end(),
                    stderr.trim_end()
                ),
            }
        }
        Ok(Err(error)) => ToolResult::error(format!("{program} failed: {error}")),
        Err(_) => ToolResult::error(format!("{program} timed out after {}s", timeout.as_secs())),
    };
    let _ = std::fs::remove_file(&path);
    outcome
}

async fn open(arguments: &Value, context: &ToolContext) -> ToolResult {
    let target = match string_arg(arguments, "target") {
        Ok(target) => target,
        Err(error) => return error,
    };
    if let Err(error) = context.gate(Category::Browser, &target).await {
        return error;
    }

    let is_url = target.starts_with("http://") || target.starts_with("https://");
    let open_target = if is_url {
        if let Some(config) = context.browser.clone() {
            return match Browser::start(&context.root, config).await {
                Ok(mut browser) => {
                    let result = browser.open(&target).await;
                    browser.close().await;
                    match result {
                        Ok(output) => ToolResult::ok(output),
                        Err(error) => ToolResult::error(error),
                    }
                }
                Err(error) => ToolResult::error(error),
            };
        }
        target.to_string()
    } else {
        let path = match resolve(&context.root, &target) {
            Ok(path) => path,
            Err(error) => return error,
        };
        if !path.exists() {
            return ToolResult::error(format!("{} does not exist", path.display()));
        }
        path.display().to_string()
    };

    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("cmd");
        command.arg("/C").arg("start").arg("");
        command
    };
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let mut command = std::process::Command::new("xdg-open");

    command
        .arg(&open_target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match command.spawn() {
        Ok(_) => ToolResult::ok(format!("opened {open_target}")),
        Err(error) => ToolResult::error(format!("cannot open {open_target}: {error}")),
    }
}

#[cfg(windows)]
fn shell_command(command: &str) -> Command {
    let mut process = Command::new("cmd");
    process.arg("/C").arg(command);
    process
}

#[cfg(not(windows))]
fn shell_command(command: &str) -> Command {
    let mut process = Command::new("sh");
    process.arg("-c").arg(command);
    process
}

async fn execute_command(arguments: &Value, context: &ToolContext) -> ToolResult {
    let command = match string_arg(arguments, "command") {
        Ok(command) => command,
        Err(error) => return error,
    };
    if let Err(error) = context.gate(Category::Shell, command).await {
        return error;
    }
    let background = arguments
        .get("background")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    if background {
        return background_command(command, context).await;
    }

    let child = shell_command(command)
        .current_dir(&context.root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();

    let child = match child {
        Ok(child) => child,
        Err(error) => return ToolResult::error(format!("cannot spawn command: {error}")),
    };

    match tokio::time::timeout(COMMAND_TIMEOUT, child.wait_with_output()).await {
        Ok(Ok(output)) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let code = output.status.code().unwrap_or(-1);
            ToolResult {
                ok: output.status.success(),
                output: format!(
                    "stdout:\n{}\nstderr:\n{}\nexit_code: {code}",
                    stdout.trim_end(),
                    stderr.trim_end()
                ),
            }
        }
        Ok(Err(error)) => ToolResult::error(format!("command failed: {error}")),
        Err(_) => ToolResult::error(format!(
            "command timed out after {}s",
            COMMAND_TIMEOUT.as_secs()
        )),
    }
}

/// Start a detached shell command and return its pid and log path.
async fn background_command(command: &str, context: &ToolContext) -> ToolResult {
    #[cfg(not(unix))]
    {
        let _ = (command, context);
        return ToolResult::error("background commands are only supported on Unix".to_string());
    }

    #[cfg(unix)]
    {
        let dir = context.root.join(".vibe/logs");
        if let Err(error) = std::fs::create_dir_all(&dir) {
            return ToolResult::error(format!("cannot create log directory: {error}"));
        }
        let log = dir.join(format!("background-{}.log", crate::session::new_id()));
        let script = format!(
            "nohup sh -c {} > {} 2>&1 & echo $!",
            shell_quote(command),
            shell_quote(&log.to_string_lossy())
        );

        let child = Command::new("sh")
            .arg("-c")
            .arg(script)
            .current_dir(&context.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn();
        let child = match child {
            Ok(child) => child,
            Err(error) => {
                return ToolResult::error(format!("cannot start background command: {error}"))
            }
        };

        match tokio::time::timeout(Duration::from_secs(10), child.wait_with_output()).await {
            Ok(Ok(output)) if output.status.success() => {
                let pid = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if pid.is_empty() {
                    return ToolResult::error(
                        "background command did not report a pid".to_string(),
                    );
                }
                ToolResult::ok(format!(
                    "started background pid {pid}\nlog: {}",
                    relative(&context.root, &log)
                ))
            }
            Ok(Ok(output)) => ToolResult::error(format!(
                "cannot start background command: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )),
            Ok(Err(error)) => ToolResult::error(format!("background command failed: {error}")),
            Err(_) => ToolResult::error("background command did not start within 10s".to_string()),
        }
    }
}

#[cfg(unix)]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Resolve a user path against the project root, rejecting escapes.
pub fn resolve(root: &Path, candidate: &str) -> Result<PathBuf, ToolResult> {
    resolve_public(root, candidate).map_err(ToolResult::error)
}

/// Same as [`resolve`] but with a string error for use by other modules.
pub fn resolve_public(root: &Path, candidate: &str) -> Result<PathBuf, String> {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let raw = Path::new(candidate);
    let joined = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        root.join(raw)
    };
    let normalized = normalize(&joined);

    if !normalized.starts_with(&root) {
        return Err(format!("path `{candidate}` escapes the project root"));
    }
    Ok(normalized)
}

/// Lexically normalise a path without touching the filesystem.
pub fn normalize(path: &Path) -> PathBuf {
    let mut output = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                output.pop();
            }
            Component::CurDir => {}
            other => output.push(other.as_os_str()),
        }
    }
    output
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .map(|value| value.display().to_string())
        .unwrap_or_else(|_| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::permissions::Engine;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vibe-tools-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn context(root: &Path) -> ToolContext {
        let raw = serde_json::json!({
            "permissions": {"read": "allow", "edit": "allow", "shell": "allow"}
        });
        let permissions = Engine::from_config(&raw, Mode::Build, true, false);
        let snapshots = Arc::new(Mutex::new(SnapshotStore::new(
            root.join(".vibe/snapshots"),
            "test",
            1,
            true,
        )));
        ToolContext::new(
            root.to_path_buf(),
            Mode::Build,
            permissions,
            snapshots,
            FormatterSet::default(),
        )
    }

    #[test]
    fn rejects_parent_escape() {
        let root = temp_root("escape");
        assert!(resolve(&root, "../outside").is_err());
    }

    #[test]
    fn resolves_nested_paths() {
        let root = temp_root("nested");
        assert!(resolve(&root, "src/main.rs")
            .unwrap()
            .ends_with("src/main.rs"));
    }

    #[test]
    fn normalizes_dot_segments() {
        assert_eq!(
            normalize(Path::new("/a/b/../c/./d")),
            PathBuf::from("/a/c/d")
        );
    }

    #[tokio::test]
    async fn edit_requires_unique_match() {
        let root = temp_root("edit");
        let ctx = context(&root);
        std::fs::write(root.join("dup.txt"), "x\nx\n").unwrap();
        let result = edit_file(
            &serde_json::json!({"path": "dup.txt", "old": "x", "new": "y"}),
            &ctx,
        )
        .await;
        assert!(!result.ok);
        assert!(result.output.contains("appears 2 times"));
    }

    #[tokio::test]
    async fn edit_replaces_exactly_once() {
        let root = temp_root("edit-ok");
        let ctx = context(&root);
        std::fs::write(root.join("one.txt"), "hello world").unwrap();
        let result = edit_file(
            &serde_json::json!({"path": "one.txt", "old": "world", "new": "rust"}),
            &ctx,
        )
        .await;
        assert!(result.ok, "{}", result.output);
        assert_eq!(
            std::fs::read_to_string(root.join("one.txt")).unwrap(),
            "hello rust"
        );
    }

    #[tokio::test]
    async fn write_then_read_roundtrips() {
        let root = temp_root("roundtrip");
        let ctx = context(&root);
        let write = write_file(
            &serde_json::json!({"path": "a/b.txt", "content": "data"}),
            &ctx,
        )
        .await;
        assert!(write.ok, "{}", write.output);
        let read = read_file(&serde_json::json!({"path": "a/b.txt"}), &ctx).await;
        assert!(read.ok);
        assert_eq!(read.output, "data");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn command_reports_exit_code() {
        let root = temp_root("cmd");
        let ctx = context(&root);
        let result = execute(
            "execute_command",
            &serde_json::json!({"command": "exit 3"}),
            &ctx,
        )
        .await;
        assert!(!result.ok);
        assert!(result.output.contains("exit_code: 3"));
    }

    #[tokio::test]
    async fn reads_entire_file_and_rejects_oversized_instead_of_truncating() {
        let root = temp_root("full-read");
        let ctx = context(&root);
        let content = "a".repeat(600 * 1024);
        std::fs::write(root.join("big.txt"), &content).unwrap();

        let full = read_file(&serde_json::json!({"path": "big.txt"}), &ctx).await;
        assert!(full.ok, "{}", full.output);
        assert_eq!(full.output.len(), content.len());

        let mut small_limit = context(&root);
        small_limit.raw = serde_json::json!({"read": {"max_bytes": 1024}});
        let oversized = read_file(&serde_json::json!({"path": "big.txt"}), &small_limit).await;
        assert!(!oversized.ok);
        assert!(oversized.output.contains("above read.max_bytes=1024"));
        assert!(oversized.output.contains("never truncated"));
        assert!(!oversized.output.contains(&content));
    }

    #[tokio::test]
    async fn find_path_grep_and_alias_work() {
        let root = temp_root("search-tools");
        let ctx = context(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "const NEEDLE: &str = \"x\";\n").unwrap();
        std::fs::write(root.join("src/b.rs"), "fn other() {}\n").unwrap();

        let found = execute(
            "find_path",
            &serde_json::json!({"pattern": "**/*.rs"}),
            &ctx,
        )
        .await;
        assert!(found.ok, "{}", found.output);
        assert!(found.output.contains("src/a.rs"), "{}", found.output);
        assert!(found.output.contains("src/b.rs"), "{}", found.output);

        let hit = execute("grep", &serde_json::json!({"pattern": "NEEDLE"}), &ctx).await;
        assert!(hit.ok, "{}", hit.output);
        assert!(hit.output.contains("src/a.rs:1:"), "{}", hit.output);

        let insensitive = execute(
            "grep",
            &serde_json::json!({"pattern": "needle", "ignore_case": true}),
            &ctx,
        )
        .await;
        assert!(insensitive.ok, "{}", insensitive.output);
        assert!(
            insensitive.output.contains("src/a.rs:1:"),
            "{}",
            insensitive.output
        );

        let listed = execute("list_directory", &serde_json::json!({}), &ctx).await;
        assert!(listed.ok, "{}", listed.output);
        assert!(listed.output.contains("src/a.rs"), "{}", listed.output);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn run_code_executes_shell_and_rejects_unknown_language() {
        let root = temp_root("run-code");
        let ctx = context(&root);

        let result = execute(
            "run_code",
            &serde_json::json!({"language": "sh", "code": "echo hi"}),
            &ctx,
        )
        .await;
        assert!(result.ok, "{}", result.output);
        assert!(result.output.contains("hi"), "{}", result.output);
        assert!(root.join(".vibe/run").is_dir());

        let unsupported = execute(
            "run_code",
            &serde_json::json!({"language": "ruby", "code": "puts 1"}),
            &ctx,
        )
        .await;
        assert!(!unsupported.ok);
        assert!(unsupported.output.contains("unsupported language"));
    }

    #[tokio::test]
    async fn now_thinking_and_parallel_classification() {
        let root = temp_root("misc-tools");
        let ctx = context(&root);
        let now = execute("now", &serde_json::json!({}), &ctx).await;
        assert!(now.ok);
        assert!(now.output.ends_with('Z'), "{}", now.output);

        let thought = execute(
            "thinking",
            &serde_json::json!({"thought": "check the parser"}),
            &ctx,
        )
        .await;
        assert!(thought.ok);
        assert!(thought.output.contains("reasoning recorded"));

        assert!(parallel_safe("read_file"));
        assert!(parallel_safe("grep"));
        assert!(!parallel_safe("write_file"));
        assert!(!parallel_safe("execute_command"));
        assert_eq!(parallel_limit(&serde_json::json!({})), 4);
        assert_eq!(
            parallel_limit(&serde_json::json!({"parallel": {"max": 9}})),
            8
        );
        assert_eq!(
            parallel_limit(&serde_json::json!({"parallel": {"max": 0}})),
            1
        );

        let missing = execute(
            "open",
            &serde_json::json!({"target": "does-not-exist.txt"}),
            &ctx,
        )
        .await;
        assert!(!missing.ok);
        assert!(
            missing.output.contains("does not exist"),
            "{}",
            missing.output
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn background_command_reports_pid() {
        let root = temp_root("background-command");
        let ctx = context(&root);
        let result = execute(
            "execute_command",
            &serde_json::json!({
                "command": "echo background-ok >/dev/null",
                "background": true
            }),
            &ctx,
        )
        .await;
        assert!(result.ok, "{}", result.output);
        assert!(
            result.output.contains("started background pid"),
            "{}",
            result.output
        );
        assert!(root.join(".vibe/logs").is_dir());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn edit_reports_diagnostics_from_configured_lsp() {
        use crate::lsp::ServerConfig;
        use std::process::Command;

        let available = Command::new("python3")
            .arg("--version")
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false);
        if !available {
            eprintln!("skipping: python3 is not available");
            return;
        }

        let root = temp_root("edit-diagnostics");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]").unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lsp_server.py");
        let config = LspConfig {
            servers: vec![ServerConfig {
                name: "fixture".to_string(),
                command: "python3".to_string(),
                args: vec!["-u".to_string(), fixture.display().to_string()],
                extensions: vec![".rs".to_string()],
                root_markers: vec!["Cargo.toml".to_string()],
            }],
        };
        let ctx = context(&root).with_lsp(Arc::new(config));

        let result = edit_file(
            &serde_json::json!({
                "path": "src/main.rs",
                "old": "fn main() {}",
                "new": "fn main() { let x: i32 = \"x\"; }"
            }),
            &ctx,
        )
        .await;
        assert!(result.ok, "{}", result.output);
        assert!(result.output.contains("diagnostics:"), "{}", result.output);
        assert!(result.output.contains("fixture error"), "{}", result.output);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn after_edit_verification_appends_result() {
        let root = temp_root("verify-after-edit");
        let mut ctx = context(&root);
        ctx.raw = serde_json::json!({"verify": "after_edit", "test": {"timeout_secs": 30}});
        ctx.test_command = Some(TestCommand {
            program: "sh".to_string(),
            args: vec!["-c".to_string(), "echo verified".to_string()],
            label: "sh -c echo verified".to_string(),
        });

        let mut output = "edited src/lib.rs".to_string();
        append_verify_after_edit(&mut output, &ctx, "src/lib.rs").await;
        assert!(
            output.contains("verification (sh -c echo verified"),
            "{output}"
        );
        assert!(output.contains("tests passed"), "{output}");
    }

    #[tokio::test]
    async fn plan_mode_denies_write() {
        let root = temp_root("plan");
        let mut ctx = context(&root);
        ctx.mode = Mode::Plan;
        ctx.permissions.set_mode(Mode::Plan);
        let result = write_file(&serde_json::json!({"path": "x.txt", "content": "no"}), &ctx).await;
        assert!(!result.ok);
        assert!(result.output.contains("denied"));
    }

    #[test]
    fn save_plan_confined_to_directory() {
        let root = temp_root("save-plan");
        let ctx = context(&root);
        let result = save_plan(&serde_json::json!({"content": "# plan"}), &ctx);
        assert!(result.ok, "{}", result.output);
        assert!(root.join(".vibe/plans").is_dir());
    }
}

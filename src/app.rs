//! Application state, commands and the agent loop.
//!
//! The UI only renders state; networking and tool execution happen in a
//! background task that reports back through `AppEvent`.

use crate::approval::{ApprovalRequest, Broker, Choice};
use crate::cli::Options;
use crate::commands::CommandSet;
use crate::compaction;
use crate::config::Config;
use crate::format::FormatterSet;
use crate::git::Git;
use crate::keybind::Bindings;
use crate::llm::{self, Attachment, Message, StreamEvent};
use crate::lsp::LspConfig;
use crate::mcp::{McpConfig, McpRegistry};
use crate::mode::Mode;
use crate::permissions::{Category, Engine};
use crate::plugins::{PluginConfig, PluginRegistry};
use crate::routing::{self, Candidate, RoutingConfig};
use crate::session::{Session, SessionStore};
use crate::skills::SkillSet;
use crate::snapshot::SnapshotStore;
use crate::subagents::AgentSet;
use crate::testrunner::{self, TestCommand};
use crate::theme::{self, Theme};
use crate::tools::{self, ToolContext};
use crate::usage::Ledger;
use crate::websearch::{WebSearchClient, WebSearchConfig};
use crossterm::event::Event as CEvent;
use futures::StreamExt;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::UnboundedSender;

/// Events sent from background work and the terminal thread to the UI loop.
#[derive(Debug)]
pub enum AppEvent {
    Input(CEvent),
    Tick,
    Delta(String),
    AssistantDone,
    ToolStarted {
        name: String,
        arguments: String,
    },
    ToolFinished {
        name: String,
        ok: bool,
        output: String,
    },
    AgentDone,
    SystemMessage(String),
    Error(String),
    History(Vec<Message>),
    Approval(ApprovalRequest),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Editing,
}

#[derive(Debug, Clone)]
pub struct ChatLine {
    pub role: String,
    pub text: String,
}

pub struct App {
    pub input: String,
    pub input_mode: InputMode,
    pub chat: Vec<ChatLine>,
    pub tool_log: Vec<String>,
    pub config: Config,
    pub model: String,
    pub provider_name: String,
    pub project_root: PathBuf,
    pub mode: Mode,
    pub permissions: Engine,
    pub snapshots: Arc<Mutex<SnapshotStore>>,
    pub formatters: FormatterSet,
    pub skills: Arc<SkillSet>,
    pub commands: CommandSet,
    pub agents: Arc<AgentSet>,
    pub web: Option<Arc<WebSearchClient>>,
    pub test_command: Option<TestCommand>,
    pub git: Git,
    pub lsp: Arc<LspConfig>,
    pub mcp: Option<Arc<McpRegistry>>,
    pub plugins: Option<Arc<PluginRegistry>>,
    pub ledger: Ledger,
    pub theme: Theme,
    pub bindings: Bindings,
    pub pending_attachments: Vec<Attachment>,
    pub pending_connect: Option<String>,
    pub watcher: crate::reload::Watcher,
    pub ticks: u32,
    pub approvals: Arc<Broker>,
    pub pending_approval: Option<ApprovalRequest>,
    approval_rx: Option<tokio::sync::mpsc::UnboundedReceiver<ApprovalRequest>>,
    pub session: Session,
    pub store: SessionStore,
    pub turn: u32,
    pub busy: bool,
    pub should_quit: bool,
    pub chat_scroll: usize,
    pub tool_scroll: usize,
    pub iteration: u32,
    pub streaming: Option<usize>,
    pub parallel_max: usize,
    pub options: Options,
    messages: Vec<Message>,
}

impl App {
    pub fn new(config: Config, options: Options) -> Self {
        let provider_name = config
            .active()
            .map(|provider| provider.name.clone())
            .unwrap_or_else(|| "none".to_string());
        let model = options
            .model
            .clone()
            .or_else(|| {
                config
                    .active()
                    .map(|provider| provider.default_model.clone())
            })
            .filter(|model| !model.is_empty())
            .unwrap_or_else(|| "unknown".to_string());
        let project_root = config.project_path();
        let mode = if options.plan {
            Mode::Plan
        } else {
            Mode::Build
        };

        let permissions =
            Engine::from_config(&config.raw, mode, options.auto_approve, options.read_only);
        let permissions = if options.json_events {
            permissions.with_json_events()
        } else {
            permissions
        };
        let (approval_tx, approval_rx) = tokio::sync::mpsc::unbounded_channel();
        let approvals = Arc::new(Broker::new(approval_tx));

        let formatters = FormatterSet::from_config(&config.raw, options.format);
        let store = SessionStore::default_store();

        let mut session = match &options.resume {
            Some(selector) => store.load(selector).unwrap_or_else(|_| {
                Session::new(&provider_name, &model, &project_root.display().to_string())
            }),
            None => Session::new(&provider_name, &model, &project_root.display().to_string()),
        };

        if options.model.is_some() {
            session.model = model.clone();
        }
        if let Some(provider) = config.active() {
            if session.provider == "none" || session.provider.is_empty() {
                session.provider = provider.name.clone();
            }
        }

        let mut messages = if session
            .messages
            .first()
            .map(|message| message.role == crate::llm::Role::System)
            .unwrap_or(false)
        {
            session.messages.clone()
        } else {
            let mut seeded = vec![Message::system(crate::prompt::SYSTEM_PROMPT)];
            seeded.extend(session.messages.clone());
            seeded
        };

        if messages.is_empty() {
            messages.push(Message::system(crate::prompt::SYSTEM_PROMPT));
        }

        let snapshots = Arc::new(Mutex::new(SnapshotStore::new(
            crate::config::snapshots_dir(),
            &session.id,
            0,
            options.snapshots,
        )));

        let config_dir = crate::config::config_dir();
        let skills = Arc::new(SkillSet::load(&config_dir.join("skills")));
        let commands = CommandSet::load(&config_dir.join("commands"));
        let agents = Arc::new(AgentSet::load(&config_dir.join("agents")));
        let web = WebSearchConfig::from_config(&config.raw)
            .map(|web| Arc::new(WebSearchClient::new(web)));
        let test_command = testrunner::detect(&project_root, &config.raw);
        let git = Git::new(&project_root);
        let lsp = Arc::new(LspConfig::from_raw(&config.raw));
        let mcp_config = McpConfig::load(&config.raw);
        let mcp = if mcp_config.is_empty() {
            None
        } else {
            Some(Arc::new(McpRegistry::new(&project_root, mcp_config)))
        };
        let plugin_config = PluginConfig::load();
        let plugins = if plugin_config.plugins.is_empty() {
            None
        } else {
            Some(Arc::new(PluginRegistry::new(&project_root, plugin_config)))
        };
        let ledger = Ledger::default_ledger();
        let (theme, theme_warnings) = theme::resolve(&config.theme, &config.raw);
        let (bindings, binding_warning) = match Bindings::from_config(&config.raw) {
            Ok(bindings) => (bindings, None),
            Err(error) => (Bindings::default(), Some(error)),
        };
        let watcher = crate::reload::Watcher::new(vec![
            config_dir.join("config.json"),
            config_dir.join("providers.json"),
            config_dir.join("mcp.json"),
            config_dir.join("plugins.json"),
            config_dir.join("lsp.json"),
            config_dir.join("browser.json"),
            config_dir.join("skills"),
            config_dir.join("commands"),
        ]);

        let parallel_max = tools::parallel_limit(&config.raw);
        let mut app = Self {
            input: String::new(),
            input_mode: InputMode::Normal,
            chat: Vec::new(),
            tool_log: Vec::new(),
            config,
            model: session.model.clone(),
            provider_name: session.provider.clone(),
            project_root,
            mode,
            permissions,
            snapshots,
            formatters,
            skills,
            commands,
            agents,
            web,
            test_command,
            git,
            lsp,
            mcp,
            plugins,
            ledger,
            theme,
            bindings,
            pending_attachments: Vec::new(),
            pending_connect: None,
            watcher,
            ticks: 0,
            approvals,
            pending_approval: None,
            approval_rx: Some(approval_rx),
            session,
            store,
            turn: 0,
            busy: false,
            should_quit: false,
            chat_scroll: 0,
            tool_scroll: 0,
            iteration: 0,
            streaming: None,
            parallel_max,
            options,
            messages: messages.clone(),
        };

        for message in &messages[1..] {
            let role = match message.role {
                crate::llm::Role::User => "user",
                crate::llm::Role::Assistant => "assistant",
                crate::llm::Role::Tool => "tool",
                crate::llm::Role::System => "system",
            };
            app.chat.push(ChatLine {
                role: role.to_string(),
                text: message.content.clone(),
            });
        }

        for warning in theme_warnings {
            app.push_chat("system", warning);
        }
        if let Some(error) = binding_warning {
            app.push_chat("system", format!("keybinds: {error}"));
        }
        let config_warnings: Vec<String> = app
            .skills
            .warnings()
            .iter()
            .chain(app.commands.warnings().iter())
            .chain(app.agents.warnings().iter())
            .cloned()
            .collect();
        for warning in config_warnings {
            app.push_chat("system", format!("warning: {warning}"));
        }

        app.push_chat(
            "system",
            format!(
                "General Bots Vibe CLI {} — i to type, Esc to stop, q to quit. /help for commands.",
                env!("CARGO_PKG_VERSION")
            ),
        );

        if app.config.providers.is_empty() {
            app.push_chat(
                "system",
                "No provider configured. Create .vibe/providers.json or set VIBE_LLM_URL/VIBE_LLM_KEY.",
            );
        }

        app
    }

    pub fn push_chat(&mut self, role: &str, text: impl Into<String>) {
        self.chat.push(ChatLine {
            role: role.to_string(),
            text: text.into(),
        });
    }

    pub fn push_tool_line(&mut self, line: impl Into<String>) {
        self.tool_log.push(line.into());
    }

    pub fn take_approval_rx(
        &mut self,
    ) -> Option<tokio::sync::mpsc::UnboundedReceiver<ApprovalRequest>> {
        self.approval_rx.take()
    }

    pub fn resolve_approval(&mut self, choice: Choice) {
        if let Some(request) = self.pending_approval.take() {
            let category = request.category.clone();
            let subject = request.subject.clone();
            request.reply(choice);
            let label = match choice {
                Choice::Once => "allowed once",
                Choice::Always => "always allowed this session",
                Choice::Deny => "denied",
            };
            self.push_chat("system", format!("{label}: {category} {subject}"));
        }
    }

    fn connect_list(&self) -> String {
        let mut lines = vec!["Providers (/connect <id> [key]):".to_string()];
        for preset in crate::providers::all() {
            let configured = self
                .config
                .providers
                .iter()
                .any(|provider| provider.name == preset.id);
            let env_key = if preset.key_env.is_empty() {
                false
            } else {
                std::env::var(preset.key_env)
                    .map(|value| !value.trim().is_empty())
                    .unwrap_or(false)
            };
            let key = if !preset.key_required {
                "none"
            } else if configured || env_key {
                "set"
            } else {
                "required"
            };
            let active = if self.config.active_provider == preset.id {
                "*"
            } else {
                " "
            };
            lines.push(format!(
                "{active} {:<11} {:<21} model {:<38} key {:<8} {}",
                preset.id, preset.name, preset.default_model, key, preset.note
            ));
        }
        lines.push("Kilo free needs no key; local providers need no key.".to_string());
        lines.join("\n")
    }

    fn connect_provider(&mut self, id: &str, pasted: &str) {
        let Some(preset) = crate::providers::find(id) else {
            self.push_chat("system", format!("Unknown provider `{id}`. Run /connect."));
            return;
        };
        let mut key = pasted.trim().to_string();
        if key.is_empty() && preset.key_required && !preset.key_env.is_empty() {
            key = std::env::var(preset.key_env).unwrap_or_default();
        }
        if preset.key_required && key.trim().is_empty() {
            self.push_chat(
                "system",
                format!(
                    "{} needs a key. Run /connect {} then paste it, or set {}.",
                    preset.name, preset.id, preset.key_env
                ),
            );
            return;
        }

        if let Err(error) = crate::providers::connect(&crate::config::config_dir(), preset, &key) {
            self.push_chat("system", format!("cannot save provider config: {error}"));
            return;
        }

        self.config
            .providers
            .retain(|provider| provider.name != preset.id);
        self.config.providers.push(crate::config::ProviderConfig {
            name: preset.id.to_string(),
            api_type: preset.api_type.to_string(),
            base_url: preset.base_url.to_string(),
            api_key: key,
            default_model: preset.default_model.to_string(),
        });
        self.config.active_provider = preset.id.to_string();
        self.provider_name = preset.id.to_string();
        self.model = preset.default_model.to_string();
        self.session.provider = self.provider_name.clone();
        self.session.model = self.model.clone();
        self.push_chat(
            "system",
            format!(
                "Connected {} (model {}). Key stored in .vibe/providers.json (gitignored).",
                preset.name, preset.default_model
            ),
        );
    }

    fn disconnect_provider(&mut self, id: &str) {
        let Some(preset) = crate::providers::find(id) else {
            self.push_chat("system", format!("Unknown provider `{id}`."));
            return;
        };
        if let Err(error) = crate::providers::disconnect(&crate::config::config_dir(), preset.id) {
            self.push_chat("system", format!("cannot update provider config: {error}"));
        }
        self.config
            .providers
            .retain(|provider| provider.name != preset.id);
        if self.config.active_provider == preset.id {
            self.config.active_provider = self
                .config
                .providers
                .first()
                .map(|provider| provider.name.clone())
                .unwrap_or_default();
            if let Some(provider) = self.config.active() {
                self.provider_name = provider.name.clone();
                self.model = provider.default_model.clone();
            }
        }
        self.push_chat("system", format!("Disconnected {}.", preset.name));
    }

    fn reload_if_changed(&mut self, force: bool) {
        let changed = if force {
            self.watcher.force()
        } else {
            self.watcher.poll()
        };
        if changed.is_empty() {
            if force {
                self.push_chat("system", "nothing to reload");
            }
            return;
        }
        self.reload_components();
    }

    fn reload_components(&mut self) {
        let dir = crate::config::config_dir();
        self.skills = Arc::new(SkillSet::load(&dir.join("skills")));
        self.commands = CommandSet::load(&dir.join("commands"));
        self.agents = Arc::new(AgentSet::load(&dir.join("agents")));

        let (theme, theme_warnings) = theme::resolve(&self.config.theme, &self.config.raw);
        self.theme = theme;

        let mut messages = theme_warnings;
        match Bindings::from_config(&self.config.raw) {
            Ok(bindings) => self.bindings = bindings,
            Err(error) => messages.push(format!("keybinds: {error}")),
        }
        let skill_warnings: Vec<String> = self.skills.warnings().to_vec();
        let command_warnings: Vec<String> = self.commands.warnings().to_vec();
        let agent_warnings: Vec<String> = self.agents.warnings().to_vec();
        messages.extend(skill_warnings);
        messages.extend(command_warnings);
        messages.extend(agent_warnings);

        for message in messages {
            self.push_chat("system", message);
        }
        self.push_chat("system", "configuration reloaded");
    }

    /// Handle Enter. Commands start with `/`; anything else is a prompt.
    pub fn submit(&mut self, tx: &UnboundedSender<AppEvent>) {
        let input = self.input.trim().to_string();
        self.input.clear();

        if input.is_empty() {
            return;
        }

        if let Some(provider) = self.pending_connect.take() {
            self.connect_provider(&provider, &input);
            return;
        }

        if input.starts_with('/') {
            self.command(&input, tx);
        } else {
            self.prompt(input, tx);
        }
    }

    fn command(&mut self, input: &str, tx: &UnboundedSender<AppEvent>) {
        let mut parts = input.split_whitespace();
        let command = parts.next().unwrap_or_default();
        let rest = input[command.len()..].trim();

        match command {
            "/quit" | "/exit" => self.should_quit = true,
            "/help" => self.push_chat(
                "system",
                "Commands: /connect /provider /model /models /add /sessions /resume /new /rename /delete /session /undo /redo /diff /snapshots /plan /build /parallel /tools /skills /commands /agents /theme /context /usage /reload /clear /quit",
            ),
            "/clear" => {
                self.chat.clear();
                self.tool_log.clear();
                self.messages = vec![Message::system(crate::prompt::SYSTEM_PROMPT)];
                self.session.messages = self.messages.clone();
                self.push_chat("system", "Conversation cleared.");
            }
            "/tools" => {
                let names: Vec<String> = tools::definitions()
                    .into_iter()
                    .map(|tool| tool.name)
                    .collect();
                self.push_chat("system", format!("Tools: {}", names.join(", ")));
            }
            "/skills" => self.push_chat("system", self.skills.list()),
            "/skill" => match parts.next() {
                Some("reload") => self.reload_components(),
                Some(name) => match self.skills.load_body(name) {
                    Ok(body) => self.push_chat("tool", body.to_string()),
                    Err(error) => self.push_chat("system", error),
                },
                None => self.push_chat("system", "Usage: /skill <name> | /skill reload"),
            },
            "/commands" => {
                if rest == "reload" {
                    self.reload_components();
                } else {
                    self.push_chat("system", self.commands.list());
                }
            }
            "/agents" => self.push_chat("system", self.agents.list()),
            "/agent" => match rest.split_once(char::is_whitespace) {
                Some((name, task)) if !task.trim().is_empty() => {
                    match self.agents.get(name).cloned() {
                        Some(definition) => {
                            let config = self.config.clone();
                            let session_id = self.session.id.clone();
                            let read_only = self.mode.is_plan();
                            let task = task.trim().to_string();
                            let tx = tx.clone();
                            self.push_chat("system", format!("delegating to {}", definition.name));
                            tokio::spawn(async move {
                                match crate::subagents::run(
                                    &config,
                                    &definition,
                                    &task,
                                    &session_id,
                                    false,
                                    read_only,
                                )
                                .await
                                {
                                    Ok(output) => {
                                        let _ = tx.send(AppEvent::SystemMessage(format!(
                                            "subagent result:\n{output}"
                                        )));
                                    }
                                    Err(error) => {
                                        let _ = tx.send(AppEvent::Error(error));
                                    }
                                }
                            });
                        }
                        None => self.push_chat(
                            "system",
                            format!(
                                "Unknown agent `{name}`. Available: {}",
                                self.agents
                                    .agents()
                                    .iter()
                                    .map(|agent| agent.name.clone())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                        ),
                    }
                }
                _ => self.push_chat("system", "Usage: /agent <name> <task>"),
            },
            "/usage" => {
                if rest == "reset" {
                    match self.ledger.reset() {
                        Ok(path) => self.push_chat(
                            "system",
                            format!("usage archived to {}", path.display()),
                        ),
                        Err(error) => self.push_chat("system", error),
                    }
                } else {
                    self.push_chat("system", self.ledger.render());
                }
            }
            "/reload" => self.reload_if_changed(true),
            "/mcp" => {
                let mcp = self.mcp.clone();
                match mcp {
                    Some(registry) => {
                        if rest == "tools" {
                            let tx = tx.clone();
                            tokio::spawn(async move {
                                let tools = registry.tools().await;
                                let list = tools
                                    .iter()
                                    .map(|tool| tool.name.clone())
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                let _ = tx.send(AppEvent::SystemMessage(format!(
                                    "MCP tools: {list}"
                                )));
                            });
                        } else {
                            let servers = registry
                                .config()
                                .servers
                                .iter()
                                .map(|server| format!("{} ({})", server.name, server.transport))
                                .collect::<Vec<_>>()
                                .join(", ");
                            self.push_chat("system", format!("MCP servers: {servers}"));
                        }
                    }
                    None => self.push_chat("system", "no MCP servers configured"),
                }
            }
            "/plugins" => {
                let plugins = self.plugins.clone();
                match plugins {
                    Some(registry) => {
                        let tx = tx.clone();
                        let command = rest.to_string();
                        tokio::spawn(async move {
                            let message = if command.is_empty() {
                                let statuses = registry.describe().await;
                                if statuses.is_empty() {
                                    "no plugins configured".to_string()
                                } else {
                                    statuses
                                        .iter()
                                        .map(|(name, status)| format!("{name}: {}", status.label()))
                                        .collect::<Vec<_>>()
                                        .join("\n")
                                }
                            } else if let Some(name) = command.strip_prefix("logs ") {
                                match registry.logs(name.trim()).await {
                                    Ok(output) => output,
                                    Err(error) => error,
                                }
                            } else if let Some(name) = command.strip_prefix("reload ") {
                                match registry.reload(name.trim()).await {
                                    Ok(output) => output,
                                    Err(error) => error,
                                }
                            } else {
                                let filter = command
                                    .strip_prefix("tools")
                                    .map(str::trim)
                                    .filter(|name| !name.is_empty());
                                let tools = registry.tools().await;
                                let list = tools
                                    .iter()
                                    .filter(|tool| match filter {
                                        Some(name) => tool
                                            .name
                                            .starts_with(&format!("plugin__{name}__")),
                                        None => true,
                                    })
                                    .map(|tool| tool.name.clone())
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                if list.is_empty() {
                                    "no plugin tools".to_string()
                                } else {
                                    format!("Plugin tools: {list}")
                                }
                            };
                            let _ = tx.send(AppEvent::SystemMessage(message));
                        });
                    }
                    None => self.push_chat("system", "no plugins configured"),
                }
            }
            "/browser" => {
                let Some(config) = crate::browser::BrowserConfig::load() else {
                    self.push_chat("system", "no browser driver configured");
                    return;
                };
                let (action, argument) = rest.split_once(' ').unwrap_or((rest, ""));
                let root = self.project_root.clone();
                let tx = tx.clone();
                let action = action.to_string();
                let argument = argument.to_string();
                self.push_chat("system", format!("browser: {action}"));
                tokio::spawn(async move {
                    let message = match crate::browser::Browser::start(&root, config).await {
                        Ok(mut browser) => {
                            let result = match action.as_str() {
                                "open" => browser.open(&argument).await,
                                "screenshot" => {
                                    browser
                                        .screenshot(if argument.is_empty() {
                                            None
                                        } else {
                                            Some(&argument)
                                        })
                                        .await
                                }
                                "close" => Ok("closed".to_string()),
                                other => Err(format!("unknown browser action `{other}`")),
                            };
                            browser.close().await;
                            match result {
                                Ok(output) => output,
                                Err(error) => error,
                            }
                        }
                        Err(error) => error,
                    };
                    let _ = tx.send(AppEvent::SystemMessage(message));
                });
            }
            "/format" => {
                if rest.is_empty() {
                    self.push_chat("system", "Usage: /format <path>");
                } else {
                    let outcome = self.formatters.run(&self.project_root, rest);
                    self.push_chat(
                        if outcome.ok { "tool" } else { "error" },
                        if outcome.message.is_empty() {
                            format!("no formatter matches {rest}")
                        } else {
                            outcome.message
                        },
                    );
                }
            }
            "/test" => {
                let Some(command) = self.test_command.clone() else {
                    self.push_chat("system", "No test command detected.");
                    return;
                };
                let command = if rest.is_empty() {
                    command
                } else {
                    testrunner::with_filter(&command, rest)
                };
                let root = self.project_root.clone();
                let tx = tx.clone();
                self.push_chat("system", format!("running {}", command.label));
                tokio::spawn(async move {
                    let outcome = testrunner::run(&root, &command, 300).await;
                    let _ = tx.send(AppEvent::SystemMessage(format!(
                        "{}\n{}",
                        outcome.summary, outcome.output
                    )));
                });
            }
            "/diagnostics" => {
                if rest.is_empty() {
                    self.push_chat("system", "Usage: /diagnostics <path>");
                    return;
                }
                let root = self.project_root.clone();
                let config = self.lsp.clone();
                let path = rest.to_string();
                let tx = tx.clone();
                tokio::spawn(async move {
                    let message = match crate::lsp::diagnostics(&root, &config, &path).await {
                        Ok(items) if items.is_empty() => "no diagnostics".to_string(),
                        Ok(items) => items
                            .iter()
                            .map(|item| item.format())
                            .collect::<Vec<_>>()
                            .join("\n"),
                        Err(error) => error,
                    };
                    let _ = tx.send(AppEvent::SystemMessage(message));
                });
            }
            "/status" => {
                let git = self.git.clone();
                let tx = tx.clone();
                tokio::spawn(async move {
                    let message = match git.status().await {
                        Ok(output) => output,
                        Err(error) => error,
                    };
                    let _ = tx.send(AppEvent::SystemMessage(message));
                });
            }
            "/commit" => {
                if rest.is_empty() {
                    self.push_chat("system", "Usage: /commit <message>");
                    return;
                }
                let git = self.git.clone();
                let message = rest.to_string();
                let tx = tx.clone();
                tokio::spawn(async move {
                    let result = match git.commit(&message).await {
                        Ok(output) => output,
                        Err(error) => error,
                    };
                    let _ = tx.send(AppEvent::SystemMessage(result));
                });
            }
            "/branch" => {
                if rest.is_empty() {
                    self.push_chat("system", "Usage: /branch <name>");
                    return;
                }
                let git = self.git.clone();
                let name = rest.to_string();
                let tx = tx.clone();
                tokio::spawn(async move {
                    let result = match git.branch(&name).await {
                        Ok(output) => output,
                        Err(error) => error,
                    };
                    let _ = tx.send(AppEvent::SystemMessage(result));
                });
            }
            "/pr" => {
                let git = self.git.clone();
                let raw = self.config.raw.clone();
                let tx = tx.clone();
                tokio::spawn(async move {
                    let result = match git.pr(&raw).await {
                        Ok(output) => output,
                        Err(error) => error,
                    };
                    let _ = tx.send(AppEvent::SystemMessage(result));
                });
            }
            "/attach" => {
                if rest.is_empty() {
                    self.push_chat("system", "Usage: /attach <path>");
                } else if self.pending_attachments.len() >= crate::attach::MAX_ATTACHMENTS {
                    self.push_chat("system", "Too many attachments.");
                } else {
                    match crate::attach::load(&self.project_root, rest) {
                        Ok(attachment) => {
                            self.push_chat(
                                "system",
                                format!("Attached {} ({})", attachment.path, attachment.mime),
                            );
                            self.pending_attachments.push(attachment);
                        }
                        Err(error) => self.push_chat("system", error),
                    }
                }
            }
            "/detach" => match rest.parse::<usize>() {
                Ok(index) if index >= 1 && index <= self.pending_attachments.len() => {
                    let removed = self.pending_attachments.remove(index - 1);
                    self.push_chat("system", format!("Detached {}.", removed.path));
                }
                _ => self.push_chat("system", "Usage: /detach <index>"),
            },
            "/attachments" => {
                if self.pending_attachments.is_empty() {
                    self.push_chat("system", "No pending attachments.");
                } else {
                    let list = self
                        .pending_attachments
                        .iter()
                        .enumerate()
                        .map(|(index, item)| format!("{}. {} ({})", index + 1, item.path, item.mime))
                        .collect::<Vec<_>>()
                        .join("\n");
                    self.push_chat("system", list);
                }
            }
            "/theme" => {
                if rest.is_empty() {
                    self.push_chat(
                        "system",
                        format!(
                            "Theme: {}. Presets: dark, light, high-contrast, mono",
                            self.theme.name
                        ),
                    );
                } else {
                    let (theme, warnings) = theme::resolve(rest, &self.config.raw);
                    self.theme = theme;
                    for warning in warnings {
                        self.push_chat("system", warning);
                    }
                    self.push_chat("system", format!("Theme set to {}.", self.theme.name));
                }
            }
            "/parallel" => match rest {
                "" => {
                    let label = if self.parallel_max == 0 {
                        "off".to_string()
                    } else {
                        format!("max {}", self.parallel_max)
                    };
                    self.push_chat("system", format!("parallel: {label}"));
                }
                "off" => {
                    self.parallel_max = 0;
                    self.push_chat("system", "parallel: off (tools run in order)");
                }
                "on" => {
                    self.parallel_max = 4;
                    self.push_chat("system", "parallel: max 4");
                }
                other => {
                    if let Some(value) = other.strip_prefix("max ") {
                        match value.trim().parse::<usize>() {
                            Ok(value) if (1..=8).contains(&value) => {
                                self.parallel_max = value;
                                self.push_chat("system", format!("parallel: max {value}"));
                            }
                            _ => self.push_chat(
                                "system",
                                "Usage: /parallel [on|off|max <1-8>]",
                            ),
                        }
                    } else {
                        self.push_chat("system", "Usage: /parallel [on|off|max <1-8>]");
                    }
                }
            },
            "/context" => {                let estimated = compaction::estimate(&self.messages);
                let window = llm::Catalog::builtin()
                    .with_overrides(&self.config.raw)
                    .resolve(&self.model)
                    .context_window;
                self.push_chat(
                    "system",
                    format!(
                        "context: ~{estimated} tokens of {window} ({:.0}%)",
                        if window == 0 {
                            0.0
                        } else {
                            estimated as f64 / window as f64 * 100.0
                        }
                    ),
                );
            }
            "/connect" => {
                let mut connect_parts = rest.split_whitespace();
                match connect_parts.next() {
                    None | Some("list") => self.push_chat("system", self.connect_list()),
                    Some("disconnect") => match connect_parts.next() {
                        Some(id) => self.disconnect_provider(id),
                        None => self.push_chat("system", "Usage: /connect disconnect <id>"),
                    },
                    Some(id) => {
                        let Some(preset) = crate::providers::find(id) else {
                            self.push_chat(
                                "system",
                                format!("Unknown provider `{id}`. Run /connect to list."),
                            );
                            return;
                        };
                        if let Some(key) = connect_parts.next() {
                            self.connect_provider(preset.id, key);
                        } else if !preset.key_required {
                            self.connect_provider(preset.id, "");
                        } else {
                            let env_key = if preset.key_env.is_empty() {
                                String::new()
                            } else {
                                std::env::var(preset.key_env).unwrap_or_default()
                            };
                            if env_key.trim().is_empty() {
                                self.pending_connect = Some(preset.id.to_string());
                                self.push_chat(
                                    "system",
                                    format!(
                                        "Paste the {} API key as the next input; it is not echoed to chat.",
                                        preset.name
                                    ),
                                );
                            } else {
                                self.connect_provider(preset.id, "");
                            }
                        }
                    }
                }
            }
            "/provider" => match parts.next() {
                Some(name) => {
                    if self.config.set_active(name) {
                        if let Some(provider) = self.config.active() {
                            self.provider_name = provider.name.clone();
                            self.model = provider.default_model.clone();
                        }
                        self.session.provider = self.provider_name.clone();
                        self.session.model = self.model.clone();
                        self.push_chat("system", format!("Switched provider to {}.", self.provider_name));
                    } else {
                        self.push_chat(
                            "system",
                            format!(
                                "Unknown provider `{name}`. Available: {}",
                                self.config.provider_names().join(", ")
                            ),
                        );
                    }
                }
                None => self.push_chat(
                    "system",
                    format!("Providers: {}", self.config.provider_names().join(", ")),
                ),
            },
            "/model" => match parts.next() {
                Some(name) => {
                    self.model = name.to_string();
                    self.session.model = self.model.clone();
                    self.push_chat("system", format!("Model set to {}.", self.model));
                }
                None => self.push_chat("system", format!("Current model: {}", self.model)),
            },
            "/models" => {
                let catalog = llm::Catalog::builtin().with_overrides(&self.config.raw);
                self.push_chat("system", catalog.render());
            }
            "/add" => match parts.next() {
                Some(path) => match std::fs::read_to_string(self.project_root.join(path)) {
                    Ok(content) => {
                        self.messages.push(Message::user(format!(
                            "Context file `{path}`:\n```\n{content}\n```"
                        )));
                        self.push_chat("system", format!("Added {path} to context."));
                    }
                    Err(error) => self.push_chat("system", format!("Cannot read {path}: {error}")),
                },
                None => self.push_chat("system", "Usage: /add <path>"),
            },
            "/sessions" => {
                let list = self.store.list();
                if list.is_empty() {
                    self.push_chat("system", "No saved sessions.");
                } else {
                    let mut lines = String::from("Saved sessions:\n");
                    for meta in list.iter().take(20) {
                        let id = &meta.id[..8.min(meta.id.len())];
                        lines.push_str(&format!(
                            "{id}  {}  {}  {}\n",
                            meta.updated_at, meta.model, meta.title
                        ));
                    }
                    self.push_chat("system", lines.trim_end().to_string());
                }
            }
            "/resume" => match parts.next() {
                Some(selector) => self.resume(selector),
                None => self.resume("latest"),
            },
            "/new" => self.new_session(),
            "/rename" => {
                if rest.is_empty() {
                    self.push_chat("system", "Usage: /rename <title>");
                } else {
                    self.session.title = rest.chars().take(80).collect();
                    let _ = self.store.save(&mut self.session);
                    self.push_chat("system", format!("Renamed to `{}`.", self.session.title));
                }
            }
            "/delete" => match parts.next() {
                Some(selector) if parts.next() == Some("confirm") => {
                    match self.store.delete(selector) {
                        Ok(()) => self.push_chat("system", format!("Deleted session `{selector}`.")),
                        Err(error) => self.push_chat("system", error),
                    }
                }
                Some(selector) => self.push_chat(
                    "system",
                    format!("run `/delete {selector} confirm` to delete it"),
                ),
                None => self.push_chat("system", "Usage: /delete <id> confirm"),
            },
            "/session" => self.push_chat(
                "system",
                format!(
                    "id {} · {} messages · {} · {}",
                    self.session.id,
                    self.session.messages.len(),
                    self.session.model,
                    self.session.updated_at
                ),
            ),
            "/undo" => {
                let force = rest == "force";
                match SnapshotStore::undo_last(
                    &crate::config::snapshots_dir(),
                    &self.project_root,
                    &self.session.id,
                    force,
                ) {
                    Ok(restored) => {
                        self.push_chat("system", format!("Restored: {}", restored.join(", ")))
                    }
                    Err(error) => self.push_chat("system", error),
                }
            }
            "/diff" => match SnapshotStore::diff_last(&crate::config::snapshots_dir(), &self.session.id)
            {
                Ok(diff) => self.push_chat("tool", diff),
                Err(error) => self.push_chat("system", error),
            },
            "/redo" => {
                match SnapshotStore::redo_last(
                    &crate::config::snapshots_dir(),
                    &self.project_root,
                    &self.session.id,
                ) {
                    Ok(restored) => {
                        self.push_chat("system", format!("Redid: {}", restored.join(", ")))
                    }
                    Err(error) => self.push_chat("system", error),
                }
            }
            "/snapshots" => {
                let turns = SnapshotStore::list(&crate::config::snapshots_dir(), &self.session.id);
                if turns.is_empty() {
                    self.push_chat("system", "No snapshots.");
                } else {
                    let list = turns
                        .iter()
                        .map(|turn| turn.to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    self.push_chat("system", format!("Snapshot turns: {list}"));
                }
            }
            "/plan" => {
                self.mode = Mode::Plan;
                self.permissions.set_mode(Mode::Plan);
                self.push_chat("system", "Plan mode: read-only.");
            }
            "/build" => {
                let plans = std::fs::read_dir(crate::config::plans_dir())
                    .map(|entries| entries.flatten().count())
                    .unwrap_or(0);
                if plans > 0 && rest != "confirm" {
                    self.push_chat(
                        "system",
                        "Review the plan in .vibe/plans, then run `/build confirm`.",
                    );
                } else {
                    self.mode = Mode::Build;
                    self.permissions.set_mode(Mode::Build);
                    self.push_chat("system", "Build mode: edits allowed by policy.");
                }
            }
            other => {
                let name = other.trim_start_matches('/');
                match self.commands.get(name).cloned() {
                    Some(command) => {
                        let expanded = crate::commands::expand(&command.body, rest);
                        self.prompt(expanded, tx);
                    }
                    None => self.push_chat("system", format!("Unknown command {other}. Try /help.")),
                }
            }
        }
    }

    fn resume(&mut self, selector: &str) {
        match self.store.load(selector) {
            Ok(session) => {
                self.session = session;
                self.provider_name = self.session.provider.clone();
                self.model = self.session.model.clone();
                self.messages = if self
                    .session
                    .messages
                    .first()
                    .map(|message| message.role == crate::llm::Role::System)
                    .unwrap_or(false)
                {
                    self.session.messages.clone()
                } else {
                    let mut seeded = vec![Message::system(crate::prompt::SYSTEM_PROMPT)];
                    seeded.extend(self.session.messages.clone());
                    seeded
                };
                self.chat.clear();
                for message in self.messages.iter().skip(1) {
                    let role = match message.role {
                        crate::llm::Role::User => "user",
                        crate::llm::Role::Assistant => "assistant",
                        crate::llm::Role::Tool => "tool",
                        crate::llm::Role::System => "system",
                    };
                    self.chat.push(ChatLine {
                        role: role.to_string(),
                        text: message.content.clone(),
                    });
                }
                self.turn = 0;
                if let Ok(mut snapshots) = self.snapshots.lock() {
                    snapshots.begin_turn(&self.session.id, 0);
                }
                self.push_chat("system", format!("Resumed session {}.", self.session.id));
            }
            Err(error) => self.push_chat("system", error),
        }
    }

    fn new_session(&mut self) {
        let provider = self.provider_name.clone();
        let model = self.model.clone();
        self.session = Session::new(&provider, &model, &self.project_root.display().to_string());
        self.messages = vec![Message::system(crate::prompt::SYSTEM_PROMPT)];
        self.chat.clear();
        self.tool_log.clear();
        self.turn = 0;
        if let Ok(mut snapshots) = self.snapshots.lock() {
            snapshots.begin_turn(&self.session.id, 0);
        }
        self.push_chat("system", "Started a new session.");
    }

    fn routed_provider(&self) -> Option<crate::config::ProviderConfig> {
        let config = RoutingConfig::from_config(&self.config.raw);
        if config.mode != "auto" {
            return None;
        }
        let catalog = llm::Catalog::builtin().with_overrides(&self.config.raw);
        let quotas = self
            .config
            .raw
            .get("routing")
            .and_then(|value| value.get("quotas"))
            .cloned()
            .unwrap_or(serde_json::Value::Null);

        let candidates: Vec<Candidate> = self
            .config
            .providers
            .iter()
            .map(|provider| {
                let info = catalog.resolve(&provider.default_model);
                let limit = quotas
                    .get(&provider.name)
                    .and_then(|value| value.get("requests_per_day"))
                    .and_then(|value| value.as_u64())
                    .unwrap_or(u32::MAX as u64) as u32;
                Candidate {
                    name: provider.name.clone(),
                    model: provider.default_model.clone(),
                    estimated_cost: Some(
                        info.input_cost_per_million + info.output_cost_per_million,
                    ),
                    tools: info.capabilities.tools,
                    vision: info.capabilities.vision,
                    quota_remaining: self.ledger.quota_remaining(&provider.name, limit),
                }
            })
            .collect();

        routing::select(&candidates, &config, self.ledger.spent_today())
            .ok()
            .and_then(|selected| selected.first().cloned())
            .and_then(|candidate| {
                self.config
                    .providers
                    .iter()
                    .find(|provider| provider.name == candidate.name)
                    .cloned()
            })
    }

    fn prompt(&mut self, input: String, tx: &UnboundedSender<AppEvent>) {
        if self.busy {
            self.push_chat("system", "A turn is already running.");
            return;
        }
        let provider = match self
            .routed_provider()
            .or_else(|| self.config.active().cloned())
        {
            Some(provider) => provider,
            None => {
                self.push_chat(
                    "system",
                    "No provider configured. Create .vibe/providers.json or set VIBE_LLM_URL/VIBE_LLM_KEY.",
                );
                return;
            }
        };

        self.push_chat("user", input.clone());
        self.messages.push(Message::user(input.clone()));

        let attachments = std::mem::take(&mut self.pending_attachments);
        if !attachments.is_empty() {
            let names = attachments
                .iter()
                .map(|attachment| attachment.path.clone())
                .collect::<Vec<_>>()
                .join(", ");
            if let Some(last) = self.messages.last_mut() {
                last.attachments = attachments;
            }
            self.push_chat("system", format!("attached: {names}"));
        }

        let compaction_settings = compaction::Settings::from_config(&self.config.raw, &self.model);

        self.session.ensure_title(&input);
        self.session.messages = self.messages.clone();
        self.session.provider = provider.name.clone();
        self.session.model = self.model.clone();

        self.turn = self.turn.saturating_add(1);
        if let Ok(mut snapshots) = self.snapshots.lock() {
            snapshots.begin_turn(&self.session.id, self.turn);
        }

        self.busy = true;
        self.iteration = 0;
        self.streaming = None;

        let mut context = ToolContext::new(
            self.project_root.clone(),
            self.mode,
            self.permissions.clone(),
            self.snapshots.clone(),
            self.formatters.clone(),
        )
        .with_raw(self.config.raw.clone());
        if !self.skills.names().is_empty() {
            context = context.with_skills(self.skills.clone());
        }
        if let Some(web) = &self.web {
            context = context.with_web(web.clone());
        }
        if let Some(command) = &self.test_command {
            context = context.with_tests(command.clone());
        }
        context = context.with_git(self.git.clone());
        if !self.lsp.servers.is_empty() {
            context = context.with_lsp(self.lsp.clone());
        }
        if let Some(mcp) = &self.mcp {
            context = context.with_mcp(mcp.clone());
        }
        if let Some(plugins) = &self.plugins {
            context = context.with_plugins(plugins.clone());
        }
        context = context
            .with_config(self.config.clone())
            .with_model(&self.model)
            .with_approvals(self.approvals.clone())
            .with_audit(&self.session.id, self.turn);
        if let Some(config) = crate::browser::BrowserConfig::load() {
            context = context.with_browser(config);
        }
        if !self.agents.agents().is_empty() {
            context = context.with_agents(self.agents.clone());
        }

        spawn_agent(
            provider,
            self.model.clone(),
            self.messages.clone(),
            context,
            self.config.max_iterations,
            compaction_settings,
            self.parallel_max,
            tx.clone(),
        );
    }

    pub fn apply(&mut self, event: AppEvent) {
        match event {
            AppEvent::Input(_) => {}
            AppEvent::Tick => {
                self.ticks = self.ticks.wrapping_add(1);
                if self.ticks % 20 == 0 {
                    self.reload_if_changed(false);
                }
            }
            AppEvent::Delta(text) => {
                let index = match self.streaming {
                    Some(index) => index,
                    None => {
                        self.chat.push(ChatLine {
                            role: "assistant".to_string(),
                            text: String::new(),
                        });
                        let index = self.chat.len() - 1;
                        self.streaming = Some(index);
                        index
                    }
                };
                if let Some(line) = self.chat.get_mut(index) {
                    line.text.push_str(&text);
                }
            }
            AppEvent::AssistantDone => self.streaming = None,
            AppEvent::ToolStarted { name, arguments } => {
                self.iteration += 1;
                self.push_tool_line(format!("→ {name}({arguments})"));
            }
            AppEvent::ToolFinished { name, ok, output } => {
                let marker = if ok { "✓" } else { "✗" };
                self.push_tool_line(format!("{marker} {name}\n{}", output.trim_end()));
                let summary = summarize(&output, 400);
                self.push_chat(
                    if ok { "tool" } else { "error" },
                    format!("{name}: {summary}"),
                );
            }
            AppEvent::AgentDone => {
                self.busy = false;
                self.streaming = None;
                if let Ok(mut snapshots) = self.snapshots.lock() {
                    let _ = snapshots.commit();
                }
                self.session.messages = self.messages.clone();
                let mut to_save = sanitize_session(&self.session);
                let _ = self.store.save(&mut to_save);
            }
            AppEvent::SystemMessage(message) => self.push_chat("system", message),
            AppEvent::Approval(request) => {
                self.pending_approval = Some(request);
            }
            AppEvent::History(messages) => {
                self.messages = messages.clone();
                self.session.messages = messages;
            }
            AppEvent::Error(message) => {
                self.push_chat("error", message);
                self.busy = false;
                self.streaming = None;
            }
        }
    }
}

/// Persist attachment metadata without embedding bytes or file bodies.
fn sanitize_session(session: &Session) -> Session {
    let mut clone = session.clone();
    for message in &mut clone.messages {
        for attachment in &mut message.attachments {
            attachment.base64.clear();
            attachment.text = None;
        }
    }
    clone
}

fn summarize(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= limit {
        trimmed.to_string()
    } else {
        let head: String = trimmed.chars().take(limit).collect();
        format!("{head}…")
    }
}

fn spawn_agent(
    provider_config: crate::config::ProviderConfig,
    model: String,
    mut messages: Vec<Message>,
    context: ToolContext,
    max_iterations: u32,
    compaction_settings: compaction::Settings,
    parallel_max: usize,
    tx: UnboundedSender<AppEvent>,
) {
    tokio::spawn(async move {
        let provider = llm::build(
            &provider_config.api_type,
            &provider_config.base_url,
            &provider_config.api_key,
        );
        let tools = context.available_definitions().await;
        let mut verify_retries = 0u32;

        for _ in 0..max_iterations.max(1) {
            if compaction_settings.is_due(&messages) {
                let cut = compaction::safe_cut(&messages, compaction_settings.keep_recent);
                if cut > 1 {
                    let removed = messages[..cut].to_vec();
                    match compaction::summarize(provider.as_ref(), &model, &removed).await {
                        Some(summary) => {
                            messages = compaction::compact_with_summary(&messages, cut, &summary);
                            let _ = tx.send(AppEvent::SystemMessage(
                                "Compacted earlier messages with a model summary.".to_string(),
                            ));
                        }
                        None => {
                            messages = compaction::fallback_truncate(&messages, cut);
                            let _ = tx.send(AppEvent::SystemMessage(
                                "Compacted earlier messages to fit the context.".to_string(),
                            ));
                        }
                    }
                }
            }

            let stream = match provider.stream(&model, &messages, &tools).await {
                Ok(stream) => stream,
                Err(error) => {
                    let _ = tx.send(AppEvent::History(messages.clone()));
                    let _ = tx.send(AppEvent::Error(error.to_string()));
                    let _ = tx.send(AppEvent::AgentDone);
                    return;
                }
            };

            let mut content = String::new();
            let mut calls = Vec::new();

            futures::pin_mut!(stream);
            while let Some(event) = stream.next().await {
                match event {
                    StreamEvent::Delta(text) => {
                        content.push_str(&text);
                        let _ = tx.send(AppEvent::Delta(text));
                    }
                    StreamEvent::ToolCall(call) => calls.push(call),
                    StreamEvent::Done => break,
                    StreamEvent::Error(message) => {
                        let _ = tx.send(AppEvent::Error(message));
                    }
                }
            }

            let _ = tx.send(AppEvent::AssistantDone);
            if !content.is_empty() || !calls.is_empty() {
                messages.push(Message::assistant_tool_calls(content, calls.clone()));
            }

            if calls.is_empty() {
                let verify = context
                    .raw
                    .get("verify")
                    .and_then(|value| value.as_str())
                    .unwrap_or("off");
                if verify == "before_done" {
                    if let Some(command) = context.test_command.clone() {
                        if context.gate(Category::Shell, &command.label).await.is_ok() {
                            let _ = tx.send(AppEvent::SystemMessage(format!(
                                "verifying with `{}`",
                                command.label
                            )));
                            let timeout = context
                                .raw
                                .get("test")
                                .and_then(|value| value.get("timeout_secs"))
                                .and_then(|value| value.as_u64())
                                .unwrap_or(300);
                            let outcome = testrunner::run(&context.root, &command, timeout).await;
                            if outcome.ok {
                                let _ =
                                    tx.send(AppEvent::SystemMessage("tests passed".to_string()));
                            } else if verify_retries < 2 {
                                verify_retries += 1;
                                messages.push(Message::user(format!(
                                    "Automatic verification failed (attempt {verify_retries} of 2). Fix the failures and continue.\n{}\n{}",
                                    outcome.summary, outcome.output
                                )));
                                let _ = tx.send(AppEvent::SystemMessage(format!(
                                    "tests failed (retry {verify_retries}/2): {}",
                                    outcome.summary
                                )));
                                continue;
                            } else {
                                let _ = tx.send(AppEvent::SystemMessage(format!(
                                    "tests still failing after 2 retries: {}",
                                    outcome.summary
                                )));
                            }
                        }
                    }
                }

                let _ = tx.send(AppEvent::History(messages.clone()));
                let _ = tx.send(AppEvent::AgentDone);
                return;
            }

            let mut index = 0usize;
            while index < calls.len() {
                let safe = tools::parallel_safe(&calls[index].name);
                let end = if safe {
                    let mut end = index + 1;
                    while end < calls.len() && tools::parallel_safe(&calls[end].name) {
                        end += 1;
                    }
                    end
                } else {
                    index + 1
                };
                let batch = &calls[index..end];
                let arguments: Vec<Value> = batch
                    .iter()
                    .map(crate::llm::ToolCall::parsed_arguments)
                    .collect();

                for (call, arguments) in batch.iter().zip(arguments.iter()) {
                    let _ = tx.send(AppEvent::ToolStarted {
                        name: call.name.clone(),
                        arguments: summarize(&call.arguments, 160),
                    });
                    if let Some(plugins) = &context.plugins {
                        plugins
                            .notify_hook(
                                "on_tool_before",
                                &json!({"tool": call.name, "arguments": arguments}),
                            )
                            .await;
                    }
                }

                let results = if safe {
                    let limit = parallel_max.max(1);
                    let mut collected = Vec::with_capacity(batch.len());
                    let mut start = 0usize;
                    while start < batch.len() {
                        let end = (start + limit).min(batch.len());
                        let futures = batch[start..end]
                            .iter()
                            .zip(arguments[start..end].iter())
                            .map(|(call, arguments)| {
                                tools::execute(&call.name, arguments, &context)
                            });
                        collected.extend(futures::future::join_all(futures).await);
                        start = end;
                    }
                    collected
                } else {
                    vec![tools::execute(&batch[0].name, &arguments[0], &context).await]
                };

                for (call, result) in batch.iter().zip(results.into_iter()) {
                    if let Some(plugins) = &context.plugins {
                        plugins
                            .notify_hook(
                                "on_tool_after",
                                &json!({
                                    "tool": call.name,
                                    "ok": result.ok,
                                    "output_chars": result.output.chars().count()
                                }),
                            )
                            .await;
                    }
                    let _ = tx.send(AppEvent::ToolFinished {
                        name: call.name.clone(),
                        ok: result.ok,
                        output: result.output.clone(),
                    });
                    messages.push(Message::tool(call.id.clone(), result.output));
                }

                index = end;
            }
        }

        let _ = tx.send(AppEvent::History(messages.clone()));
        let _ = tx.send(AppEvent::SystemMessage(format!(
            "Stopped after {max_iterations} iterations without a final answer."
        )));
        let _ = tx.send(AppEvent::AgentDone);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::new(Config::default(), Options::defaults())
    }

    #[test]
    fn history_event_replaces_conversation() {
        let mut app = app();
        app.apply(AppEvent::History(vec![
            Message::system("system"),
            Message::user("hello"),
        ]));
        assert_eq!(app.messages.len(), 2);
        assert_eq!(app.messages[1].content, "hello");
    }

    #[test]
    fn delta_creates_single_assistant_line() {
        let mut app = app();
        let before = app.chat.len();
        app.apply(AppEvent::Delta("Hel".to_string()));
        app.apply(AppEvent::Delta("lo".to_string()));
        app.apply(AppEvent::AssistantDone);
        assert_eq!(app.chat.len(), before + 1);
        assert_eq!(app.chat.last().unwrap().text, "Hello");
    }

    #[test]
    fn plan_command_switches_mode() {
        let mut app = app();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        app.input = "/plan".to_string();
        app.submit(&tx);
        drop(rx);
        assert_eq!(app.mode, Mode::Plan);
        assert_eq!(app.permissions.mode(), Mode::Plan);
    }

    #[test]
    fn new_session_resets_history() {
        let mut app = app();
        let old_id = app.session.id.clone();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        app.input = "/new".to_string();
        app.submit(&tx);
        drop(rx);
        assert_ne!(app.session.id, old_id);
    }

    #[test]
    fn connect_list_shows_free_and_keyed_providers() {
        let app = app();
        let list = app.connect_list();
        assert!(list.contains("kilo"), "{list}");
        assert!(list.contains("tokenrouter"), "{list}");
        assert!(list.contains("openai"), "{list}");
        assert!(list.contains("key none"), "{list}");
        assert!(list.contains("key required"), "{list}");
    }

    #[test]
    fn parallel_command_controls_max_concurrency() {
        let mut app = app();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        app.input = "/parallel max 2".to_string();
        app.submit(&tx);
        assert_eq!(app.parallel_max, 2);

        app.input = "/parallel off".to_string();
        app.submit(&tx);
        assert_eq!(app.parallel_max, 0);

        app.input = "/parallel on".to_string();
        app.submit(&tx);
        assert_eq!(app.parallel_max, 4);
        drop(rx);
    }

    #[tokio::test]
    async fn approval_event_is_answerable() {
        let mut app = app();
        let (respond, decision) = tokio::sync::oneshot::channel();
        app.apply(AppEvent::Approval(ApprovalRequest {
            id: 1,
            category: "shell".to_string(),
            subject: "cargo test".to_string(),
            respond,
        }));
        assert!(app.pending_approval.is_some());
        app.resolve_approval(Choice::Always);
        assert!(app.pending_approval.is_none());
        assert_eq!(decision.await.unwrap(), Choice::Always);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn before_done_retries_twice_then_passes() {
        use crate::config::ProviderConfig;
        use std::sync::atomic::{AtomicU64, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "vibe-before-done-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&root).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let events = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"done\"}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{}",
            events.len(),
            events
        );
        tokio::spawn(async move {
            for _ in 0..3 {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buffer = [0u8; 8192];
                let _ = socket.read(&mut buffer).await;
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let script =
            "n=$(cat count 2>/dev/null || echo 0); n=$((n+1)); echo $n > count; [ \"$n\" -ge 3 ]";
        let command = TestCommand {
            program: "sh".to_string(),
            args: vec!["-c".to_string(), script.to_string()],
            label: "verify-fixture".to_string(),
        };
        let raw = json!({
            "permissions": {"read": "allow", "edit": "allow", "shell": "allow"},
            "verify": "before_done",
            "test": {"timeout_secs": 20}
        });
        let permissions = Engine::from_config(&raw, Mode::Build, true, false);
        let context = ToolContext::new(
            root.clone(),
            Mode::Build,
            permissions,
            Arc::new(Mutex::new(SnapshotStore::new(
                root.join(".vibe/snapshots"),
                "verify",
                1,
                false,
            ))),
            FormatterSet::default(),
        )
        .with_raw(raw.clone())
        .with_tests(command);

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        spawn_agent(
            ProviderConfig {
                name: "mock".to_string(),
                api_type: "openai".to_string(),
                base_url: format!("http://{address}/v1"),
                api_key: "test".to_string(),
                default_model: "m".to_string(),
            },
            "m".to_string(),
            vec![Message::system("system"), Message::user("finish")],
            context,
            6,
            compaction::Settings::from_config(&raw, "m"),
            2,
            tx,
        );

        let mut retries = 0;
        let mut passed = false;
        loop {
            let event = tokio::time::timeout(std::time::Duration::from_secs(20), rx.recv())
                .await
                .expect("agent timed out")
                .expect("event channel closed");
            match event {
                AppEvent::SystemMessage(message) => {
                    if message.contains("tests failed (retry") {
                        retries += 1;
                    }
                    if message == "tests passed" {
                        passed = true;
                    }
                }
                AppEvent::AgentDone => break,
                _ => {}
            }
        }
        assert_eq!(retries, 2, "expected two retries");
        assert!(passed, "third verification should pass");

        let audit = std::fs::read_to_string(root.join(".vibe/audit.jsonl"))
            .expect("audit log written by the gate");
        assert!(audit.lines().count() >= 3, "{audit}");
        assert!(audit.contains("\"tool\":\"shell\""), "{audit}");
    }

    #[tokio::test]
    async fn read_only_tool_batch_runs_together() {
        use crate::config::ProviderConfig;
        use std::sync::atomic::{AtomicU64, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "vibe-parallel-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.txt"), "A").unwrap();
        std::fs::write(root.join("b.txt"), "B").unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let tool_events = concat!(
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[",
            "{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"a.txt\\\"}\"}},",
            "{\"index\":1,\"id\":\"c2\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"b.txt\\\"}\"}}",
            "]}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let final_events = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"done\"}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let responses = [tool_events, final_events].map(|events| {
            format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{}",
                events.len(),
                events
            )
        });
        tokio::spawn(async move {
            for response in responses {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buffer = [0u8; 8192];
                let _ = socket.read(&mut buffer).await;
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let raw = json!({"permissions": {"read": "allow", "edit": "allow", "shell": "allow"}});
        let permissions = Engine::from_config(&raw, Mode::Build, true, false);
        let context = ToolContext::new(
            root.clone(),
            Mode::Build,
            permissions,
            Arc::new(Mutex::new(SnapshotStore::new(
                root.join(".vibe/snapshots"),
                "parallel",
                1,
                false,
            ))),
            FormatterSet::default(),
        )
        .with_raw(raw.clone());

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        spawn_agent(
            ProviderConfig {
                name: "mock".to_string(),
                api_type: "openai".to_string(),
                base_url: format!("http://{address}/v1"),
                api_key: "test".to_string(),
                default_model: "m".to_string(),
            },
            "m".to_string(),
            vec![Message::system("system"), Message::user("read both")],
            context,
            4,
            compaction::Settings::from_config(&raw, "m"),
            2,
            tx,
        );

        let mut history = None;
        loop {
            let event = tokio::time::timeout(std::time::Duration::from_secs(20), rx.recv())
                .await
                .expect("agent timed out")
                .expect("event channel closed");
            match event {
                AppEvent::History(messages) => history = Some(messages),
                AppEvent::AgentDone => break,
                _ => {}
            }
        }

        let messages = history.expect("history event");
        let tool_outputs: Vec<&str> = messages
            .iter()
            .filter(|message| message.role == crate::llm::Role::Tool)
            .map(|message| message.content.as_str())
            .collect();
        assert_eq!(tool_outputs, vec!["A", "B"], "{messages:?}");
        assert_eq!(
            messages.last().map(|message| message.content.as_str()),
            Some("done")
        );
    }
}

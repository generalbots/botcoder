use serde::{Deserialize, Serialize};
use std::fs;
use tokio::sync::mpsc::UnboundedSender;
use crate::llm::{LLMProvider, OpenAICompatibleClient};
use crate::tui::AppEvent;

pub enum InputMode {
    Normal,
    Editing,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ProviderConfig {
    pub name: String,
    pub api_type: String,
    pub base_url: String,
    pub api_key: String,
    pub default_model: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Config {
    pub active_provider: String,
    pub providers: Vec<ProviderConfig>,
}

impl Config {
    pub fn load() -> Self {
        if let Ok(data) = fs::read_to_string("providers.json") {
            serde_json::from_str(&data).unwrap_or_else(|_| Self::default())
        } else {
            Self::default()
        }
    }

    pub fn default() -> Self {
        Config {
            active_provider: String::new(),
            providers: vec![],
        }
    }

    pub fn get_active(&self) -> Option<ProviderConfig> {
        self.providers
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(&self.active_provider))
            .cloned()
    }
}

pub struct App {
    pub input: String,
    pub input_mode: InputMode,
    pub messages: Vec<String>,
    pub context_files: Vec<String>,
    pub config: Config,
    pub active_model: String,
    pub tpm_usage: u32,
    pub max_tpm: u32,
    pub should_quit: bool,
}

impl App {
    pub fn new() -> App {
        let config = Config::load();
        let active_model = config
            .get_active()
            .map(|p| p.default_model)
            .unwrap_or_else(|| String::from("unknown"));

        App {
            input: String::new(),
            input_mode: InputMode::Normal,
            messages: vec![
                "Welcome to botcoder TUI!".to_string(),
                "Commands: /provider <name>, /models, /model <name>, /add <file>, /clear, /quit".to_string(),
                "Press 'i' to enter command mode, 'Esc' to exit command mode.".to_string(),
            ],
            context_files: vec![
                "src/main.rs".to_string(),
                "Cargo.toml".to_string(),
            ],
            config,
            active_model,
            tpm_usage: 0,
            max_tpm: 20000,
            should_quit: false,
        }
    }

    pub fn handle_command(&mut self, input: &str, tx: UnboundedSender<AppEvent>) {
        let input = input.trim();
        if input.starts_with('/') {
            let parts: Vec<&str> = input.split_whitespace().collect();
            match parts[0] {
                "/quit" => {
                    self.should_quit = true;
                }
                "/clear" => {
                    self.messages.clear();
                }
                "/provider" => {
                    if parts.len() > 1 {
                        let name = parts[1];
                        if let Some(p) = self.config.providers.iter().find(|p| p.name.eq_ignore_ascii_case(name)) {
                            self.config.active_provider = p.name.clone();
                            self.active_model = p.default_model.clone();
                            self.messages.push(format!("System: Switched provider to {} (Model: {})", p.name, self.active_model));
                        } else {
                            self.messages.push(format!("System: Provider {} not found in providers.json", name));
                        }
                    }
                }
                "/model" => {
                    if parts.len() > 1 {
                        self.active_model = parts[1].to_string();
                        self.messages.push(format!("System: Switched model to {}", self.active_model));
                    }
                }
                "/models" => {
                    self.messages.push("System: Fetching available models...".to_string());
                    if let Some(provider_cfg) = self.config.get_active() {
                        tokio::spawn(async move {
                            let client = OpenAICompatibleClient::new(provider_cfg.base_url, provider_cfg.api_key);
                            match client.list_models().await {
                                Ok(models) => {
                                    let list = models.join(", ");
                                    let _ = tx.send(AppEvent::SystemMessage(format!("Available models: {}", list)));
                                }
                                Err(e) => {
                                    let _ = tx.send(AppEvent::SystemMessage(format!("Error fetching models: {}", e)));
                                }
                            }
                        });
                    }
                }
                "/add" => {
                    if parts.len() > 1 {
                        self.context_files.push(parts[1].to_string());
                        self.messages.push(format!("System: Added {} to context", parts[1]));
                    }
                }
                _ => {
                    self.messages.push(format!("System: Unknown command {}", parts[0]));
                }
            }
        } else {
            self.messages.push(format!("User: {}", input));
            
            if let Some(provider_cfg) = self.config.get_active() {
                let mut full_prompt = std::fs::read_to_string("prompt.txt").unwrap_or_else(|_| "You are an AI assistant.".to_string());
                full_prompt.push_str("\n\nUser Task: ");
                full_prompt.push_str(input);

                let prompt = full_prompt.clone();
                let model = self.active_model.clone();
                tokio::spawn(async move {
                    let client = OpenAICompatibleClient::new(provider_cfg.base_url, provider_cfg.api_key);
                    match client.generate(&model, &prompt, &serde_json::json!({})).await {
                        Ok(resp) => {
                            let _ = tx.send(AppEvent::LLMResponse(resp.clone()));
                            
                            // Wire up tool extraction and execution
                            let tools = crate::tools::extract_tools(&resp);
                            for (tool, param) in tools {
                                let _ = tx.send(AppEvent::SystemMessage(format!("Executing tool {}...", tool)));
                                let result = crate::tools::execute_tool(&tool, &param, "/tmp");
                                let _ = tx.send(AppEvent::SystemMessage(format!("Tool result:\n{}", result)));
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(AppEvent::SystemMessage(format!("LLM Error: {}", e)));
                        }
                    }
                });
            } else {
                 self.messages.push("System: No active provider configured!".to_string());
            }
        }
    }
}

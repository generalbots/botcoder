//! Configuration loading with layered resolution.
//!
//! Providers come from `providers.json` (project or `.vibe/`, overridable with
//! `VIBE_CONFIG_DIR`) or environment variables. General settings come from
//! `.vibe/config.json`. `${VAR}` placeholders are expanded and never logged.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub name: String,
    #[serde(default = "default_api_type")]
    pub api_type: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub default_model: String,
}

fn default_api_type() -> String {
    "openai".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub active_provider: String,
    #[serde(default)]
    pub project_root: String,
    #[serde(default)]
    pub providers: Vec<ProviderConfig>,
    #[serde(default = "default_max_tpm")]
    pub max_tpm: u32,
    #[serde(default = "default_iterations")]
    pub max_iterations: u32,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_verify")]
    pub verify: String,
    /// Raw merged configuration; modules read their own sections from here.
    #[serde(skip)]
    pub raw: Value,
}

fn default_max_tpm() -> u32 {
    90_000
}

fn default_iterations() -> u32 {
    12
}

fn default_theme() -> String {
    "dark".to_string()
}

fn default_verify() -> String {
    "off".to_string()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            active_provider: String::new(),
            project_root: String::new(),
            providers: Vec::new(),
            max_tpm: default_max_tpm(),
            max_iterations: default_iterations(),
            theme: default_theme(),
            verify: default_verify(),
            raw: Value::Null,
        }
    }
}

impl Config {
    /// Load configuration from disk/environment and normalise it.
    pub fn load() -> Self {
        let raw = merged_raw();
        let mut config = serde_json::from_value::<Config>(raw.clone()).unwrap_or_default();
        config.raw = raw;

        for provider in &mut config.providers {
            provider.base_url = expand_env(&provider.base_url);
            provider.api_key = expand_env(&provider.api_key);
            provider.default_model = expand_env(&provider.default_model);
        }

        if config.providers.is_empty() {
            config.providers.extend(from_environment());
        }

        if config.active_provider.is_empty() {
            if let Some(first) = config.providers.first() {
                config.active_provider = first.name.clone();
            }
        }

        if config.project_root.trim().is_empty() {
            config.project_root = env::var("VIBE_PROJECT_PATH")
                .or_else(|_| env::var("PROJECT_PATH"))
                .unwrap_or_else(|_| ".".to_string());
        }

        if let Ok(tpm) = env::var("VIBE_LLM_TPM").or_else(|_| env::var("LLM_TPM")) {
            if let Ok(value) = tpm.parse() {
                config.max_tpm = value;
            }
        }

        config
    }

    pub fn active(&self) -> Option<&ProviderConfig> {
        self.providers
            .iter()
            .find(|provider| provider.name.eq_ignore_ascii_case(&self.active_provider))
            .or_else(|| self.providers.first())
    }

    pub fn provider_names(&self) -> Vec<String> {
        self.providers
            .iter()
            .map(|provider| provider.name.clone())
            .collect()
    }

    pub fn set_active(&mut self, name: &str) -> bool {
        if let Some(provider) = self
            .providers
            .iter()
            .find(|provider| provider.name.eq_ignore_ascii_case(name))
        {
            self.active_provider = provider.name.clone();
            true
        } else {
            false
        }
    }

    pub fn project_path(&self) -> PathBuf {
        Path::new(&expand_tilde(&self.project_root)).to_path_buf()
    }

    /// Read a top-level section from the merged configuration.
    pub fn section(&self, key: &str) -> Value {
        self.raw.get(key).cloned().unwrap_or(Value::Null)
    }
}

/// Directory holding Vibe configuration and state.
pub fn config_dir() -> PathBuf {
    if let Ok(custom) = env::var("VIBE_CONFIG_DIR") {
        if !custom.trim().is_empty() {
            return PathBuf::from(expand_tilde(&custom));
        }
    }
    PathBuf::from(".vibe")
}

pub fn sessions_dir() -> PathBuf {
    config_dir().join("sessions")
}

pub fn snapshots_dir() -> PathBuf {
    config_dir().join("snapshots")
}

pub fn plans_dir() -> PathBuf {
    config_dir().join("plans")
}

pub fn logs_dir() -> PathBuf {
    config_dir().join("logs")
}

/// Merge provider configuration and general configuration into one document.
pub fn load_raw() -> Value {
    let mut merged = Value::Object(serde_json::Map::new());

    if let Some(providers) = read_first(&[
        config_dir().join("providers.json"),
        PathBuf::from("providers.json"),
    ]) {
        merge_object(&mut merged, providers);
    }

    if let Some(settings) = read_first(&[config_dir().join("config.json")]) {
        merge_object(&mut merged, settings);
    }

    merged
}

fn merged_raw() -> Value {
    use crate::team::{merge_layers, Layer};

    let project = load_raw();
    let mut layers: Vec<(Layer, Value)> =
        vec![(Layer::Defaults, Value::Object(Default::default()))];

    if let Some(user) = read_user_config() {
        layers.push((Layer::User, user));
    }

    let team_path = project
        .get("team")
        .and_then(|value| value.get("profile"))
        .and_then(|value| value.as_str())
        .map(expand_env)
        .or_else(|| env::var("VIBE_TEAM_PROFILE").ok());

    if let Some(path) = team_path {
        let path = PathBuf::from(expand_tilde(&path));
        if let Some(team) = read_json(&path) {
            layers.push((Layer::Team, team));
        }
    }

    layers.push((Layer::Project, project));
    merge_layers(&layers).value
}

fn read_user_config() -> Option<Value> {
    let base = env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|_| env::var("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok()?;
    read_json(&base.join("vibe/config.json"))
}

fn read_first(paths: &[PathBuf]) -> Option<Value> {
    for path in paths {
        if let Ok(text) = fs::read_to_string(path) {
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                return Some(value);
            }
        }
    }
    None
}

fn merge_object(target: &mut Value, source: Value) {
    match (target, source) {
        (Value::Object(target), Value::Object(source)) => {
            for (key, value) in source {
                target.insert(key, value);
            }
        }
        (target, source) => *target = source,
    }
}

fn from_environment() -> Vec<ProviderConfig> {
    let url = env::var("VIBE_LLM_URL")
        .or_else(|_| env::var("LLM_URL"))
        .ok()
        .filter(|url| !url.trim().is_empty());
    let url = match url {
        Some(url) => url,
        None => return Vec::new(),
    };
    let key = env::var("VIBE_LLM_KEY")
        .or_else(|_| env::var("LLM_KEY"))
        .unwrap_or_default();
    let api_type = if url.to_ascii_lowercase().contains("anthropic") {
        "anthropic"
    } else {
        "openai"
    };

    vec![ProviderConfig {
        name: "default".to_string(),
        api_type: api_type.to_string(),
        base_url: url,
        api_key: key,
        default_model: env::var("VIBE_LLM_MODEL")
            .or_else(|_| env::var("LLM_MODEL"))
            .unwrap_or_else(|_| "gpt-4o".to_string()),
    }]
}

/// Expand `${VAR}` placeholders against the process environment.
pub fn expand_env(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(character) = chars.next() {
        if character == '$' && chars.peek() == Some(&'{') {
            chars.next();
            let mut name = String::new();
            while let Some(&next) = chars.peek() {
                chars.next();
                if next == '}' {
                    break;
                }
                name.push(next);
            }
            output.push_str(&env::var(&name).unwrap_or_default());
        } else {
            output.push(character);
        }
    }

    output
}

pub fn read_json(path: &Path) -> Option<Value> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
}

pub fn expand_tilde(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Ok(home) = env::var("HOME") {
            return format!("{home}/{rest}");
        }
    }
    path.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_known_variables() {
        env::set_var("VIBE_TEST_VAR", "secret");
        assert_eq!(expand_env("x-${VIBE_TEST_VAR}-y"), "x-secret-y");
    }

    #[test]
    fn leaves_unknown_variables_empty() {
        assert_eq!(expand_env("${VIBE_MISSING_VAR}"), "");
    }

    #[test]
    fn ignores_plain_dollar_signs() {
        assert_eq!(expand_env("cost is $5"), "cost is $5");
    }

    #[test]
    fn config_dir_honours_override() {
        env::set_var("VIBE_CONFIG_DIR", "/tmp/vibe-test-config");
        assert_eq!(config_dir(), PathBuf::from("/tmp/vibe-test-config"));
        env::remove_var("VIBE_CONFIG_DIR");
    }

    #[test]
    fn merges_objects_shallowly() {
        let mut base = serde_json::json!({"a":1,"b":{"c":2}});
        merge_object(&mut base, serde_json::json!({"b":3,"d":4}));
        assert_eq!(base, serde_json::json!({"a":1,"b":3,"d":4}));
    }

    #[test]
    fn expands_tilde_with_home() {
        env::set_var("HOME", "/home/tester");
        assert_eq!(expand_tilde("~/x"), "/home/tester/x");
        assert_eq!(expand_tilde("/abs"), "/abs");
    }
}

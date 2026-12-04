//! Built-in provider presets for `/connect`.
//!
//! A preset only stores public connection data. API keys are written to the
//! git-ignored `.vibe/providers.json` and are never rendered in the TUI.

use serde_json::{json, Value};
use std::path::Path;

#[derive(Debug, Clone, Copy)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub api_type: &'static str,
    pub base_url: &'static str,
    pub key_env: &'static str,
    pub key_required: bool,
    pub default_model: &'static str,
    pub models: &'static [&'static str],
    pub note: &'static str,
}

pub fn all() -> &'static [Preset] {
    PRESETS
}

pub fn find(id: &str) -> Option<&'static Preset> {
    let id = id.to_ascii_lowercase();
    PRESETS
        .iter()
        .find(|preset| preset.id == id || preset.name.eq_ignore_ascii_case(&id))
}

/// Human-readable list used by `vibe --list-providers` and `/connect`.
pub fn render() -> String {
    let mut lines = vec!["Providers (id, key requirement, default model):".to_string()];
    for preset in PRESETS {
        let key = if !preset.key_required {
            "none"
        } else if preset.key_env.is_empty() {
            "required"
        } else {
            preset.key_env
        };
        lines.push(format!(
            "{:<11} {:<21} key {:<22} model {:<38} {}",
            preset.id, preset.name, key, preset.default_model, preset.note
        ));
    }
    lines.join("\n")
}

/// Persist a provider entry under `<dir>/providers.json` and make it active.
pub fn connect(dir: &Path, preset: &Preset, key: &str) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let path = dir.join("providers.json");
    let mut root = crate::config::read_json(&path).unwrap_or_else(|| json!({}));
    if !root.is_object() {
        root = json!({});
    }
    let mut entries = root
        .get("providers")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    entries.retain(|entry| entry.get("name").and_then(|value| value.as_str()) != Some(preset.id));
    entries.push(json!({
        "name": preset.id,
        "api_type": preset.api_type,
        "base_url": preset.base_url,
        "api_key": key,
        "default_model": preset.default_model,
    }));
    root["providers"] = Value::Array(entries);
    root["active_provider"] = json!(preset.id);
    write_document(&path, &root)
}

/// Remove a provider entry and leave the remaining providers intact.
pub fn disconnect(dir: &Path, id: &str) -> Result<(), String> {
    let path = dir.join("providers.json");
    let mut root = crate::config::read_json(&path).unwrap_or_else(|| json!({}));
    if let Some(entries) = root
        .get_mut("providers")
        .and_then(|value| value.as_array_mut())
    {
        entries.retain(|entry| entry.get("name").and_then(|value| value.as_str()) != Some(id));
    }
    write_document(&path, &root)
}

fn write_document(path: &Path, root: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(root).map_err(|error| error.to_string())?;
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&temporary, text).map_err(|error| error.to_string())?;
    if let Err(error) = std::fs::rename(&temporary, path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error.to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

static PRESETS: &[Preset] = &[
    Preset {
        id: "kilo",
        name: "Kilo Free",
        api_type: "openai",
        base_url: "https://api.kilo.ai/api/gateway",
        key_env: "KILO_API_KEY",
        key_required: false,
        default_model: "kilo-auto/free",
        models: &[
            "kilo-auto/free",
            "nvidia/nemotron-3.5-super-vl:free",
            "nvidia/nemotron-3.5-lightning:free",
            "nvidia/nemotron-3-ultra-550b-a55b:free",
        ],
        note: "free pool; key is optional; rate-limited",
    },
    Preset {
        id: "tokenrouter",
        name: "TokenRouter",
        api_type: "openai",
        base_url: "https://api.tokenrouter.com/v1",
        key_env: "TOKENROUTER_API_KEY",
        key_required: true,
        default_model: "deepseek/deepseek-v4.1-flash-1017-free",
        models: &[
            "deepseek/deepseek-v4.1-flash-1017-free",
            "openai/gpt-5.4-mini",
            "anthropic/claude-haiku-4.5",
        ],
        note: "free DeepSeek route when the account provides it",
    },
    Preset {
        id: "openai",
        name: "OpenAI",
        api_type: "openai",
        base_url: "https://api.openai.com/v1",
        key_env: "OPENAI_API_KEY",
        key_required: true,
        default_model: "gpt-4o",
        models: &["gpt-4o", "gpt-4.1", "gpt-4o-mini"],
        note: "native OpenAI-compatible endpoint",
    },
    Preset {
        id: "anthropic",
        name: "Anthropic",
        api_type: "anthropic",
        base_url: "https://api.anthropic.com",
        key_env: "ANTHROPIC_API_KEY",
        key_required: true,
        default_model: "claude-sonnet-4-20250514",
        models: &[
            "claude-sonnet-4-20250514",
            "claude-opus-4-20250514",
            "claude-3-5-haiku-latest",
        ],
        note: "native Messages API",
    },
    Preset {
        id: "deepseek",
        name: "DeepSeek",
        api_type: "openai",
        base_url: "https://api.deepseek.com/v1",
        key_env: "DEEPSEEK_API_KEY",
        key_required: true,
        default_model: "deepseek-chat",
        models: &["deepseek-chat", "deepseek-reasoner"],
        note: "OpenAI-compatible",
    },
    Preset {
        id: "groq",
        name: "Groq",
        api_type: "openai",
        base_url: "https://api.groq.com/openai/v1",
        key_env: "GROQ_API_KEY",
        key_required: true,
        default_model: "llama-3.3-70b-versatile",
        models: &["llama-3.3-70b-versatile", "llama-3.1-8b-instant"],
        note: "OpenAI-compatible",
    },
    Preset {
        id: "grok",
        name: "xAI",
        api_type: "openai",
        base_url: "https://api.x.ai/v1",
        key_env: "XAI_API_KEY",
        key_required: true,
        default_model: "grok-4",
        models: &["grok-4", "grok-3-mini"],
        note: "OpenAI-compatible",
    },
    Preset {
        id: "moonshot",
        name: "Moonshot",
        api_type: "openai",
        base_url: "https://api.moonshot.ai/v1",
        key_env: "MOONSHOT_API_KEY",
        key_required: true,
        default_model: "kimi-k2-0711-preview",
        models: &["kimi-k2-0711-preview"],
        note: "OpenAI-compatible",
    },
    Preset {
        id: "mistral",
        name: "Mistral",
        api_type: "openai",
        base_url: "https://api.mistral.ai/v1",
        key_env: "MISTRAL_API_KEY",
        key_required: true,
        default_model: "mistral-large-latest",
        models: &["mistral-large-latest", "mistral-small-latest"],
        note: "OpenAI-compatible",
    },
    Preset {
        id: "openrouter",
        name: "OpenRouter",
        api_type: "openai",
        base_url: "https://openrouter.ai/api/v1",
        key_env: "OPENROUTER_API_KEY",
        key_required: true,
        default_model: "openrouter/auto",
        models: &["openrouter/auto", "openrouter/free"],
        note: "OpenAI-compatible router",
    },
    Preset {
        id: "together",
        name: "Together",
        api_type: "openai",
        base_url: "https://api.together.xyz/v1",
        key_env: "TOGETHER_API_KEY",
        key_required: true,
        default_model: "meta-llama/Llama-3.3-70B-Instruct-Turbo",
        models: &["meta-llama/Llama-3.3-70B-Instruct-Turbo"],
        note: "OpenAI-compatible",
    },
    Preset {
        id: "ollama",
        name: "Ollama (local)",
        api_type: "openai",
        base_url: "http://127.0.0.1:11434/v1",
        key_env: "",
        key_required: false,
        default_model: "qwen2.5-coder",
        models: &["qwen2.5-coder", "llama3.1"],
        note: "local server; no key",
    },
    Preset {
        id: "lmstudio",
        name: "LM Studio (local)",
        api_type: "openai",
        base_url: "http://127.0.0.1:1234/v1",
        key_env: "",
        key_required: false,
        default_model: "local-model",
        models: &["local-model"],
        note: "local server; no key",
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique() {
        let mut seen = HashSet::new();
        for preset in all() {
            assert!(seen.insert(preset.id), "duplicate provider {}", preset.id);
        }
    }

    #[test]
    fn free_and_keyed_providers_are_marked() {
        let kilo = find("KILO").expect("kilo");
        assert!(!kilo.key_required);
        assert!(kilo.default_model.ends_with(":free") || kilo.default_model == "kilo-auto/free");

        let tokenrouter = find("tokenrouter").expect("tokenrouter");
        assert!(tokenrouter.key_required);
        assert_eq!(tokenrouter.key_env, "TOKENROUTER_API_KEY");

        let ollama = find("ollama").expect("ollama");
        assert!(!ollama.key_required);
    }

    #[test]
    fn names_are_short_and_models_non_empty() {
        for preset in all() {
            assert!(!preset.name.is_empty());
            assert!(!preset.models.is_empty());
            assert!(preset.models.iter().all(|model| !model.is_empty()));
        }
    }

    #[test]
    fn connect_and_disconnect_roundtrip() {
        let dir = std::env::temp_dir().join(format!("vibe-providers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let kilo = find("kilo").expect("kilo");
        connect(&dir, kilo, "").expect("connect kilo");
        let document = crate::config::read_json(&dir.join("providers.json")).expect("json");
        assert_eq!(document["active_provider"], "kilo");
        assert_eq!(document["providers"][0]["base_url"], kilo.base_url);
        assert_eq!(document["providers"][0]["api_key"], "");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("providers.json"))
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        let tokenrouter = find("tokenrouter").expect("tokenrouter");
        connect(&dir, tokenrouter, "test-key").expect("connect tokenrouter");
        let document = crate::config::read_json(&dir.join("providers.json")).expect("json");
        assert_eq!(document["active_provider"], "tokenrouter");
        assert_eq!(document["providers"].as_array().map(Vec::len), Some(2));

        disconnect(&dir, "tokenrouter").expect("disconnect");
        let document = crate::config::read_json(&dir.join("providers.json")).expect("json");
        assert_eq!(document["providers"].as_array().map(Vec::len), Some(1));
        assert_eq!(document["providers"][0]["name"], "kilo");
    }
}

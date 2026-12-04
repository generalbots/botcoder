//! Local model catalog with capabilities and costs.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capabilities {
    #[serde(default)]
    pub tools: bool,
    #[serde(default)]
    pub streaming: bool,
    #[serde(default)]
    pub vision: bool,
    #[serde(default)]
    pub reasoning: bool,
    #[serde(default)]
    pub json_mode: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub context_window: u32,
    #[serde(default)]
    pub max_output: u32,
    #[serde(default)]
    pub input_cost_per_million: f64,
    #[serde(default)]
    pub output_cost_per_million: f64,
    #[serde(default)]
    pub capabilities: Capabilities,
    #[serde(default)]
    pub unknown: bool,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self {
            tools: false,
            streaming: true,
            vision: false,
            reasoning: false,
            json_mode: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    models: Vec<ModelInfo>,
}

impl Catalog {
    /// Embedded catalog; parsed once.
    pub fn builtin() -> &'static Catalog {
        static CATALOG: OnceLock<Catalog> = OnceLock::new();
        CATALOG.get_or_init(|| Catalog::from_json(include_str!("catalog.json")).unwrap_or_default())
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let models: Vec<ModelInfo> =
            serde_json::from_str(text).map_err(|error| error.to_string())?;
        Ok(Self { models })
    }

    pub fn models(&self) -> &[ModelInfo] {
        &self.models
    }

    /// Look up by full id or by `provider/model`.
    pub fn find(&self, id: &str) -> Option<&ModelInfo> {
        self.models.iter().find(|model| model.id == id).or_else(|| {
            let (provider, bare) = id.split_once('/')?;
            self.models
                .iter()
                .find(|model| model.id == bare && model.provider == provider)
        })
    }

    /// Find or synthesise a conservative entry for an unknown model.
    pub fn resolve(&self, id: &str) -> ModelInfo {
        if let Some(model) = self.find(id) {
            return model.clone();
        }
        ModelInfo {
            id: id.to_string(),
            display_name: id.to_string(),
            provider: String::new(),
            context_window: 32_000,
            max_output: 4_096,
            input_cost_per_million: 0.0,
            output_cost_per_million: 0.0,
            capabilities: Capabilities {
                streaming: true,
                ..Capabilities::default()
            },
            unknown: true,
        }
    }

    /// Apply `models.override` from the merged configuration.
    pub fn with_overrides(&self, raw: &Value) -> Catalog {
        let mut models = self.models.clone();
        let Some(overrides) = raw
            .get("models")
            .and_then(|value| value.get("override"))
            .and_then(|value| value.as_object())
        else {
            return Catalog { models };
        };

        for (id, patch) in overrides {
            if let Some(model) = models.iter_mut().find(|model| &model.id == id) {
                merge_model(model, patch);
            } else {
                let mut model = self.resolve(id);
                merge_model(&mut model, patch);
                model.unknown = false;
                models.push(model);
            }
        }
        Catalog { models }
    }

    /// Estimated cost for a turn given token counts.
    pub fn cost(&self, id: &str, prompt_tokens: u32, completion_tokens: u32) -> Option<f64> {
        let model = self.find(id)?;
        if model.input_cost_per_million == 0.0 && model.output_cost_per_million == 0.0 {
            return None;
        }
        Some(
            (prompt_tokens as f64 / 1_000_000.0) * model.input_cost_per_million
                + (completion_tokens as f64 / 1_000_000.0) * model.output_cost_per_million,
        )
    }

    pub fn render(&self) -> String {
        self.models
            .iter()
            .map(|model| {
                format!(
                    "{:<38} ctx {:>7}  out {:>6}  tools {:<5} vision {:<5} ${:.2}/${:.2}",
                    model.id,
                    model.context_window,
                    model.max_output,
                    model.capabilities.tools,
                    model.capabilities.vision,
                    model.input_cost_per_million,
                    model.output_cost_per_million
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn merge_model(model: &mut ModelInfo, patch: &Value) {
    if let Some(value) = patch.get("display_name").and_then(|value| value.as_str()) {
        model.display_name = value.to_string();
    }
    if let Some(value) = patch.get("provider").and_then(|value| value.as_str()) {
        model.provider = value.to_string();
    }
    if let Some(value) = patch.get("context_window").and_then(|value| value.as_u64()) {
        model.context_window = value as u32;
    }
    if let Some(value) = patch.get("max_output").and_then(|value| value.as_u64()) {
        model.max_output = value as u32;
    }
    if let Some(value) = patch
        .get("input_cost_per_million")
        .and_then(|value| value.as_f64())
    {
        model.input_cost_per_million = value;
    }
    if let Some(value) = patch
        .get("output_cost_per_million")
        .and_then(|value| value.as_f64())
    {
        model.output_cost_per_million = value;
    }
    if let Some(capabilities) = patch.get("capabilities") {
        for (key, target) in [
            ("tools", &mut model.capabilities.tools),
            ("streaming", &mut model.capabilities.streaming),
            ("vision", &mut model.capabilities.vision),
            ("reasoning", &mut model.capabilities.reasoning),
            ("json_mode", &mut model.capabilities.json_mode),
        ] {
            if let Some(value) = capabilities.get(key).and_then(|value| value.as_bool()) {
                *target = value;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_embedded_catalog() {
        let catalog = Catalog::builtin();
        assert!(catalog.models().len() >= 12);
        assert!(catalog.find("gpt-4o").is_some());
    }

    #[test]
    fn unknown_defaults_are_conservative() {
        let model = Catalog::builtin().resolve("totally-unknown");
        assert_eq!(model.context_window, 32_000);
        assert!(model.unknown);
        assert!(!model.capabilities.tools);
    }

    #[test]
    fn override_merges_fields() {
        let raw = serde_json::json!({
            "models": {"override": {"gpt-4o": {"context_window": 999, "capabilities": {"vision": true}}}}
        });
        let catalog = Catalog::builtin().with_overrides(&raw);
        let model = catalog.find("gpt-4o").unwrap();
        assert_eq!(model.context_window, 999);
        assert!(model.capabilities.vision);
        assert!(model.capabilities.tools);
    }

    #[test]
    fn lookup_by_full_and_bare_id() {
        let catalog = Catalog::builtin();
        assert!(catalog.find("deepseek/deepseek-chat").is_some());
        assert!(catalog.find("deepseek-chat").is_some());
    }

    #[test]
    fn cost_estimate_math() {
        let raw = serde_json::json!({
            "models": {"override": {"priced": {
                "input_cost_per_million": 2.0,
                "output_cost_per_million": 10.0
            }}}
        });
        let catalog = Catalog::builtin().with_overrides(&raw);
        let cost = catalog.cost("priced", 500_000, 100_000).unwrap();
        assert!((cost - 2.0).abs() < 1e-9);
    }

    #[test]
    fn free_models_have_no_cost() {
        let catalog = Catalog::builtin();
        assert!(catalog.cost("qwen2.5-coder", 1000, 1000).is_none());
    }

    #[test]
    fn free_remote_routes_are_catalogued() {
        let catalog = Catalog::builtin();
        for id in [
            "kilo-auto/free",
            "nvidia/nemotron-3-ultra-550b-a55b:free",
            "deepseek/deepseek-v4.1-flash-1017-free",
        ] {
            let model = catalog.resolve(id);
            assert!(!model.unknown, "{id} is not catalogued");
            assert!(model.capabilities.tools, "{id} does not advertise tools");
            assert_eq!(model.input_cost_per_million, 0.0);
            assert_eq!(model.output_cost_per_million, 0.0);
        }
    }
}

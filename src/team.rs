//! Layered configuration with provenance.

use serde_json::{Map, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    Defaults,
    User,
    Team,
    Project,
    Environment,
    Flags,
}

impl Layer {
    pub fn label(self) -> &'static str {
        match self {
            Layer::Defaults => "defaults",
            Layer::User => "user",
            Layer::Team => "team",
            Layer::Project => "project",
            Layer::Environment => "environment",
            Layer::Flags => "flags",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Merged {
    pub value: Value,
    pub provenance: BTreeMap<String, Layer>,
}

impl Merged {
    pub fn explain(&self, key: &str) -> (Option<&Value>, Option<Layer>) {
        let pointer = key.replace('.', "/");
        let value = self.value.pointer(&format!("/{pointer}"));
        let layer = self.provenance.get(key).copied();
        (value, layer)
    }
}

/// Merge layers from lowest to highest precedence.
pub fn merge_layers(layers: &[(Layer, Value)]) -> Merged {
    let mut merged = Merged {
        value: Value::Object(Map::new()),
        provenance: BTreeMap::new(),
    };
    for (layer, value) in layers {
        merge(
            &mut merged.value,
            value.clone(),
            *layer,
            "",
            &mut merged.provenance,
        );
    }
    merged
}

fn merge(
    target: &mut Value,
    source: Value,
    layer: Layer,
    path: &str,
    provenance: &mut BTreeMap<String, Layer>,
) {
    match (target, source) {
        (Value::Object(target), Value::Object(source)) => {
            for (key, value) in source {
                let child = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                if value.is_null() {
                    target.remove(&key);
                    continue;
                }
                match target.get_mut(&key) {
                    Some(existing) => merge(existing, value, layer, &child, provenance),
                    None => {
                        target.insert(key.clone(), value.clone());
                        record(value, layer, &child, provenance);
                    }
                }
            }
        }
        (target, source) => {
            if should_append(path) {
                if let (Value::Array(target), Value::Array(source)) = (&mut *target, &source) {
                    for item in source {
                        if !target.contains(item) {
                            target.push(item.clone());
                        }
                    }
                    provenance.insert(path.to_string(), layer);
                    return;
                }
            }
            *target = source;
            provenance.insert(path.to_string(), layer);
        }
    }
}

fn record(value: Value, layer: Layer, path: &str, provenance: &mut BTreeMap<String, Layer>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                let child = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                record(value, layer, &child, provenance);
            }
        }
        _ => {
            provenance.insert(path.to_string(), layer);
        }
    }
}

fn should_append(path: &str) -> bool {
    path == "providers" || path == "permissions.allow.paths"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn deep_merge_objects() {
        let merged = merge_layers(&[
            (Layer::Defaults, json!({"a": {"b": 1, "c": 2}})),
            (Layer::Project, json!({"a": {"c": 3}})),
        ]);
        assert_eq!(merged.value, json!({"a": {"b": 1, "c": 3}}));
    }

    #[test]
    fn arrays_replace_by_default() {
        let merged = merge_layers(&[
            (Layer::Defaults, json!({"x": [1, 2]})),
            (Layer::Project, json!({"x": [3]})),
        ]);
        assert_eq!(merged.value, json!({"x": [3]}));
    }

    #[test]
    fn provider_array_appends_unique() {
        let merged = merge_layers(&[
            (Layer::User, json!({"providers": ["a"]})),
            (Layer::Project, json!({"providers": ["a", "b"]})),
        ]);
        assert_eq!(merged.value, json!({"providers": ["a", "b"]}));
    }

    #[test]
    fn null_removes_value() {
        let merged = merge_layers(&[
            (Layer::Defaults, json!({"a": 1, "b": 2})),
            (Layer::Project, json!({"a": null})),
        ]);
        assert_eq!(merged.value, json!({"b": 2}));
    }

    #[test]
    fn provenance_reports_winner() {
        let merged = merge_layers(&[
            (Layer::Defaults, json!({"theme": "dark"})),
            (Layer::Team, json!({"theme": "light"})),
            (Layer::Project, json!({"theme": "mono"})),
        ]);
        let (value, layer) = merged.explain("theme");
        assert_eq!(value, Some(&json!("mono")));
        assert_eq!(layer, Some(Layer::Project));
    }
}

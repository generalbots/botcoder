//! Formatter integration.
//!
//! A formatter is a command template selected by the first glob that matches the
//! edited file. A failing formatter never rolls back the edit.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone)]
pub struct FormatterRule {
    pub glob: String,
    pub command: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct FormatterSet {
    rules: Vec<FormatterRule>,
    enabled: bool,
}

#[derive(Debug, Clone)]
pub struct FormatOutcome {
    pub ran: bool,
    pub ok: bool,
    pub message: String,
}

impl FormatterSet {
    pub fn from_config(raw: &Value, enabled: bool) -> Self {
        let rules = raw
            .get("formatters")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let glob = item.get("glob")?.as_str()?.to_string();
                        let command: Vec<String> = item
                            .get("command")?
                            .as_array()?
                            .iter()
                            .filter_map(|part| part.as_str().map(ToString::to_string))
                            .collect();
                        if command.is_empty() {
                            return None;
                        }
                        Some(FormatterRule { glob, command })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Self { rules, enabled }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled && !self.rules.is_empty()
    }

    pub fn select(&self, path: &str) -> Option<&FormatterRule> {
        self.rules
            .iter()
            .find(|rule| crate::permissions::glob_match(&rule.glob, path))
    }

    pub fn run(&self, root: &Path, relative: &str) -> FormatOutcome {
        if !self.enabled {
            return FormatOutcome {
                ran: false,
                ok: true,
                message: String::new(),
            };
        }
        let Some(rule) = self.select(relative) else {
            return FormatOutcome {
                ran: false,
                ok: true,
                message: String::new(),
            };
        };

        let absolute = root.join(relative);
        let mut parts = rule.command.iter().map(|part| {
            if part == "{file}" {
                absolute.display().to_string()
            } else {
                part.clone()
            }
        });
        let Some(program) = parts.next() else {
            return FormatOutcome {
                ran: false,
                ok: false,
                message: "formatter command is empty".to_string(),
            };
        };

        match Command::new(program).args(parts).current_dir(root).output() {
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let message = if output.status.success() {
                    format!("formatted with `{}`", rule.command.join(" "))
                } else {
                    format!(
                        "formatter failed (exit {}): {}",
                        output.status.code().unwrap_or(-1),
                        stderr.trim()
                    )
                };
                FormatOutcome {
                    ran: true,
                    ok: output.status.success(),
                    message,
                }
            }
            Err(error) => FormatOutcome {
                ran: true,
                ok: false,
                message: format!("formatter could not start: {error}"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("vibe-format-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn selects_first_matching_rule() {
        let raw = serde_json::json!({
            "formatters": [
                {"glob": "**/*.rs", "command": ["one", "{file}"]},
                {"glob": "**/*.rs", "command": ["two", "{file}"]}
            ]
        });
        let set = FormatterSet::from_config(&raw, true);
        assert_eq!(set.select("src/a.rs").unwrap().command[0], "one");
    }

    #[cfg(unix)]
    #[test]
    fn failure_keeps_content_and_reports() {
        let root = temp("fail");
        let raw = serde_json::json!({
            "formatters": [{"glob": "**/*.txt", "command": ["sh", "-c", "exit 2"]}]
        });
        let set = FormatterSet::from_config(&raw, true);
        fs::write(root.join("a.txt"), "keep").unwrap();
        let outcome = set.run(&root, "a.txt");
        assert!(outcome.ran);
        assert!(!outcome.ok);
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "keep");
        assert!(outcome.message.contains("formatter failed"));
    }

    #[test]
    fn no_rule_means_noop() {
        let root = temp("noop");
        let raw = serde_json::json!({"formatters": []});
        let set = FormatterSet::from_config(&raw, true);
        let outcome = set.run(&root, "a.unknown");
        assert!(!outcome.ran);
        assert!(outcome.ok);
    }

    #[cfg(unix)]
    #[test]
    fn substitutes_file_placeholder() {
        let root = temp("sub");
        let raw = serde_json::json!({
            "formatters": [
                {"glob": "**/*.txt",
                 "command": ["sh", "-c", "printf x >> \"$0\"", "{file}"]}
            ]
        });
        let set = FormatterSet::from_config(&raw, true);
        fs::write(root.join("a.txt"), "a").unwrap();
        let outcome = set.run(&root, "a.txt");
        assert!(outcome.ok, "{}", outcome.message);
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "ax");
    }

    #[test]
    fn disabled_set_does_nothing() {
        let set = FormatterSet::from_config(&serde_json::json!({}), false);
        assert!(!set.is_enabled());
    }
}

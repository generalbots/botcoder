//! Permission engine.
//!
//! Every tool call resolves to `Allow`, `Deny` or `Ask`. Deny always wins.
//! Plan mode and `--read-only` are enforced here, not in the prompt.

use crate::mode::{command_allowed_in_plan, Mode};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Read,
    Edit,
    Shell,
    Network,
    Browser,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Category::Read => "read",
            Category::Edit => "edit",
            Category::Shell => "shell",
            Category::Network => "network",
            Category::Browser => "browser",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "read" => Some(Category::Read),
            "edit" => Some(Category::Edit),
            "shell" => Some(Category::Shell),
            "network" => Some(Category::Network),
            "browser" => Some(Category::Browser),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny,
    Ask,
}

impl Decision {
    fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "allow" => Some(Decision::Allow),
            "deny" => Some(Decision::Deny),
            "ask" => Some(Decision::Ask),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Engine {
    defaults: BTreeMap<Category, Decision>,
    allow_paths: Vec<String>,
    deny_paths: Vec<String>,
    allow_commands: Vec<String>,
    deny_commands: Vec<String>,
    plan_commands: Vec<String>,
    mode: Mode,
    auto_approve: bool,
    read_only: bool,
    json_events: bool,
}

impl Engine {
    /// Build from the merged configuration document.
    pub fn from_config(raw: &Value, mode: Mode, auto_approve: bool, read_only: bool) -> Self {
        let mut defaults: BTreeMap<Category, Decision> = BTreeMap::new();
        defaults.insert(Category::Read, Decision::Allow);
        defaults.insert(Category::Edit, Decision::Ask);
        defaults.insert(Category::Shell, Decision::Ask);
        defaults.insert(Category::Network, Decision::Ask);
        defaults.insert(Category::Browser, Decision::Ask);

        if let Some(map) = raw.get("permissions").and_then(|value| value.as_object()) {
            for (key, value) in map {
                if let (Some(category), Some(decision)) = (
                    Category::parse(key),
                    value.as_str().and_then(Decision::parse),
                ) {
                    defaults.insert(category, decision);
                }
            }
        }

        let allow_paths = string_list(raw, "allow", "paths");
        let deny_paths = string_list(raw, "deny", "paths");
        let allow_commands = string_list(raw, "allow", "commands");
        let deny_commands = string_list(raw, "deny", "commands");
        let plan_commands = raw
            .get("plan_mode")
            .and_then(|value| value.get("allowed_commands"))
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default();

        // Sensitive files are denied even with no configuration.
        let mut deny_paths = deny_paths;
        for protected in [".env", "**/*.pem", "**/*.key", ".git/**"] {
            if !deny_paths.iter().any(|entry| entry == protected) {
                deny_paths.push(protected.to_string());
            }
        }

        Self {
            defaults,
            allow_paths,
            deny_paths,
            allow_commands,
            deny_commands,
            plan_commands,
            mode,
            auto_approve,
            read_only,
            json_events: false,
        }
    }

    /// Non-interactive mode: `ask` becomes `deny` and a JSON event is written.
    pub fn with_json_events(mut self) -> Self {
        self.json_events = true;
        self
    }

    pub fn json_events(&self) -> bool {
        self.json_events
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn check(&self, category: Category, subject: &str) -> Decision {
        if self.read_only
            && matches!(
                category,
                Category::Edit | Category::Shell | Category::Network | Category::Browser
            )
        {
            return Decision::Deny;
        }

        if self.mode.is_plan() {
            match category {
                Category::Edit => return Decision::Deny,
                Category::Shell => {
                    return if command_allowed_in_plan(subject, &self.plan_commands) {
                        Decision::Allow
                    } else {
                        Decision::Deny
                    };
                }
                _ => {}
            }
        }

        let deny_list = match category {
            Category::Shell => &self.deny_commands,
            _ => &self.deny_paths,
        };
        if deny_list.iter().any(|pattern| glob_match(pattern, subject)) {
            return Decision::Deny;
        }

        let allow_list = match category {
            Category::Shell => &self.allow_commands,
            _ => &self.allow_paths,
        };
        if allow_list
            .iter()
            .any(|pattern| glob_match(pattern, subject))
        {
            return Decision::Allow;
        }

        let default = self
            .defaults
            .get(&category)
            .copied()
            .unwrap_or(Decision::Ask);

        match default {
            Decision::Ask if self.auto_approve => Decision::Allow,
            Decision::Ask if self.json_events => Decision::Deny,
            other => other,
        }
    }
}

/// One appended audit record. Secrets are redacted before writing.
pub struct AuditEntry<'a> {
    pub session: &'a str,
    pub turn: u32,
    pub tool: &'a str,
    pub summary: &'a str,
    pub decision: &'a str,
    pub resolved: &'a str,
    pub ok: bool,
}

/// Append one line to `.vibe/audit.jsonl`.
pub fn append_audit(entry: &AuditEntry<'_>) -> std::io::Result<()> {
    append_audit_in(&crate::config::config_dir(), entry)
}

/// Append one line to `<dir>/audit.jsonl`.
pub fn append_audit_in(dir: &std::path::Path, entry: &AuditEntry<'_>) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("audit.jsonl");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let record = serde_json::json!({
        "ts": crate::session::now_rfc3339(),
        "session": entry.session,
        "turn": entry.turn,
        "tool": entry.tool,
        "summary": redact(entry.summary),
        "decision": entry.decision,
        "resolved": entry.resolved,
        "ok": entry.ok,
    });
    writeln!(file, "{record}")
}

/// Replace values that follow a secret-looking key with `***`.
pub fn redact(text: &str) -> String {
    text.split_whitespace()
        .map(|word| {
            let lower = word.to_ascii_lowercase();
            if ["token", "key", "secret", "password"]
                .iter()
                .any(|needle| lower.contains(needle))
            {
                if let Some(index) = word.find(['=', ':']) {
                    let (head, tail) = word.split_at(index + 1);
                    if !tail.is_empty() {
                        return format!("{head}***");
                    }
                }
            }
            word.to_string()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn string_list(raw: &Value, section: &str, key: &str) -> Vec<String> {
    raw.get(section)
        .and_then(|value| value.get(key))
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Glob matcher: `*` within a segment, `**` across segments, `?` one character.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    glob(pattern.as_bytes(), text.as_bytes())
}

fn glob(pattern: &[u8], text: &[u8]) -> bool {
    if pattern.is_empty() {
        return text.is_empty();
    }

    match pattern[0] {
        b'*' if pattern.get(1) == Some(&b'*') => {
            let mut index = 2;
            while pattern.get(index) == Some(&b'*') {
                index += 1;
            }
            let rest = &pattern[index..];
            if rest.is_empty() {
                return true;
            }
            for position in 0..=text.len() {
                if glob(rest, &text[position..]) {
                    return true;
                }
            }
            // `**/x` also matches `x` at the root (zero directories).
            if rest.first() == Some(&b'/') && glob(&rest[1..], text) {
                return true;
            }
            false
        }
        b'*' => {
            let rest = &pattern[1..];
            for position in 0..=text.len() {
                if position > 0 && text[position - 1] == b'/' {
                    break;
                }
                if glob(rest, &text[position..]) {
                    return true;
                }
            }
            false
        }
        b'?' => !text.is_empty() && text[0] != b'/' && glob(&pattern[1..], &text[1..]),
        byte => !text.is_empty() && text[0] == byte && glob(&pattern[1..], &text[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(raw: Value, mode: Mode) -> Engine {
        Engine::from_config(&raw, mode, false, false)
    }

    #[test]
    fn glob_matches_nested_paths() {
        assert!(glob_match("src/**", "src/a/b.rs"));
        assert!(glob_match("**/*.rs", "src/a/b.rs"));
        assert!(!glob_match("src/*", "src/a/b.rs"));
    }

    #[test]
    fn deny_beats_allow() {
        let raw = serde_json::json!({
            "allow": {"paths": ["**/*.rs"]},
            "deny": {"paths": ["src/secret.rs"]}
        });
        let policy = engine(raw, Mode::Build);
        assert_eq!(
            policy.check(Category::Edit, "src/secret.rs"),
            Decision::Deny
        );
    }

    #[test]
    fn defaults_ask_for_mutation() {
        let policy = engine(serde_json::json!({}), Mode::Build);
        assert_eq!(policy.check(Category::Edit, "src/a.rs"), Decision::Ask);
        assert_eq!(policy.check(Category::Read, "src/a.rs"), Decision::Allow);
    }

    #[test]
    fn read_only_denies_edits() {
        let policy = Engine::from_config(&serde_json::json!({}), Mode::Build, false, true);
        assert_eq!(policy.check(Category::Edit, "src/a.rs"), Decision::Deny);
        assert_eq!(policy.check(Category::Shell, "ls"), Decision::Deny);
        assert_eq!(policy.check(Category::Read, "src/a.rs"), Decision::Allow);
    }

    #[test]
    fn plan_denies_edit_and_allowlists_reads() {
        let policy = engine(serde_json::json!({}), Mode::Plan);
        assert_eq!(policy.check(Category::Edit, "src/a.rs"), Decision::Deny);
        assert_eq!(
            policy.check(Category::Shell, "cargo check"),
            Decision::Allow
        );
        assert_eq!(policy.check(Category::Shell, "rm -rf src"), Decision::Deny);
    }

    #[test]
    fn auto_approve_turns_ask_into_allow() {
        let policy = Engine::from_config(&serde_json::json!({}), Mode::Build, true, false);
        assert_eq!(policy.check(Category::Edit, "src/a.rs"), Decision::Allow);
    }

    #[test]
    fn sensitive_files_denied_by_default() {
        let policy = engine(serde_json::json!({}), Mode::Build);
        assert_eq!(policy.check(Category::Read, ".env"), Decision::Deny);
    }

    #[test]
    fn command_glob_matches_full_line() {
        let raw = serde_json::json!({"allow": {"commands": ["cargo test*"]}});
        let policy = engine(raw, Mode::Build);
        assert_eq!(
            policy.check(Category::Shell, "cargo test --all"),
            Decision::Allow
        );
    }

    #[test]
    fn audit_redacts_secrets() {
        let redacted = redact("curl -H token=abc123 --password:hunter2 safe=1");
        assert!(!redacted.contains("abc123"), "{redacted}");
        assert!(!redacted.contains("hunter2"), "{redacted}");
        assert!(redacted.contains("token=***"), "{redacted}");
        assert!(redacted.contains("safe=1"), "{redacted}");
    }

    #[test]
    fn json_events_turn_ask_into_deny() {
        let policy = Engine::from_config(&serde_json::json!({}), Mode::Build, false, false)
            .with_json_events();
        assert_eq!(policy.check(Category::Edit, "src/a.rs"), Decision::Deny);
        assert!(policy.json_events());
    }
}

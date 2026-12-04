//! Execution modes.
//!
//! Plan mode is enforced in the tool layer: mutations are denied regardless of
//! what the model asks for.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Plan,
    Build,
}

impl Default for Mode {
    fn default() -> Self {
        Mode::Build
    }
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Plan => "PLAN",
            Mode::Build => "BUILD",
        }
    }

    pub fn is_plan(self) -> bool {
        matches!(self, Mode::Plan)
    }
}

/// Commands that only read state and are therefore safe in plan mode.
pub const PLAN_COMMANDS: &[&str] = &[
    "cargo check",
    "cargo metadata",
    "cargo tree",
    "cargo clippy",
    "cargo fmt --check",
    "git status",
    "git diff",
    "git log",
    "git show",
    "ls",
    "find",
    "rg",
    "cat",
    "wc",
    "head",
    "tail",
    "pwd",
    "echo",
];

/// True when `command` starts with an allowlisted read-only command.
pub fn command_allowed_in_plan(command: &str, extra: &[String]) -> bool {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return false;
    }
    // Reject shell composition: plan mode never chains commands.
    if trimmed.contains("&&")
        || trimmed.contains("||")
        || trimmed.contains(';')
        || trimmed.contains('|')
        || trimmed.contains('>')
        || trimmed.contains('<')
        || trimmed.contains('`')
        || trimmed.contains("$(")
    {
        return false;
    }

    PLAN_COMMANDS
        .iter()
        .map(|entry| entry.to_string())
        .chain(extra.iter().cloned())
        .any(|allowed| {
            trimmed == allowed
                || trimmed
                    .strip_prefix(&allowed)
                    .map(|rest| rest.starts_with(' '))
                    .unwrap_or(false)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_allows_read_only_command() {
        assert!(command_allowed_in_plan("cargo check", &[]));
        assert!(command_allowed_in_plan("git diff --stat", &[]));
    }

    #[test]
    fn plan_rejects_mutation() {
        assert!(!command_allowed_in_plan("rm -rf src", &[]));
        assert!(!command_allowed_in_plan("cargo build", &[]));
    }

    #[test]
    fn plan_rejects_chaining() {
        assert!(!command_allowed_in_plan("cargo check && rm -rf src", &[]));
    }

    #[test]
    fn extra_allowlist_is_honoured() {
        assert!(command_allowed_in_plan(
            "make lint",
            &["make lint".to_string()]
        ));
    }

    #[test]
    fn label_is_stable() {
        assert_eq!(Mode::Plan.label(), "PLAN");
        assert_eq!(Mode::Build.label(), "BUILD");
    }
}

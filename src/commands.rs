//! User-defined slash commands from `.vibe/commands/*.md`.

use crate::frontmatter;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct CommandDef {
    pub name: String,
    pub description: String,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub body: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct CommandSet {
    commands: Vec<CommandDef>,
    warnings: Vec<String>,
}

const MAX_BODY: usize = 20_000;

impl CommandSet {
    pub fn load(dir: &Path) -> Self {
        let mut set = CommandSet::default();
        let Ok(entries) = fs::read_dir(dir) else {
            return set;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("md") {
                continue;
            }
            match load_one(&path) {
                Ok(command) => {
                    if set
                        .commands
                        .iter()
                        .any(|existing| existing.name == command.name)
                    {
                        set.warnings
                            .push(format!("duplicate command `{}` skipped", command.name));
                    } else if is_builtin(&command.name) {
                        set.warnings.push(format!(
                            "command `{}` shadows a built-in and is ignored",
                            command.name
                        ));
                    } else {
                        set.commands.push(command);
                    }
                }
                Err(error) => set.warnings.push(format!("{}: {error}", path.display())),
            }
        }
        set.commands
            .sort_by(|left, right| left.name.cmp(&right.name));
        set
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn names(&self) -> Vec<&str> {
        self.commands
            .iter()
            .map(|command| command.name.as_str())
            .collect()
    }

    pub fn get(&self, name: &str) -> Option<&CommandDef> {
        self.commands.iter().find(|command| command.name == name)
    }

    pub fn list(&self) -> String {
        if self.commands.is_empty() {
            return "no custom commands".to_string();
        }
        self.commands
            .iter()
            .map(|command| {
                format!(
                    "/{} — {}{}",
                    command.name,
                    command.description,
                    command
                        .agent
                        .as_ref()
                        .map(|agent| format!(" [agent: {agent}]"))
                        .unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn load_one(path: &Path) -> Result<CommandDef, String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let parsed = frontmatter::parse(&text).ok_or_else(|| "missing frontmatter".to_string())?;
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| "invalid file name".to_string())?
        .to_string();

    let description = parsed
        .fields
        .get("description")
        .cloned()
        .ok_or_else(|| "missing `description`".to_string())?;
    if parsed.body.chars().count() > MAX_BODY {
        return Err("body is too large".to_string());
    }

    Ok(CommandDef {
        name,
        description,
        agent: parsed.fields.get("agent").cloned(),
        model: parsed
            .fields
            .get("model")
            .cloned()
            .filter(|model| model != "inherit"),
        body: parsed.body,
        path: path.to_path_buf(),
    })
}

pub fn is_builtin(name: &str) -> bool {
    matches!(
        name,
        "quit"
            | "exit"
            | "help"
            | "clear"
            | "tools"
            | "provider"
            | "model"
            | "models"
            | "add"
            | "sessions"
            | "resume"
            | "new"
            | "rename"
            | "delete"
            | "session"
            | "undo"
            | "diff"
            | "snapshots"
            | "plan"
            | "build"
    )
}

/// Expand a command body with the raw argument string.
pub fn expand(body: &str, raw_args: &str) -> String {
    let tokens = tokenize(raw_args);
    let marker = "\u{0}DOLLAR\u{0}";

    let mut output = body.replace("$$", marker);
    output = output.replace("$ARGUMENTS", raw_args.trim());

    for index in 1..=9 {
        let value = tokens.get(index - 1).cloned().unwrap_or_default();
        output = output.replace(&format!("${index}"), &value);
    }

    if !body.contains("$ARGUMENTS") && !tokens.is_empty() {
        output.push_str("\n\nArguments: ");
        output.push_str(raw_args.trim());
    }

    output.replace(marker, "$")
}

/// Split arguments with single/double quote grouping and backslash escapes.
pub fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut started = false;

    for character in input.chars() {
        if escaped {
            current.push(character);
            escaped = false;
            started = true;
            continue;
        }
        match quote {
            Some('"') => match character {
                '"' => quote = None,
                '\\' => escaped = true,
                _ => current.push(character),
            },
            Some('\'') => {
                if character == '\'' {
                    quote = None;
                } else {
                    current.push(character);
                }
            }
            _ => match character {
                '"' | '\'' => {
                    quote = Some(character);
                    started = true;
                }
                '\\' => {
                    escaped = true;
                    started = true;
                }
                character if character.is_whitespace() => {
                    if started {
                        tokens.push(std::mem::take(&mut current));
                        started = false;
                    }
                }
                _ => {
                    current.push(character);
                    started = true;
                }
            },
        }
    }

    if started {
        tokens.push(current);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vibe-commands-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_command(root: &Path, name: &str, body: &str) {
        fs::write(
            root.join(format!("{name}.md")),
            format!("---\ndescription: test command\n---\n{body}"),
        )
        .unwrap();
    }

    #[test]
    fn parses_frontmatter_and_body() {
        let root = temp("parse");
        write_command(&root, "review", "Review this.");
        let set = CommandSet::load(&root);
        let command = set.get("review").unwrap();
        assert_eq!(command.description, "test command");
        assert_eq!(command.body.trim(), "Review this.");
    }

    #[test]
    fn substitutes_arguments() {
        let expanded = expand("Fix $1 for $2. $ARGUMENTS", "42 \"flaky login\"");
        assert!(expanded.contains("Fix 42 for flaky login."));
    }

    #[test]
    fn handles_quotes_and_escapes() {
        let tokens = tokenize(r#"a "b c" 'd e' f\ g"#);
        assert_eq!(tokens, vec!["a", "b c", "d e", "f g"]);
    }

    #[test]
    fn dollar_escape_is_literal() {
        assert_eq!(expand("cost $$5", ""), "cost $5");
    }

    #[test]
    fn builtin_wins_collision() {
        let root = temp("builtin");
        write_command(&root, "help", "custom");
        let set = CommandSet::load(&root);
        assert!(set.get("help").is_none());
        assert!(!set.warnings().is_empty());
    }

    #[test]
    fn appends_arguments_when_placeholder_missing() {
        let expanded = expand("Do the thing.", "extra");
        assert!(expanded.contains("Arguments: extra"));
    }
}

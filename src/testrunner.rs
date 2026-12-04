//! Test detection, execution and failure parsing.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestCommand {
    pub program: String,
    pub args: Vec<String>,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct TestOutcome {
    pub ok: bool,
    pub summary: String,
    pub output: String,
}

pub fn detect(root: &Path, raw: &Value) -> Option<TestCommand> {
    if let Some(command) = override_command(raw) {
        return Some(command);
    }

    if root.join("Cargo.toml").is_file() {
        return Some(TestCommand {
            program: "cargo".to_string(),
            args: vec!["test".to_string()],
            label: "cargo test".to_string(),
        });
    }
    if root.join("package.json").is_file() {
        return Some(TestCommand {
            program: "npm".to_string(),
            args: vec!["test".to_string(), "--".to_string()],
            label: "npm test".to_string(),
        });
    }
    if root.join("pyproject.toml").is_file() || root.join("pytest.ini").is_file() {
        return Some(TestCommand {
            program: "python3".to_string(),
            args: vec!["-m".to_string(), "pytest".to_string(), "-q".to_string()],
            label: "pytest".to_string(),
        });
    }
    if root.join("go.mod").is_file() {
        return Some(TestCommand {
            program: "go".to_string(),
            args: vec!["test".to_string(), "./...".to_string()],
            label: "go test".to_string(),
        });
    }
    if let Ok(makefile) = std::fs::read_to_string(root.join("Makefile")) {
        if makefile.contains("test:") {
            return Some(TestCommand {
                program: "make".to_string(),
                args: vec!["test".to_string()],
                label: "make test".to_string(),
            });
        }
    }
    None
}

fn override_command(raw: &Value) -> Option<TestCommand> {
    let command = raw
        .get("test")
        .and_then(|value| value.get("command"))
        .and_then(|value| value.as_array())?;
    let mut parts = command.iter().filter_map(|part| part.as_str());
    let program = parts.next()?.to_string();
    let args: Vec<String> = parts.map(ToString::to_string).collect();
    Some(TestCommand {
        label: format!("{program} {}", args.join(" ")).trim().to_string(),
        program,
        args,
    })
}

pub fn with_filter(command: &TestCommand, filter: &str) -> TestCommand {
    let mut command = command.clone();
    match command.program.as_str() {
        "cargo" => command.args.extend([filter.to_string()]),
        "python3" => command.args.extend(["-k".to_string(), filter.to_string()]),
        "go" => {
            let mut args = vec!["test".to_string(), "-run".to_string(), filter.to_string()];
            if let Some(position) = command.args.iter().position(|arg| arg == "./...") {
                args.push(command.args[position].clone());
            }
            command.args = args;
        }
        "npm" => command.args.push(filter.to_string()),
        _ => command.args.push(filter.to_string()),
    }
    command
}

pub async fn run(root: &Path, command: &TestCommand, timeout_secs: u64) -> TestOutcome {
    let timeout = Duration::from_secs(timeout_secs.clamp(5, 900));
    let child = Command::new(&command.program)
        .args(&command.args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();

    let child = match child {
        Ok(child) => child,
        Err(error) => {
            return TestOutcome {
                ok: false,
                summary: format!("cannot run {}: {error}", command.label),
                output: String::new(),
            }
        }
    };

    match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(output)) => {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let ok = output.status.success();
            TestOutcome {
                ok,
                summary: summarize(&text, ok),
                output: tail(&text, 400),
            }
        }
        Ok(Err(error)) => TestOutcome {
            ok: false,
            summary: format!("test process failed: {error}"),
            output: String::new(),
        },
        Err(_) => TestOutcome {
            ok: false,
            summary: format!("tests timed out after {}s", timeout.as_secs()),
            output: String::new(),
        },
    }
}

pub fn summarize(output: &str, ok: bool) -> String {
    if ok {
        return "tests passed".to_string();
    }
    let mut lines = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.contains("FAILED")
            || trimmed.starts_with("✕")
            || trimmed.contains("--- FAIL")
            || trimmed.contains("panicked")
            || trimmed.contains("test result: FAILED")
        {
            lines.push(trimmed.to_string());
            if lines.len() >= 12 {
                break;
            }
        }
    }
    if lines.is_empty() {
        "tests failed (no failure lines parsed)".to_string()
    } else {
        lines.join("\n")
    }
}

pub fn tail(text: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= max_lines {
        return text.to_string();
    }
    let start = lines.len() - max_lines;
    format!("...output truncated...\n{}", lines[start..].join("\n"))
}

pub fn root_or_current(root: &Path) -> PathBuf {
    if root.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        root.to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vibe-tests-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_cargo() {
        let root = temp("cargo");
        std::fs::write(root.join("Cargo.toml"), "[package]").unwrap();
        let command = detect(&root, &serde_json::json!({})).unwrap();
        assert_eq!(command.program, "cargo");
    }

    #[test]
    fn detects_package_json_script() {
        let root = temp("npm");
        std::fs::write(root.join("package.json"), "{}").unwrap();
        let command = detect(&root, &serde_json::json!({})).unwrap();
        assert_eq!(command.program, "npm");
    }

    #[test]
    fn override_wins() {
        let root = temp("override");
        std::fs::write(root.join("Cargo.toml"), "[package]").unwrap();
        let raw = serde_json::json!({"test": {"command": ["make", "check"]}});
        let command = detect(&root, &raw).unwrap();
        assert_eq!(command.program, "make");
        assert_eq!(command.args, vec!["check"]);
    }

    #[test]
    fn parses_rust_failure() {
        let text = "test tests::a ... FAILED\ntest result: FAILED. 1 failed";
        let summary = summarize(text, false);
        assert!(summary.contains("FAILED"));
    }

    #[test]
    fn caps_tail() {
        let text = (0..500)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let tailed = tail(&text, 10);
        assert!(tailed.starts_with("...output truncated..."));
        assert_eq!(tailed.lines().count(), 11);
    }

    #[test]
    fn filter_is_appended_per_ecosystem() {
        let command = TestCommand {
            program: "cargo".to_string(),
            args: vec!["test".to_string()],
            label: String::new(),
        };
        assert_eq!(with_filter(&command, "foo").args.last().unwrap(), "foo");
    }
}

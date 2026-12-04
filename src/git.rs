//! Git-aware tools with a conservative safety policy.
//!
//! Only read operations plus stage/commit/branch are constructed. Force-push,
//! hard reset and pushing to the default branch are never built.

use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
pub struct Git {
    root: PathBuf,
}

impl Git {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }

    pub fn is_repo(&self) -> bool {
        self.root.join(".git").exists()
    }

    async fn run(&self, args: &[&str]) -> Result<String, String> {
        if !self.is_repo() {
            return Err("not a git repository".to_string());
        }
        let child = Command::new("git")
            .arg("--no-pager")
            .arg("-c")
            .arg("color.ui=false")
            .args(args)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("cannot run git: {error}"))?;

        match tokio::time::timeout(TIMEOUT, child.wait_with_output()).await {
            Ok(Ok(output)) => {
                if output.status.success() {
                    Ok(String::from_utf8_lossy(&output.stdout).to_string())
                } else {
                    Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
                }
            }
            Ok(Err(error)) => Err(format!("git failed: {error}")),
            Err(_) => Err("git timed out".to_string()),
        }
    }

    pub async fn status(&self) -> Result<String, String> {
        let branch = self
            .run(&["rev-parse", "--abbrev-ref", "HEAD"])
            .await
            .unwrap_or_else(|_| "unknown".to_string());
        let porcelain = self.run(&["status", "--porcelain"]).await?;
        let changed = porcelain.lines().count();
        Ok(format!(
            "branch: {}\nchanged files: {}\n{}",
            branch.trim(),
            changed,
            porcelain.trim_end()
        ))
    }

    pub async fn diff(&self, path: Option<&str>, staged: bool) -> Result<String, String> {
        let mut args = vec!["diff"];
        if staged {
            args.push("--staged");
        }
        if let Some(path) = path {
            args.push("--");
            args.push(path);
        }
        let output = self.run(&args).await?;
        Ok(cap_lines(&output, 800))
    }

    pub async fn log(&self, count: usize) -> Result<String, String> {
        let count = count.clamp(1, 20).to_string();
        let output = self.run(&["log", "-n", &count, "--format=%h %s"]).await?;
        Ok(output)
    }

    pub async fn stage(&self, paths: &[String]) -> Result<String, String> {
        if paths.is_empty() {
            return Err("no paths to stage".to_string());
        }
        let mut args: Vec<&str> = vec!["add", "--"];
        for path in paths {
            args.push(path);
        }
        self.run(&args).await?;
        Ok(format!("staged {}", paths.join(", ")))
    }

    pub async fn commit(&self, message: &str) -> Result<String, String> {
        if message.trim().is_empty() {
            return Err("commit message is empty".to_string());
        }
        let staged = self.run(&["diff", "--cached", "--name-only"]).await?;
        if staged.trim().is_empty() {
            return Err("nothing is staged".to_string());
        }
        self.run(&["commit", "-m", message]).await?;
        Ok(format!(
            "committed: {}",
            message.lines().next().unwrap_or("")
        ))
    }

    pub async fn branch(&self, name: &str) -> Result<String, String> {
        if name.trim().is_empty() {
            return Err("branch name is empty".to_string());
        }
        self.run(&["switch", "-c", name]).await?;
        Ok(format!("switched to new branch {name}"))
    }

    pub async fn default_branch(&self) -> String {
        if let Ok(output) = self
            .run(&["symbolic-ref", "refs/remotes/origin/HEAD"])
            .await
        {
            if let Some(name) = output.trim().rsplit('/').next() {
                if !name.is_empty() {
                    return name.to_string();
                }
            }
        }
        for candidate in ["main", "master"] {
            if self
                .run(&[
                    "show-ref",
                    "--verify",
                    "--quiet",
                    &format!("refs/heads/{candidate}"),
                ])
                .await
                .is_ok()
            {
                return candidate.to_string();
            }
        }
        "main".to_string()
    }

    pub async fn pr(&self, config: &Value) -> Result<String, String> {
        let command = config
            .get("git")
            .and_then(|value| value.get("pr_command"))
            .and_then(|value| value.as_array())
            .ok_or_else(|| {
                "no PR command configured; set git.pr_command in .vibe/config.json".to_string()
            })?;
        let mut parts = command.iter().filter_map(|part| part.as_str());
        let program = parts.next().ok_or_else(|| "empty PR command".to_string())?;
        let args: Vec<&str> = parts.collect();
        let output = Command::new(program)
            .args(&args)
            .current_dir(&self.root)
            .kill_on_drop(true)
            .output()
            .await
            .map_err(|error| format!("cannot run PR command: {error}"))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).to_string())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
        }
    }

    pub async fn detect_style(&self) -> String {
        let Ok(log) = self.run(&["log", "-n", "20", "--format=%s"]).await else {
            return "feat".to_string();
        };
        let mut counts: HashMap<String, usize> = HashMap::new();
        for line in log.lines() {
            if let Some((prefix, _)) = line.split_once(':') {
                let prefix = prefix.trim().to_ascii_lowercase();
                if !prefix.is_empty() && prefix.len() <= 12 {
                    *counts.entry(prefix).or_insert(0) += 1;
                }
            }
        }
        counts
            .into_iter()
            .max_by_key(|(_, count)| *count)
            .map(|(prefix, _)| prefix)
            .unwrap_or_else(|| "feat".to_string())
    }

    pub async fn draft_message(&self, summary: &str) -> String {
        let style = self.detect_style().await;
        let summary = summary.trim().lines().next().unwrap_or("update code");
        let summary = if summary.chars().count() > 60 {
            summary.chars().take(60).collect::<String>()
        } else {
            summary.to_string()
        };
        format!("{style}: {summary}")
    }
}

fn cap_lines(text: &str, limit: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= limit {
        return text.to_string();
    }
    format!("{}\n...diff truncated...", lines[..limit].join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command as StdCommand;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn repo() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vibe-git-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        StdCommand::new("git")
            .arg("init")
            .arg("-q")
            .current_dir(&dir)
            .status()
            .unwrap();
        StdCommand::new("git")
            .args(["config", "user.email", "test@example.test"])
            .current_dir(&dir)
            .status()
            .unwrap();
        StdCommand::new("git")
            .args(["config", "user.name", "Test"])
            .current_dir(&dir)
            .status()
            .unwrap();
        dir
    }

    #[test]
    fn detects_non_repository() {
        let dir = std::env::temp_dir().join(format!("vibe-nogit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!Git::new(&dir).is_repo());
    }

    #[tokio::test]
    async fn status_and_commit_flow() {
        let dir = repo();
        let git = Git::new(&dir);
        std::fs::write(dir.join("a.txt"), "hello").unwrap();
        let status = git.status().await.unwrap();
        assert!(status.contains("changed files: 1"));

        git.stage(&["a.txt".to_string()]).await.unwrap();
        let empty = git.commit("").await.unwrap_err();
        assert!(empty.contains("empty"));
        git.commit("feat: add a").await.unwrap();

        let log = git.log(5).await.unwrap();
        assert!(log.contains("feat: add a"));
        let default = git.default_branch().await;
        assert!(default == "main" || default == "master");
    }

    #[tokio::test]
    async fn refuses_commit_without_staging() {
        let dir = repo();
        let git = Git::new(&dir);
        std::fs::write(dir.join("a.txt"), "hello").unwrap();
        let error = git.commit("feat: x").await.unwrap_err();
        assert!(error.contains("nothing is staged"));
    }

    #[tokio::test]
    async fn diff_empty_then_non_empty() {
        let dir = repo();
        let git = Git::new(&dir);
        std::fs::write(dir.join("a.txt"), "one").unwrap();
        git.stage(&["a.txt".to_string()]).await.unwrap();
        git.commit("feat: one").await.unwrap();
        assert!(git.diff(None, false).await.unwrap().trim().is_empty());

        std::fs::write(dir.join("a.txt"), "two").unwrap();
        let diff = git.diff(None, false).await.unwrap();
        assert!(diff.contains("+two"));
    }

    #[tokio::test]
    async fn pr_requires_configuration() {
        let dir = repo();
        let error = Git::new(&dir).pr(&serde_json::json!({})).await.unwrap_err();
        assert!(error.contains("pr_command"));
    }

    #[test]
    fn caps_large_diffs() {
        let text = (0..1000)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(cap_lines(&text, 10).contains("truncated"));
    }
}

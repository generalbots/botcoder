//! Subagents loaded from `.vibe/agents/*.md`.

use crate::config::Config;
use crate::frontmatter;
use crate::llm::{self, Message};
use crate::tools;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AgentDefinition {
    pub name: String,
    pub description: String,
    pub tools: Vec<String>,
    pub model: String,
    pub max_steps: u32,
    pub system_prompt: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct AgentSet {
    agents: Vec<AgentDefinition>,
    warnings: Vec<String>,
}

impl AgentSet {
    pub fn load(dir: &Path) -> Self {
        let mut set = AgentSet::default();
        let Ok(entries) = fs::read_dir(dir) else {
            return set;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("md"))
            .collect();
        paths.sort();

        for path in paths {
            match load_one(&path) {
                Ok(agent) => {
                    if set
                        .agents
                        .iter()
                        .any(|existing| existing.name == agent.name)
                    {
                        set.warnings
                            .push(format!("duplicate agent `{}` skipped", agent.name));
                    } else {
                        set.agents.push(agent);
                    }
                }
                Err(error) => set.warnings.push(format!("{}: {error}", path.display())),
            }
        }
        set
    }

    pub fn agents(&self) -> &[AgentDefinition] {
        &self.agents
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn get(&self, name: &str) -> Option<&AgentDefinition> {
        self.agents.iter().find(|agent| agent.name == name)
    }

    pub fn first(&self) -> Option<&AgentDefinition> {
        self.agents.first()
    }

    pub fn list(&self) -> String {
        if self.agents.is_empty() {
            return "no agents".to_string();
        }
        self.agents
            .iter()
            .map(|agent| {
                format!(
                    "{} — {} [tools: {}]",
                    agent.name,
                    agent.description,
                    agent.tools.join(", ")
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn load_one(path: &Path) -> Result<AgentDefinition, String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let parsed = frontmatter::parse(&text).ok_or_else(|| "missing frontmatter".to_string())?;
    let name = parsed
        .fields
        .get("name")
        .cloned()
        .or_else(|| {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .map(ToString::to_string)
        })
        .ok_or_else(|| "missing name".to_string())?;

    let tools = parsed
        .fields
        .get("tools")
        .map(|value| {
            value
                .split(',')
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect()
        })
        .filter(|tools: &Vec<String>| !tools.is_empty())
        .unwrap_or_else(|| vec!["*".to_string()]);

    let max_steps = parsed
        .fields
        .get("max_steps")
        .and_then(|value| value.parse().ok())
        .unwrap_or(8)
        .clamp(1, 20);

    Ok(AgentDefinition {
        name,
        description: parsed
            .fields
            .get("description")
            .cloned()
            .unwrap_or_default(),
        tools,
        model: parsed
            .fields
            .get("model")
            .cloned()
            .unwrap_or_else(|| "inherit".to_string()),
        max_steps,
        system_prompt: parsed.body,
        path: path.to_path_buf(),
    })
}

/// Run a child agent and return only its final text.
pub async fn run(
    config: &Config,
    definition: &AgentDefinition,
    task: &str,
    session_id: &str,
    auto_approve: bool,
    read_only: bool,
) -> Result<String, String> {
    let provider_config = config
        .active()
        .cloned()
        .ok_or_else(|| "no provider configured".to_string())?;
    let model = if definition.model == "inherit" || definition.model.is_empty() {
        provider_config.default_model.clone()
    } else {
        definition.model.clone()
    };
    let provider = llm::build(
        &provider_config.api_type,
        &provider_config.base_url,
        &provider_config.api_key,
    );

    let context = crate::headless::build_context(config, session_id, 1, auto_approve, read_only);
    let all_tools = context.available_definitions().await;
    let allowed = |name: &str| {
        name != "delegate"
            && definition
                .tools
                .iter()
                .any(|rule| rule == "*" || rule == name)
    };
    let tools = all_tools
        .into_iter()
        .filter(|tool| allowed(&tool.name))
        .collect::<Vec<_>>();

    let mut messages = vec![
        Message::system(format!(
            "{}\n\nYou are a focused subagent. Complete the delegated task and report back concisely.",
            definition.system_prompt
        )),
        Message::user(task),
    ];

    for _ in 0..definition.max_steps.max(1) {
        let completion = provider
            .complete(&model, &messages, &tools)
            .await
            .map_err(|error| error.to_string())?;

        if completion.tool_calls.is_empty() {
            return Ok(cap(&completion.content, 8_000));
        }

        messages.push(Message::assistant_tool_calls(
            completion.content.clone(),
            completion.tool_calls.clone(),
        ));

        for call in completion.tool_calls {
            let result = if allowed(&call.name) {
                tools::execute(&call.name, &call.parsed_arguments(), &context).await
            } else {
                tools::ToolResult::error(format!(
                    "tool `{}` is not allowed for this agent",
                    call.name
                ))
            };
            messages.push(Message::tool(call.id.clone(), result.output));
        }
    }

    Err("subagent step budget exhausted".to_string())
}

fn cap(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_string()
    } else {
        text.chars().take(limit).collect::<String>() + "…"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vibe-agents-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_agent(root: &Path, name: &str, body: &str) {
        fs::write(root.join(format!("{name}.md")), body).unwrap();
    }

    #[test]
    fn parses_frontmatter_and_allowlist() {
        let root = temp();
        write_agent(
            &root,
            "reviewer",
            "---\nname: reviewer\ndescription: reviews\ntools: read_file, list_files\nmodel: inherit\nmax_steps: 4\n---\nReview carefully.",
        );
        let set = AgentSet::load(&root);
        let agent = set.get("reviewer").unwrap();
        assert_eq!(agent.tools, vec!["read_file", "list_files"]);
        assert_eq!(agent.max_steps, 4);
        assert!(agent.system_prompt.contains("Review carefully"));
    }

    #[test]
    fn defaults_to_star_and_inherit() {
        let root = temp();
        write_agent(&root, "plain", "---\ndescription: plain\n---\nBody");
        let agent = AgentSet::load(&root).get("plain").cloned().unwrap();
        assert_eq!(agent.tools, vec!["*"]);
        assert_eq!(agent.model, "inherit");
    }

    #[test]
    fn clamps_max_steps() {
        let root = temp();
        write_agent(&root, "big", "---\nmax_steps: 999\n---\nx");
        assert_eq!(AgentSet::load(&root).get("big").unwrap().max_steps, 20);
    }

    #[test]
    fn rejects_missing_frontmatter() {
        let root = temp();
        write_agent(&root, "bad", "no frontmatter");
        let set = AgentSet::load(&root);
        assert!(set.agents().is_empty());
        assert!(!set.warnings().is_empty());
    }
}

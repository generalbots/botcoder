//! Context estimation and compaction.
//!
//! Older turns are replaced by one summary message at a safe boundary so that an
//! assistant tool-call message is never separated from its tool results.

use crate::llm::{LLMProvider, Message, Role};
use serde_json::Value;

/// Rough token estimate: four characters per token plus per-message overhead.
pub fn estimate(messages: &[Message]) -> u32 {
    let mut characters = 0usize;
    for message in messages {
        characters += message.content.chars().count();
        if let Some(calls) = &message.tool_calls {
            for call in calls {
                characters += call.name.chars().count() + call.arguments.chars().count();
            }
        }
        characters += 8;
    }
    (characters / 4) as u32
}

/// Index at which older messages may be removed while keeping `keep_recent`.
pub fn safe_cut(messages: &[Message], keep_recent: usize) -> usize {
    let length = messages.len();
    if length <= keep_recent + 1 {
        return 1;
    }

    let mut cut = length.saturating_sub(keep_recent).max(1);
    // Never start the kept window with a tool result whose assistant is removed.
    while cut > 1 && messages[cut].role == Role::Tool {
        cut -= 1;
    }
    cut
}

/// Replace `messages[1..cut]` with a summary while preserving the system prompt.
pub fn compact_with_summary(messages: &[Message], cut: usize, summary: &str) -> Vec<Message> {
    let mut output = Vec::new();
    if let Some(first) = messages.first() {
        if first.role == Role::System {
            output.push(first.clone());
        }
    }
    output.push(Message::system(format!(
        "Earlier conversation summary:\n{}",
        summary.trim()
    )));
    output.extend(messages.iter().skip(cut).cloned());
    output
}

/// Lossy fallback used when summarisation fails.
pub fn fallback_truncate(messages: &[Message], cut: usize) -> Vec<Message> {
    let mut output = Vec::new();
    if let Some(first) = messages.first() {
        if first.role == Role::System {
            output.push(first.clone());
        }
    }
    output.push(Message::system(
        "Earlier messages were removed to fit the context.",
    ));
    output.extend(messages.iter().skip(cut).cloned());
    output
}

/// Build the summariser request for the removed span.
pub fn summary_request(removed: &[Message]) -> (String, String) {
    let system = "Summarise the conversation for another coding agent. Preserve decisions, file paths, commands run, errors, and unresolved tasks. Use terse bullets."
        .to_string();
    let mut user = String::new();
    for message in removed {
        user.push_str(&format!(
            "[{}] {}\n",
            message.role.as_str(),
            message.content
        ));
        if let Some(calls) = &message.tool_calls {
            for call in calls {
                user.push_str(&format!("  tool_call {} {}\n", call.name, call.arguments));
            }
        }
    }
    (system, user)
}

/// Decide whether compaction should run.
pub fn should_compact(estimated: u32, context_window: u32, trigger_ratio: f64) -> bool {
    let threshold = (context_window as f64 * trigger_ratio.clamp(0.1, 0.95)) as u32;
    estimated >= threshold
}

/// Compaction configuration resolved for one model.
#[derive(Debug, Clone)]
pub struct Settings {
    pub enabled: bool,
    pub trigger_ratio: f64,
    pub keep_recent: usize,
    pub context_window: u32,
}

impl Settings {
    pub fn from_config(raw: &Value, model: &str) -> Self {
        let section = raw.get("compaction");
        let enabled = section
            .and_then(|value| value.get("enabled"))
            .and_then(|value| value.as_bool())
            .unwrap_or(true);
        let trigger_ratio = section
            .and_then(|value| value.get("trigger_ratio"))
            .and_then(|value| value.as_f64())
            .unwrap_or(0.75);
        let keep_recent = section
            .and_then(|value| value.get("keep_recent_messages"))
            .and_then(|value| value.as_u64())
            .unwrap_or(8) as usize;
        let context_window = section
            .and_then(|value| value.get("context_window"))
            .and_then(|value| value.as_u64())
            .map(|value| value as u32)
            .unwrap_or_else(|| {
                crate::llm::Catalog::builtin()
                    .with_overrides(raw)
                    .resolve(model)
                    .context_window
            });
        Self {
            enabled,
            trigger_ratio,
            keep_recent,
            context_window,
        }
    }

    pub fn is_due(&self, messages: &[Message]) -> bool {
        self.enabled && should_compact(estimate(messages), self.context_window, self.trigger_ratio)
    }
}

/// Ask the model to summarise removed messages. `None` means use truncation.
pub async fn summarize(
    provider: &dyn LLMProvider,
    model: &str,
    removed: &[Message],
) -> Option<String> {
    if removed.is_empty() {
        return None;
    }
    let (system, user) = summary_request(removed);
    let reply = provider
        .complete(model, &[Message::system(system), Message::user(user)], &[])
        .await
        .ok()?;
    let text = reply.content.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{Message, ToolCall};

    fn call(id: &str) -> ToolCall {
        ToolCall {
            id: id.to_string(),
            name: "read_file".to_string(),
            arguments: "{\"path\":\"a\"}".to_string(),
        }
    }

    fn conversation() -> Vec<Message> {
        vec![
            Message::system("system"),
            Message::user("one"),
            Message::assistant_tool_calls("", vec![call("c1")]),
            Message::tool("c1", "result"),
            Message::assistant("four"),
            Message::user("five"),
            Message::assistant("six"),
            Message::user("seven"),
        ]
    }

    #[test]
    fn estimate_grows_with_content() {
        let short = vec![Message::user("hi")];
        let long = vec![Message::user("hi".repeat(100))];
        assert!(estimate(&long) > estimate(&short));
    }

    #[test]
    fn cut_preserves_tool_pairs() {
        let messages = conversation();
        for keep in 1..messages.len() {
            let cut = safe_cut(&messages, keep);
            assert_ne!(messages[cut].role, Role::Tool);
        }
    }

    #[test]
    fn keeps_recent_window() {
        let messages = conversation();
        let cut = safe_cut(&messages, 3);
        assert!(messages.len() - cut >= 3);
    }

    #[test]
    fn below_threshold_is_noop() {
        assert!(!should_compact(100, 128_000, 0.75));
        assert!(should_compact(100_000, 128_000, 0.75));
    }

    #[test]
    fn fallback_truncates_at_safe_boundary() {
        let messages = conversation();
        let cut = safe_cut(&messages, 2);
        let compacted = fallback_truncate(&messages, cut);
        assert_eq!(compacted[0].role, Role::System);
        assert!(compacted[1].content.contains("removed"));
        assert_ne!(compacted[2].role, Role::Tool);
    }

    #[test]
    fn summary_request_contains_tool_calls() {
        let (_, user) = summary_request(&conversation()[2..3]);
        assert!(user.contains("read_file"));
    }

    struct FakeProvider;

    #[async_trait::async_trait]
    impl LLMProvider for FakeProvider {
        fn name(&self) -> &str {
            "fake"
        }

        fn default_model(&self) -> &str {
            "fake-model"
        }

        async fn complete(
            &self,
            _model: &str,
            _messages: &[Message],
            _tools: &[crate::llm::ToolDef],
        ) -> Result<crate::llm::Completion, crate::llm::LlmError> {
            Ok(crate::llm::Completion {
                content: "- kept the plan".to_string(),
                tool_calls: Vec::new(),
                usage: None,
            })
        }

        async fn list_models(&self) -> Result<Vec<String>, crate::llm::LlmError> {
            Ok(vec!["fake-model".to_string()])
        }
    }

    #[tokio::test]
    async fn summarizer_uses_the_model() {
        let removed = conversation();
        let summary = summarize(&FakeProvider, "fake-model", &removed)
            .await
            .expect("summary");
        assert_eq!(summary, "- kept the plan");
    }

    #[tokio::test]
    async fn empty_removed_span_skips_the_model() {
        assert!(summarize(&FakeProvider, "fake-model", &[]).await.is_none());
    }
}

//! Core types shared by every LLM provider.
//!
//! The agent loop speaks one dialect (`Message`, `ToolDef`, `Completion`) and each
//! provider translates to/from its own wire format.

use async_trait::async_trait;
use futures::Stream;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::pin::Pin;

/// Who produced a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
        }
    }
}

/// A tool invocation requested by the model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// Raw JSON arguments as emitted by the model.
    pub arguments: String,
}

impl ToolCall {
    pub fn parsed_arguments(&self) -> serde_json::Value {
        serde_json::from_str(&self.arguments)
            .unwrap_or_else(|_| serde_json::json!({ "raw": self.arguments }))
    }
}

/// A file or image attached to a user message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub path: String,
    pub mime: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base64: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// One conversation turn in provider-neutral form.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    #[serde(default)]
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
}

impl Message {
    pub fn system(content: impl Into<String>) -> Self {
        Self::new(Role::System, content)
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self::new(Role::User, content)
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self::new(Role::Assistant, content)
    }

    pub fn tool(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: Role::Tool,
            content: content.into(),
            tool_calls: None,
            tool_call_id: Some(tool_call_id.into()),
            attachments: Vec::new(),
        }
    }

    pub fn assistant_tool_calls(content: impl Into<String>, calls: Vec<ToolCall>) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
            tool_calls: Some(calls),
            tool_call_id: None,
            attachments: Vec::new(),
        }
    }

    fn new(role: Role, content: impl Into<String>) -> Self {
        Self {
            role,
            content: content.into(),
            tool_calls: None,
            tool_call_id: None,
            attachments: Vec::new(),
        }
    }
}

/// JSON-schema description of a callable tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

/// Token accounting reported by a provider.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Usage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

/// A fully materialised response (non-streaming path).
#[derive(Debug, Clone, Default)]
pub struct Completion {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Option<Usage>,
}

/// Incremental events produced while streaming.
#[derive(Debug, Clone)]
pub enum StreamEvent {
    Delta(String),
    ToolCall(ToolCall),
    Done,
    Error(String),
}

/// Provider errors, kept free of secrets.
#[derive(Debug, Clone)]
pub enum LlmError {
    Http(String),
    Api(String),
    Parse(String),
    Config(String),
}

impl fmt::Display for LlmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LlmError::Http(e) => write!(f, "network error: {e}"),
            LlmError::Api(e) => write!(f, "api error: {e}"),
            LlmError::Parse(e) => write!(f, "parse error: {e}"),
            LlmError::Config(e) => write!(f, "configuration error: {e}"),
        }
    }
}

impl std::error::Error for LlmError {}

pub type EventStream = Pin<Box<dyn Stream<Item = StreamEvent> + Send>>;

/// Everything a provider must implement.
///
/// `stream` has a default implementation that falls back to `complete`, so a
/// provider only needs a real streaming implementation when it can do better.
#[async_trait]
pub trait LLMProvider: Send + Sync {
    fn name(&self) -> &str;

    fn default_model(&self) -> &str;

    async fn complete(
        &self,
        model: &str,
        messages: &[Message],
        tools: &[ToolDef],
    ) -> Result<Completion, LlmError>;

    async fn stream(
        &self,
        model: &str,
        messages: &[Message],
        tools: &[ToolDef],
    ) -> Result<EventStream, LlmError> {
        let completion = self.complete(model, messages, tools).await?;
        let mut events = Vec::new();
        if !completion.content.is_empty() {
            events.push(StreamEvent::Delta(completion.content));
        }
        for call in completion.tool_calls {
            events.push(StreamEvent::ToolCall(call));
        }
        events.push(StreamEvent::Done);
        Ok(Box::pin(futures::stream::iter(events)))
    }

    async fn list_models(&self) -> Result<Vec<String>, LlmError>;
}

/// Build a provider from a configuration's `api_type`.
pub fn build(api_type: &str, base_url: &str, api_key: &str) -> Box<dyn LLMProvider> {
    match api_type.to_ascii_lowercase().as_str() {
        "anthropic" | "claude" => Box::new(AnthropicProvider::new(base_url, api_key)),
        _ => Box::new(OpenAiProvider::new(base_url, api_key)),
    }
}

pub mod anthropic;
pub mod catalog;
pub mod openai;

pub use anthropic::AnthropicProvider;
pub use catalog::{Catalog, ModelInfo};
pub use openai::OpenAiProvider;

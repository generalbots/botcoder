//! OpenAI-compatible provider.
//!
//! Works with OpenAI, Azure OpenAI, DeepSeek, Groq, xAI, Moonshot, OpenRouter,
//! LM Studio, Ollama (`/v1`) and anything else exposing the Chat Completions API.
//! Supports native tool calling and server-sent-event streaming.

use super::{
    Completion, EventStream, LLMProvider, LlmError, Message, Role, StreamEvent, ToolCall, ToolDef,
    Usage,
};
use async_trait::async_trait;
use futures::StreamExt;
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub struct OpenAiProvider {
    base_url: String,
    api_key: String,
    default_model: String,
    client: Client,
}

impl OpenAiProvider {
    pub fn new(base_url: &str, api_key: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key: api_key.to_string(),
            default_model: "gpt-4o".to_string(),
            client: Client::new(),
        }
    }

    pub fn with_default_model(mut self, model: &str) -> Self {
        if !model.is_empty() {
            self.default_model = model.to_string();
        }
        self
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}/{}", self.base_url, path.trim_start_matches('/'))
    }

    fn request_body(
        &self,
        model: &str,
        messages: &[Message],
        tools: &[ToolDef],
        stream: bool,
    ) -> Value {
        let mut body = json!({
            "model": model,
            "messages": messages.iter().map(message_json).collect::<Vec<_>>(),
            "temperature": 0.2,
        });
        if stream {
            body["stream"] = json!(true);
            body["stream_options"] = json!({ "include_usage": true });
        }
        if !tools.is_empty() {
            body["tools"] = json!(tools.iter().map(tool_json).collect::<Vec<_>>());
            body["tool_choice"] = json!("auto");
        }
        body
    }
}

fn authorized(builder: reqwest::RequestBuilder, api_key: &str) -> reqwest::RequestBuilder {
    if api_key.trim().is_empty() {
        builder
    } else {
        builder.bearer_auth(api_key)
    }
}

#[async_trait]
impl LLMProvider for OpenAiProvider {
    fn name(&self) -> &str {
        "openai-compatible"
    }

    fn default_model(&self) -> &str {
        &self.default_model
    }

    async fn complete(
        &self,
        model: &str,
        messages: &[Message],
        tools: &[ToolDef],
    ) -> Result<Completion, LlmError> {
        let body = self.request_body(model, messages, tools, false);
        let response = authorized(
            self.client.post(self.endpoint("chat/completions")),
            &self.api_key,
        )
        .json(&body)
        .send()
        .await
        .map_err(|e| LlmError::Http(e.to_string()))?;

        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| LlmError::Http(e.to_string()))?;

        if !status.is_success() {
            return Err(LlmError::Api(format!("{status}: {}", shorten(&text))));
        }

        let value: Value =
            serde_json::from_str(&text).map_err(|e| LlmError::Parse(e.to_string()))?;

        if let Some(error) = value.get("error") {
            return Err(LlmError::Api(shorten(&error.to_string())));
        }

        let message = value
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("message"));

        let content = message
            .and_then(|m| m.get("content"))
            .and_then(|c| c.as_str())
            .unwrap_or_default()
            .to_string();

        let tool_calls = message.map(parse_tool_calls).unwrap_or_default();

        Ok(Completion {
            content,
            tool_calls,
            usage: parse_usage(value.get("usage")),
        })
    }

    async fn stream(
        &self,
        model: &str,
        messages: &[Message],
        tools: &[ToolDef],
    ) -> Result<EventStream, LlmError> {
        let (tx, rx) = tokio::sync::mpsc::channel::<StreamEvent>(128);
        let client = self.client.clone();
        let url = self.endpoint("chat/completions");
        let api_key = self.api_key.clone();
        let body = self.request_body(model, messages, tools, true);

        tokio::spawn(async move {
            let response = match authorized(client.post(&url), &api_key)
                .json(&body)
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) => {
                    let _ = tx.send(StreamEvent::Error(e.to_string())).await;
                    return;
                }
            };

            let status = response.status();
            if !status.is_success() {
                let text = response.text().await.unwrap_or_default();
                let _ = tx
                    .send(StreamEvent::Error(format!("{status}: {}", shorten(&text))))
                    .await;
                return;
            }

            let mut bytes = response.bytes_stream();
            let mut buffer = String::new();
            let mut calls: BTreeMap<usize, PartialCall> = BTreeMap::new();

            while let Some(chunk) = bytes.next().await {
                let chunk = match chunk {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = tx.send(StreamEvent::Error(e.to_string())).await;
                        return;
                    }
                };
                buffer.push_str(&String::from_utf8_lossy(&chunk));

                while let Some(position) = buffer.find("\n\n") {
                    let event: String = buffer.drain(..position + 2).collect();
                    for line in event.lines() {
                        let Some(data) = line.trim_start().strip_prefix("data:") else {
                            continue;
                        };
                        let data = data.trim();
                        if data == "[DONE]" {
                            emit_calls(&tx, &calls).await;
                            let _ = tx.send(StreamEvent::Done).await;
                            return;
                        }
                        if data.is_empty() {
                            continue;
                        }
                        let Ok(value) = serde_json::from_str::<Value>(data) else {
                            continue;
                        };
                        if let Some(error) = value.get("error") {
                            let _ = tx
                                .send(StreamEvent::Error(shorten(&error.to_string())))
                                .await;
                            return;
                        }
                        if let Some(delta) = value
                            .get("choices")
                            .and_then(|c| c.get(0))
                            .and_then(|c| c.get("delta"))
                        {
                            if let Some(text) = delta.get("content").and_then(|c| c.as_str()) {
                                if !text.is_empty() {
                                    let _ = tx.send(StreamEvent::Delta(text.to_string())).await;
                                }
                            }
                            if let Some(list) = delta.get("tool_calls").and_then(|t| t.as_array()) {
                                for item in list {
                                    let index =
                                        item.get("index").and_then(|i| i.as_u64()).unwrap_or(0)
                                            as usize;
                                    let call = calls.entry(index).or_default();
                                    if let Some(id) = item.get("id").and_then(|i| i.as_str()) {
                                        call.id = id.to_string();
                                    }
                                    if let Some(function) = item.get("function") {
                                        if let Some(name) =
                                            function.get("name").and_then(|n| n.as_str())
                                        {
                                            call.name = name.to_string();
                                        }
                                        if let Some(args) =
                                            function.get("arguments").and_then(|a| a.as_str())
                                        {
                                            call.arguments.push_str(args);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            emit_calls(&tx, &calls).await;
            let _ = tx.send(StreamEvent::Done).await;
        });

        Ok(Box::pin(tokio_stream::wrappers::ReceiverStream::new(rx)))
    }

    async fn list_models(&self) -> Result<Vec<String>, LlmError> {
        let response = authorized(self.client.get(self.endpoint("models")), &self.api_key)
            .send()
            .await
            .map_err(|e| LlmError::Http(e.to_string()))?;

        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| LlmError::Http(e.to_string()))?;
        if !status.is_success() {
            return Err(LlmError::Api(format!("{status}: {}", shorten(&text))));
        }

        let value: Value =
            serde_json::from_str(&text).map_err(|e| LlmError::Parse(e.to_string()))?;

        let models = value
            .get("data")
            .and_then(|d| d.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("id").and_then(|id| id.as_str()))
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_default();

        Ok(models)
    }
}

#[derive(Default)]
struct PartialCall {
    id: String,
    name: String,
    arguments: String,
}

async fn emit_calls(
    tx: &tokio::sync::mpsc::Sender<StreamEvent>,
    calls: &BTreeMap<usize, PartialCall>,
) {
    for (index, call) in calls {
        if call.name.is_empty() {
            continue;
        }
        let id = if call.id.is_empty() {
            format!("call_{index}")
        } else {
            call.id.clone()
        };
        let arguments = if call.arguments.trim().is_empty() {
            "{}".to_string()
        } else {
            call.arguments.clone()
        };
        let _ = tx
            .send(StreamEvent::ToolCall(ToolCall {
                id,
                name: call.name.clone(),
                arguments,
            }))
            .await;
    }
}

fn message_json(message: &Message) -> Value {
    let mut text = message.content.clone();
    text.push_str(&crate::attach::render_text_attachments(
        &message.attachments,
    ));
    let images: Vec<&crate::llm::Attachment> = message
        .attachments
        .iter()
        .filter(|attachment| !attachment.base64.is_empty())
        .collect();

    let content = if images.is_empty() {
        json!(text)
    } else {
        let mut parts = vec![json!({ "type": "text", "text": text })];
        for image in images {
            parts.push(json!({
                "type": "image_url",
                "image_url": { "url": format!("data:{};base64,{}", image.mime, image.base64) }
            }));
        }
        Value::Array(parts)
    };

    let mut value = json!({
        "role": message.role.as_str(),
        "content": content,
    });

    if message.role == Role::Tool {
        if let Some(id) = &message.tool_call_id {
            value["tool_call_id"] = json!(id);
        }
    }

    if let Some(calls) = &message.tool_calls {
        value["tool_calls"] = json!(calls
            .iter()
            .map(|call| json!({
                "id": call.id,
                "type": "function",
                "function": { "name": call.name, "arguments": call.arguments }
            }))
            .collect::<Vec<_>>());
    }

    value
}

fn tool_json(tool: &ToolDef) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": tool.name,
            "description": tool.description,
            "parameters": tool.parameters,
        }
    })
}

fn parse_tool_calls(message: &Value) -> Vec<ToolCall> {
    message
        .get("tool_calls")
        .and_then(|calls| calls.as_array())
        .map(|calls| {
            calls
                .iter()
                .filter_map(|call| {
                    let name = call
                        .get("function")
                        .and_then(|f| f.get("name"))
                        .and_then(|n| n.as_str())?
                        .to_string();
                    Some(ToolCall {
                        id: call
                            .get("id")
                            .and_then(|i| i.as_str())
                            .unwrap_or("call_0")
                            .to_string(),
                        name,
                        arguments: call
                            .get("function")
                            .and_then(|f| f.get("arguments"))
                            .and_then(|a| a.as_str())
                            .unwrap_or("{}")
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_usage(value: Option<&Value>) -> Option<Usage> {
    let value = value?;
    Some(Usage {
        prompt_tokens: value
            .get("prompt_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32,
        completion_tokens: value
            .get("completion_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32,
        total_tokens: value
            .get("total_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32,
    })
}

/// Keep error bodies readable in the UI and free of huge payloads.
pub(crate) fn shorten(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > 400 {
        collapsed.chars().take(400).collect::<String>() + "…"
    } else {
        collapsed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{Attachment, Message};

    #[test]
    fn text_attachment_is_appended_to_text() {
        let mut message = Message::user("hi");
        message.attachments.push(Attachment {
            path: "a.md".to_string(),
            mime: "text/markdown".to_string(),
            base64: String::new(),
            text: Some("body".to_string()),
        });
        let value = message_json(&message);
        let content = value
            .get("content")
            .and_then(|value| value.as_str())
            .unwrap();
        assert!(content.contains("hi"));
        assert!(content.contains("<file path=\"a.md\">"));
    }

    #[test]
    fn image_is_serialised_as_data_url() {
        let mut message = Message::user("look");
        message.attachments.push(Attachment {
            path: "a.png".to_string(),
            mime: "image/png".to_string(),
            base64: "AAAA".to_string(),
            text: None,
        });
        let value = message_json(&message);
        let parts = value
            .get("content")
            .and_then(|value| value.as_array())
            .unwrap();
        assert_eq!(parts[0]["type"], "text");
        assert_eq!(parts[1]["type"], "image_url");
        assert!(parts[1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,"));
    }
}

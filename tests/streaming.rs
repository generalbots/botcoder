//! End-to-end provider tests against a local mock HTTP server.
//!
//! These exercise the real reqwest/SSE code paths without any external network.

use botcoder::llm::{LLMProvider, Message, OpenAiProvider, StreamEvent};
use futures::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn serve_once(response: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();

    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buffer = [0u8; 4096];
        let _ = socket.read(&mut buffer).await;
        let _ = socket.write_all(response.as_bytes()).await;
        let _ = socket.shutdown().await;
    });

    format!("http://{address}/v1")
}

#[tokio::test]
async fn streams_text_and_tool_calls() {
    let sse = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"a.txt\\\"}\"}}]}}]}\n\n",
        "data: [DONE]\n\n"
    );

    let body = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{}",
        sse.len(),
        sse
    );

    let base_url = serve_once(body).await;
    let provider = OpenAiProvider::new(&base_url, "test-key");

    let mut stream = provider
        .stream("gpt-4o", &[Message::user("hi")], &[])
        .await
        .unwrap();

    let mut text = String::new();
    let mut tool_name = None;
    let mut tool_arguments = None;
    let mut done = false;

    while let Some(event) = stream.next().await {
        match event {
            StreamEvent::Delta(delta) => text.push_str(&delta),
            StreamEvent::ToolCall(call) => {
                tool_name = Some(call.name);
                tool_arguments = Some(call.arguments);
            }
            StreamEvent::Done => done = true,
            StreamEvent::Error(error) => panic!("unexpected stream error: {error}"),
        }
    }

    assert_eq!(text, "Hello");
    assert_eq!(tool_name.as_deref(), Some("read_file"));
    assert_eq!(tool_arguments.as_deref(), Some("{\"path\":\"a.txt\"}"));
    assert!(done);
}

#[tokio::test]
async fn complete_parses_tool_calls() {
    let json = r#"{
        "choices": [{
            "message": {
                "content": "checking",
                "tool_calls": [{
                    "id": "call_9",
                    "function": { "name": "list_files", "arguments": "{\"path\":\".\"}" }
                }]
            }
        }],
        "usage": { "prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15 }
    }"#;

    let body = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{}",
        json.len(),
        json
    );

    let base_url = serve_once(body).await;
    let provider = OpenAiProvider::new(&base_url, "test-key");

    let completion = provider
        .complete("gpt-4o", &[Message::user("list")], &[])
        .await
        .unwrap();

    assert_eq!(completion.content, "checking");
    assert_eq!(completion.tool_calls.len(), 1);
    assert_eq!(completion.tool_calls[0].name, "list_files");
    assert_eq!(
        completion.usage.as_ref().map(|usage| usage.total_tokens),
        Some(15)
    );
}

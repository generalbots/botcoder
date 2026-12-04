//! Integration test for the HTTP API.

use botcoder::config::{Config, ProviderConfig};
use botcoder::server::{router, ServerState};
use botcoder::session::SessionStore;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

static COUNTER: AtomicU64 = AtomicU64::new(0);

async fn spawn_with_config(config: Config) -> (String, Arc<ServerState>) {
    let dir = std::env::temp_dir().join(format!(
        "vibe-server-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let state = Arc::new(ServerState {
        config,
        store: SessionStore::new(dir),
        token: "test-token".to_string(),
        busy: Arc::new(tokio::sync::Mutex::new(std::collections::HashSet::new())),
    });

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = router(state.clone());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    (format!("http://{address}"), state)
}

async fn spawn() -> (String, Arc<ServerState>) {
    spawn_with_config(Config::default()).await
}

/// Serve a fixed sequence of HTTP responses, one per incoming request.
async fn serve_responses(responses: Vec<String>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for response in responses {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut buffer = [0u8; 8192];
            let _ = socket.read(&mut buffer).await;
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    });
    format!("http://{address}/v1")
}

fn sse_response(events: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{}",
        events.len(),
        events
    )
}

#[tokio::test]
async fn health_is_public_and_sessions_require_auth() {
    let (base, _state) = spawn().await;
    let client = reqwest::Client::new();

    let health = client.get(format!("{base}/health")).send().await.unwrap();
    assert_eq!(health.status(), 200);

    let anonymous = client
        .get(format!("{base}/api/sessions"))
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), 401);

    let authorized = client
        .get(format!("{base}/api/sessions"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    assert_eq!(authorized.status(), 200);
}

#[tokio::test]
async fn session_crud_and_tools() {
    let (base, _state) = spawn().await;
    let client = reqwest::Client::new();

    let created = client
        .post(format!("{base}/api/sessions"))
        .bearer_auth("test-token")
        .json(&serde_json::json!({"provider": "p", "model": "m"}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), 200);
    let body: serde_json::Value = created.json().await.unwrap();
    let id = body["id"].as_str().unwrap().to_string();

    let fetched = client
        .get(format!("{base}/api/sessions/{id}"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    assert_eq!(fetched.status(), 200);

    let tools = client
        .get(format!("{base}/api/tools"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    let tools: serde_json::Value = tools.json().await.unwrap();
    assert!(tools["tools"].as_array().unwrap().len() >= 5);

    let openapi = client
        .get(format!("{base}/openapi.json"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    let openapi: serde_json::Value = openapi.json().await.unwrap();
    assert!(openapi["paths"]["/api/sessions"].is_object());

    let deleted = client
        .delete(format!("{base}/api/sessions/{id}"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    assert_eq!(deleted.status(), 200);
}

#[tokio::test]
async fn stream_emits_tool_events() {
    let project = std::env::temp_dir().join(format!(
        "vibe-server-project-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("note.txt"), "hello").unwrap();

    let first = sse_response(concat!(
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"note.txt\\\"}\"}}]}}]}\n\n",
        "data: [DONE]\n\n"
    ));
    let second = sse_response(concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"finished\"}}]}\n\n",
        "data: [DONE]\n\n"
    ));
    let base_url = serve_responses(vec![first, second]).await;

    let mut config = Config::default();
    config.active_provider = "mock".to_string();
    config.providers = vec![ProviderConfig {
        name: "mock".to_string(),
        api_type: "openai".to_string(),
        base_url,
        api_key: "test-key".to_string(),
        default_model: "mock-model".to_string(),
    }];
    config.raw = serde_json::json!({"permissions": {"read": "allow"}});

    let (base, _state) = spawn_with_config(config).await;
    let client = reqwest::Client::new();
    let created = client
        .post(format!("{base}/api/sessions"))
        .bearer_auth("test-token")
        .json(&serde_json::json!({
            "provider": "mock",
            "model": "mock-model",
            "project_root": project.display().to_string()
        }))
        .send()
        .await
        .unwrap();
    let body: serde_json::Value = created.json().await.unwrap();
    let id = body["id"].as_str().unwrap().to_string();

    let stream = client
        .get(format!("{base}/api/sessions/{id}/stream"))
        .bearer_auth("test-token")
        .query(&[("prompt", "read the note")])
        .send()
        .await
        .unwrap();
    assert_eq!(stream.status(), 200);
    let text = stream.text().await.unwrap();

    assert!(text.contains("event: tool_start"), "{text}");
    assert!(text.contains("\"name\":\"read_file\""), "{text}");
    assert!(text.contains("event: tool_end"), "{text}");
    assert!(text.contains("\"ok\":true"), "{text}");
    assert!(text.contains("hello"), "{text}");
    assert!(text.contains("event: delta"), "{text}");
    assert!(text.contains("finished"), "{text}");
    assert!(text.contains("event: done"), "{text}");
}

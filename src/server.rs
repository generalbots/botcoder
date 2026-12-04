//! HTTP API server (`vibe serve`).
//!
//! Bearer-authenticated JSON endpoints over the same session store and provider
//! layer as the TUI. Streaming uses server-sent events.

use crate::cli::Options;
use crate::config::Config;
use crate::format::FormatterSet;
use crate::llm::{self, Message, StreamEvent, ToolDef};
use crate::mode::Mode;
use crate::permissions::Engine;
use crate::session::{Session, SessionStore};
use crate::snapshot::SnapshotStore;
use crate::tools::ToolContext;
use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::sse::{Event, Sse},
    response::{Html, IntoResponse},
    routing::{get, post},
    Json, Router,
};
use futures::{stream, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;

#[derive(Clone)]
pub struct ServerState {
    pub config: Config,
    pub store: SessionStore,
    pub token: String,
    pub busy: Arc<tokio::sync::Mutex<std::collections::HashSet<String>>>,
}

type ApiError = (StatusCode, Json<Value>);

pub fn router(state: Arc<ServerState>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/manifest.json", get(manifest))
        .route("/icon.svg", get(icon))
        .route("/health", get(health))
        .route("/api/sessions", get(list_sessions).post(create_session))
        .route("/api/sessions/:id", get(get_session).delete(delete_session))
        .route("/api/sessions/:id/messages", post(send_message))
        .route("/api/sessions/:id/stream", get(stream_message))
        .route("/api/models", get(list_models))
        .route("/api/tools", get(list_tools))
        .route("/openapi.json", get(openapi))
        .with_state(state)
}

pub async fn serve(config: Config, options: &Options) -> Result<(), Box<dyn std::error::Error>> {
    let host = options
        .host
        .clone()
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let loopback = matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1");
    if !loopback && !options.allow_remote {
        return Err("refusing to bind a non-loopback address without --allow-remote".into());
    }
    let port = options.port.unwrap_or(8787);
    let token = options.token.clone().unwrap_or_else(random_token);

    let state = Arc::new(ServerState {
        config,
        store: SessionStore::default_store(),
        token: token.clone(),
        busy: Arc::new(tokio::sync::Mutex::new(std::collections::HashSet::new())),
    });
    let app = router(state);

    let listener = TcpListener::bind((host.as_str(), port)).await?;
    println!("vibe server listening on http://{host}:{port}");
    println!("token: {token}");
    axum::serve(listener, app).await?;
    Ok(())
}

fn random_token() -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_nanos() as u64)
        .unwrap_or(0);
    let mut hasher = DefaultHasher::new();
    nanos.hash(&mut hasher);
    std::process::id().hash(&mut hasher);
    format!("{nanos:016x}{:016x}", hasher.finish())
}

fn authorized(headers: &HeaderMap, state: &ServerState) -> bool {
    let Some(value) = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let Some(token) = value.strip_prefix("Bearer ") else {
        return false;
    };
    constant_time_eq(token.as_bytes(), state.token.as_bytes())
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in left.iter().zip(right) {
        difference |= a ^ b;
    }
    difference == 0
}

fn unauthorized() -> ApiError {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({"error": {"code": "unauthorized", "message": "missing or invalid token"}})),
    )
}

fn not_found(message: &str) -> ApiError {
    (
        StatusCode::NOT_FOUND,
        Json(json!({"error": {"code": "not_found", "message": message}})),
    )
}

fn bad_request(message: &str) -> ApiError {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error": {"code": "bad_request", "message": message}})),
    )
}

fn conflict() -> ApiError {
    (
        StatusCode::CONFLICT,
        Json(json!({"error": {"code": "busy", "message": "a turn is already running"}})),
    )
}

async fn health() -> Json<Value> {
    Json(json!({"status": "ok", "version": env!("CARGO_PKG_VERSION")}))
}

async fn index() -> Html<&'static str> {
    Html(include_str!("web/index.html"))
}

async fn manifest() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "application/manifest+json")],
        include_str!("web/manifest.json"),
    )
}

async fn icon() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "image/svg+xml")],
        include_str!("web/icon.svg"),
    )
}

async fn list_sessions(
    State(state): State<Arc<ServerState>>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    if !authorized(&headers, &state) {
        return Err(unauthorized());
    }
    let sessions: Vec<Value> = state
        .store
        .list()
        .into_iter()
        .map(|meta| {
            json!({
                "id": meta.id,
                "updated_at": meta.updated_at,
                "model": meta.model,
                "title": meta.title,
                "messages": meta.messages,
            })
        })
        .collect();
    Ok(Json(json!({"sessions": sessions})))
}

#[derive(Deserialize)]
struct CreateRequest {
    provider: Option<String>,
    model: Option<String>,
    project_root: Option<String>,
}

async fn create_session(
    State(state): State<Arc<ServerState>>,
    headers: HeaderMap,
    Json(request): Json<CreateRequest>,
) -> Result<Json<Value>, ApiError> {
    if !authorized(&headers, &state) {
        return Err(unauthorized());
    }
    let provider = request
        .provider
        .or_else(|| state.config.active().map(|provider| provider.name.clone()))
        .unwrap_or_else(|| "none".to_string());
    let model = request
        .model
        .or_else(|| {
            state
                .config
                .active()
                .map(|provider| provider.default_model.clone())
        })
        .unwrap_or_else(|| "unknown".to_string());
    let root = request
        .project_root
        .unwrap_or_else(|| state.config.project_root.clone());
    let mut session = Session::new(&provider, &model, &root);
    state
        .store
        .save(&mut session)
        .map_err(|error| bad_request(&error))?;
    Ok(Json(
        json!({"id": session.id, "provider": provider, "model": model}),
    ))
}

async fn get_session(
    State(state): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if !authorized(&headers, &state) {
        return Err(unauthorized());
    }
    let session = state.store.load(&id).map_err(|error| not_found(&error))?;
    serde_json::to_value(&session)
        .map(Json)
        .map_err(|error| bad_request(&error.to_string()))
}

async fn delete_session(
    State(state): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if !authorized(&headers, &state) {
        return Err(unauthorized());
    }
    state.store.delete(&id).map_err(|error| not_found(&error))?;
    Ok(Json(json!({"deleted": id})))
}

async fn list_models(State(state): State<Arc<ServerState>>) -> Json<Value> {
    let catalog = llm::Catalog::builtin().with_overrides(&state.config.raw);
    Json(json!({"models": catalog.models()}))
}

async fn list_tools() -> Json<Value> {
    let tools: Vec<ToolDef> = crate::tools::definitions();
    Json(json!({"tools": tools}))
}

#[derive(Deserialize)]
struct MessageRequest {
    content: String,
}

async fn send_message(
    State(state): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(request): Json<MessageRequest>,
) -> Result<Json<Value>, ApiError> {
    if !authorized(&headers, &state) {
        return Err(unauthorized());
    }
    if request.content.trim().is_empty() {
        return Err(bad_request("content is empty"));
    }

    {
        let mut busy = state.busy.lock().await;
        if !busy.insert(id.clone()) {
            return Err(conflict());
        }
    }
    let result = do_send(state.clone(), id.clone(), request).await;
    state.busy.lock().await.remove(&id);
    result
}

async fn do_send(
    state: Arc<ServerState>,
    id: String,
    request: MessageRequest,
) -> Result<Json<Value>, ApiError> {
    let mut session = state.store.load(&id).map_err(|error| not_found(&error))?;
    session.ensure_title(&request.content);
    session
        .messages
        .push(Message::user(request.content.clone()));

    let provider_config = state
        .config
        .active()
        .cloned()
        .ok_or_else(|| bad_request("no provider configured"))?;
    let provider = llm::build(
        &provider_config.api_type,
        &provider_config.base_url,
        &provider_config.api_key,
    );
    let tools = crate::tools::definitions();
    let completion = provider
        .complete(&session.model, &session.messages, &tools)
        .await
        .map_err(|error| bad_request(&error.to_string()))?;

    session
        .messages
        .push(Message::assistant(completion.content.clone()));
    session.add_usage(completion.usage.as_ref());
    state
        .store
        .save(&mut session)
        .map_err(|error| bad_request(&error))?;

    Ok(Json(json!({
        "id": session.id,
        "content": completion.content,
        "usage": completion.usage,
    })))
}

#[derive(Deserialize)]
struct StreamQuery {
    prompt: String,
}

async fn stream_message(
    State(state): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<StreamQuery>,
) -> Result<Sse<impl futures::Stream<Item = Result<Event, Infallible>>>, ApiError> {
    if !authorized(&headers, &state) {
        return Err(unauthorized());
    }
    {
        let mut busy = state.busy.lock().await;
        if !busy.insert(id.clone()) {
            return Err(conflict());
        }
    }
    let result = run_stream(state.clone(), id.clone(), query).await;
    state.busy.lock().await.remove(&id);
    result
}

async fn run_stream(
    state: Arc<ServerState>,
    id: String,
    query: StreamQuery,
) -> Result<Sse<impl futures::Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let mut session = state.store.load(&id).map_err(|error| not_found(&error))?;
    session.ensure_title(&query.prompt);
    session.messages.push(Message::user(query.prompt.clone()));

    let provider_config = state
        .config
        .active()
        .cloned()
        .ok_or_else(|| bad_request("no provider configured"))?;
    let provider = llm::build(
        &provider_config.api_type,
        &provider_config.base_url,
        &provider_config.api_key,
    );

    let root = if session.project_root.trim().is_empty() {
        crate::testrunner::root_or_current(std::path::Path::new(&state.config.project_root))
    } else {
        PathBuf::from(&session.project_root)
    };
    let permissions = Engine::from_config(&state.config.raw, Mode::Build, true, false);
    let context = ToolContext::new(
        root.clone(),
        Mode::Build,
        permissions,
        Arc::new(Mutex::new(SnapshotStore::new(
            root.join(".vibe/snapshots"),
            &session.id,
            0,
            false,
        ))),
        FormatterSet::default(),
    )
    .with_config(state.config.clone())
    .with_raw(state.config.raw.clone())
    .with_audit(&session.id, 0);
    let tools: Vec<ToolDef> = context.available_definitions().await;

    let mut events: Vec<(String, String)> = Vec::new();
    let mut messages = session.messages.clone();
    let parallel_max = crate::tools::parallel_limit(&state.config.raw);

    for _ in 0..state.config.max_iterations.max(1) {
        let mut stream = provider
            .stream(&session.model, &messages, &tools)
            .await
            .map_err(|error| bad_request(&error.to_string()))?;

        let mut content = String::new();
        let mut calls = Vec::new();
        while let Some(event) = stream.next().await {
            match event {
                StreamEvent::Delta(text) => {
                    content.push_str(&text);
                    events.push(("delta".to_string(), json!({ "text": text }).to_string()));
                }
                StreamEvent::ToolCall(call) => calls.push(call),
                StreamEvent::Done => break,
                StreamEvent::Error(message) => {
                    events.push((
                        "error".to_string(),
                        json!({ "message": message }).to_string(),
                    ));
                }
            }
        }

        if !content.is_empty() || !calls.is_empty() {
            messages.push(Message::assistant_tool_calls(
                content.clone(),
                calls.clone(),
            ));
        }
        if calls.is_empty() {
            if !content.is_empty() {
                session.messages.push(Message::assistant(content));
            }
            break;
        }

        let mut index = 0usize;
        while index < calls.len() {
            let safe = crate::tools::parallel_safe(&calls[index].name);
            let end = if safe {
                let mut end = index + 1;
                while end < calls.len() && crate::tools::parallel_safe(&calls[end].name) {
                    end += 1;
                }
                end
            } else {
                index + 1
            };
            let batch = &calls[index..end];
            let arguments: Vec<Value> = batch
                .iter()
                .map(crate::llm::ToolCall::parsed_arguments)
                .collect();

            for (call, _) in batch.iter().zip(arguments.iter()) {
                events.push((
                    "tool_start".to_string(),
                    json!({ "name": call.name, "arguments": call.arguments }).to_string(),
                ));
            }

            let results = if safe {
                let limit = parallel_max.max(1);
                let mut collected = Vec::with_capacity(batch.len());
                let mut start = 0usize;
                while start < batch.len() {
                    let end = (start + limit).min(batch.len());
                    let futures = batch[start..end]
                        .iter()
                        .zip(arguments[start..end].iter())
                        .map(|(call, arguments)| {
                            crate::tools::execute(&call.name, arguments, &context)
                        });
                    collected.extend(futures::future::join_all(futures).await);
                    start = end;
                }
                collected
            } else {
                vec![crate::tools::execute(&batch[0].name, &arguments[0], &context).await]
            };

            for (call, result) in batch.iter().zip(results.into_iter()) {
                events.push((
                    "tool_end".to_string(),
                    json!({
                        "name": call.name,
                        "ok": result.ok,
                        "output": result.output,
                    })
                    .to_string(),
                ));
                messages.push(Message::tool(call.id.clone(), result.output));
            }

            index = end;
        }
    }

    session.messages = messages;
    let _ = state.store.save(&mut session);

    events.push(("done".to_string(), "{}".to_string()));
    let encoded: Vec<Result<Event, Infallible>> = events
        .into_iter()
        .map(|(name, data)| Ok(Event::default().event(name).data(data)))
        .collect();
    Ok(Sse::new(stream::iter(encoded)))
}

async fn openapi() -> Json<Value> {
    Json(json!({
        "openapi": "3.1.0",
        "info": {"title": "vibe", "version": env!("CARGO_PKG_VERSION")},
        "paths": {
            "/health": {"get": {"summary": "Health check"}},
            "/api/sessions": {
                "get": {"summary": "List sessions"},
                "post": {"summary": "Create a session"}
            },
            "/api/sessions/{id}": {
                "get": {"summary": "Read a session"},
                "delete": {"summary": "Delete a session"}
            },
            "/api/sessions/{id}/messages": {"post": {"summary": "Send a message"}},
            "/api/sessions/{id}/stream": {"get": {"summary": "Stream a reply over SSE"}},
            "/api/models": {"get": {"summary": "List the model catalog"}},
            "/api/tools": {"get": {"summary": "List tools"}},
            "/openapi.json": {"get": {"summary": "This document"}}
        }
    }))
}

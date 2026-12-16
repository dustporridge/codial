use super::context::{AcpScope, ScopeTarget};
use crate::http::{error, App, Response};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
    routing::{delete, get, post, put},
    Json, Router,
};
use codial_infra::acp_config::AcpAgentConfig;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio_stream::{wrappers::BroadcastStream, Stream, StreamExt};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateSessionBody {
    #[serde(default)]
    agent_id: Option<String>,
    scope: AcpScope,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    module_id: Option<String>,
}

#[derive(Deserialize)]
struct PromptBody {
    content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PermissionBody {
    request_id: String,
    #[serde(default)]
    option_id: Option<String>,
    #[serde(default)]
    cancelled: bool,
}

fn payload(reg: codial_infra::acp_config::AcpRegistry, presets: Vec<AcpAgentConfig>) -> Value {
    json!({
        "version": reg.version,
        "defaultAgentId": reg.default_agent_id,
        "agents": reg.agents,
        "presets": presets,
    })
}

async fn list_agents(State(app): State<App>) -> Response {
    let (reg, presets) = app
        .acp
        .list_agents()
        .map_err(|e| error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;
    Ok(Json(payload(reg, presets)))
}

async fn upsert_agent(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(mut body): Json<AcpAgentConfig>,
) -> Response {
    body.id = id;
    let (reg, presets) = app
        .acp
        .upsert_agent(body)
        .map_err(|e| error(StatusCode::BAD_REQUEST, &e.to_string()))?;
    Ok(Json(payload(reg, presets)))
}

async fn delete_agent(State(app): State<App>, Path(id): Path<String>) -> Response {
    let (reg, presets) = app
        .acp
        .remove_agent(&id)
        .map_err(|e| error(StatusCode::NOT_FOUND, &e.to_string()))?;
    Ok(Json(payload(reg, presets)))
}

async fn set_default_agent(State(app): State<App>, Path(id): Path<String>) -> Response {
    let (reg, presets) = app
        .acp
        .set_default_agent(&id)
        .map_err(|e| error(StatusCode::NOT_FOUND, &e.to_string()))?;
    Ok(Json(payload(reg, presets)))
}

async fn test_agent(State(app): State<App>, Path(id): Path<String>) -> Response {
    let info = app
        .acp
        .test_agent(&id)
        .await
        .map_err(|e| error(StatusCode::NOT_FOUND, &e.to_string()))?;
    Ok(Json(serde_json::to_value(info).unwrap_or_default()))
}

async fn list_sessions(State(app): State<App>) -> Response {
    let sessions = app.acp.list_sessions().await;
    Ok(Json(json!({ "sessions": sessions })))
}

async fn create_session(State(app): State<App>, Json(body): Json<CreateSessionBody>) -> Response {
    let (ws, snapshot) = {
        let guard = app.current.read().await;
        (guard.0.clone(), guard.1.clone())
    };
    let target = ScopeTarget {
        scope: body.scope,
        project_id: body.project_id,
        module_id: body.module_id,
    };
    let info = app
        .acp
        .create_session(
            body.agent_id.as_deref(),
            target,
            &ws,
            &snapshot,
            app.read_only,
        )
        .await
        .map_err(|e| error(StatusCode::BAD_REQUEST, &e.to_string()))?;
    Ok(Json(serde_json::to_value(info).unwrap_or_default()))
}

async fn close_session(State(app): State<App>, Path(id): Path<String>) -> Response {
    app.acp.close_session(&id).await;
    Ok(Json(json!({ "ok": true })))
}

async fn send_prompt(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(body): Json<PromptBody>,
) -> Response {
    let session = app
        .acp
        .get_session(&id)
        .await
        .map_err(|e| error(StatusCode::NOT_FOUND, &e.to_string()))?;
    session
        .send_prompt(body.content)
        .map_err(|e| error(StatusCode::BAD_REQUEST, &e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

async fn cancel_prompt(State(app): State<App>, Path(id): Path<String>) -> Response {
    let session = app
        .acp
        .get_session(&id)
        .await
        .map_err(|e| error(StatusCode::NOT_FOUND, &e.to_string()))?;
    session
        .cancel()
        .map_err(|e| error(StatusCode::BAD_REQUEST, &e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

async fn respond_permission(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(body): Json<PermissionBody>,
) -> Response {
    let session = app
        .acp
        .get_session(&id)
        .await
        .map_err(|e| error(StatusCode::NOT_FOUND, &e.to_string()))?;
    session
        .respond_permission(&body.request_id, body.option_id, body.cancelled)
        .await
        .map_err(|e| error(StatusCode::BAD_REQUEST, &e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

async fn session_events(
    State(app): State<App>,
    Path(id): Path<String>,
) -> Result<
    Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>>,
    (StatusCode, Json<Value>),
> {
    let session = app
        .acp
        .get_session(&id)
        .await
        .map_err(|e| error(StatusCode::NOT_FOUND, &e.to_string()))?;
    let rx = session.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|item| {
        let ev = item.ok()?;
        let data = serde_json::to_string(&ev).ok()?;
        Some(Ok(Event::default().data(data)))
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

pub fn router() -> Router<App> {
    Router::new()
        .route("/api/acp/agents", get(list_agents))
        .route(
            "/api/acp/agents/{id}",
            put(upsert_agent).delete(delete_agent),
        )
        .route("/api/acp/agents/{id}/default", post(set_default_agent))
        .route("/api/acp/agents/{id}/test", post(test_agent))
        .route("/api/acp/sessions", get(list_sessions).post(create_session))
        .route("/api/acp/sessions/{id}", delete(close_session))
        .route("/api/acp/sessions/{id}/events", get(session_events))
        .route("/api/acp/sessions/{id}/prompt", post(send_prompt))
        .route("/api/acp/sessions/{id}/cancel", post(cancel_prompt))
        .route(
            "/api/acp/sessions/{id}/permission",
            post(respond_permission),
        )
}

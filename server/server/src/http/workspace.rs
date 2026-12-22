use super::{run_blocking, try_lock_mutation, ApiError, App, Response};
use crate::query::Filters;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) fn router() -> Router<App> {
    Router::new()
        .route("/api/workspace", get(current).post(switch_workspace))
        .route("/api/workspaces", get(list).post(register_workspace))
        .route("/api/workspaces/create", post(create_workspace))
        .route("/api/workspaces/reorder", post(reorder_workspaces))
        .route("/api/workspaces/update", post(update_workspace))
        .route("/api/workspaces/remove", post(remove_workspace))
        .route("/api/workspace/rename", post(rename_workspace))
        .route("/api/workspace/init", post(init_workspace))
        .route("/api/directories", get(directories))
        .route("/api/pick/file", post(pick_file))
        .route("/api/pick/directory", post(pick_directory))
}

async fn current(State(app): State<App>) -> Json<Value> {
    let current = app.current.read().await;
    let ws = &current.0;
    let config = (!ws.root.as_os_str().is_empty()).then_some(&ws.config);
    Json(json!({ "root": ws.root, "workspace": config }))
}

async fn list(State(app): State<App>) -> Response {
    let ws = app.current.read().await.0.clone();
    if app.read_only {
        return Ok(Json(json!([{
            "id": "local",
            "name": ws.name,
            "path": ws.root,
            "hasWorkspace": true
        }])));
    }
    run_blocking("读取工作区失败", move || {
        ws.registered()
            .map(Json)
            .map_err(|e| ApiError::from_anyhow(StatusCode::INTERNAL_SERVER_ERROR, e))
    })
    .await
}

async fn manage_action(app: App, action: &'static str, body: Value) -> Response {
    let guard = try_lock_mutation(&app, "Workspace is busy")?;
    run_blocking("工作区变更失败", move || {
        let _guard = guard;
        let ws = app.current.blocking_read().0.clone();
        let change = ws
            .manage(action, body)
            .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))?;
        if let Some((mut next, mut facts)) = change.active {
            if !app.read_only && next.heal_orphans().unwrap_or(false) {
                if let Ok(reloaded) = next.load() {
                    facts = reloaded;
                }
            }
            let outdated = if app.read_only {
                Vec::new()
            } else {
                next.outdated_parser_projects(&facts)
            };
            *app.current.blocking_write() = (Arc::new(next), Arc::new(facts));
            if !outdated.is_empty() {
                super::spawn_parser_upgrade_scan(app.clone(), outdated);
            }
        }
        app.changes.send_replace(());
        Ok(Json(change.response))
    })
    .await
}

async fn switch_workspace(State(app): State<App>, Json(body): Json<Value>) -> Response {
    manage_action(app, "switch", body).await
}

async fn register_workspace(State(app): State<App>, Json(body): Json<Value>) -> Response {
    manage_action(app, "register", body).await
}

async fn create_workspace(State(app): State<App>, Json(body): Json<Value>) -> Response {
    manage_action(app, "create", body).await
}

async fn reorder_workspaces(State(app): State<App>, Json(body): Json<Value>) -> Response {
    manage_action(app, "reorder", body).await
}

async fn remove_workspace(State(app): State<App>, Json(body): Json<Value>) -> Response {
    manage_action(app, "remove", body).await
}

async fn update_workspace(State(app): State<App>, Json(body): Json<Value>) -> Response {
    manage_action(app, "update", body).await
}

async fn rename_workspace(State(app): State<App>, Json(body): Json<Value>) -> Response {
    manage_action(app, "rename", body).await
}

async fn init_workspace(State(app): State<App>, Json(_body): Json<Value>) -> Response {
    let ws = app.current.read().await.0.clone();
    run_blocking("本地文件操作失败", move || {
        codial_workspace::files::prepare(&ws.root)
            .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))?;
        Ok(Json(json!(ws.config)))
    })
    .await
}

async fn pick_file(State(_app): State<App>, Json(body): Json<Value>) -> Response {
    run_blocking("本地文件操作失败", move || {
        Ok(Json(codial_workspace::files::pick(&body, true)))
    })
    .await
}

async fn pick_directory(State(_app): State<App>, Json(body): Json<Value>) -> Response {
    run_blocking("本地文件操作失败", move || {
        Ok(Json(codial_workspace::files::pick(&body, false)))
    })
    .await
}

async fn directories(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    let ws = app.current.read().await.0.clone();
    run_blocking("无法读取目录", move || {
        codial_workspace::files::directories(&ws.root, q.get("cwd").map(String::as_str))
            .map(Json)
            .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))
    })
    .await
}

use super::{run_blocking, try_lock_mutation, ApiError, App, Response};
use crate::query::Filters;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde_json::Value;
use std::sync::Arc;

pub(super) fn router() -> Router<App> {
    Router::new()
        .route("/api/databases", get(list_databases).post(save_database))
        .route("/api/databases/remove", post(remove_database))
        .route("/api/databases/snapshot", post(snapshot_database))
        .route("/api/databases/{id}/snapshot", get(database_snapshot))
        .route("/api/connections/test", post(test_connection))
        .route("/api/connections/save", post(save_connection))
        .route("/api/connections/{id}/info", get(connection_info))
        .route("/api/drivers", get(drivers))
        .route("/api/tbls/status", get(tbls_status))
}

async fn list_databases(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    let (ws, data) = app.current.read().await.clone();
    ws.inspect("databases", &q, &data)
        .map(Json)
        .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))
}

async fn read_key(app: App, key: &'static str) -> Response {
    let ws = app.current.read().await.0.clone();
    run_blocking("查询驱动失败", move || {
        ws.database_get(key, "")
            .map(Json)
            .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))
    })
    .await
}

async fn detail_key(app: App, key: &'static str, id: String) -> Response {
    let ws = app.current.read().await.0.clone();
    run_blocking("读取数据库配置失败", move || {
        ws.database_get(key, &id)
            .map(Json)
            .map_err(|e| ApiError::from_anyhow(StatusCode::NOT_FOUND, e))
    })
    .await
}

async fn write_key(app: App, key: &'static str, body: Value) -> Response {
    let guard = try_lock_mutation(&app, "Workspace is busy")?;
    run_blocking("数据库操作失败", move || {
        let _guard = guard;
        let ws = app.current.blocking_read().0.clone();
        let response = ws
            .database_change(key, &body)
            .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))?;
        if key != "connections/test" {
            let tables = ws
                .tables()
                .map_err(|e| ApiError::from_anyhow(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            Arc::make_mut(&mut app.current.blocking_write().1)["tables"] = tables;
            app.changes.send_replace(());
        }
        Ok(Json(response))
    })
    .await
}

async fn drivers(State(app): State<App>) -> Response {
    read_key(app, "drivers").await
}
async fn tbls_status(State(app): State<App>) -> Response {
    read_key(app, "tbls/status").await
}
async fn database_snapshot(State(app): State<App>, Path(id): Path<String>) -> Response {
    detail_key(app, "databases", id).await
}
async fn connection_info(State(app): State<App>, Path(id): Path<String>) -> Response {
    detail_key(app, "connections", id).await
}
async fn save_database(State(app): State<App>, Json(body): Json<Value>) -> Response {
    write_key(app, "databases", body).await
}
async fn remove_database(State(app): State<App>, Json(body): Json<Value>) -> Response {
    write_key(app, "databases/remove", body).await
}
async fn snapshot_database(State(app): State<App>, Json(body): Json<Value>) -> Response {
    write_key(app, "databases/snapshot", body).await
}
async fn test_connection(State(app): State<App>, Json(body): Json<Value>) -> Response {
    write_key(app, "connections/test", body).await
}
async fn save_connection(State(app): State<App>, Json(body): Json<Value>) -> Response {
    write_key(app, "connections/save", body).await
}

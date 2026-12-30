use super::{run_blocking, try_lock_mutation, ApiError, App, Response};
use crate::query::Filters;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde_json::Value;
use std::sync::Arc;

pub(super) fn router() -> Router<App> {
    Router::new()
        .route("/api/classify/queue", get(classify_queue))
        .route("/api/classify/explain", get(classify_explain))
        .route("/api/classify/units", post(classify_units))
        .route(
            "/api/review/responsibility",
            post(
                |State(app): State<App>, Json(body): Json<Value>| async move {
                    write_key(app, "review/responsibility", body).await
                },
            ),
        )
        .route("/api/classify/revert", post(classify_revert))
        .route(
            "/api/annotations",
            get(list_annotations).post(set_annotation),
        )
        .route("/api/annotations/remove", post(remove_annotation))
        .route("/api/annotations/doc", post(create_doc))
        .route("/api/annotations/skill", post(create_skill))
        .route("/api/target-context", get(target_context))
        .route("/api/activity", get(activity_list))
        .route("/api/activity/revert", post(activity_revert))
}

async fn read_key(app: App, key: &'static str, q: Filters) -> Response {
    let (ws, data) = app.current.read().await.clone();
    run_blocking("复核查询失败", move || {
        ws.review_read(key, &q, &data)
            .map(Json)
            .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))
    })
    .await
}

async fn write_key(app: App, key: &'static str, body: Value) -> Response {
    let guard = try_lock_mutation(&app, "Workspace is busy")?;
    run_blocking("复核写入失败", move || {
        let _guard = guard;
        let ws = app.current.blocking_read().0.clone();
        let (response, facts) = ws
            .review_write(key, body)
            .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))?;
        app.current.blocking_write().1 = Arc::new(facts);
        app.changes.send_replace(());
        Ok(Json(response))
    })
    .await
}

async fn classify_queue(State(app): State<App>, Query(mut q): Query<Filters>) -> Response {
    // The HTTP review screen includes tasks owned by humans. MCP only receives
    // actionable Agent targets by default, even when the same unit has both.
    if q.get("mode").is_none_or(|mode| mode == "review") {
        q.insert("mode".into(), "interactive".into());
    }
    read_key(app, "classify/queue", q).await
}
async fn classify_explain(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    read_key(app, "classify/explain", q).await
}
async fn list_annotations(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    read_key(app, "annotations", q).await
}
async fn target_context(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    read_key(app, "target-context", q).await
}
async fn activity_list(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    read_key(app, "activity", q).await
}

async fn classify_units(State(app): State<App>, Json(body): Json<Value>) -> Response {
    write_key(app, "classify/units", body).await
}
async fn classify_revert(State(app): State<App>, Json(body): Json<Value>) -> Response {
    write_key(app, "classify/revert", body).await
}
async fn set_annotation(State(app): State<App>, Json(body): Json<Value>) -> Response {
    write_key(app, "annotations", body).await
}
async fn remove_annotation(State(app): State<App>, Json(body): Json<Value>) -> Response {
    write_key(app, "annotations/remove", body).await
}
async fn create_doc(State(app): State<App>, Json(body): Json<Value>) -> Response {
    write_key(app, "annotations/doc", body).await
}
async fn create_skill(State(app): State<App>, Json(body): Json<Value>) -> Response {
    write_key(app, "annotations/skill", body).await
}
async fn activity_revert(State(app): State<App>, Json(body): Json<Value>) -> Response {
    write_key(app, "activity/revert", body).await
}

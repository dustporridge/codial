use super::{run_blocking, ApiError, App, Response};
use axum::{
    extract::{Path, Query, State},
    response::Html,
    routing::{get, patch, post},
    Json, Router,
};
use codial_ui::{
    infer_component_props, render_preview_page, ComponentPreviewRequest, ComponentScreenshotRequest,
    CreateUiDesignInput, CreateUiPinInput, SaveComponentPresetInput, SaveProjectMockInput,
    SaveUiRevisionInput, SaveUiSnapshotInput, UiDesignStore, UpdateUiDesignInput, UpdateUiPinInput,
    UpdateUiSnapshotInput,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListQuery {
    project_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct VersionQuery {
    version: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreviewComponentBody {
    project_id: String,
    file: String,
    framework: Option<String>,
    props: Option<serde_json::Value>,
    width: Option<u32>,
    height: Option<u32>,
    #[serde(default)]
    refresh: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StopSandboxBody {
    project_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ComponentPropsQuery {
    project_id: String,
    file: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveComponentPropsBody {
    project_id: String,
    file: String,
    props: serde_json::Value,
}

async fn get_component_props(
    State(app): State<App>,
    Query(q): Query<ComponentPropsQuery>,
) -> Response {
    let ws = app.current.read().await.0.clone();
    let root = ws.root.clone();
    let project_root = ws
        .projects
        .iter()
        .find(|p| p.id.as_str() == q.project_id.as_str())
        .map(|p| p.absolute_path.clone());
    let payload = run_blocking("get component props failed", move || {
        let saved = UiDesignStore::for_workspace(&root)
            .get_component_props(&q.project_id, &q.file)
            .map_err(ApiError::from)?;
        let inferred = project_root
            .as_deref()
            .map(|pr| infer_component_props(pr, &q.file))
            .unwrap_or_else(|| json!({}));
        let mut effective = inferred.clone();
        if let (Some(eff_obj), Some(saved_obj)) = (
            effective.as_object_mut(),
            saved.as_ref().and_then(|v| v.as_object()),
        ) {
            for (k, v) in saved_obj {
                eff_obj.insert(k.clone(), v.clone());
            }
        }
        Ok(json!({
            "savedProps": saved,
            "inferredProps": inferred,
            "effectiveProps": effective,
        }))
    })
    .await?;
    Ok(Json(payload))
}

async fn reset_component_props(
    State(app): State<App>,
    Query(q): Query<ComponentPropsQuery>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    run_blocking("reset component props failed", move || {
        UiDesignStore::for_workspace(&root)
            .delete_component_props(&q.project_id, &q.file)
            .map_err(ApiError::from)
    })
    .await?;
    Ok(Json(json!({ "ok": true })))
}

async fn save_component_props(
    State(app): State<App>,
    Json(body): Json<SaveComponentPropsBody>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    let saved = run_blocking("save component props failed", move || {
        UiDesignStore::for_workspace(&root)
            .save_component_props(&body.project_id, &body.file, &body.props)
            .map_err(ApiError::from)
    })
    .await?;
    Ok(Json(json!({ "ok": true, "props": saved })))
}

async fn preview_component(
    State(app): State<App>,
    Json(body): Json<PreviewComponentBody>,
) -> Response {
    let ws = app.current.read().await.0.clone();
    let project_root = ws
        .projects
        .iter()
        .find(|p| p.id.as_str() == body.project_id.as_str())
        .map(|p| p.absolute_path.clone())
        .ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::NOT_FOUND,
                format!("工程不存在：{}", body.project_id),
            )
        })?;
    let ws_root = ws.root.clone();
    let mgr = app.ui_sandboxes.clone();
    let file_log = body.file.clone();
    let pid_log = body.project_id.clone();
    let result = run_blocking("start component sandbox failed", move || {
        let props = match body.props {
            Some(p) => Some(p),
            None => UiDesignStore::for_workspace(&ws_root)
                .get_component_props(&body.project_id, &body.file)
                .ok()
                .flatten(),
        };
        let req = ComponentPreviewRequest {
            project_id: body.project_id,
            project_root,
            file: body.file,
            framework: body.framework,
            props,
        };
        mgr.preview_component(req).map_err(ApiError::from)
    })
    .await;
    match &result {
        Ok(r) => tracing::info!(project_id = %pid_log, file = %file_log, port = r.port, framework = %r.framework, "component preview ready"),
        Err(e) => tracing::warn!(project_id = %pid_log, file = %file_log, error = ?e, "component preview failed"),
    }
    Ok(Json(json!(result?)))
}

async fn screenshot_component(
    State(app): State<App>,
    Json(body): Json<PreviewComponentBody>,
) -> Response {
    let ws = app.current.read().await.0.clone();
    let project_root = ws
        .projects
        .iter()
        .find(|p| p.id.as_str() == body.project_id.as_str())
        .map(|p| p.absolute_path.clone())
        .ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::NOT_FOUND,
                format!("工程不存在：{}", body.project_id),
            )
        })?;
    let ws_root = ws.root.clone();
    let mgr = app.ui_sandboxes.clone();
    let file_log = body.file.clone();
    let pid_log = body.project_id.clone();
    let result = run_blocking("screenshot component failed", move || {
        let props = match body.props {
            Some(p) => Some(p),
            None => UiDesignStore::for_workspace(&ws_root)
                .get_component_props(&body.project_id, &body.file)
                .ok()
                .flatten(),
        };
        let req = ComponentScreenshotRequest {
            project_id: body.project_id,
            project_root,
            file: body.file,
            framework: body.framework,
            props,
            width: body.width,
            height: body.height,
            refresh: body.refresh,
        };
        mgr.screenshot_component(req).map_err(ApiError::from)
    })
    .await;
    match &result {
        Ok(r) => tracing::info!(project_id = %pid_log, file = %file_log, cached = r.cached, framework = %r.framework, "component screenshot ready"),
        Err(e) => tracing::warn!(project_id = %pid_log, file = %file_log, error = ?e, "component screenshot failed"),
    }
    Ok(Json(json!(result?)))
}

async fn list_sandboxes(State(app): State<App>) -> Response {
    let items = app.ui_sandboxes.list();
    Ok(Json(json!({ "sandboxes": items })))
}

async fn stop_sandboxes(
    State(app): State<App>,
    body: Option<Json<StopSandboxBody>>,
) -> Response {
    let pid = body.and_then(|b| b.0.project_id);
    let stopped = app.ui_sandboxes.stop(pid.as_deref());
    Ok(Json(json!({ "ok": true, "stopped": stopped })))
}

async fn list_designs(State(app): State<App>, Query(q): Query<ListQuery>) -> Response {
    let root = app.current.read().await.0.root.clone();
    let project_id = q.project_id;
    let items = run_blocking("ui designs list failed", move || {
        UiDesignStore::for_workspace(&root)
            .list(project_id.as_deref())
            .map_err(ApiError::from)
    })
    .await?;
    Ok(Json(json!({ "designs": items })))
}

async fn create_design(State(app): State<App>, Json(input): Json<CreateUiDesignInput>) -> Response {
    let root = app.current.read().await.0.root.clone();
    let detail = run_blocking("create ui design failed", move || {
        UiDesignStore::for_workspace(&root)
            .create(input)
            .map_err(ApiError::from)
    })
    .await?;
    app.changes.send_replace(());
    Ok(Json(json!(detail)))
}

async fn get_design(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(q): Query<VersionQuery>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    let version = q.version;
    let detail = run_blocking("get ui design failed", move || {
        UiDesignStore::for_workspace(&root)
            .get(&id, version)
            .map_err(ApiError::from)
    })
    .await?;
    Ok(Json(json!(detail)))
}

async fn update_design(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(input): Json<UpdateUiDesignInput>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    let detail = run_blocking("update ui design failed", move || {
        UiDesignStore::for_workspace(&root)
            .update(&id, input)
            .map_err(ApiError::from)
    })
    .await?;
    app.changes.send_replace(());
    Ok(Json(json!(detail)))
}

async fn delete_design(State(app): State<App>, Path(id): Path<String>) -> Response {
    let root = app.current.read().await.0.root.clone();
    run_blocking("delete ui design failed", move || {
        UiDesignStore::for_workspace(&root)
            .delete(&id)
            .map_err(ApiError::from)
    })
    .await?;
    app.changes.send_replace(());
    Ok(Json(json!({ "ok": true })))
}

async fn save_revision(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(input): Json<SaveUiRevisionInput>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    let detail = run_blocking("save ui revision failed", move || {
        UiDesignStore::for_workspace(&root)
            .save_revision(&id, input)
            .map_err(ApiError::from)
    })
    .await?;
    app.changes.send_replace(());
    Ok(Json(json!(detail)))
}

async fn add_pin(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(input): Json<CreateUiPinInput>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    let pin = run_blocking("add ui pin failed", move || {
        UiDesignStore::for_workspace(&root)
            .add_pin(&id, input)
            .map_err(ApiError::from)
    })
    .await?;
    app.changes.send_replace(());
    Ok(Json(json!(pin)))
}

async fn update_pin(
    State(app): State<App>,
    Path((id, pin_id)): Path<(String, String)>,
    Json(input): Json<UpdateUiPinInput>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    let pin = run_blocking("update ui pin failed", move || {
        UiDesignStore::for_workspace(&root)
            .update_pin(&id, &pin_id, input)
            .map_err(ApiError::from)
    })
    .await?;
    app.changes.send_replace(());
    Ok(Json(json!(pin)))
}

async fn delete_pin(
    State(app): State<App>,
    Path((id, pin_id)): Path<(String, String)>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    run_blocking("delete ui pin failed", move || {
        UiDesignStore::for_workspace(&root)
            .delete_pin(&id, &pin_id)
            .map_err(ApiError::from)
    })
    .await?;
    app.changes.send_replace(());
    Ok(Json(json!({ "ok": true })))
}

async fn preview_design(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(q): Query<VersionQuery>,
) -> Result<Html<String>, ApiError> {
    let root = app.current.read().await.0.root.clone();
    let version = q.version;
    let html = run_blocking("render ui preview failed", move || {
        let detail = UiDesignStore::for_workspace(&root)
            .get(&id, version)
            .map_err(ApiError::from)?;
        Ok(render_preview_page(&detail))
    })
    .await?;
    Ok(Html(html))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotListQuery {
    project_id: Option<String>,
    file: Option<String>,
}

async fn get_project_mock(
    State(app): State<App>,
    Query(q): Query<ListQuery>,
) -> Response {
    let pid = q.project_id.unwrap_or_default();
    let root = app.current.read().await.0.root.clone();
    let cfg = run_blocking("get project mock failed", move || {
        UiDesignStore::for_workspace(&root)
            .get_project_mock(&pid)
            .map_err(ApiError::from)
    })
    .await?;
    Ok(Json(json!(cfg)))
}

async fn save_project_mock(
    State(app): State<App>,
    Json(input): Json<SaveProjectMockInput>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    let cfg = run_blocking("save project mock failed", move || {
        UiDesignStore::for_workspace(&root)
            .save_project_mock(input)
            .map_err(ApiError::from)
    })
    .await?;
    app.changes.send_replace(());
    Ok(Json(json!(cfg)))
}

async fn list_presets(
    State(app): State<App>,
    Query(q): Query<ComponentPropsQuery>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    let items = run_blocking("list component presets failed", move || {
        UiDesignStore::for_workspace(&root)
            .list_presets(&q.project_id, &q.file)
            .map_err(ApiError::from)
    })
    .await?;
    Ok(Json(json!({ "presets": items })))
}

async fn save_preset(
    State(app): State<App>,
    Json(input): Json<SaveComponentPresetInput>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    let saved = run_blocking("save component preset failed", move || {
        UiDesignStore::for_workspace(&root)
            .save_preset(input)
            .map_err(ApiError::from)
    })
    .await?;
    app.changes.send_replace(());
    Ok(Json(json!(saved)))
}

async fn delete_preset(State(app): State<App>, Path(id): Path<String>) -> Response {
    let root = app.current.read().await.0.root.clone();
    run_blocking("delete component preset failed", move || {
        UiDesignStore::for_workspace(&root)
            .delete_preset(&id)
            .map_err(ApiError::from)
    })
    .await?;
    app.changes.send_replace(());
    Ok(Json(json!({ "ok": true })))
}

async fn list_snapshots(
    State(app): State<App>,
    Query(q): Query<SnapshotListQuery>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    let items = run_blocking("list ui snapshots failed", move || {
        UiDesignStore::for_workspace(&root)
            .list_snapshots(q.project_id.as_deref(), q.file.as_deref())
            .map_err(ApiError::from)
    })
    .await?;
    Ok(Json(json!({ "snapshots": items })))
}

async fn save_snapshot(
    State(app): State<App>,
    Json(input): Json<SaveUiSnapshotInput>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    let saved = run_blocking("save ui snapshot failed", move || {
        UiDesignStore::for_workspace(&root)
            .save_snapshot(input)
            .map_err(ApiError::from)
    })
    .await?;
    app.changes.send_replace(());
    Ok(Json(json!(saved)))
}

async fn get_snapshot(State(app): State<App>, Path(id): Path<String>) -> Response {
    let root = app.current.read().await.0.root.clone();
    let item = run_blocking("get ui snapshot failed", move || {
        UiDesignStore::for_workspace(&root)
            .get_snapshot(&id)
            .map_err(ApiError::from)
    })
    .await?;
    Ok(Json(json!(item)))
}

async fn update_snapshot(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(input): Json<UpdateUiSnapshotInput>,
) -> Response {
    let root = app.current.read().await.0.root.clone();
    let item = run_blocking("update ui snapshot failed", move || {
        UiDesignStore::for_workspace(&root)
            .update_snapshot(&id, input)
            .map_err(ApiError::from)
    })
    .await?;
    app.changes.send_replace(());
    Ok(Json(json!(item)))
}

async fn delete_snapshot(State(app): State<App>, Path(id): Path<String>) -> Response {
    let root = app.current.read().await.0.root.clone();
    run_blocking("delete ui snapshot failed", move || {
        UiDesignStore::for_workspace(&root)
            .delete_snapshot(&id)
            .map_err(ApiError::from)
    })
    .await?;
    app.changes.send_replace(());
    Ok(Json(json!({ "ok": true })))
}

pub(super) fn router() -> Router<App> {
    Router::new()
        .route("/api/ui/designs", get(list_designs).post(create_design))
        .route(
            "/api/ui/designs/{id}",
            get(get_design).patch(update_design).delete(delete_design),
        )
        .route("/api/ui/designs/{id}/revisions", post(save_revision))
        .route("/api/ui/designs/{id}/pins", post(add_pin))
        .route(
            "/api/ui/designs/{id}/pins/{pin_id}",
            patch(update_pin).delete(delete_pin),
        )
        .route("/api/ui/designs/{id}/preview", get(preview_design))
        .route("/api/ui/preview/component", post(preview_component))
        .route(
            "/api/ui/preview/component/screenshot",
            post(screenshot_component),
        )
        .route(
            "/api/ui/preview/component/props",
            get(get_component_props)
                .post(save_component_props)
                .delete(reset_component_props),
        )
        .route(
            "/api/ui/mocks/project",
            get(get_project_mock).put(save_project_mock),
        )
        .route("/api/ui/presets", get(list_presets).post(save_preset))
        .route("/api/ui/presets/{id}", axum::routing::delete(delete_preset))
        .route("/api/ui/snapshots", get(list_snapshots).post(save_snapshot))
        .route(
            "/api/ui/snapshots/{id}",
            get(get_snapshot)
                .patch(update_snapshot)
                .delete(delete_snapshot),
        )
        .route("/api/ui/preview/sandboxes", get(list_sandboxes))
        .route("/api/ui/preview/sandboxes/stop", post(stop_sandboxes))
}

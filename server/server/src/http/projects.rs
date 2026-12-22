use super::{run_blocking, try_lock_mutation, ApiError, App, Response};
use crate::{
    contract::{AddProject, RemoveProject, WorkspaceProject},
    projects::{self as app_projects, Change},
    query::{items, matching, Filters},
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) fn router() -> Router<App> {
    Router::new()
        .route("/api/projects", get(projects).post(add_project))
        .route("/api/projects/remove", post(remove_project))
        .route("/api/projects/{id}/units", get(project_units))
        .route("/api/projects/{id}/profile", get(project_profile))
        .route("/api/scan", post(scan))
}

#[utoipa::path(get, path="/api/projects",responses((status=200,body=[WorkspaceProject])))]
pub(crate) async fn projects(State(app): State<App>) -> Json<Value> {
    Json(json!(app.current.read().await.0.projects))
}

#[utoipa::path(post, path="/api/projects",request_body=AddProject,responses((status=200,body=[WorkspaceProject])))]
pub(crate) async fn add_project(State(app): State<App>, Json(input): Json<AddProject>) -> Response {
    let change = if input.create {
        if input.root.is_none() {
            return Err(super::error(
                StatusCode::BAD_REQUEST,
                "新建工程需要指定工作区",
            ));
        }
        Change::Create(input.path)
    } else {
        Change::Add(app_projects::AddProject {
            path: input.path,
            id: input.id,
            name: input.name,
            stacks: input.stacks,
        })
    };
    update(app, change, input.scan, input.root).await
}

#[utoipa::path(post, path="/api/projects/remove",request_body=RemoveProject,responses((status=200,body=[WorkspaceProject])))]
pub(crate) async fn remove_project(
    State(app): State<App>,
    Json(input): Json<RemoveProject>,
) -> Response {
    update(
        app,
        Change::Remove(app_projects::RemoveProject { id: input.id }),
        false,
        None,
    )
    .await
}

async fn update(app: App, change: Change, scan: bool, root: Option<String>) -> Response {
    let guard = try_lock_mutation(&app, "Workspace is busy")?;
    run_blocking("Project update failed", move || {
        let _guard = guard;
        let (ws, facts) = app.current.blocking_read().clone();
        if root
            .as_deref()
            .is_some_and(|r| r != ws.root.to_string_lossy())
        {
            return Err(super::error(StatusCode::CONFLICT, "工作区已切换，请刷新"));
        }
        let (next, data) = match change {
            Change::Add(input) if scan => ws
                .import_project(input)
                .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))?,
            change => {
                let next = ws
                    .update_projects(change)
                    .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))?;
                let mut data = (*facts).clone();
                next.reconcile(&mut data);
                codial_workflows::runtime::derive_views(&mut data, &next.config);
                (next, data)
            }
        };
        let projects = json!(next.projects);
        *app.current.blocking_write() = (Arc::new(next), Arc::new(data));
        app.changes.send_replace(());
        Ok(Json(projects))
    })
    .await
}

async fn project_profile(State(app): State<App>, Path(id): Path<String>) -> Response {
    let (ws, data) = app.current.read().await.clone();
    ws.inspect(
        "project-profile",
        &Filters::from([("projectId".into(), id)]),
        &data,
    )
    .map(Json)
    .map_err(|e| ApiError::from_anyhow(StatusCode::NOT_FOUND, e))
}

#[utoipa::path(get, path="/api/projects/{id}/units",params(("id"=String,Path)),responses((status=200,body=Object)))]
pub(crate) async fn project_units(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(mut q): Query<Filters>,
) -> Response {
    q.insert("projectId".into(), id);
    let page = q
        .get("page")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1)
        .max(1);
    let size = q
        .get("pageSize")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(100)
        .clamp(1, 1000);
    let data = app.current.read().await.1.clone();
    let offset = (page - 1).saturating_mul(size);
    let mut total = 0;
    let mut summary = Vec::with_capacity(size);
    for u in matching(&data, "units", &q) {
        total += 1usize;
        if total <= offset || summary.len() >= size {
            continue;
        }
        summary.push(json!({
            "id": u["id"],
            "projectId": u["projectId"],
            "stack": u["stack"],
            "fqn": u["fqn"],
            "file": u["file"],
            "kind": u["kind"],
            "category": u["role"]["category"],
            "layer": u["role"]["layer"],
            "roleSource": u["role"]["roleSource"],
            "methodCount": items(u, "methods").len(),
            "fieldCount": items(u, "fields").len()
        }));
    }
    Ok(Json(json!({ "items": summary, "total": total })))
}

#[utoipa::path(post, path="/api/scan",request_body=Object,responses((status=200,body=Object)))]
pub(crate) async fn scan(State(app): State<App>, Json(options): Json<Value>) -> Response {
    let options = serde_json::from_value(options)
        .map_err(|e| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, format!("{e}")))?;
    let guard = try_lock_mutation(&app, "Scan in progress")?;
    // Publish from the worker even if the HTTP caller disconnects.
    let data = run_blocking("Scan task failed", move || {
        let _guard = guard;
        let ws = app.current.blocking_read().0.clone();
        let started = std::time::Instant::now();
        let mut data = Arc::new(
            ws.scan_with(options)
                .map_err(|e| ApiError::from_anyhow(StatusCode::UNPROCESSABLE_ENTITY, e))?,
        );
        tracing::info!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            "workspace scan finished"
        );
        super::incremental::publish(
            &ws,
            &app.current.blocking_read().1,
            Arc::make_mut(&mut data),
        );
        app.current.blocking_write().1 = data.clone();
        app.changes.send_replace(());
        Ok(data)
    })
    .await?;
    Ok(Json(data.as_ref().clone()))
}

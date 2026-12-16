use super::{
    contract::{AddProject, Health, RemoveProject, WorkspaceProject, API_VERSION},
    projects::{self, Change},
    query::{filter, items, matching, Filters},
    Workspace,
};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::Arc};
use tokio::sync::{Mutex, RwLock};
use tokio_stream::{wrappers::WatchStream, Stream, StreamExt};
use tower_http::services::ServeDir;

type Failure = (StatusCode, Json<Value>);
pub(crate) type Response = Result<Json<Value>, Failure>;
pub(crate) type App = Arc<Service>;

pub(crate) struct Service {
    pub(crate) current: RwLock<(Arc<Workspace>, Arc<Value>)>,
    pub(crate) read_only: bool,
    changes: tokio::sync::watch::Sender<()>,
    scanning: Arc<Mutex<()>>,
    pub(crate) acp: Arc<crate::acp::AcpManager>,
}

pub(crate) fn error(code: StatusCode, message: &str) -> Failure {
    (code, Json(json!({"error":message})))
}

#[utoipa::path(get,path="/api/health",responses((status=200,body=Health)))]
pub(crate) async fn health(State(app): State<App>) -> Json<Health> {
    let ws = app.current.read().await.0.clone();
    Json(Health {
        ok: true,
        root: ws.root.display().to_string(),
        runtime: "rust".into(),
        preview: true,
        read_only: app.read_only,
        api_version: API_VERSION,
    })
}

#[utoipa::path(get, path="/api/events",responses((status=200,body=String,content_type="text/event-stream")))]
pub(crate) async fn events(
    State(app): State<App>,
) -> Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>> {
    let changes = WatchStream::from_changes(app.changes.subscribe())
        .map(|_| Ok(Event::default().event("workspace-changed").data("{}")));
    Sse::new(changes).keep_alive(KeepAlive::default())
}

async fn workspace(State(app): State<App>) -> Json<Value> {
    let current = app.current.read().await;
    Json(json!({"root":current.0.root,"workspace":current.0.config}))
}
async fn workspaces(State(app): State<App>) -> Response {
    let ws = app.current.read().await.0.clone();
    if app.read_only {
        return Ok(Json(
            json!([{"id":"local","name":ws.name,"path":ws.root,"hasWorkspace":true}]),
        ));
    }
    tokio::task::spawn_blocking(move || {
        ws.registered()
            .map(Json)
            .map_err(|e| error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "读取工作区失败"))?
}
async fn manage(State(app): State<App>, uri: axum::http::Uri, Json(body): Json<Value>) -> Response {
    if app.read_only {
        return Err(error(StatusCode::FORBIDDEN, "Workspace is read-only"));
    }
    let action = match uri.path() {
        "/api/workspace" => "switch",
        "/api/workspaces" => "register",
        "/api/workspaces/create" => "create",
        "/api/workspaces/reorder" => "reorder",
        "/api/workspaces/remove" => "remove",
        "/api/workspaces/update" => "update",
        "/api/workspace/rename" => "rename",
        _ => return Err(error(StatusCode::NOT_FOUND, "未知工作区操作")),
    };
    let guard = app
        .scanning
        .clone()
        .try_lock_owned()
        .map_err(|_| error(StatusCode::CONFLICT, "Workspace is busy"))?;
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let ws = app.current.blocking_read().0.clone();
        let change = ws
            .manage(action, body)
            .map_err(|e| error(StatusCode::BAD_REQUEST, &format!("{e:#}")))?;
        if let Some((next, facts)) = change.active {
            *app.current.blocking_write() = (Arc::new(next), Arc::new(facts));
        }
        app.changes.send_replace(());
        Ok(Json(change.response))
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "工作区变更失败"))?
}

async fn database_read(State(app): State<App>, uri: axum::http::Uri) -> Response {
    let ws = app.current.read().await.0.clone();
    tokio::task::spawn_blocking(move || {
        let key = uri.path().trim_start_matches("/api/");
        ws.database_get(key, "")
            .map(Json)
            .map_err(|e| error(StatusCode::BAD_REQUEST, &e.to_string()))
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "查询驱动失败"))?
}
async fn database_detail(
    State(app): State<App>,
    uri: axum::http::Uri,
    Path(id): Path<String>,
) -> Response {
    let ws = app.current.read().await.0.clone();
    tokio::task::spawn_blocking(move || {
        let key = uri.path().split('/').nth(2).unwrap_or_default();
        ws.database_get(key, &id)
            .map(Json)
            .map_err(|e| error(StatusCode::NOT_FOUND, &e.to_string()))
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "读取数据库配置失败"))?
}
async fn database_write(
    State(app): State<App>,
    uri: axum::http::Uri,
    Json(body): Json<Value>,
) -> Response {
    if app.read_only {
        return Err(error(StatusCode::FORBIDDEN, "Workspace is read-only"));
    }
    let guard = app
        .scanning
        .clone()
        .try_lock_owned()
        .map_err(|_| error(StatusCode::CONFLICT, "Workspace is busy"))?;
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let ws = app.current.blocking_read().0.clone();
        let key = uri.path().trim_start_matches("/api/");
        let response = ws
            .database_change(key, &body)
            .map_err(|e| error(StatusCode::BAD_REQUEST, &e.to_string()))?;
        if key != "connections/test" {
            let tables = ws
                .tables()
                .map_err(|e| error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;
            Arc::make_mut(&mut app.current.blocking_write().1)["tables"] = tables;
            app.changes.send_replace(());
        }
        Ok(Json(response))
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "数据库操作失败"))?
}

async fn files(State(app): State<App>, uri: axum::http::Uri, Json(body): Json<Value>) -> Response {
    if app.read_only {
        return Err(error(StatusCode::FORBIDDEN, "Workspace is read-only"));
    }
    let ws = app.current.read().await.0.clone();
    tokio::task::spawn_blocking(move || {
        if uri.path() == "/api/workspace/init" {
            codial_infra::files::prepare(&ws.root)
                .map_err(|e| error(StatusCode::BAD_REQUEST, &e.to_string()))?;
            Ok(Json(json!(ws.config)))
        } else {
            Ok(Json(codial_infra::files::pick(
                &body,
                uri.path() == "/api/pick/file",
            )))
        }
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "本地文件操作失败"))?
}
async fn directories(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    let ws = app.current.read().await.0.clone();
    tokio::task::spawn_blocking(move || {
        codial_infra::files::directories(&ws.root, q.get("cwd").map(String::as_str))
            .map(Json)
            .map_err(|e| error(StatusCode::BAD_REQUEST, &e.to_string()))
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "无法读取目录"))?
}

async fn module_view(
    State(app): State<App>,
    uri: axum::http::Uri,
    Path(id): Path<String>,
) -> Response {
    let facts = app.current.read().await.1.clone();
    let view = uri.path().split('/').nth(2).unwrap_or_default();
    codial_application::navigation::module(&facts, view, &id)
        .map(Json)
        .map_err(|e| error(StatusCode::NOT_FOUND, &e.to_string()))
}

async fn project_profile(State(app): State<App>, Path(id): Path<String>) -> Response {
    let (ws, data) = app.current.read().await.clone();
    ws.inspect(
        "project-profile",
        &Filters::from([("projectId".into(), id)]),
        &data,
    )
    .map(Json)
    .map_err(|e| error(StatusCode::NOT_FOUND, &e.to_string()))
}
async fn inspect(
    State(app): State<App>,
    uri: axum::http::Uri,
    Query(q): Query<Filters>,
) -> Response {
    let (ws, data) = app.current.read().await.clone();
    ws.inspect(uri.path().trim_start_matches("/api/"), &q, &data)
        .map(Json)
        .map_err(|e| error(StatusCode::BAD_REQUEST, &format!("{e:#}")))
}
async fn configure(
    State(app): State<App>,
    uri: axum::http::Uri,
    Json(body): Json<Value>,
) -> Response {
    if app.read_only {
        return Err(error(StatusCode::FORBIDDEN, "Workspace is read-only"));
    }
    let guard = app
        .scanning
        .clone()
        .try_lock_owned()
        .map_err(|_| error(StatusCode::CONFLICT, "Workspace is busy"))?;
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let (ws, mut facts) = app.current.blocking_read().clone();
        let key = uri.path().trim_start_matches("/api/");
        let (next, response) = ws
            .configure(key, body, &facts)
            .map_err(|e| error(StatusCode::BAD_REQUEST, &format!("{e:#}")))?;
        if key.starts_with("domains") || key.starts_with("plan/") {
            codial_application::views::derive(Arc::make_mut(&mut facts), &next.config);
        }
        *app.current.blocking_write() = (Arc::new(next), facts);
        app.changes.send_replace(());
        Ok(Json(response))
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "配置更新失败"))?
}
async fn read_review(
    State(app): State<App>,
    uri: axum::http::Uri,
    Query(q): Query<Filters>,
) -> Response {
    let (ws, data) = app.current.read().await.clone();
    tokio::task::spawn_blocking(move || {
        ws.review_read(uri.path().trim_start_matches("/api/"), &q, &data)
            .map(Json)
            .map_err(|e| error(StatusCode::BAD_REQUEST, &format!("{e:#}")))
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "复核查询失败"))?
}
async fn write_review(
    State(app): State<App>,
    uri: axum::http::Uri,
    Json(body): Json<Value>,
) -> Response {
    if app.read_only {
        return Err(error(StatusCode::FORBIDDEN, "Workspace is read-only"));
    }
    let guard = app
        .scanning
        .clone()
        .try_lock_owned()
        .map_err(|_| error(StatusCode::CONFLICT, "Workspace is busy"))?;
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let ws = app.current.blocking_read().0.clone();
        let (response, facts) = ws
            .review_write(uri.path().trim_start_matches("/api/"), body)
            .map_err(|e| error(StatusCode::BAD_REQUEST, &format!("{e:#}")))?;
        app.current.blocking_write().1 = Arc::new(facts);
        app.changes.send_replace(());
        Ok(Json(response))
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "复核写入失败"))?
}
async fn resource(
    State(app): State<App>,
    Path(key): Path<String>,
    Query(q): Query<Filters>,
) -> Response {
    let (ws, data) = app.current.read().await.clone();
    Ok(Json(match key.as_str() {
        "facts" => data.as_ref().clone(),
        "status" => ws.status(&data),
        "units" | "entries" | "chains" | "links" | "tables" | "modules" => {
            Value::Array(filter(&data, &key, &q))
        }
        _ => {
            return Err(error(
                StatusCode::NOT_IMPLEMENTED,
                "This operation is not available in the native preview",
            ))
        }
    }))
}

#[utoipa::path(get, path="/api/relations/{id}",params(("id"=String,Path)),responses((status=200,body=Object)))]
pub(crate) async fn relations(State(app): State<App>, Path(id): Path<String>) -> Response {
    let data = app.current.read().await.1.clone();
    crate::relations::project(&data, &id)
        .map(Json)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Unknown center"))
}

#[utoipa::path(get, path="/api/units/{id}",params(("id"=String,Path)),responses((status=200,body=Object)))]
pub(crate) async fn detail(State(app): State<App>, Path(id): Path<String>) -> Response {
    let data = app.current.read().await.1.clone();
    let unit = items(&data, "units")
        .iter()
        .find(|u| u["id"] == id.as_str())
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Unknown unit"))?;
    let related = |key: &str| {
        items(&data, "links")
            .iter()
            .filter(|l| l[key] == id.as_str())
            .collect::<Vec<_>>()
    };
    let tables: Vec<_> = items(&data, "tables")
        .iter()
        .filter(|t| items(unit, "tables").iter().any(|r| r["key"] == t["key"]))
        .collect();
    Ok(Json(
        json!({"unit":unit,"upstream":related("to"),"downstream":related("from"),
        "refs":unit["refs"].as_array().cloned().unwrap_or_default(),"tables":tables,"comparisons":[]}),
    ))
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
        summary.push(
        json!({"id":u["id"],"projectId":u["projectId"],"stack":u["stack"],"fqn":u["fqn"],
            "file":u["file"],"kind":u["kind"],"category":u["role"]["category"],"layer":u["role"]["layer"],
            "roleSource":u["role"]["roleSource"],"methodCount":items(u,"methods").len(),"fieldCount":items(u,"fields").len()})
    );
    }
    Ok(Json(json!({"items":summary,"total":total})))
}

#[utoipa::path(get, path="/api/projects",responses((status=200,body=[WorkspaceProject])))]
pub(crate) async fn projects(State(app): State<App>) -> Json<Value> {
    Json(json!(app.current.read().await.0.projects))
}

#[utoipa::path(post, path="/api/projects",request_body=AddProject,responses((status=200,body=[WorkspaceProject])))]
pub(crate) async fn add_project(State(app): State<App>, Json(input): Json<AddProject>) -> Response {
    update(
        app,
        Change::Add(projects::AddProject {
            path: input.path,
            id: input.id,
            name: input.name,
            stacks: input.stacks,
        }),
        input.scan,
    )
    .await
}
#[utoipa::path(post, path="/api/projects/remove",request_body=RemoveProject,responses((status=200,body=[WorkspaceProject])))]
pub(crate) async fn remove_project(
    State(app): State<App>,
    Json(input): Json<RemoveProject>,
) -> Response {
    update(
        app,
        Change::Remove(projects::RemoveProject { id: input.id }),
        false,
    )
    .await
}

async fn update(app: App, change: Change, scan: bool) -> Response {
    if app.read_only {
        return Err(error(StatusCode::FORBIDDEN, "Workspace is read-only"));
    }
    let guard = app
        .scanning
        .clone()
        .try_lock_owned()
        .map_err(|_| error(StatusCode::CONFLICT, "Workspace is busy"))?;
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let (ws, facts) = app.current.blocking_read().clone();
        let (next, data) = match change {
            Change::Add(input) if scan => ws
                .import_project(input)
                .map_err(|e| error(StatusCode::BAD_REQUEST, &format!("{e:#}")))?,
            change => {
                let next = ws
                    .update_projects(change)
                    .map_err(|e| error(StatusCode::BAD_REQUEST, &format!("{e:#}")))?;
                let mut data = (*facts).clone();
                next.reconcile(&mut data);
                codial_application::views::derive(&mut data, &next.config);
                (next, data)
            }
        };
        let projects = json!(next.projects);
        *app.current.blocking_write() = (Arc::new(next), Arc::new(data));
        app.changes.send_replace(());
        Ok(Json(projects))
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Project update failed"))?
}

#[utoipa::path(post, path="/api/scan",request_body=Object,responses((status=200,body=Object)))]
pub(crate) async fn scan(State(app): State<App>, Json(options): Json<Value>) -> Response {
    if app.read_only {
        return Err(error(StatusCode::FORBIDDEN, "Workspace is read-only"));
    }
    let options = serde_json::from_value(options)
        .map_err(|e| error(StatusCode::UNPROCESSABLE_ENTITY, &format!("{e}")))?;
    let guard = app
        .scanning
        .clone()
        .try_lock_owned()
        .map_err(|_| error(StatusCode::CONFLICT, "Scan in progress"))?;
    // Publish from the worker even if the HTTP caller disconnects.
    let data = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let ws = app.current.blocking_read().0.clone();
        let data = Arc::new(ws.scan_with(options)?);
        app.current.blocking_write().1 = data.clone();
        app.changes.send_replace(());
        Ok::<_, anyhow::Error>(data)
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Scan task failed"))?
    .map_err(|e| error(StatusCode::UNPROCESSABLE_ENTITY, &format!("{e:#}")))?;
    Ok(Json(data.as_ref().clone()))
}

// MCP 和 CLI 可以独立运行。检测其写入，在扫描互斥锁内整体替换画布快照。
async fn watch_workspace(state: App) {
    let mut previous = None;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let (ws, current) = state.current.read().await.clone();
        if !ws.root.as_os_str().is_empty() {
            let signature = (ws.root.clone(), codial_infra::revision(&ws.root));
            if previous.as_ref() != Some(&signature) {
                let result = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
                    let fresh = ws.reopen()?;
                    let data = fresh.load()?;
                    Ok((fresh, data))
                })
                .await;
                if let Ok(Ok((fresh, data))) = result {
                    let Ok(_guard) = state.scanning.clone().try_lock_owned() else {
                        continue;
                    };
                    if !Arc::ptr_eq(&current, &state.current.read().await.1) {
                        continue;
                    }
                    previous = Some(signature);
                    if data != *current || fresh.config != state.current.read().await.0.config {
                        *state.current.write().await = (Arc::new(fresh), Arc::new(data));
                        state.changes.send_replace(());
                    }
                }
            }
        }
    }
}
pub async fn serve(
    ws: Workspace,
    port: u16,
    web: Option<PathBuf>,
    read_only: bool,
) -> anyhow::Result<()> {
    let facts = Arc::new(ws.load()?);
    let current = RwLock::new((Arc::new(ws), facts));
    let state = Arc::new(Service {
        current,
        read_only,
        scanning: Arc::default(),
        changes: tokio::sync::watch::channel(()).0,
        acp: Arc::default(),
    });
    tokio::spawn(watch_workspace(state.clone()));
    let mut router = Router::new()
        .route("/api/{resource}", get(resource))
        .route("/api/workspace/init", post(files))
        .route("/api/directories", get(directories))
        .route("/api/pick/file", post(files))
        .route("/api/pick/directory", post(files))
        .route("/api/annotations/doc", post(write_review))
        .route("/api/annotations/skill", post(write_review))
        .route("/api/view/tree", get(inspect))
        .route("/api/plan", get(inspect))
        .route("/api/plan/propose", post(configure))
        .route("/api/plan/apply", post(configure))
        .route("/api/requirements", get(inspect))
        .route("/api/fchains/{id}/units", get(module_view))
        .route("/api/modules/{id}/fchains", get(module_view))
        .route("/api/module-overview/{id}", get(module_view))
        .route("/api/domain-view/{id}", get(module_view))
        .route("/api/context/{id}", get(module_view))
        .route("/api/profiles", get(inspect).post(configure))
        .route("/api/intent", get(inspect).post(configure))
        .route("/api/domains", get(inspect).post(configure))
        .route("/api/domains/apply", post(configure))
        .route("/api/functional-chains", get(inspect))
        .route("/api/projects/{id}/profile", get(project_profile))
        .route("/api/exit-points", get(inspect))
        .route("/api/contract-matches", get(inspect))
        .route("/api/search", get(inspect))
        .route("/api/databases", get(inspect).post(database_write))
        .route("/api/databases/remove", post(database_write))
        .route("/api/databases/snapshot", post(database_write))
        .route("/api/databases/{id}/snapshot", get(database_detail))
        .route("/api/connections/test", post(database_write))
        .route("/api/connections/save", post(database_write))
        .route("/api/connections/{id}/info", get(database_detail))
        .route("/api/drivers", get(database_read))
        .route("/api/tbls/status", get(database_read))
        .route("/api/taxonomy", get(inspect))
        .route("/api/graph", get(inspect))
        .route("/api/drift", get(inspect))
        .route("/api/workspace", get(workspace).post(manage))
        .route("/api/workspaces", get(workspaces).post(manage))
        .route("/api/workspaces/create", post(manage))
        .route("/api/workspaces/reorder", post(manage))
        .route("/api/workspaces/update", post(manage))
        .route("/api/workspaces/remove", post(manage))
        .route("/api/workspace/rename", post(manage))
        .route("/api/projects", get(projects).post(add_project))
        .route("/api/projects/remove", post(remove_project))
        .route("/api/health", get(health))
        .route("/api/events", get(events))
        .route("/api/classify/queue", get(read_review))
        .route("/api/classify/explain", get(read_review))
        .route("/api/classify/units", post(write_review))
        .route("/api/classify/revert", post(write_review))
        .route("/api/annotations", get(read_review).post(write_review))
        .route("/api/annotations/remove", post(write_review))
        .route("/api/target-context", get(read_review))
        .route("/api/activity", get(read_review))
        .route("/api/activity/revert", post(write_review))
        .route("/api/units/{id}", get(detail))
        .route("/api/relations/{id}", get(relations))
        .route("/api/projects/{id}/units", get(project_units))
        .route("/api/scan", post(scan))
        .merge(crate::acp::http::router())
        .with_state(state);
    if let Some(dir) = web {
        anyhow::ensure!(dir.join("index.html").is_file(), "Missing web index.html");
        router = router.fallback_service(ServeDir::new(dir));
    }
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    eprintln!("codial http://{}", listener.local_addr()?);
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

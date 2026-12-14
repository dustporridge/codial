use super::{
    projects::{AddProject, Change, RemoveProject},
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
type Response = Result<Json<Value>, Failure>;
type App = Arc<Service>;

struct Service {
    current: RwLock<(Arc<Workspace>, Arc<Value>)>,
    original: bool,
    changes: tokio::sync::watch::Sender<()>,
    scanning: Arc<Mutex<()>>,
}

fn error(code: StatusCode, message: &str) -> Failure {
    (code, Json(json!({"error":message})))
}

async fn events(
    State(app): State<App>,
) -> Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>> {
    let changes = WatchStream::from_changes(app.changes.subscribe())
        .map(|_| Ok(Event::default().event("workspace-changed").data("{}")));
    Sse::new(changes).keep_alive(KeepAlive::default())
}

async fn resource(
    State(app): State<App>,
    Path(key): Path<String>,
    Query(q): Query<Filters>,
) -> Response {
    let (ws, data) = app.current.read().await.clone();
    Ok(Json(match key.as_str() {
        "health" => {
            json!({"ok":true,"root":ws.root,"runtime":"rust","preview":true,"readOnly":app.original})
        }
        "workspace" => json!({"root":ws.root,"workspace":{"name":ws.name}}),
        "workspaces" => json!([{"id":"local","name":ws.name,"path":ws.root,"hasWorkspace":true}]),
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

async fn relations(State(app): State<App>, Path(id): Path<String>) -> Response {
    let data = app.current.read().await.1.clone();
    crate::relations::project(&data, &id)
        .map(Json)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Unknown center"))
}

async fn detail(State(app): State<App>, Path(id): Path<String>) -> Response {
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
    Ok(Json(
        json!({"unit":unit,"upstream":related("to"),"downstream":related("from"),
        "refs":unit["refs"].as_array().cloned().unwrap_or_default(),"tables":[],"comparisons":[]}),
    ))
}

async fn project_units(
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

async fn projects(State(app): State<App>) -> Json<Value> {
    Json(json!(app.current.read().await.0.projects))
}

async fn add_project(State(app): State<App>, Json(input): Json<AddProject>) -> Response {
    update(app, Change::Add(input)).await
}
async fn remove_project(State(app): State<App>, Json(input): Json<RemoveProject>) -> Response {
    update(app, Change::Remove(input)).await
}

async fn update(app: App, change: Change) -> Response {
    if app.original {
        return Err(error(
            StatusCode::FORBIDDEN,
            "Original database is read-only",
        ));
    }
    let guard = app
        .scanning
        .clone()
        .try_lock_owned()
        .map_err(|_| error(StatusCode::CONFLICT, "Workspace is busy"))?;
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let (ws, facts) = app.current.blocking_read().clone();
        let next = ws
            .update_projects(change)
            .map_err(|e| error(StatusCode::BAD_REQUEST, &format!("{e:#}")))?;
        let mut data = (*facts).clone();
        next.reconcile(&mut data);
        let projects = json!(next.projects);
        *app.current.blocking_write() = (Arc::new(next), Arc::new(data));
        app.changes.send_replace(());
        Ok(Json(projects))
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Project update failed"))?
}

async fn scan(State(app): State<App>, Json(options): Json<Value>) -> Response {
    if app.original {
        return Err(error(
            StatusCode::FORBIDDEN,
            "Original database is read-only",
        ));
    }
    if !options.as_object().is_some_and(|m| m.is_empty()) {
        return Err(error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Native preview supports full scans only",
        ));
    }
    let guard = app
        .scanning
        .clone()
        .try_lock_owned()
        .map_err(|_| error(StatusCode::CONFLICT, "Scan in progress"))?;
    // Publish from the worker even if the HTTP caller disconnects.
    let data = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let ws = app.current.blocking_read().0.clone();
        let data = Arc::new(ws.scan()?);
        app.current.blocking_write().1 = data.clone();
        app.changes.send_replace(());
        Ok::<_, anyhow::Error>(data)
    })
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Scan task failed"))?
    .map_err(|e| error(StatusCode::UNPROCESSABLE_ENTITY, &format!("{e:#}")))?;
    Ok(Json(data.as_ref().clone()))
}

pub async fn serve(
    ws: Workspace,
    port: u16,
    web: Option<PathBuf>,
    original: bool,
) -> anyhow::Result<()> {
    let facts = Arc::new(ws.load(original)?);
    let current = RwLock::new((Arc::new(ws), facts));
    let state = Arc::new(Service {
        current,
        original,
        scanning: Arc::default(),
        changes: tokio::sync::watch::channel(()).0,
    });
    let mut router = Router::new()
        .route("/api/{resource}", get(resource))
        .route("/api/projects", get(projects).post(add_project))
        .route("/api/projects/remove", post(remove_project))
        .route("/api/events", get(events))
        .route("/api/units/{id}", get(detail))
        .route("/api/relations/{id}", get(relations))
        .route("/api/projects/{id}/units", get(project_units))
        .route("/api/scan", post(scan))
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

mod analysis;
pub(crate) mod incremental;
mod projects;
mod review;
mod spec;
mod ui;
mod workspace;

use crate::{
    contract::{Health, API_VERSION},
    Workspace,
};
use axum::{
    extract::{Request, State},
    http::{Method, StatusCode},
    middleware::{self, Next},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response as AxumResponse,
    },
    routing::get,
    Json, Router,
};
use codial_shared::CodialError;
use serde_json::{json, Value};
use std::{path::PathBuf, sync::Arc};
use tokio::sync::{Mutex, OwnedMutexGuard, RwLock};
use tokio_stream::{wrappers::WatchStream, Stream, StreamExt};
use tower_http::{services::ServeDir, trace::TraceLayer};

#[allow(unused_imports)]
pub(crate) use analysis::{__path_detail, __path_relations};
#[allow(unused_imports)]
pub(crate) use projects::{
    __path_add_project, __path_project_units, __path_projects, __path_remove_project, __path_scan,
};

/// 统一的 HTTP 错误类型，自动映射 `CodialError` 为标准 HTTP 状态码与 JSON 错误体。
#[derive(Debug)]
pub(crate) struct ApiError {
    status: StatusCode,
    message: String,
    code: Option<&'static str>,
    args: Vec<(String, String)>,
}

impl ApiError {
    pub(crate) fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            code: None,
            args: Vec::new(),
        }
    }

    pub(crate) fn from_anyhow(default_status: StatusCode, err: anyhow::Error) -> Self {
        if let Some(domain) = err.downcast_ref::<CodialError>() {
            return Self::from(domain.clone());
        }
        Self::new(default_status, format!("{err:#}"))
    }
}

impl From<CodialError> for ApiError {
    fn from(err: CodialError) -> Self {
        let status = match err.kind() {
            codial_shared::ErrorKind::NotFound => StatusCode::NOT_FOUND,
            codial_shared::ErrorKind::InvalidInput => StatusCode::BAD_REQUEST,
            codial_shared::ErrorKind::Conflict => StatusCode::CONFLICT,
            codial_shared::ErrorKind::ReadOnly => StatusCode::FORBIDDEN,
            codial_shared::ErrorKind::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self {
            status,
            code: err.code(),
            args: err.args().to_vec(),
            message: err.message().to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> AxumResponse {
        let body = if let Some(code) = self.code {
            let args_map: serde_json::Map<String, Value> = self
                .args
                .into_iter()
                .map(|(k, v)| (k, Value::String(v)))
                .collect();
            json!({
                "error": self.message,
                "code": code,
                "args": Value::Object(args_map),
            })
        } else {
            json!({ "error": self.message })
        };
        (self.status, Json(body)).into_response()
    }
}

pub(crate) type Response = Result<Json<Value>, ApiError>;
pub(crate) type App = Arc<Service>;

pub(crate) struct Service {
    pub(crate) current: RwLock<(Arc<Workspace>, Arc<Value>)>,
    pub(crate) read_only: bool,
    pub(crate) changes: tokio::sync::watch::Sender<()>,
    pub(crate) scanning: Arc<Mutex<()>>,
    pub(crate) acp: Arc<crate::acp::AcpManager>,
    pub(crate) ui_sandboxes: codial_ui::SandboxManager,
}

impl Service {
    pub(crate) fn new(ws: Workspace, facts: Value, read_only: bool) -> App {
        Arc::new(Self {
            current: RwLock::new((Arc::new(ws), Arc::new(facts))),
            read_only,
            scanning: Arc::default(),
            changes: tokio::sync::watch::channel(()).0,
            acp: Arc::default(),
            ui_sandboxes: codial_ui::SandboxManager::new(),
        })
    }
}

pub(crate) fn error(code: StatusCode, message: &str) -> ApiError {
    ApiError::new(code, message)
}

pub(crate) fn try_lock_mutation(
    app: &App,
    busy_message: &str,
) -> Result<OwnedMutexGuard<()>, ApiError> {
    app.scanning
        .clone()
        .try_lock_owned()
        .map_err(|_| ApiError::new(StatusCode::CONFLICT, busy_message))
}

pub(crate) async fn run_blocking<F, T>(join_error_msg: &'static str, f: F) -> Result<T, ApiError>
where
    F: FnOnce() -> Result<T, ApiError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, join_error_msg))?
}

/// 统一只读模式写拦截中间件：放行只读方法与 ACP 会话交互（ACP 内部通过 `--read-only` MCP 限制写权限）。
async fn guard_readonly_writes(
    State(app): State<App>,
    req: Request,
    next: Next,
) -> Result<AxumResponse, ApiError> {
    let is_safe = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    let is_acp = req.uri().path().starts_with("/api/acp/");
    if app.read_only && !is_safe && !is_acp {
        return Err(ApiError::from(CodialError::read_only(
            "Workspace is read-only",
        )));
    }
    // Never resolve a workspace-relative file against the server's current directory.
    let path = req.uri().path();
    if !matches!(
        path,
        "/api/health"
            | "/api/events"
            | "/api/workspace"
            | "/api/workspaces"
            | "/api/workspaces/remove"
            | "/api/workspaces/create"
            | "/api/pick/directory"
            | "/api/facts"
            | "/api/projects"
            | "/api/workbench"
    ) && !path.starts_with("/api/acp/agents")
        && app.current.read().await.0.root.as_os_str().is_empty()
    {
        return Err(error(StatusCode::CONFLICT, "请先选择工作区目录"));
    }
    Ok(next.run(req).await)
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

// MCP 和 CLI 可以独立运行。检测其写入，在扫描互斥锁内整体替换画布快照。
async fn watch_workspace(state: App) {
    let mut previous = None;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let (ws, current) = state.current.read().await.clone();
        if !ws.root.as_os_str().is_empty() {
            let signature = (ws.root.clone(), codial_app::workflows::revision(&ws.root));
            if previous.as_ref() != Some(&signature) {
                let original = ws.clone();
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
                    let (active, facts) = state.current.read().await.clone();
                    if !Arc::ptr_eq(&current, &facts) || !Arc::ptr_eq(&original, &active) {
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

pub(crate) fn build_router(state: App, web: Option<PathBuf>) -> anyhow::Result<Router> {
    let mut router = Router::new()
        .route("/api/health", get(health))
        .route("/api/events", get(events))
        .merge(workspace::router())
        .merge(projects::router())
        .merge(review::router())
        .merge(analysis::router())
        .merge(spec::router())
        .merge(ui::router())
        .merge(crate::acp::http::router())
        .layer(middleware::from_fn_with_state(
            state.clone(),
            guard_readonly_writes,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state);
    if let Some(dir) = web {
        anyhow::ensure!(dir.join("index.html").is_file(), "Missing web index.html");
        router = router.fallback_service(ServeDir::new(dir));
    }
    Ok(router)
}

pub(super) fn spawn_parser_upgrade_scan(app: App, projects: Vec<String>) {
    if projects.is_empty() || app.read_only {
        return;
    }
    tokio::spawn(async move {
        let Ok(guard) = app.scanning.clone().try_lock_owned() else {
            return;
        };
        tracing::info!(
            ?projects,
            "detected outdated parser cache, running background upgrade scan"
        );
        let app_bg = app.clone();
        let res = tokio::task::spawn_blocking(move || {
            let _guard = guard;
            let (ws, prev) = app_bg.current.blocking_read().clone();
            let options = codial_classifier::ScanOptions {
                projects,
                ..Default::default()
            };
            let mut next = ws.scan_with(options)?;
            incremental::publish(&ws, &prev, &mut next);
            *app_bg.current.blocking_write() = (ws, Arc::new(next));
            app_bg.changes.send_replace(());
            Ok::<_, anyhow::Error>(())
        })
        .await;
        match res {
            Ok(Ok(())) => tracing::info!("background parser upgrade scan finished"),
            Ok(Err(err)) => tracing::warn!(%err, "background parser upgrade scan failed"),
            Err(err) => tracing::warn!(%err, "background parser upgrade scan task panicked"),
        }
    });
}

pub async fn serve(
    mut ws: Workspace,
    port: u16,
    web: Option<PathBuf>,
    read_only: bool,
) -> anyhow::Result<()> {
    if !read_only && !ws.root.as_os_str().is_empty() {
        if let Err(err) = ws.heal_orphans() {
            tracing::warn!(%err, "failed to heal orphaned workspace references on startup");
        }
    }
    let facts = ws.load()?;
    let outdated = if read_only {
        Vec::new()
    } else {
        ws.outdated_parser_projects(&facts)
    };
    let state = Service::new(ws, facts, read_only);
    if !outdated.is_empty() {
        spawn_parser_upgrade_scan(state.clone(), outdated);
    }
    tokio::spawn(watch_workspace(state.clone()));
    tokio::spawn(incremental::watch(state.clone()));
    let router = build_router(state.clone(), web)?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    #[cfg(windows)]
    if let Err(error) = codial_agent::acp::process_tree::bind_server_children() {
        tracing::warn!(%error, "Windows job unavailable, relying on graceful ACP shutdown");
    }
    let addr = listener.local_addr()?;
    tracing::info!(%addr, read_only, "codial server listening");
    eprintln!("codial http://{addr}");
    let (stopping, stopped) = tokio::sync::oneshot::channel();
    let server = axum::serve(listener, router).with_graceful_shutdown(async move {
        let _ = tokio::signal::ctrl_c().await;
        tracing::info!("shutdown signal received");
        let _ = stopping.send(());
    });
    // Long-lived SSE subscriptions must not indefinitely block a rebuild.
    let drain = std::future::IntoFuture::into_future(server);
    tokio::pin!(drain);
    tokio::select! {
        result = &mut drain => result?,
        Ok(()) = stopped => {
            state.acp.shutdown_all().await;
            if let Ok(result) = tokio::time::timeout(std::time::Duration::from_secs(2), drain).await {
                result?;
            }
            return Ok(());
        }
    }
    state.acp.shutdown_all().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use codial_app::workflows::workspace::init;

    use tower::ServiceExt;

    fn test_router(read_only: bool) -> (tempfile::TempDir, Router) {
        let tmp = tempfile::tempdir().expect("create tempdir");
        init(tmp.path(), &[]).expect("init workspace");
        let ws = Workspace::open(tmp.path().to_owned()).expect("open ws");
        let facts = ws.load().expect("load facts");
        let state = Service::new(ws, facts, read_only);
        let router = build_router(state, None).expect("build router");
        (tmp, router)
    }

    async fn json_body(res: axum::response::Response) -> Value {
        let bytes = to_bytes(res.into_body(), usize::MAX)
            .await
            .expect("read body");
        serde_json::from_slice(&bytes).expect("parse json")
    }

    #[tokio::test]
    async fn independent_spec_http_flow() {
        let (_tmp, router) = test_router(false);
        let get = |path: String| Request::builder().uri(path).body(Body::empty()).unwrap();
        let index = json_body(
            router
                .clone()
                .oneshot(get("/api/specs".into()))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(
            index["targets"][0]["scope"],
            json!({"kind":"workspace"}),
            "{index}"
        );
        let body = json!({"action":"create","workspace":index["workspace"],"owner":index["targets"][0]["scope"],"impacts":[],"title":"test","spec":"- AC1 ok","execution":"- T1 do"});
        let post = |v: Value| {
            Request::post("/api/specs")
                .header("content-type", "application/json")
                .body(Body::from(v.to_string()))
                .unwrap()
        };
        let created = json_body(router.clone().oneshot(post(body.clone())).await.unwrap()).await;
        let id = created["id"].as_str().unwrap();
        let detail = json_body(
            router
                .clone()
                .oneshot(get(format!("/api/specs?id={id}")))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(created, detail["record"]);
        let mut bad = body.clone();
        bad["workspace"] = json!("stale");
        assert_eq!(
            router.oneshot(post(bad)).await.unwrap().status(),
            StatusCode::CONFLICT
        );
        let (_other, ro) = test_router(true);
        assert_eq!(
            ro.oneshot(post(body)).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn health_endpoint_reports_runtime_and_readonly() {
        let (_tmp, router) = test_router(true);
        let res = router
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = json_body(res).await;
        assert_eq!(body["ok"], true);
        assert_eq!(body["runtime"], "rust");
        assert_eq!(body["readOnly"], true);
    }

    #[tokio::test]
    async fn readonly_middleware_blocks_workspace_writes_and_allows_reads() {
        let (_tmp, router) = test_router(true);

        let read_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/projects")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(read_res.status(), StatusCode::OK);

        for uri in [
            "/api/workspace",
            "/api/scan",
            "/api/projects",
            "/api/classify/units",
        ] {
            let write_res = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(uri)
                        .header("content-type", "application/json")
                        .body(Body::from("{}"))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                write_res.status(),
                StatusCode::FORBIDDEN,
                "expected 403 for POST {uri} in read-only mode"
            );
            let body = json_body(write_res).await;
            assert_eq!(body["error"], "Workspace is read-only");
        }
    }

    #[tokio::test]
    async fn add_project_scan_and_query_unit_detail_flow() {
        let (tmp, router) = test_router(false);
        let proj_dir = tmp.path().join("demo-svc");
        std::fs::create_dir_all(&proj_dir).unwrap();
        std::fs::write(
            proj_dir.join("OrderService.java"),
            "package demo;\npublic class OrderService { public void create() {} }\n",
        )
        .unwrap();

        let add_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/projects")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "path": proj_dir, "scan": true }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(add_res.status(), StatusCode::OK);
        let projects = json_body(add_res).await;
        let project_id = projects[0]["id"].as_str().unwrap().to_owned();

        let mut responses = Vec::new();
        for uri in ["/api/workbench", "/api/facts?workbench=1", "/api/facts"] {
            let response = router
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            responses.push(json_body(response).await);
        }
        assert_eq!(responses[0]["projects"][0]["id"], project_id);
        assert_eq!(responses[0], responses[1]["workbench"]);
        assert!(responses[2].get("workbench").is_none());

        let units_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/projects/{project_id}/units"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(units_res.status(), StatusCode::OK);
        let units = json_body(units_res).await;
        assert_eq!(units["total"], 1);
        let unit_id = units["items"][0]["id"].as_str().unwrap().to_owned();

        let detail_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/units/{unit_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(detail_res.status(), StatusCode::OK);

        let missing_res = router
            .oneshot(
                Request::builder()
                    .uri("/api/units/does-not-exist")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_res.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn codial_error_maps_to_expected_http_status() {
        assert_eq!(
            ApiError::from(CodialError::not_found("x")).status,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            ApiError::from(CodialError::invalid_input("x")).status,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            ApiError::from(CodialError::conflict("x")).status,
            StatusCode::CONFLICT
        );
        assert_eq!(
            ApiError::from(CodialError::read_only("x")).status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            ApiError::from(CodialError::internal("x")).status,
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }
}

#[cfg(test)]
mod spec_tests;

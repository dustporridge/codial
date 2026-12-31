use super::{run_blocking, try_lock_mutation, ApiError, App, Response};
use crate::query::{filter, items, Filters};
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
        .route("/api/{resource}", get(resource))
        .route("/api/units/{id}", get(detail))
        .route("/api/relations/{id}", get(relations))
        .route("/api/fchains/{id}/units", get(fchain_units))
        .route("/api/modules/{id}/fchains", get(module_fchains))
        .route("/api/module-overview/{id}", get(module_overview))
        .route("/api/domain-view/{id}", get(domain_view))
        .route("/api/context/{id}", get(context_view))
        .route("/api/view/tree", get(view_tree))
        .route("/api/plan", get(get_plan))
        .route("/api/plan/{action}", post(change_plan))
        .route("/api/requirements", get(requirements))
        .route("/api/profiles", get(get_profiles).post(save_profiles))
        .route("/api/intent", get(get_intent).post(save_intent))
        .route(
            "/api/business-domains/{action}",
            post(change_business_domain),
        )
        .route("/api/layer-status", get(layer_status))
        .route("/api/sync-state", get(sync_state))
        .route("/api/hierarchy/lineage", get(hierarchy_lineage))
        .route("/api/domains", get(domains))
        .route("/api/functional-chains", get(functional_chains))
        .route("/api/exit-points", get(exit_points))
        .route("/api/contract-matches", get(contract_matches))
        .route("/api/search", get(search))
        .route("/api/taxonomy", get(taxonomy))
        .route("/api/graph", get(graph))
        .route("/api/drift", get(drift))
}

async fn resource(
    State(app): State<App>,
    Path(key): Path<String>,
    Query(q): Query<Filters>,
) -> Response {
    let (ws, data) = app.current.read().await.clone();
    Ok(Json(match key.as_str() {
        "module-plan-context" => {
            let project = q
                .get("projectId")
                .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "请指定 projectId"))?;
            if !ws.config.projects.iter().any(|p| &p.id.0 == project) {
                return Err(ApiError::new(StatusCode::BAD_REQUEST, "未知工程"));
            }
            let mut args = json!({"projectId":project});
            if let Some(filter) = q.get("filter") {
                args["filter"] = json!(filter);
            }
            for key in ["offset", "limit"] {
                if let Some(value) = q.get(key) {
                    args[key] = json!(value.parse::<u64>().map_err(|_| ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "分页参数必须为非负整数"
                    ))?);
                }
            }
            ws.module_plan("module_plan_context", &args)
                .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))?
        }
        "workbench" if q.contains_key("businessDomainId") => {
            let graph = codial_app::workflows::workbench_view::project(&data, &ws.config);
            codial_app::workflows::business_domains::context(
                &graph,
                "business_domain_context",
                &json!({"id":q["businessDomainId"]}),
            )
            .map_err(|e| ApiError::from_anyhow(StatusCode::NOT_FOUND, e))?
        }
        "workbench" => codial_app::workflows::workbench_view::project(&data, &ws.config),
        "facts" if q.get("workbench").is_some_and(|v| v == "1") => {
            let mut facts = data.as_ref().clone();
            facts["workbench"] = codial_app::workflows::workbench_view::project(&data, &ws.config);
            facts["impact"] = crate::impact::latest(&ws);
            facts["projectVersions"] = json!(crate::impact::versions(&data));
            facts
        }
        "facts" => data.as_ref().clone(),
        "status" => ws.status(&data),
        "units" | "entries" | "chains" | "links" | "tables" | "modules" => {
            Value::Array(filter(&data, &key, &q))
        }
        _ => {
            return Err(ApiError::new(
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
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Unknown center"))
}

#[utoipa::path(get, path="/api/units/{id}",params(("id"=String,Path)),responses((status=200,body=Object)))]
pub(crate) async fn detail(State(app): State<App>, Path(id): Path<String>) -> Response {
    let data = app.current.read().await.1.clone();
    let unit = items(&data, "units")
        .iter()
        .find(|u| u["id"] == id.as_str())
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Unknown unit"))?;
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
    Ok(Json(json!({
        "unit": unit,
        "upstream": related("to"),
        "downstream": related("from"),
        "refs": unit["refs"].as_array().cloned().unwrap_or_default(),
        "tables": tables,
        "comparisons": []
    })))
}

async fn module_view_for(app: App, view: &'static str, id: String) -> Response {
    let facts = app.current.read().await.1.clone();
    codial_app::workflows::navigation::module(&facts, view, &id)
        .map(Json)
        .map_err(|e| ApiError::from_anyhow(StatusCode::NOT_FOUND, e))
}

async fn fchain_units(State(app): State<App>, Path(id): Path<String>) -> Response {
    module_view_for(app, "fchains", id).await
}
async fn module_fchains(State(app): State<App>, Path(id): Path<String>) -> Response {
    module_view_for(app, "modules", id).await
}
async fn module_overview(State(app): State<App>, Path(id): Path<String>) -> Response {
    module_view_for(app, "module-overview", id).await
}
async fn domain_view(State(app): State<App>, Path(id): Path<String>) -> Response {
    module_view_for(app, "domain-view", id).await
}
async fn context_view(State(app): State<App>, Path(id): Path<String>) -> Response {
    module_view_for(app, "context", id).await
}

async fn inspect_key(app: App, key: &'static str, q: Filters) -> Response {
    let (ws, data) = app.current.read().await.clone();
    ws.inspect(key, &q, &data)
        .map(Json)
        .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))
}

async fn view_tree(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    inspect_key(app, "view/tree", q).await
}
async fn get_plan(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    inspect_key(app, "plan", q).await
}
async fn requirements(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    inspect_key(app, "requirements", q).await
}
async fn get_profiles(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    inspect_key(app, "profiles", q).await
}
async fn get_intent(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    inspect_key(app, "intent", q).await
}
async fn layer_status(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    let (ws, data) = app.current.read().await.clone();
    ws.layer_status(&data, q.get("projectId").map(String::as_str))
        .map(Json)
        .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))
}
async fn sync_state(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    let (ws, data) = app.current.read().await.clone();
    ws.sync_state(&data, q.get("projectId").map(String::as_str))
        .map(Json)
        .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))
}
async fn domains(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    inspect_key(app, "domains", q).await
}
async fn functional_chains(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    inspect_key(app, "functional-chains", q).await
}
async fn exit_points(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    inspect_key(app, "exit-points", q).await
}
async fn contract_matches(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    inspect_key(app, "contract-matches", q).await
}
async fn search(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    inspect_key(app, "search", q).await
}
async fn taxonomy(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    inspect_key(app, "taxonomy", q).await
}
async fn graph(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    inspect_key(app, "graph", q).await
}
async fn drift(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    inspect_key(app, "drift", q).await
}

async fn configure_key(app: App, key: &'static str, body: Value) -> Response {
    let guard = try_lock_mutation(&app, "Workspace is busy")?;
    run_blocking("配置更新失败", move || {
        let _guard = guard;
        let (ws, mut facts) = app.current.blocking_read().clone();
        let (next, response) = ws
            .configure(key, body, &facts)
            .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))?;
        if key.starts_with("business-domains/") || key.starts_with("module_plan_") {
            codial_app::workflows::derive_views(Arc::make_mut(&mut facts), &next.config);
        }
        *app.current.blocking_write() = (Arc::new(next), facts);
        app.changes.send_replace(());
        Ok(Json(response))
    })
    .await
}

async fn change_plan(
    State(app): State<App>,
    Path(action): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let op = match action.as_str() {
        "propose" => "module_plan_propose",
        "apply" => "module_plan_apply",
        "cleanup" => "module_plan_cleanup",
        "discard" => "module_plan_discard",
        _ => return Err(ApiError::new(StatusCode::NOT_FOUND, "未知规划操作")),
    };
    configure_key(app, op, body).await
}

async fn change_business_domain(
    State(app): State<App>,
    Path(action): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let op = match action.as_str() {
        "save" => "business-domains/save",
        "delete" => "business-domains/delete",
        "approve" => "business-domains/approve",
        "discard" => "business-domains/discard",
        _ => return Err(ApiError::new(StatusCode::NOT_FOUND, "未知业务域操作")),
    };
    configure_key(app, op, body).await
}

async fn save_profiles(State(app): State<App>, Json(body): Json<Value>) -> Response {
    configure_key(app, "profiles", body).await
}
async fn save_intent(State(app): State<App>, Json(body): Json<Value>) -> Response {
    configure_key(app, "intent", body).await
}

async fn hierarchy_lineage(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    let (ws, data) = app.current.read().await.clone();
    let kind = q.get("kind").map(String::as_str).unwrap_or("unit");
    let id = q.get("id").map(String::as_str).unwrap_or("");
    let lineage =
        codial_app::workflows::workbench_view::resolve_lineage(&data, &ws.config, kind, id);
    Ok(Json(serde_json::to_value(lineage).unwrap_or_default()))
}

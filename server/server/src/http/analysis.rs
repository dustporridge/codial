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
        .route("/api/spec", get(read_spec).post(write_spec))
        .route("/api/spec/finish", post(finish_spec))
        .route("/api/units/{id}", get(detail))
        .route("/api/relations/{id}", get(relations))
        .route("/api/fchains/{id}/units", get(fchain_units))
        .route("/api/modules/{id}/fchains", get(module_fchains))
        .route("/api/module-overview/{id}", get(module_overview))
        .route("/api/domain-view/{id}", get(domain_view))
        .route("/api/context/{id}", get(context_view))
        .route("/api/view/tree", get(view_tree))
        .route("/api/plan", get(get_plan))
        .route("/api/requirements", get(requirements))
        .route("/api/profiles", get(get_profiles).post(save_profiles))
        .route("/api/intent", get(get_intent).post(save_intent))
        .route("/api/workbenches", post(save_workbench))
        .route("/api/business-domains/{action}", post(change_business_domain))
        .route("/api/layer-status", get(layer_status))
        .route("/api/sync-state", get(sync_state))
        .route("/api/classify/dataset", get(classify_dataset))
        .route("/api/classify/routing-preview", get(classify_routing_preview))
        .route("/api/hierarchy/lineage", get(hierarchy_lineage))
        .route("/api/functional-chains", get(functional_chains))
        .route("/api/exit-points", get(exit_points))
        .route("/api/contract-matches", get(contract_matches))
        .route("/api/search", get(search))
        .route("/api/taxonomy", get(taxonomy))
        .route("/api/graph", get(graph))
        .route("/api/drift", get(drift))
}

async fn spec_op(app: App, op: &'static str, body: Value) -> Response {
    let write = op != "read";
    let guard = if write {
        Some(try_lock_mutation(&app, "工作区忙碌中")?)
    } else {
        None
    };
    run_blocking("文档操作失败", move || {
        let _guard = guard;
        let (ws, facts) = app.current.blocking_read().clone();
        let out = crate::spec::handle(&ws, &facts, op, &body)
            .map_err(|e| ApiError::from_anyhow(StatusCode::CONFLICT, e))?;
        if write {
            app.changes.send_replace(());
        }
        Ok(Json(out))
    })
    .await
}
async fn read_spec(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    spec_op(app, "read", json!(q)).await
}
async fn write_spec(State(app): State<App>, Json(body): Json<Value>) -> Response {
    spec_op(app, "write", body).await
}
async fn finish_spec(State(app): State<App>, Json(body): Json<Value>) -> Response {
    spec_op(app, "finish", body).await
}

async fn resource(
    State(app): State<App>,
    Path(key): Path<String>,
    Query(q): Query<Filters>,
) -> Response {
    let (ws, data) = app.current.read().await.clone();
    Ok(Json(match key.as_str() {
        "workbench" if q.contains_key("businessDomainId") => {
            let mut graph = codial_application::workbench::project(&data, &ws.config);
            if let Some(id) = q.get("workbenchId") {
                graph = codial_application::portfolio::boards::select(graph, id)
                    .map_err(|e| ApiError::from_anyhow(StatusCode::NOT_FOUND, e))?;
            }
            codial_application::business_domains::context(
                &graph,
                "business_domain_context",
                &json!({"id":q["businessDomainId"]}),
            )
            .map_err(|e| ApiError::from_anyhow(StatusCode::NOT_FOUND, e))?
        }
        "workbench" => {
            let mut g = codial_application::workbench::project(&data, &ws.config);
            if let Some(id) = q.get("workbenchId") {
                g = codial_application::portfolio::boards::select(g, id)
                    .map_err(|e| ApiError::from_anyhow(StatusCode::NOT_FOUND, e))?;
            }
            crate::spec::progress(&ws, &mut g);
            g
        }
        "facts" if q.get("workbench").is_some_and(|v| v == "1") => {
            let mut facts = data.as_ref().clone();
            facts["workbench"] = codial_application::workbench::project(&data, &ws.config);
            crate::spec::progress(&ws, &mut facts["workbench"]);
            facts["impact"] = super::incremental::latest(&ws);
            facts["projectVersions"] = json!(super::incremental::versions(&data));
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
    codial_application::navigation::module(&facts, view, &id)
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
    ws.workbench_sync_state(&data, q.get("projectId").map(String::as_str), q.get("workbenchId").map(String::as_str))
        .map(Json)
        .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))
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
        if key.starts_with("domains") || key.starts_with("plan/") {
            codial_application::views::derive(Arc::make_mut(&mut facts), &next.config);
        }
        *app.current.blocking_write() = (Arc::new(next), facts);
        app.changes.send_replace(());
        Ok(Json(response))
    })
    .await
}

async fn save_workbench(State(app): State<App>, Json(body): Json<Value>) -> Response {
    configure_key(app, "workbenches", body).await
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

async fn classify_dataset(
    State(app): State<App>,
    Query(q): Query<Filters>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let (_, data) = app.current.read().await.clone();
    let project = q.get("projectId").map(String::as_str).filter(|s| !s.is_empty());
    let labeled_only = q
        .get("labeledOnly")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let format = q.get("format").map(String::as_str).unwrap_or("jsonl");
    if format.eq_ignore_ascii_case("json") {
        let samples = codial_application::classify::extract_classify_samples(
            &data,
            project,
            labeled_only,
        );
        return Json(json!({
            "schemaVersion": codial_domain::analysis::CLASSIFY_SCHEMA_VERSION,
            "count": samples.len(),
            "samples": samples,
        }))
        .into_response();
    }
    match codial_application::classify::export_jsonl(&data, project, labeled_only) {
        Ok(body) => (
            [(
                axum::http::header::CONTENT_TYPE,
                "application/x-ndjson; charset=utf-8",
            )],
            body,
        )
            .into_response(),
        Err(e) => ApiError::from_anyhow(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

async fn classify_routing_preview(
    State(app): State<App>,
    Query(q): Query<Filters>,
) -> Response {
    let (_, data) = app.current.read().await.clone();
    let project = q.get("projectId").map(String::as_str).filter(|s| !s.is_empty());
    let mut cfg = codial_application::classify::RouterConfig::default();
    if let Some(t) = q
        .get("skipThreshold")
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| (0.0..=1.0).contains(v))
    {
        cfg.skip_threshold = t;
    }
    let samples = codial_application::classify::extract_classify_samples(&data, project, false);
    let mut skipped = 0usize;
    let mut model_primary = 0usize;
    let mut model_audit = 0usize;
    for s in &samples {
        let (call_model, is_audit) = codial_application::classify::needs_model_call(
            &s.input.identity.id,
            s.label,
            s.meta.rule_confidence,
            &cfg,
        );
        if !call_model {
            skipped += 1;
        } else if is_audit {
            model_audit += 1;
        } else {
            model_primary += 1;
        }
    }
    let total = samples.len();
    let model_total = model_primary + model_audit;
    let model_ratio = if total == 0 {
        0.0
    } else {
        (model_total as f32 / total as f32 * 1000.0).round() / 1000.0
    };
    Ok(Json(json!({
        "config": cfg,
        "totalUnits": total,
        "skippedByRule": skipped,
        "routedToModel": model_primary,
        "sampledForAudit": model_audit,
        "modelCallRatio": model_ratio,
    })))
}

async fn hierarchy_lineage(State(app): State<App>, Query(q): Query<Filters>) -> Response {
    let (ws, data) = app.current.read().await.clone();
    let kind = q.get("kind").map(String::as_str).unwrap_or("unit");
    let id = q.get("id").map(String::as_str).unwrap_or("");
    let lineage = codial_application::workbench::resolve_lineage(&data, &ws.config, kind, id);
    Ok(Json(serde_json::to_value(lineage).unwrap_or_default()))
}

use super::{run_blocking, try_lock_mutation, ApiError, App, Response};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use codial_application::spec::{self, SpecStore};
use codial_infra::spec::LocalSpecs;
use serde_json::{json, Value};

pub(super) fn router() -> Router<App> {
    Router::new().route("/api/specs", get(query).post(change))
}
async fn query(State(app): State<App>, Query(q): Query<Value>) -> Response {
    operate(app, q, false).await
}
async fn change(State(app): State<App>, Json(body): Json<Value>) -> Response {
    operate(app, body, true).await
}
async fn operate(app: App, body: Value, write: bool) -> Response {
    let guard = if write {
        Some(try_lock_mutation(&app, "工作区忙碌中")?)
    } else {
        None
    };
    run_blocking("Spec 操作失败", move || {
        let _guard = guard;
        let (ws, facts) = app.current.blocking_read().clone();
        let result = (|| -> anyhow::Result<Value> {
            let key = spec::key(&ws);
            anyhow::ensure!(
                !write && body["workspace"].is_null() || body["workspace"] == key,
                "工作区已切换，请重新打开页面"
            );
            let store = if app.read_only {
                let Some(store) = LocalSpecs::read_only(&ws.root)? else {
                    return Ok(
                        json!({"workspace":key,"targets":spec::scopes(&ws,&facts),"list":[]}),
                    );
                };
                store
            } else {
                LocalSpecs::open(&ws.root)?
            };
            if write {
                return spec::command(&store, &spec::scopes(&ws, &facts), body, store.new_id()?);
            }
            if let Some(id) = body["id"].as_str() {
                if let Some(rev) = body["rev"].as_str() {
                    return Ok(json!(store.version(id, rev.parse()?)?));
                }
                return Ok(json!({"record":store.current(id)?,"history":store.history(id)?}));
            }
            if let Some(scope) = body["legacy"].as_str() {
                let scope = serde_json::from_str(scope)?;
                anyhow::ensure!(
                    spec::scopes(&ws, &facts).iter().any(|t| t.scope == scope),
                    "未知范围"
                );
                return Ok(json!(store.legacy(&scope)?));
            }
            Ok(json!({"workspace":key,"targets":spec::scopes(&ws,&facts),"list":store.list()?}))
        })()
        .map_err(|e| ApiError::from_anyhow(StatusCode::CONFLICT, e))?;
        if write {
            app.changes.send_replace(());
        }
        Ok(Json(result))
    })
    .await
}

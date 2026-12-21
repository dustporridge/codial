use super::*;
use anyhow::{ensure, Context};
use codial_application::{
    agent::context::{AcpScope, ScopeTarget},
    knowledge,
};
use codial_domain::spec::Scope;

fn conflict(e: anyhow::Error) -> ApiError {
    ApiError::from_anyhow(StatusCode::CONFLICT, e)
}
pub(super) async fn read(State(app): State<App>, Query(mut q): Query<Value>) -> Response {
    q["scope"] = serde_json::from_str(q["scope"].as_str().unwrap_or_default())
        .map_err(|e| conflict(e.into()))?;
    q["action"] = json!("read");
    process(app, q, None).await
}
pub(super) async fn write(State(app): State<App>, Json(body): Json<Value>) -> Response {
    let generated = if body["action"] == "generate" {
        let Json(payload) = process(app.clone(), body.clone(), None).await?;
        let agent = body["agentId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| conflict(anyhow::anyhow!("请选择 Agent")))?;
        Some(
            generate(
                &app,
                agent,
                &body,
                payload["prompt"].as_str().unwrap_or_default(),
            )
            .await
            .map_err(conflict)?,
        )
    } else {
        None
    };
    process(app, body, generated).await
}
async fn process(app: App, body: Value, generated: Option<String>) -> Response {
    let writing = body["action"] != "read" && (body["action"] != "generate" || generated.is_some());
    let guard = if writing {
        Some(try_lock_mutation(&app, "工作区忙碌中")?)
    } else {
        None
    };
    run_blocking("节点文档操作失败", move || {
        let _guard = guard;
        let read_guard = app.current.blocking_read();
        let (ws, facts) = &*read_guard;
        let result = (|| -> anyhow::Result<Value> {
            ensure!(body["workspace"] == spec::key(&ws), "工作区已切换");
            let scope: Scope = serde_json::from_value(body["scope"].clone())?;
            let target = spec::scopes(ws, facts)
                .into_iter()
                .find(|t| t.scope == scope)
                .context("关联节点已失效")?;
            let store = if writing {
                Some(LocalSpecs::open(&ws.root)?)
            } else {
                LocalSpecs::read_only(&ws.root)?
            };
            let snapshot = knowledge::snapshot(ws, facts, &target);
            let state = LocalSpecs::note_state(&ws.root, store.as_ref(), &target, snapshot)?;
            if body["action"] == "read" {
                return Ok(state);
            }
            if body["action"] == "generate" {
                ensure!(
                    state["proposal"].is_null()
                        && body["base"] == state["base"]
                        && body["stamp"] == state["stamp"],
                    "已有提案或节点已变化，请刷新复核"
                );
                let source = if !body["specId"].is_null() {
                    let r = store
                        .as_ref()
                        .context("未找到 Spec")?
                        .current(body["specId"].as_str().context("无效 Spec")?)?;
                    knowledge::accepted(&r, &scope, &body["revision"])?
                } else {
                    Value::Null
                };
                if generated.is_none() {
                    return Ok(json!({"prompt":knowledge::prompt(&state,&source)?}));
                }
            }
            let store = store.as_ref().context("无法保存文档")?;
            store.update_note(&scope, &state, &body, generated.as_deref())?;
            app.changes.send_replace(());
            LocalSpecs::note_state(&ws.root, Some(store), &target, state["facts"].clone())
        })()
        .map_err(conflict)?;
        Ok(Json(result))
    })
    .await
}

async fn generate(app: &App, agent: &str, body: &Value, prompt: &str) -> anyhow::Result<String> {
    let (ws, facts) = app.current.read().await.clone();
    ensure!(spec::key(&ws) == body["workspace"], "工作区已切换");
    let target = ScopeTarget {
        scope: AcpScope::Workspace,
        profile: Some("spec".into()),
        project_id: None,
        module_id: None,
    };
    let info = app
        .acp
        .create_session(Some(agent), target, &ws, &facts, true, None, None)
        .await?;
    let id = &info.session_id;
    let result = tokio::time::timeout(std::time::Duration::from_secs(120), async {
        let handle = app.acp.get_session(id).await?;
        let mut rx = handle.subscribe();
        handle.send_prompt(prompt.to_owned(), None)?;
        let mut text = String::new();
        loop {
            let event = serde_json::to_value(rx.recv().await?)?;
            match event["type"].as_str() {
                Some("message") => {
                    text.push_str(event["text"].as_str().unwrap_or_default());
                    ensure!(text.len() <= 512 * 1024, "Agent 输出过长");
                }
                Some("error") => anyhow::bail!("{}", event["message"]),
                Some("done") => {
                    ensure!(
                        matches!(
                            event["stopReason"].as_str(),
                            Some("EndTurn" | "end_turn" | "endTurn" | "completed")
                        ),
                        "Agent 未完整返回文档"
                    );
                    return Ok(text);
                }
                _ => {}
            }
        }
    })
    .await;
    app.acp.close_session(id).await;
    result.context("Agent 生成超时")?
}

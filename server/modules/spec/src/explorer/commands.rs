use super::model::*;
use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::collections::BTreeSet;

pub trait SpecStore {
    fn current(&self, id: &str) -> Result<Record>;
    fn list(&self) -> Result<Vec<Value>>;
    fn history(&self, id: &str) -> Result<Vec<Value>>;
    fn commit(&self, r: &Record, previous: Option<&Record>) -> Result<()>;
    fn delete(&self, _id: &str) -> Result<()> {
        anyhow::bail!("当前存储不支持删除 Spec")
    }
}
fn resolve(targets: &[Target], key: &Value) -> Result<Target> {
    let scope: Scope = serde_json::from_value(key.clone())?;
    targets
        .iter()
        .find(|t| t.scope == scope)
        .cloned()
        .context("关联对象已变化，请重新选择")
}
fn resolve_nodes(targets: &[Target], body: &Value) -> Result<Nodes> {
    if let Some(nodes) = body.get("associations") {
        ensure!(
            body.get("owner").is_none() && body.get("impacts").is_none(),
            "不能同时提交两种节点格式"
        );
        let mut associations = Vec::new();
        let mut seen = BTreeSet::new();
        for node in nodes.as_array().context("关联节点必须为数组")? {
            let target = resolve(targets, &node["scope"])?;
            ensure!(
                seen.insert(target.scope.clone()),
                "同一节点只能指定一个角色"
            );
            let role = serde_json::from_value(node["role"].clone())
                .context("节点角色应为 core、collaborator 或 reference")?;
            associations.push(Association { target, role });
        }
        Ok(Nodes::Current { associations })
    } else if body.get("owner").is_some() {
        let owner = resolve(targets, &body["owner"])?;
        let mut seen = BTreeSet::from([owner.scope.clone()]);
        let mut impacts = Vec::new();
        for s in body["impacts"].as_array().context("缺少影响范围")? {
            let target = resolve(targets, s)?;
            if seen.insert(target.scope.clone()) {
                impacts.push(target)
            }
        }
        Ok(Nodes::Legacy { owner, impacts })
    } else {
        ensure!(
            body["action"] == "create" && body.get("impacts").is_none(),
            "请明确提交关联节点"
        );
        Ok(Nodes::Current {
            associations: vec![],
        })
    }
}

pub fn command(
    store: &dyn SpecStore,
    targets: &[Target],
    body: Value,
    new_id: String,
) -> Result<Value> {
    command_inner(store, targets, body, new_id, false)
}

/// Creation through MCP has a narrower contract than an editable local draft.
pub fn agent_draft(
    workspace_key: &str,
    store: &dyn SpecStore,
    targets: &[Target],
    mut body: Value,
    new_id: String,
) -> Result<Value> {
    ensure!(
        body["workspaceKey"] == workspace_key,
        "工作区不匹配，请重新查询 spec_targets"
    );
    ensure!(
        body.as_object().is_some_and(|m| m.keys().all(|k| matches!(
            k.as_str(),
            "workspaceKey" | "title" | "spec" | "execution" | "associations"
        ))),
        "仅允许新建草稿，不能指定操作、状态或已有记录"
    );
    ensure!(
        body["associations"]
            .as_array()
            .is_some_and(|nodes| nodes.iter().any(|n| n["role"] == "core")),
        "请指定至少一个核心节点"
    );
    body["action"] = "create".into();
    command_inner(store, targets, body, new_id, true)
}

/// Update an existing Spec via MCP (for user-requested revisions or `/spec-run` progress/test updates).
/// Agents cannot mark a Spec as `done` or `archived` on behalf of the human user.
pub fn agent_update(store: &dyn SpecStore, body: Value) -> Result<Value> {
    let id = body["specId"]
        .as_str()
        .or_else(|| body["id"].as_str())
        .context("缺少 specId")?;
    let previous = store.current(id)?;
    ensure!(
        previous.stage != Stage::Archived,
        "已归档的 Spec 不可修改，请先重新打开"
    );
    if let Some(rev) = body.get("revision").and_then(Value::as_u64) {
        ensure!(rev == previous.revision, "Spec 版本已变化，请先调用 spec_get 刷新");
    }
    let mut r = previous.clone();
    let mut touched = false;

    if let Some(title) = body.get("title").and_then(Value::as_str) {
        let trimmed = title.trim();
        ensure!(
            !trimmed.is_empty() && trimmed.len() <= 512,
            "请填写标题（最多 512 字节）"
        );
        r.definition.title = trimmed.into();
        touched = true;
    }
    if let Some(spec) = body.get("spec").and_then(Value::as_str) {
        r.definition
            .change_document("spec", Some(spec.to_owned()))
            .map_err(anyhow::Error::msg)?;
        touched = true;
    }
    if let Some(execution) = body.get("execution").and_then(Value::as_str) {
        r.definition
            .change_document("execution", Some(execution.to_owned()))
            .map_err(anyhow::Error::msg)?;
        touched = true;
    }
    if let Some(doc_key) = body.get("supplementId").and_then(Value::as_str) {
        let content = body
            .get("supplementContent")
            .and_then(Value::as_str)
            .context("缺少补充文档正文 supplementContent")?;
        ensure!(
            !document::lookup(doc_key).map_err(anyhow::Error::msg)?.required,
            "基础文档请直接通过 spec 或 execution 字段更新"
        );
        r.definition
            .change_document(doc_key, Some(content.to_owned()))
            .map_err(anyhow::Error::msg)?;
        touched = true;
    }
    if let Some(done_val) = body.get("done") {
        let done: BTreeSet<String> = serde_json::from_value(done_val.clone())
            .context("done 必须为任务编号字符串数组，例如 [\"T1\"]")?;
        r.done = done;
        touched = true;
    }

    r.definition.number_nodes();
    r.sync_checked_tasks();

    let trace = r.trace();
    ensure!(
        trace.errors.is_empty(),
        "文档存在无效编号或引用：{}",
        trace.errors.join("；")
    );

    let total_tasks = trace.rows.iter().filter(|row| row.kind == "T").count();
    let all_tasks_done = total_tasks > 0 && r.done.len() >= total_tasks;
    let tests_all_clear = trace.tests.iter().all(|t| t.status == "pass");

    let start_running = body
        .get("markRunning")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || body.get("done").is_some()
        || !r.done.is_empty();

    if all_tasks_done && tests_all_clear && matches!(r.stage, Stage::Draft | Stage::Running) {
        r.stage = Stage::Done;
        touched = true;
    } else if start_running && r.stage == Stage::Draft {
        r.stage = Stage::Running;
        touched = true;
    }

    ensure!(touched, "请至少提供一项需要更新的内容");

    r.revision += 1;
    r.updated = chrono::Utc::now().timestamp_millis();
    r.action = "agent_update".to_owned();
    store.commit(&r, Some(&previous))?;
    Ok(r.view())
}

fn command_inner(
    store: &dyn SpecStore,
    targets: &[Target],
    body: Value,
    new_id: String,
    agent_create: bool,
) -> Result<Value> {
    let action = body["action"].as_str().context("缺少操作")?;
    ensure!(
        matches!(
            action,
            "create"
                | "save"
                | "associate"
                | "run"
                | "start"
                | "progress"
                | "done"
                | "archive"
                | "reopen"
                | "delete"
                | "document"
                | "removeDocument"
        ),
        "无效操作"
    );
    let previous = if action == "create" {
        None
    } else {
        let r = store.current(body["id"].as_str().context("缺少 ID")?)?;
        ensure!(
            body["revision"] == r.revision,
            "版本已变化，请保留草稿并刷新"
        );
        Some(r)
    };
    if action == "delete" {
        let old = previous.context("Spec 不存在")?;
        store.delete(&old.id)?;
        return Ok(serde_json::json!({"deleted": true, "id": old.id}));
    }
    let now = chrono::Utc::now().timestamp_millis();
    let mut r = if matches!(action, "create" | "save") {
        let title = body["title"].as_str().unwrap_or("").trim();
        ensure!(
            !title.is_empty() && title.len() <= 512,
            "请填写标题（最多 512 字节）"
        );
        let mut definition = Definition {
            supplements: previous
                .as_ref()
                .map(|r| r.definition.supplements.clone())
                .unwrap_or_default(),
            format_version: previous
                .as_ref()
                .map(|r| r.definition.format_version)
                .unwrap_or(4),
            node_keys: previous
                .as_ref()
                .map(|r| r.definition.node_keys.clone())
                .unwrap_or_default(),
            title: title.into(),
            nodes: resolve_nodes(targets, &body)?,
            spec: body["spec"].as_str().context("缺少需求")?.into(),
            execution: body["execution"].as_str().context("缺少计划")?.into(),
        };
        if previous.is_none() {
            if let Some(values) = body.get("supplements") {
                for (k, v) in values.as_object().context("选配文档格式错误")? {
                    ensure!(
                        !document::lookup(k).map_err(anyhow::Error::msg)?.required,
                        "基础文档不能重复"
                    );
                    definition
                        .change_document(k, Some(v.as_str().context("需要正文")?.into()))
                        .map_err(anyhow::Error::msg)?;
                }
            }
        }
        let mut record = Record {
            id: new_id,
            revision: 0,
            updated: now,
            stage: Stage::Draft,
            definition,
            done: Default::default(),
            evidence: Default::default(),
            action: String::new(),
            source: None,
        };
        if let Some(old) = &previous {
            record.id = old.id.clone();
            record.revision = old.revision;
            record.stage = old.stage;
            record.done = old.done.clone();
            record.source = old.source.clone();
        }
        record
    } else {
        previous.clone().context("无效操作")?
    };
    if let Some(old) = &previous {
        if r.definition.node_keys.is_empty() {
            r.definition.node_keys = old
                .definition
                .nodes
                .associations()
                .iter()
                .map(|n| n.target.scope.clone())
                .collect()
        }
    }
    if action == "associate" {
        ensure!(r.stage != Stage::Archived, "已归档的记录不可修改");
        ensure!(body.get("associations").is_some(), "缺少节点列表");
        r.definition.nodes = resolve_nodes(targets, &body)?;
    }
    r.definition.number_nodes();
    if action == "associate" && r.stage != Stage::Draft {
        ensure!(r.trace().errors.is_empty(), "仍有任务引用该节点");
    }
    if action == "progress" {
        if let Some(ev) = body.get("evidence").filter(|v| !v.is_null()) {
            r.evidence = serde_json::from_value(ev.clone())?;
        }
        r.done = serde_json::from_value(body["done"].clone())?;
    }
    if matches!(action, "run" | "start") {
        for t in r.definition.nodes.associations().iter() {
            ensure!(
                targets.iter().any(|x| x.scope == t.target.scope),
                "范围已失效，请重新绑定"
            );
        }
    }
    if matches!(action, "document" | "removeDocument") {
        let key = body["document"].as_str().context("缺少文档类型")?;
        let content = if action == "document" {
            Some(body["content"].as_str().context("缺少正文")?.to_string())
        } else {
            None
        };
        r.definition
            .change_document(key, content)
            .map_err(anyhow::Error::msg)?;
        r.advance(match key {
            "spec" | "execution" => "save",
            _ => "supplement",
        })
        .map_err(anyhow::Error::msg)?;
    } else if !matches!(action, "create" | "associate") {
        r.advance(action).map_err(anyhow::Error::msg)?
    }
    if agent_create {
        let trace = r.trace();
        ensure!(
            trace.errors.is_empty() && trace.gaps.is_empty(),
            "请补全 FR、AC、T、节点引用后重试：{}",
            [trace.errors, trace.gaps].concat().join("；")
        );
        // The local store holds its writer lock throughout lookup and commit.
        for item in store.list()? {
            if item["title"] != r.definition.title || item["stage"].as_str() == Some("archived") {
                continue;
            }
            let saved = store.current(item["id"].as_str().context("缺少 Spec ID")?)?;
            ensure!(
                saved.stage == Stage::Draft && saved.definition == r.definition,
                "同名 Spec 已存在（{}），请先用 spec_get 核对，不能覆盖",
                saved.id
            );
            return Ok(saved.view());
        }
    }
    r.revision += 1;
    r.updated = now;
    r.action = action.to_owned();
    store.commit(&r, previous.as_ref())?;
    Ok(r.view())
}

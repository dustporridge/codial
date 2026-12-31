//! Cross-module Spec & Knowledge collaboration bridge (Workspace + Workbench + Agent + Spec + Knowledge).
use crate::workflows::{workbench_view, Workspace};
use anyhow::{ensure, Context, Result};
use codial_agent::managed::{
    acp_chats::{self, ChatRecord, ChatSummary},
    acp_config,
};
use codial_classifier::query::items;
use codial_shared::{Scope, Target};
use codial_spec::explorer::{
    agent::{self, CollaborationStore, Proposal},
    commands::SpecStore,
    model::Record,
    store::LocalSpecs,
};
use codial_spec::knowledge::notes::LocalKnowledge;
use serde_json::{json, Value};

pub fn key(ws: &Workspace) -> String {
    blake3::hash(ws.root.to_string_lossy().as_bytes()).to_hex()[..24].into()
}

pub fn scopes(ws: &Workspace, facts: &Value) -> Vec<Target> {
    note_scopes(ws, facts)
}

/// 3-tier status document targets: Workspace + Project + Module.
pub fn note_scopes(ws: &Workspace, facts: &Value) -> Vec<Target> {
    let mut targets = vec![Target {
        scope: Scope::Workspace,
        label: ws.name.clone(),
    }];
    for p in &ws.projects {
        targets.push(Target {
            scope: Scope::Project {
                project_id: p.id.0.clone(),
            },
            label: p.name.clone().unwrap_or_else(|| p.id.0.clone()),
        });
    }
    for m in items(&facts["domains"], "domains") {
        if let (Some(pid), Some(id)) = (m["projectId"].as_str(), m["id"].as_str()) {
            targets.push(Target {
                scope: Scope::Module {
                    project_id: pid.into(),
                    module_id: id.into(),
                },
                label: format!("{} · {}", pid, m["name"].as_str().unwrap_or(id)),
            });
        }
    }
    targets
}

fn scope_auto_update_enabled(ws: &Workspace, scope: &Scope) -> bool {
    let cfg = ws.config.status_doc_auto_update();
    match scope {
        Scope::Workspace => cfg.workspace,
        Scope::Project { .. } => cfg.project,
        Scope::Module { .. } => cfg.module,
        Scope::Domain { .. } => false,
    }
}

fn completed_specs_for(ws: &Workspace) -> Vec<Record> {
    let Ok(Some(store)) = LocalSpecs::read_only(&ws.root) else {
        return Vec::new();
    };
    let Ok(list) = store.list() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in list {
        let stage = item["stage"].as_str().unwrap_or_default();
        if !matches!(stage, "done" | "archived") {
            continue;
        }
        if let Some(id) = item["id"].as_str() {
            if let Ok(rec) = store.current(id) {
                out.push(rec);
            }
        }
    }
    out
}

fn note_snapshot(ws: &Workspace, facts: &Value, target: &Target, done_specs: &[Record]) -> Value {
    let mut snap = knowledge::snapshot(ws, facts, target);
    let related: Vec<Value> = done_specs
        .iter()
        .filter(|r| {
            r.definition.nodes.associations().iter().any(|a| {
                a.role != codial_spec::explorer::model::Role::Reference
                    && match (&target.scope, &a.target.scope) {
                        (Scope::Workspace, _) => true,
                        (Scope::Project { project_id }, Scope::Project { project_id: p }) => {
                            project_id == p
                        }
                        (Scope::Project { project_id }, Scope::Module { project_id: p, .. }) => {
                            project_id == p
                        }
                        (
                            Scope::Module {
                                project_id,
                                module_id,
                            },
                            Scope::Module {
                                project_id: p,
                                module_id: m,
                            },
                        ) => project_id == p && module_id == m,
                        (Scope::Domain { domain_id }, Scope::Domain { domain_id: d }) => {
                            domain_id == d
                        }
                        _ => false,
                    }
            })
        })
        .map(|r| {
            json!({
                "id": r.id,
                "title": r.definition.title,
                "stage": r.stage,
                "revision": r.revision,
            })
        })
        .collect();
    if !related.is_empty() {
        snap["completedSpecs"] = json!(related);
    }
    snap
}

fn note_status_label(state: &Value) -> &'static str {
    if state["content"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .is_empty()
    {
        "missing"
    } else if state["factsChanged"] == true {
        "stale"
    } else {
        "clean"
    }
}

pub fn note_nodes_summary(ws: &Workspace, facts: &Value) -> Vec<Value> {
    let targets = note_scopes(ws, facts);
    let kstore = LocalKnowledge::read_only(&ws.root).ok().flatten();
    let done_specs = completed_specs_for(ws);
    targets
        .into_iter()
        .map(|target| {
            let snap = note_snapshot(ws, facts, &target, &done_specs);
            let state = LocalKnowledge::note_state(&ws.root, kstore.as_ref(), &target, snap);
            let (status, path) = match state {
                Ok(s) => (
                    note_status_label(&s),
                    s["path"].as_str().unwrap_or_default().to_owned(),
                ),
                Err(_) => ("missing", String::new()),
            };
            let auto_update = scope_auto_update_enabled(ws, &target.scope);
            json!({
                "scope": target.scope,
                "label": target.label,
                "status": status,
                "path": path,
                "autoUpdate": auto_update,
            })
        })
        .collect()
}

fn parse_flat_note_scope(obj: &Value) -> Result<Option<Scope>> {
    let Some(kind) = obj["kind"].as_str().filter(|s| !s.trim().is_empty()) else {
        return Ok(None);
    };
    let scope = match kind {
        "workspace" => Scope::Workspace,
        "project" => {
            let project_id = obj["projectId"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .context("project 节点缺少 projectId")?
                .to_owned();
            Scope::Project { project_id }
        }
        "module" => {
            let project_id = obj["projectId"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .context("module 节点缺少 projectId")?
                .to_owned();
            let module_id = obj["moduleId"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .context("module 节点缺少 moduleId")?
                .to_owned();
            Scope::Module {
                project_id,
                module_id,
            }
        }
        "domain" => anyhow::bail!(
            "状态文档仅维护工作台(workspace)、工程(project)与模块(module)三层节点，不再为业务域单独维护状态文档"
        ),
        other => anyhow::bail!("未知节点类型: {other}"),
    };
    Ok(Some(scope))
}

pub fn note_sync_state(ws: &Workspace, facts: &Value, args: &Value) -> Result<Value> {
    let filter_scope = parse_flat_note_scope(args)?;
    let include_clean = args["includeClean"].as_bool().unwrap_or(false) || filter_scope.is_some();
    let targets = note_scopes(ws, facts);
    let kstore = LocalKnowledge::read_only(&ws.root)?;
    let done_specs = completed_specs_for(ws);

    let selected: Vec<Target> = if let Some(ref wanted) = filter_scope {
        let found = targets
            .into_iter()
            .find(|t| &t.scope == wanted)
            .context("未找到对应的状态文档节点")?;
        vec![found]
    } else if let Some(pid) = args["projectId"].as_str().filter(|s| !s.trim().is_empty()) {
        targets
            .into_iter()
            .filter(|t| {
                scope_auto_update_enabled(ws, &t.scope)
                    && match &t.scope {
                        Scope::Project { project_id } => project_id == pid,
                        Scope::Module { project_id, .. } => project_id == pid,
                        _ => false,
                    }
            })
            .collect()
    } else {
        targets
            .into_iter()
            .filter(|t| scope_auto_update_enabled(ws, &t.scope))
            .collect()
    };

    let mut missing = 0usize;
    let mut stale = 0usize;
    let mut clean = 0usize;
    let mut nodes = Vec::new();

    for target in selected {
        let snap = note_snapshot(ws, facts, &target, &done_specs);
        let state = LocalKnowledge::note_state(&ws.root, kstore.as_ref(), &target, snap)?;
        let status = note_status_label(&state);
        match status {
            "missing" => missing += 1,
            "stale" => stale += 1,
            _ => clean += 1,
        }
        let mut entry = json!({
            "kind": match &target.scope {
                Scope::Workspace => "workspace",
                Scope::Project { .. } => "project",
                Scope::Domain { .. } => "domain",
                Scope::Module { .. } => "module",
            },
            "scope": target.scope,
            "label": target.label,
            "path": state["path"],
            "status": status,
            "revision": state["revision"],
            "factsChanged": state["factsChanged"],
        });
        if let Scope::Project { project_id } = &target.scope {
            entry["projectId"] = json!(project_id);
        }
        if let Scope::Module {
            project_id,
            module_id,
        } = &target.scope
        {
            entry["projectId"] = json!(project_id);
            entry["moduleId"] = json!(module_id);
        }
        if let Scope::Domain { domain_id } = &target.scope {
            entry["domainId"] = json!(domain_id);
        }
        if status != "clean" || include_clean {
            entry["content"] = state["content"].clone();
            let facts_str = state["facts"].to_string();
            if facts_str.chars().count() <= 10000 {
                entry["facts"] = state["facts"].clone();
            } else {
                entry["factsSummary"] = json!(facts_str.chars().take(10000).collect::<String>());
                entry["factsTruncated"] = json!(true);
            }
        }
        nodes.push(entry);
    }

    Ok(json!({
        "workspaceId": key(ws),
        "autoUpdate": ws.config.status_doc_auto_update(),
        "total": missing + stale + clean,
        "missing": missing,
        "stale": stale,
        "clean": clean,
        "needsSync": (missing + stale) > 0,
        "nodes": nodes,
    }))
}

pub fn note_save(ws: &Workspace, facts: &Value, args: Value) -> Result<Value> {
    let items_list: Vec<Value> = if let Some(arr) = args["items"].as_array() {
        ensure!(!arr.is_empty(), "items 不能为空");
        arr.clone()
    } else {
        vec![args]
    };
    let targets = note_scopes(ws, facts);
    let kstore = LocalKnowledge::open(&ws.root)?;
    let done_specs = completed_specs_for(ws);
    let mut saved = Vec::new();
    for item in items_list {
        let scope = parse_flat_note_scope(&item)?
            .context("缺少节点类型 kind（workspace / project / module）")?;
        let target = targets
            .iter()
            .find(|t| t.scope == scope)
            .context("未找到对应的状态文档节点")?;
        let content = item["content"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .context("状态文档正文 content 不能为空")?;
        let snap = note_snapshot(ws, facts, target, &done_specs);
        let current = LocalKnowledge::note_state(&ws.root, Some(&kstore), target, snap.clone())?;
        let expected_rev = item["revision"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| current["revision"].as_str().unwrap_or_default());
        let updated = kstore.note_write(
            target,
            snap,
            &json!({
                "action": "save",
                "content": content,
                "revision": expected_rev,
            }),
        )?;
        saved.push(json!({
            "scope": target.scope,
            "label": target.label,
            "path": updated["path"],
            "revision": updated["revision"],
            "status": note_status_label(&updated),
        }));
    }
    Ok(json!({
        "savedCount": saved.len(),
        "saved": saved,
    }))
}

pub fn spec_context(ws: &Workspace, facts: &Value, r: &Record) -> Result<Value> {
    let graph = workbench_view::project(facts, &ws.config);
    let mut nodes = Vec::new();
    for assoc in r.definition.nodes.associations().iter() {
        let note = LocalKnowledge::note_state(&ws.root, None, &assoc.target, json!({}))
            .ok()
            .and_then(|v| v["content"].as_str().map(str::to_owned));
        let mut entry = json!({
            "scope": assoc.target.scope,
            "label": assoc.target.label,
            "role": assoc.role,
        });
        if let Some(text) = note.filter(|s| !s.trim().is_empty()) {
            entry["note"] = json!(text.chars().take(1500).collect::<String>());
        }
        nodes.push(entry);
    }
    let d = &r.definition;
    Ok(json!({
        "specId": r.id,
        "title": d.title,
        "stage": r.stage,
        "revision": r.revision,
        "associations": r.definition.nodes.associations(),
        "spec": d.spec.chars().take(7000).collect::<String>(),
        "execution": d.execution.chars().take(5000).collect::<String>(),
        "supplements": d.supplements,
        "trace": r.trace(),
        "nodes": nodes,
        "moduleCount": items(&graph, "modules").len(),
    }))
}

struct WorkflowCollab<'a> {
    ws: &'a Workspace,
    store: &'a LocalSpecs,
}

impl SpecStore for WorkflowCollab<'_> {
    fn current(&self, id: &str) -> Result<Record> {
        self.store.current(id)
    }
    fn list(&self) -> Result<Vec<Value>> {
        self.store.list()
    }
    fn history(&self, id: &str) -> Result<Vec<Value>> {
        self.store.history(id)
    }
    fn commit(&self, r: &Record, previous: Option<&Record>) -> Result<()> {
        self.store.commit(r, previous)
    }
}

impl CollaborationStore for WorkflowCollab<'_> {
    fn allocate_id(&self) -> Result<String> {
        self.store.new_id()
    }
    fn selected(&self, id: &str) -> Result<Option<String>> {
        self.store.active_chat(id)
    }
    fn new_chat(&self, r: &Record, agent: &str) -> Result<String> {
        let cfg = acp_config::load()?
            .agents
            .into_iter()
            .find(|a| a.id == agent && a.enabled)
            .context("请先在 Agent 设置中启用所选 Agent")?;
        let id = format!("spec-{}", self.store.new_id()?);
        let now = acp_chats::now_millis();
        let summary = ChatSummary {
            id: id.clone(),
            title: format!("Spec · {}", r.definition.title),
            agent_id: cfg.id,
            agent_name: cfg.name,
            scope: "workspace".into(),
            profile: None,
            module_id: None,
            project_id: None,
            created_at: now,
            updated_at: now,
            message_count: 0,
            last_preview: String::new(),
            native_session_id: None,
            native_cwd: None,
        };
        acp_chats::save(
            &self.ws.root,
            &ChatRecord {
                summary,
                messages: vec![],
            },
        )?;
        Ok(id)
    }
    fn bind(&self, id: &str, chat: &str) -> Result<()> {
        ensure!(acp_chats::get(&self.ws.root, chat)?.is_some(), "会话不存在");
        self.store.bind_chat_row(id, chat)
    }
    fn resume(&self, id: &str, chat: &str) -> Result<()> {
        ensure!(
            self.store.bound_spec(chat)?.as_deref() == Some(id),
            "会话关联已变化，请刷新"
        );
        self.bind(id, chat)
    }
    fn unlink(&self, id: &str, chat: &str) -> Result<()> {
        self.store.unlink_chat_row(id, chat)
    }
    fn proposal(&self, id: &str) -> Result<Option<Proposal>> {
        self.store.latest_proposal_for(id)
    }
    fn store_proposal(&self, p: &Proposal) -> Result<()> {
        self.store.store_proposal_row(p)
    }
    fn reject(&self, id: &str) -> Result<()> {
        self.store.reject_proposal_row(id)
    }
    fn snapshot(&self, r: &Record) -> Result<Value> {
        let id = &r.id;
        let active = self.store.active_chat(id)?;
        let mut links = vec![];
        for key in self.store.linked_chats_for(id)? {
            let summary = acp_chats::get(&self.ws.root, &key)?.map(|c| c.summary);
            links.push(json!({"id": key, "summary": summary}));
        }
        let chat = match &active {
            Some(c) => acp_chats::get(&self.ws.root, c)?,
            None => None,
        };
        let p = self.proposal(id)?;
        Ok(json!({
            "record": r.view(),
            "chat": chat,
            "active": active,
            "links": links,
            "proposal": p,
            "history": self.history(id)?,
        }))
    }
}

pub fn collaborate(
    ws: &Workspace,
    store: &LocalSpecs,
    body: &Value,
    targets: &[Target],
) -> Result<Value> {
    let collab = WorkflowCollab { ws, store };
    agent::collaborate(&collab, body, targets)
}

use super::{knowledge, spec_bridge as spec};
use codial_spec::explorer::commands;
use std::path::Path;

pub fn operate(
    ws: &Workspace,
    facts: &Value,
    body: Value,
    write: bool,
    linked: bool,
    read_only: bool,
) -> Result<Value> {
    ensure!(!write || !read_only, "只读工作区");
    let key = spec::key(ws);
    anyhow::ensure!(
        !write && body["workspace"].is_null() || body["workspace"] == key,
        "工作区已切换，请重新打开页面"
    );
    let store = if read_only {
        let Some(store) = LocalSpecs::read_only(&ws.root)? else {
            return Ok(
                json!({"workspace":key,"documentTypes":codial_spec::explorer::model::document::TYPES,"targets":spec::scopes(ws,facts),"noteNodes":note_nodes_summary(ws,facts),"list":[]}),
            );
        };
        store
    } else {
        LocalSpecs::open(&ws.root)?
    };
    if linked {
        let targets = if matches!(body["action"].as_str(), Some("confirm" | "start")) {
            spec::scopes(ws, facts)
        } else {
            Vec::new()
        };
        return spec::collaborate(ws, &store, &body, &targets);
    }
    if write {
        return commands::command(&store, &spec::scopes(ws, facts), body, store.new_id()?);
    }
    if let Some(id) = body["id"].as_str() {
        if let Some(rev) = body["rev"].as_str() {
            return Ok(store.version(id, rev.parse()?)?.view());
        }
        let record = store.current(id)?;
        let targets = scopes(ws, facts);
        let missing = record
            .definition
            .nodes
            .associations()
            .iter()
            .filter(|node| !targets.iter().any(|t| t.scope == node.target.scope))
            .map(|node| node.target.scope.clone())
            .collect::<Vec<_>>();
        return Ok(
            json!({"record":record.view(),"history":store.history(id)?,"invalidScopes":missing}),
        );
    }
    Ok(
        json!({"workspace":key,"documentTypes":codial_spec::explorer::model::document::TYPES,"targets":spec::scopes(ws,facts),"noteNodes":note_nodes_summary(ws,facts),"list":store.list()?}),
    )
}
pub fn note(
    ws: &Workspace,
    facts: &Value,
    body: Value,
    generated: Option<String>,
    writing: bool,
) -> Result<Value> {
    ensure!(body["workspace"] == spec::key(ws), "工作区已切换");
    let scope: Scope = serde_json::from_value(body["scope"].clone())?;
    let target = spec::scopes(ws, facts)
        .into_iter()
        .find(|t| t.scope == scope)
        .context("关联节点已失效")?;
    let kstore = if writing {
        Some(LocalKnowledge::open(&ws.root)?)
    } else {
        LocalKnowledge::read_only(&ws.root)?
    };
    let done_specs = completed_specs_for(ws);
    let snapshot = note_snapshot(ws, facts, &target, &done_specs);
    let mut state = LocalKnowledge::note_state(&ws.root, kstore.as_ref(), &target, snapshot)?;
    state["status"] = json!(note_status_label(&state));
    if body["action"] == "read" {
        return Ok(state);
    }
    if body["action"] == "generate" {
        ensure!(
            state["proposal"].is_null()
                && body["base"] == state["revision"]
                && body["stamp"] == state["factStamp"],
            "已有提案或节点已变化，请刷新复核"
        );
        let source = if !body["specId"].is_null() {
            let sstore = LocalSpecs::read_only(&ws.root)?.context("未找到 Spec")?;
            let r = sstore.current(body["specId"].as_str().context("无效 Spec")?)?;
            codial_spec::knowledge::proposals::accepted(&r, &scope, &body["revision"])?
        } else {
            Value::Null
        };
        if generated.is_none() {
            return Ok(
                json!({"prompt":codial_spec::knowledge::proposals::prompt(&state,&source)?}),
            );
        }
    }
    let kstore = kstore.as_ref().context("无法保存文档")?;
    let mut write_body = body.clone();
    if let Some(gen_text) = generated {
        write_body["action"] = json!("propose");
        write_body["content"] = json!(gen_text);
    }
    let updated = kstore.note_write(&target, state["facts"].clone(), &write_body)?;

    Ok(updated)
}
fn normalize_agent_draft_args(mut args: Value) -> Value {
    if let Some(obj) = args.as_object_mut() {
        if let Some(ws_id) = obj.remove("workspaceId") {
            obj.entry("workspaceKey".to_owned()).or_insert(ws_id);
        }
        if let Some(assocs) = obj.get_mut("associations").and_then(Value::as_array_mut) {
            for item in assocs.iter_mut() {
                let Some(map) = item.as_object_mut() else {
                    continue;
                };
                if map.contains_key("scope") {
                    continue;
                }
                if let Some(target) = map.remove("target") {
                    map.insert("scope".to_owned(), target);
                    continue;
                }
                if let Some(kind) = map.remove("kind") {
                    let mut scope = serde_json::Map::new();
                    scope.insert("kind".to_owned(), kind);
                    for id_key in ["projectId", "domainId", "moduleId"] {
                        if let Some(val) = map.remove(id_key) {
                            scope.insert(id_key.to_owned(), val);
                        }
                    }
                    map.insert("scope".to_owned(), Value::Object(scope));
                }
            }
        }
    }
    args
}

pub fn create_draft(ws: &Workspace, args: Value) -> Result<Value> {
    let targets = spec::scopes(ws, &ws.load()?);
    let store = LocalSpecs::open(&ws.root)?;
    let normalized = normalize_agent_draft_args(args);
    let r = commands::agent_draft(
        &spec::key(ws),
        &store,
        &targets,
        normalized,
        store.new_id()?,
    )?;
    Ok(r)
}

pub fn update_draft(ws: &Workspace, args: Value) -> Result<Value> {
    let store = LocalSpecs::open(&ws.root)?;
    commands::agent_update(&store, args)
}
pub fn current(root: &Path, id: &str) -> Result<Record> {
    LocalSpecs::read_only(root)?
        .context("未找到 Spec 管理库")?
        .current(id)
}
pub fn linked_record(
    root: &Path,
    spec_id: &str,
    chat_id: &str,
    revision: Option<u64>,
) -> Result<Record> {
    let store = LocalSpecs::read_only(root)?.ok_or_else(|| anyhow::anyhow!("未找到 Spec"))?;
    anyhow::ensure!(
        store.active_chat(spec_id)?.as_deref() == Some(chat_id),
        "当前会话未关联此 Spec"
    );
    let record = store.current(spec_id)?;
    anyhow::ensure!(
        Some(record.revision) == revision,
        "Spec 已更新，请刷新后再发送"
    );
    Ok(record)
}
pub fn attach_chat_links(root: &Path, chats: &mut Value) -> Result<()> {
    if let Some(store) = LocalSpecs::read_only(root)? {
        let links = store.chat_specs()?;
        for row in chats.as_array_mut().into_iter().flatten() {
            if let Some(id) = row["id"].as_str().and_then(|id| links.get(id)) {
                row["specId"] = json!(id);
            }
        }
    }
    Ok(())
}
pub fn chat_bound(root: &Path, id: &str) -> Result<bool> {
    let Some(store) = LocalSpecs::read_only(root)? else {
        return Ok(false);
    };
    Ok(store.bound_spec(id)?.is_some())
}

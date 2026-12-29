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
    for d in items(
        &workbench_view::project(facts, &ws.config),
        "businessDomains",
    ) {
        if let Some(id) = d["id"].as_str() {
            targets.push(Target {
                scope: Scope::Domain {
                    domain_id: id.into(),
                },
                label: d["name"].as_str().unwrap_or(id).into(),
            });
        }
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
        "domainCount": items(&graph, "businessDomains").len(),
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
                json!({"workspace":key,"documentTypes":codial_spec::explorer::model::document::TYPES,"targets":spec::scopes(ws,facts),"list":[]}),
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
        json!({"workspace":key,"documentTypes":codial_spec::explorer::model::document::TYPES,"targets":spec::scopes(ws,facts),"list":store.list()?}),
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
    let snapshot = knowledge::snapshot(ws, facts, &target);
    let state = LocalKnowledge::note_state(&ws.root, kstore.as_ref(), &target, snapshot)?;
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

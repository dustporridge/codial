//! Cross-module Spec & Knowledge collaboration bridge (Workspace + Workbench + Agent + Spec + Knowledge).
use crate::runtime::{workbench_view, Workspace};
use anyhow::{ensure, Context, Result};
use codial_agent::managed::{
    acp_chats::{self, ChatRecord, ChatSummary},
    acp_config,
};
use codial_analysis::query::items;
use codial_foundation::{Scope, Target};
use codial_knowledge::notes::LocalKnowledge;
use codial_spec::explorer::{
    agent::{self, CollaborationStore, Proposal},
    commands::SpecStore,
    model::Record,
    store::LocalSpecs,
};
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

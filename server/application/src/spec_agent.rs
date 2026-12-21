//! Policies shared by the native workspace, ACP context and read-only MCP.
use crate::{query::items, workbench, Workspace};
use anyhow::{ensure, Context, Result};
use codial_domain::spec::{Record, Scope, Stage};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub id: String,
    pub spec_id: String,
    pub revision: u64,
    pub chat_id: String,
    pub document: String,
    pub section: Option<String>,
    pub replacement: String,
}
impl Proposal {
    pub fn preview(&self, record: &Record) -> Result<String> {
        ensure!(
            self.spec_id == record.id && self.revision == record.revision,
            "提案基于旧版本，请重新生成"
        );
        ensure!(
            matches!(record.stage, Stage::Draft | Stage::Confirmed)
                && (self.document != "execution" || record.stage == Stage::Confirmed),
            "开发文档请先确认需求，执行阶段不能提案"
        );
        let before = record
            .definition
            .body(&self.document)
            .context("请先添加对应文档")?;
        ensure!(!self.replacement.trim().is_empty(), "提案不能为空");
        let after = if let Some(part) = &self.section {
            ensure!(
                !part.is_empty() && before.matches(part).count() == 1,
                "原文段落已变化或不唯一"
            );
            before.replacen(part, &self.replacement, 1)
        } else {
            self.replacement.clone()
        };
        ensure!(after.len() <= 500 * 1024, "提案过长");
        ensure!(&after != before, "提案与现有文档相同");
        Ok(after)
    }
    pub fn apply(&self, old: &Record) -> Result<Record> {
        let mut next = old.clone();
        let changed = self.preview(old)?;
        next.definition
            .change_document(&self.document, Some(changed))
            .map_err(anyhow::Error::msg)?;
        let op = match self.document.as_str() {
            "spec" => "save",
            "execution" => "plan",
            _ => "supplement",
        };
        next.advance(op).map_err(anyhow::Error::msg)?;
        next.action = format!("proposal:{}:{}", self.document, self.id);
        next.revision += 1;
        next.updated = chrono::Utc::now().timestamp_millis();
        Ok(next)
    }
}

fn excerpt(s: &str, n: usize) -> String {
    let mut out = s.chars().take(n).collect::<String>();
    if out.len() < s.len() {
        out.push_str("…[已截断]")
    }
    out
}
pub fn context(
    ws: &Workspace,
    facts: &Value,
    r: &Record,
    mut read: impl FnMut(&Scope) -> Option<String>,
) -> Result<Value> {
    let graph = workbench::project(facts, &ws.config);
    let mut selected = Vec::new();
    let mut board_projects = std::collections::BTreeSet::new();
    let mut profiles = vec![];
    let associations = r.definition.nodes.associations();
    for node in associations.iter() {
        let t = &node.target;
        match &t.scope {
            Scope::Workbench { workbench_id } => {
                let b = items(&graph, "workbenches")
                    .iter()
                    .find(|b| b["id"] == *workbench_id)
                    .context("工作台已失效，请重新绑定")?;
                board_projects.extend(items(b, "projectIds").iter().filter_map(Value::as_str));
            }
            Scope::Project { project_id } => ensure!(
                ws.projects.iter().any(|p| p.id.0 == *project_id),
                "工程已失效，请重新绑定"
            ),
            Scope::Module {
                project_id,
                module_id,
            } => ensure!(
                items(&graph, "modules")
                    .iter()
                    .any(|m| m["projectId"] == *project_id && m["id"] == *module_id),
                "模块已失效，请重新绑定"
            ),
            _ => {}
        }
        selected.push(t.scope.clone());
        if let Scope::Domain { domain_id } = &t.scope {
            if let Some(id) = items(&graph, "workbenches")
                .iter()
                .find(|b| items(b, "domainIds").iter().any(|d| d == domain_id))
                .and_then(|b| b["id"].as_str())
            {
                selected.push(Scope::Workbench {
                    workbench_id: id.into(),
                });
            }
            let domain = items(&graph, "businessDomains")
                .iter()
                .find(|d| d["id"] == *domain_id)
                .context("业务域已失效，请先重新绑定")?;
            profiles.push(json!({"name":domain["name"],"summary":domain["summary"],"members":domain["members"]}));
            for m in items(domain, "members") {
                if let (Some(pid), Some(mid)) = (m["projectId"].as_str(), m["moduleId"].as_str()) {
                    selected.push(Scope::Module {
                        project_id: pid.into(),
                        module_id: mid.into(),
                    })
                }
            }
        }
    }
    let mut visited = std::collections::BTreeSet::new();
    let mut scopes = vec![];
    for s in selected {
        if let Scope::Module { project_id, .. } = &s {
            let p = Scope::Project {
                project_id: project_id.clone(),
            };
            if visited.insert(p.clone()) {
                scopes.push(p)
            }
        }
        if visited.insert(s.clone()) {
            scopes.push(s)
        }
    }
    let mut docs = vec![];
    for s in scopes.iter().take(16) {
        let summary = read(s).map(|text| excerpt(&text, 650));
        docs.push(json!({"scope":s,"note":summary}));
    }
    let selected_modules: std::collections::BTreeSet<_> = scopes
        .iter()
        .filter_map(|s| match s {
            Scope::Module {
                project_id,
                module_id,
            } => Some((project_id.as_str(), module_id.as_str())),
            _ => None,
        })
        .collect();
    let mut modules = vec![];
    for m in items(&graph, "modules") {
        let matched = m["projectId"]
            .as_str()
            .is_some_and(|p| board_projects.contains(p))
            || selected_modules.contains(&(
                m["projectId"].as_str().unwrap_or(""),
                m["id"].as_str().unwrap_or(""),
            ))
            || associations.iter().any(|t| match &t.target.scope {
                Scope::Project { project_id } => m["projectId"] == *project_id,
                Scope::Workspace => true,
                _ => false,
            });
        if matched {
            modules.push(json!({"project":m["projectId"],"name":m["name"],"summary":m["summary"],"features":items(m,"features").iter().take(10).collect::<Vec<_>>() }))
        }
    }
    let d = &r.definition;
    Ok(
        json!({"specId":r.id,"revision":r.revision,"stage":r.stage,"title":d.title,"associations":associations,"spec":excerpt(&d.spec,7000),"execution":excerpt(&d.execution,5000),
 "supplements":d.supplements.iter().map(|(k,v)|(k,excerpt(v,1400))).collect::<std::collections::BTreeMap<_,_>>(),"trace":excerpt(&json!(r.trace()).to_string(),3000),"knowledge":docs,"omittedScopes":scopes.len().saturating_sub(16),
 "domains":excerpt(&json!(profiles).to_string(),2500),"modules":excerpt(&json!(modules).to_string(),6000)}),
    )
}

pub trait CollaborationStore: crate::spec::SpecStore {
    fn allocate_id(&self) -> Result<String>;
    fn selected(&self, id: &str) -> Result<Option<String>>;
    fn new_chat(&self, r: &Record, agent: &str) -> Result<String>;
    fn bind(&self, id: &str, chat: &str) -> Result<()>;
    fn resume(&self, id: &str, chat: &str) -> Result<()>;
    fn unlink(&self, id: &str, chat: &str) -> Result<()>;
    fn proposal(&self, id: &str) -> Result<Option<Proposal>>;
    fn store_proposal(&self, p: &Proposal) -> Result<()>;
    fn reject(&self, id: &str) -> Result<()>;
    fn snapshot(&self, r: &Record) -> Result<Value>;
}
pub fn collaborate(
    store: &impl CollaborationStore,
    body: &Value,
    targets: &[codial_domain::spec::Target],
) -> Result<Value> {
    let id = body["id"].as_str().context("缺少 Spec ID")?;
    let mut r = store.current(id)?;
    let action = body["action"].as_str().context("缺少动作")?;
    let cid = body["chatId"].as_str().unwrap_or("");
    if action != "load" {
        ensure!(
            body["revision"] == r.revision,
            "Spec 已更新，请刷新后重新操作"
        )
    }
    match action {
        "load" => {}
        "confirm" | "start" => {
            ensure!(store.proposal(id)?.is_none(), "请先处理待审提案");
            let mut request = body.clone();
            request["action"] = json!(action);
            crate::spec::command(store, targets, request, String::new())?;
            r = store.current(id)?;
        }
        "bind" => {
            ensure!(
                !matches!(r.stage, Stage::Archived | Stage::Cancelled),
                "归档或已取消的 Spec 不接受新会话"
            );
            if cid.is_empty() {
                let new = store.new_chat(&r, body["agentId"].as_str().context("请选择 Agent")?)?;
                store.bind(id, &new)?;
            } else {
                store.bind(id, cid)?;
            }
        }
        "resume" => store.resume(id, cid)?,
        "unlink" => store.unlink(id, cid)?,
        "propose" => {
            ensure!(
                store.selected(id)?.as_deref() == Some(cid),
                "关联会话已变化"
            );
            let p = Proposal {
                id: store.allocate_id()?,
                spec_id: id.into(),
                revision: r.revision,
                chat_id: cid.into(),
                document: body["document"].as_str().context("缺少文档类型")?.into(),
                section: body["section"].as_str().map(str::to_string),
                replacement: body["replacement"]
                    .as_str()
                    .context("缺少提案正文")?
                    .to_string(),
            };
            p.preview(&r)?;
            ensure!(store.proposal(id)?.is_none(), "请先处理已有提案");
            store.store_proposal(&p)?;
        }
        "adopt" | "reject" => {
            let p = store.proposal(id)?.context("提案不存在")?;
            ensure!(body["proposalId"] == p.id, "提案已变化");
            if action == "adopt" {
                let next = p.apply(&r)?;
                store.commit(&next, Some(&r))?;
                r = next;
            } else {
                store.reject(&p.id)?;
            }
        }
        _ => anyhow::bail!("未知协作动作"),
    }
    store.snapshot(&r)
}

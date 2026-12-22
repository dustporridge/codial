//! Policies shared by the native workspace, ACP context and read-only MCP.

use super::model::{Record, Stage};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};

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

pub trait CollaborationStore: super::commands::SpecStore {
    fn allocate_id(&self) -> Result<String>;
    fn selected(&self, id: &str) -> Result<Option<String>>;
    fn new_chat(&self, r: &Record, agent: &str) -> Result<String>;
    fn bind(&self, id: &str, chat: &str) -> Result<()>;
    fn resume(&self, id: &str, chat: &str) -> Result<()>;
    fn unlink(&self, id: &str, chat: &str) -> Result<()>;
    fn proposal(&self, id: &str) -> Result<Option<Proposal>>;
    fn store_proposal(&self, p: &Proposal) -> Result<()>;
    fn reject(&self, id: &str) -> Result<()>;
    fn snapshot(&self, r: &Record) -> Result<serde_json::Value>;
}

pub fn collaborate(
    store: &impl CollaborationStore,
    body: &serde_json::Value,
    targets: &[codial_foundation::Target],
) -> Result<serde_json::Value> {
    let id = body["id"].as_str().context("缺少 Spec ID")?;
    let mut r = store.current(id)?;
    let action = body["action"].as_str().context("缺少动作")?;
    let cid = body["chatId"].as_str().unwrap_or("");
    if action != "load" {
        ensure!(
            body["revision"] == r.revision,
            "Spec 已更新，请刷新后重新操作"
        );
    }
    match action {
        "load" => {}
        "confirm" | "start" => {
            ensure!(store.proposal(id)?.is_none(), "请先处理待审提案");
            let mut request = body.clone();
            request["action"] = serde_json::json!(action);
            super::commands::command(store, targets, request, String::new())?;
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

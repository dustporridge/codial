use super::*;
use crate::{
    acp_chats::{self, ChatRecord, ChatSummary},
    acp_config,
};
use codial_application::{
    spec_agent::{self, Proposal},
    Workspace,
};
use rusqlite::OptionalExtension;

impl LocalSpecs {
    pub fn spec_context(&self, ws: &Workspace, facts: &Value, r: &Record) -> Result<Value> {
        spec_agent::context(ws, facts, r, |scope| {
            let path = match scope {
                Scope::Workspace => legacy::path(&self.root, "", "", "project"),
                Scope::Project { project_id } => {
                    legacy::path(&self.root, project_id, "", "engineering")
                }
                Scope::Domain { domain_id } => legacy::domain_path(&self.root, domain_id, "domain"),
                Scope::Module {
                    project_id,
                    module_id,
                } => legacy::path(&self.root, project_id, module_id, "module"),
            }
            .ok()?;
            read(&path).ok().flatten()
        })
    }

    fn has_links(&self) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='spec_links')",
            [],
            |r| r.get::<_, bool>(0),
        )?)
    }
    pub fn chat_specs(&self) -> Result<std::collections::HashMap<String, String>> {
        if !self.has_links()? {
            return Ok(Default::default());
        }
        let mut q = self.db.prepare("SELECT chat,spec FROM spec_links")?;
        let pairs = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(pairs.collect::<rusqlite::Result<_>>()?)
    }
    pub fn bound_spec(&self, chat: &str) -> Result<Option<String>> {
        if !self.has_links()? {
            return Ok(None);
        }
        Ok(self
            .db
            .query_row("SELECT spec FROM spec_links WHERE chat=?", [chat], |r| {
                r.get(0)
            })
            .optional()?)
    }
    pub fn active_chat(&self, id: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT chat FROM spec_links WHERE spec=? AND active=1",
                [id],
                |r| r.get(0),
            )
            .optional()?)
    }
}
impl codial_application::spec_agent::CollaborationStore for LocalSpecs {
    fn allocate_id(&self) -> Result<String> {
        self.new_id()
    }
    fn selected(&self, id: &str) -> Result<Option<String>> {
        self.active_chat(id)
    }
    fn store_proposal(&self, p: &Proposal) -> Result<()> {
        self.db.execute(
            "INSERT INTO proposals VALUES (?,?,?,?,?)",
            params![
                p.id,
                p.spec_id,
                p.revision,
                p.chat_id,
                serde_json::to_string(p)?
            ],
        )?;
        Ok(())
    }
    fn reject(&self, id: &str) -> Result<()> {
        self.db.execute("DELETE FROM proposals WHERE id=?", [id])?;
        Ok(())
    }
    fn resume(&self, id: &str, chat: &str) -> Result<()> {
        ensure!(
            self.bound_spec(chat)?.as_deref() == Some(id),
            "会话关联已变化，请刷新"
        );
        self.bind(id, chat)
    }
    fn bind(&self, id: &str, chat: &str) -> Result<()> {
        ensure!(acp_chats::get(&self.root, chat)?.is_some(), "会话不存在");
        ensure!(
            self.bound_spec(chat)?.is_none_or(|s| s == id),
            "会话已关联其他 Spec，请先解除原关联"
        );
        let tx = self.db.unchecked_transaction()?;
        tx.execute("UPDATE spec_links SET active=0 WHERE spec=?", [id])?;
        tx.execute(
            "INSERT INTO spec_links VALUES (?,?,1) ON CONFLICT(chat) DO UPDATE SET active=1",
            params![chat, id],
        )?;
        tx.commit()?;
        Ok(())
    }
    fn unlink(&self, id: &str, chat: &str) -> Result<()> {
        ensure!(
            self.db.execute(
                "DELETE FROM spec_links WHERE spec=? AND chat=?",
                params![id, chat]
            )? == 1,
            "会话关联已变化"
        );
        Ok(())
    }
    fn new_chat(&self, r: &Record, agent: &str) -> Result<String> {
        let cfg = acp_config::load()?
            .agents
            .into_iter()
            .find(|a| a.id == agent && a.enabled)
            .context("请先在 Agent 设置中启用所选 Agent")?;
        let id = format!("spec-{}", self.new_id()?);
        let now = acp_chats::now_millis();
        let summary = ChatSummary {
            id: id.clone(),
            title: format!("Spec · {}", r.definition.title),
            agent_id: cfg.id,
            agent_name: cfg.name,
            scope: "workspace".into(),
            module_id: None,
            project_id: None,
            created_at: now,
            updated_at: now,
            message_count: 0,
            last_preview: String::new(),
        };
        acp_chats::save(
            &self.root,
            &ChatRecord {
                summary,
                messages: vec![],
            },
        )?;
        Ok(id)
    }
    fn proposal(&self, id: &str) -> Result<Option<Proposal>> {
        let raw: Option<String> = self
            .db
            .query_row(
                "SELECT payload FROM proposals WHERE spec=? ORDER BY rowid DESC LIMIT 1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?)
    }
    fn snapshot(&self, r: &Record) -> Result<Value> {
        let id = &r.id;
        let active = self.active_chat(id)?;
        let mut links = vec![];
        let mut q = self
            .db
            .prepare("SELECT chat FROM spec_links WHERE spec=? ORDER BY rowid DESC")?;
        for row in q.query_map([id], |r| r.get::<_, String>(0))? {
            let key = row?;
            let summary = acp_chats::get(&self.root, &key)?.map(|c| c.summary);
            links.push(json!({"id":key,"summary":summary}));
        }
        let chat = match &active {
            Some(c) => acp_chats::get(&self.root, c)?,
            None => None,
        };
        let p = self.proposal(id)?;
        Ok(
            json!({"record":r,"chat":chat,"active":active,"links":links,"proposal":p,"history":self.history(id)?}),
        )
    }
}

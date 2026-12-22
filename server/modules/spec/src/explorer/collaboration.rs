//! Pure SQLite spec-link and proposal storage for `LocalSpecs`.
//! Chat creation & workspace context assembly live in `codial-workflows`.
use super::agent::Proposal;
use super::store::LocalSpecs;
use anyhow::{ensure, Result};
use codial_foundation::sqlite::rusqlite::{params, OptionalExtension};

impl LocalSpecs {
    fn has_links(&self) -> Result<bool> {
        Ok(self.db_conn().query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='spec_links')",
            [],
            |r| r.get::<_, bool>(0),
        )?)
    }

    pub fn chat_specs(&self) -> Result<std::collections::HashMap<String, String>> {
        if !self.has_links()? {
            return Ok(Default::default());
        }
        let mut q = self.db_conn().prepare("SELECT chat,spec FROM spec_links")?;
        let pairs = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(pairs.collect::<codial_foundation::sqlite::rusqlite::Result<_>>()?)
    }

    pub fn bound_spec(&self, chat: &str) -> Result<Option<String>> {
        if !self.has_links()? {
            return Ok(None);
        }
        Ok(self
            .db_conn()
            .query_row("SELECT spec FROM spec_links WHERE chat=?", [chat], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn active_chat(&self, id: &str) -> Result<Option<String>> {
        Ok(self
            .db_conn()
            .query_row(
                "SELECT chat FROM spec_links WHERE spec=? AND active=1",
                [id],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn store_proposal_row(&self, p: &Proposal) -> Result<()> {
        self.db_conn().execute(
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

    pub fn reject_proposal_row(&self, id: &str) -> Result<()> {
        self.db_conn()
            .execute("DELETE FROM proposals WHERE id=?", [id])?;
        Ok(())
    }

    pub fn bind_chat_row(&self, id: &str, chat: &str) -> Result<()> {
        ensure!(
            self.bound_spec(chat)?.is_none_or(|s| s == id),
            "会话已关联其他 Spec，请先解除原关联"
        );
        let tx = self.db_conn().unchecked_transaction()?;
        tx.execute("UPDATE spec_links SET active=0 WHERE spec=?", [id])?;
        tx.execute(
            "INSERT INTO spec_links VALUES (?,?,1) ON CONFLICT(chat) DO UPDATE SET active=1",
            params![chat, id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn unlink_chat_row(&self, id: &str, chat: &str) -> Result<()> {
        ensure!(
            self.db_conn().execute(
                "DELETE FROM spec_links WHERE spec=? AND chat=?",
                params![id, chat]
            )? == 1,
            "会话关联已变化"
        );
        Ok(())
    }

    pub fn latest_proposal_for(&self, id: &str) -> Result<Option<Proposal>> {
        let raw: Option<String> = self
            .db_conn()
            .query_row(
                "SELECT payload FROM proposals WHERE spec=? ORDER BY rowid DESC LIMIT 1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?)
    }

    pub fn linked_chats_for(&self, id: &str) -> Result<Vec<String>> {
        if !self.has_links()? {
            return Ok(Vec::new());
        }
        let mut q = self
            .db_conn()
            .prepare("SELECT chat FROM spec_links WHERE spec=? ORDER BY rowid DESC")?;
        let rows = q.query_map([id], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<codial_foundation::sqlite::rusqlite::Result<_>>()?)
    }
}

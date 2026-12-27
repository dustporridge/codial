//! Durable receipts. The OS releases a chat lock on process exit; a stale
//! dispatch is never replayed on the strength of a missing terminal event.
use super::acp_chats::{now_millis, writer};
use anyhow::{ensure, Result};
use codial_shared::sqlite::rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{
    fs::File,
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub request_id: String,
    pub chat_id: String,
    pub state: String,
    #[serde(skip)]
    digest: String,
}
fn valid(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}
fn lock(root: &Path, id: &str) -> Result<Option<File>> {
    ensure!(valid(id), "invalid chat id");
    let dir = codial_shared::sqlite::state_path(root)
        .parent()
        .unwrap()
        .join("turn-locks");
    std::fs::create_dir_all(&dir)?;
    let f = File::options()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(dir.join(format!("chat-{id}.lock")))?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(e) => Err(e.into()),
    }
}
fn read(db: &Connection, id: &str) -> Result<Option<Receipt>> {
    Ok(db
        .query_row(
            "SELECT chat_id,state,digest FROM agent_turns WHERE request_id=?1",
            [id],
            |r| {
                Ok(Receipt {
                    request_id: id.into(),
                    chat_id: r.get(0)?,
                    state: r.get(1)?,
                    digest: r.get(2)?,
                })
            },
        )
        .optional()?)
}
fn recover(db: &Connection, chat: &str) -> Result<()> {
    db.execute("UPDATE agent_turns SET state=CASE WHEN state='preparing' THEN 'notExecuted' ELSE 'outcomeUnknown' END, updated_at=?2 WHERE chat_id=?1 AND state IN ('preparing','dispatching')",params![chat,now_millis()])?;
    Ok(())
}
pub fn status(root: &Path, id: &str) -> Result<Option<Receipt>> {
    ensure!(valid(id), "invalid requestId");
    let db = writer(root)?;
    let Some(r) = read(&db, id)? else {
        return Ok(None);
    };
    if matches!(r.state.as_str(), "preparing" | "dispatching") {
        if let Some(_lease) = lock(root, &r.chat_id)? {
            recover(&db, &r.chat_id)?;
            return read(&db, id);
        }
    }
    Ok(Some(r))
}
pub(crate) struct ChatStore<'a> {
    pub root: &'a Path,
    pub chat: &'a str,
}
impl crate::application::TurnStore for ChatStore<'_> {
    type Lease = Turn;
    type Existing = Receipt;
    fn lookup(&self, id: &str, digest: &str) -> Result<Option<Receipt>> {
        Turn::duplicate(self.root, self.chat, id, digest)
    }
    fn acquire(&self, id: String, digest: &str) -> Result<Turn> {
        Turn::reserve(self.root, self.chat, id, digest)
    }
}
pub(crate) struct Turn {
    pub id: String,
    root: PathBuf,
    _lock: File,
    pub dispatched: bool,
}
impl Turn {
    pub fn duplicate(root: &Path, chat: &str, id: &str, digest: &str) -> Result<Option<Receipt>> {
        let r = status(root, id)?;
        if let Some(r) = &r {
            ensure!(
                r.digest == digest && r.chat_id == chat,
                "requestId 已用于不同请求"
            );
        }
        Ok(r)
    }
    pub fn reserve(root: &Path, chat: &str, id: String, digest: &str) -> Result<Self> {
        ensure!(valid(&id), "invalid requestId");
        let lease = lock(root, chat)?.ok_or_else(|| anyhow::anyhow!("当前对话有正在执行的任务"))?;
        let db = writer(root)?;
        recover(&db, chat)?;
        db.execute(
            "INSERT INTO agent_turns VALUES(?1,?2,?3,'preparing',?4)",
            params![id, chat, digest, now_millis()],
        )?;
        Ok(Self {
            id,
            root: root.to_owned(),
            _lock: lease,
            dispatched: false,
        })
    }
    pub fn dispatch(&mut self, record: &crate::ChatRecord) -> Result<()> {
        use codial_shared::{sqlite::rusqlite::TransactionBehavior, CodialError, WorkspaceId};
        let mut db = writer(&self.root)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ws = WorkspaceId::new("local");
        let mut next = record.clone();
        match crate::storage::load_chat(&tx, &ws, &next.summary.id) {
            Ok(old) => {
                ensure!(
                    next.messages.len() == old.messages.len() + 1
                        && next.messages.starts_with(&old.messages),
                    "对话已变化，请重试"
                );
                if !old.summary.title.is_empty() && old.summary.title != "新对话" {
                    next.summary.title = old.summary.title;
                }
            }
            Err(CodialError::NotFound(_)) if next.messages.len() == 1 => {}
            Err(e) => return Err(e.into()),
        }
        crate::storage::save_chat_tx(&tx, &ws, &next)?;
        self.mark_dispatch(&tx)?;
        tx.commit()?;
        self.dispatched = true;
        Ok(())
    }
    fn mark_dispatch(&self, db: &Connection) -> Result<()> {
        ensure!(db.execute("UPDATE agent_turns SET state='dispatching',updated_at=?2 WHERE request_id=?1 AND state='preparing'",params![self.id,now_millis()])?==1,"turn expired");
        Ok(())
    }
    pub fn finish(db: &Connection, id: &str, outcome: &str) -> Result<()> {
        ensure!(db.execute("UPDATE agent_turns SET state=?2,updated_at=?3 WHERE request_id=?1 AND state='dispatching'",params![id,outcome,now_millis()])?==1,"turn expired");
        Ok(())
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        // Fail closed if enqueue, synchronization or the recorder failed.
        if let Ok(db) = writer(&self.root) {
            let _=db.execute("UPDATE agent_turns SET state=CASE WHEN state='preparing' THEN 'notExecuted' ELSE 'outcomeUnknown' END,updated_at=?2 WHERE request_id=?1 AND state IN ('preparing','dispatching')",params![self.id,now_millis()]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn abandoned_requests_never_replay() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let db = writer(root)?;
        db.execute_batch("INSERT INTO agent_turns VALUES('a','chat','digest','preparing',0),('b','chat','digest','dispatching',0)")?;
        assert_eq!(status(root, "a")?.unwrap().state, "notExecuted");
        assert_eq!(status(root, "b")?.unwrap().state, "outcomeUnknown");
        assert!(matches!(
            crate::application::admit(
                &ChatStore { root, chat: "chat" },
                "b".into(),
                "digest",
                true
            )?,
            crate::application::Admission::Replay(_)
        ));
        Ok(())
    }
    #[test]
    fn durable_receipts_and_exclusion() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let t = Turn::reserve(root, "a", "one".into(), "d")?;
        assert!(Turn::reserve(root, "a", "two".into(), "d").is_err());
        assert!(Turn::duplicate(root, "a", "one", "other").is_err());
        assert_eq!(
            Turn::duplicate(root, "a", "one", "d")?.unwrap().state,
            "preparing"
        );
        drop(Turn::reserve(root, "b", "two".into(), "d")?);
        assert_eq!(status(root, "two")?.unwrap().state, "notExecuted");
        t.mark_dispatch(&writer(root)?)?;
        drop(t);
        assert_eq!(status(root, "one")?.unwrap().state, "outcomeUnknown");
        let t = Turn::reserve(root, "a", "three".into(), "d")?;
        t.mark_dispatch(&writer(root)?)?;
        Turn::finish(&writer(root)?, "three", "completed")?;
        drop(t);
        assert_eq!(status(root, "three")?.unwrap().state, "completed");
        assert!(Turn::reserve(root, "a", "three".into(), "d").is_err());
        Ok(())
    }
}

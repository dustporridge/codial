pub use crate::domain::{
    ChatDiffRecord, ChatMessageRecord, ChatRecord, ChatSummary, ChatToolCallRecord,
};
use crate::{domain::validate_chat_id, storage};
use anyhow::Result;
use codial_shared::{
    sqlite::{in_tx, open_ro, open_rw, rusqlite::Connection},
    CodialError, WorkspaceId,
};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

// Each workspace owns a separate database. Keep its local namespace portable
// when the workspace directory moves to another machine.
fn local() -> WorkspaceId {
    WorkspaceId::new("local")
}
pub(crate) fn reader(root: &Path) -> Result<Option<Connection>> {
    let path = codial_shared::sqlite::state_path(root);
    if root.as_os_str().is_empty() || !path.try_exists()? {
        return Ok(None);
    }
    let db = open_ro(&path)?;
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='agent_chats')",
        [],
        |r| r.get(0),
    )?;
    Ok(exists.then_some(db))
}
pub(crate) fn writer(root: &Path) -> Result<Connection> {
    anyhow::ensure!(!root.as_os_str().is_empty(), "请先打开工作区");
    let db = open_rw(&codial_shared::sqlite::state_path(root))?;
    storage::init_tables(&db)?;
    Ok(db)
}

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn derive_title(text: &str) -> String {
    let cleaned: String = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("新对话")
        .chars()
        .take(36)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "新对话".to_owned()
    } else if text.trim().chars().count() > 36 {
        format!("{trimmed}…")
    } else {
        trimmed.to_owned()
    }
}

pub fn derive_preview(text: &str) -> String {
    let single_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let preview: String = single_line.chars().take(80).collect();
    if single_line.chars().count() > 80 {
        format!("{preview}…")
    } else {
        preview
    }
}

pub fn list(root: &Path) -> Result<Vec<ChatSummary>> {
    let Some(db) = reader(root)? else {
        return Ok(vec![]);
    };
    Ok(storage::list_chats(&db, &local())?)
}
pub fn get(root: &Path, id: &str) -> Result<Option<ChatRecord>> {
    validate_chat_id(id)?;
    let Some(db) = reader(root)? else {
        return Ok(None);
    };
    match storage::load_chat(&db, &local(), id) {
        Ok(record) => Ok(Some(record)),
        Err(CodialError::NotFound(_)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub fn save(root: &Path, record: &ChatRecord) -> Result<ChatSummary> {
    validate_chat_id(&record.summary.id)?;
    let mut db = writer(root)?;
    in_tx(&mut db, |tx| storage::save_chat_tx(tx, &local(), record))?;
    Ok(record.summary.clone())
}
pub fn rename(root: &Path, id: &str, title: &str) -> Result<ChatSummary> {
    let title = title.trim();
    anyhow::ensure!(!title.is_empty(), "会话标题不能为空");
    validate_chat_id(id)?;
    let mut db = writer(root)?;
    Ok(in_tx(&mut db, |tx| {
        let mut record = storage::load_chat(tx, &local(), id)?;
        record.summary.title = title.chars().take(80).collect();
        record.summary.updated_at = now_millis();
        storage::save_chat_tx(tx, &local(), &record)?;
        Ok(record.summary)
    })?)
}
/// Agent removal never owns the master transcript.
pub fn clear_agent(root: &Path, agent: &str) -> Result<()> {
    if reader(root)?.is_none() {
        return Ok(());
    }
    let mut db = writer(root)?;
    let tx = db.transaction()?;
    tx.execute("DELETE FROM agent_chat_children WHERE agent_id=?1", [agent])?;
    tx.execute(
        "DELETE FROM agent_session_bindings WHERE json_extract(payload_json,'$.agentId')=?1",
        [agent],
    )?;
    tx.execute(
        "DELETE FROM agent_sync_jobs WHERE json_extract(payload,'$.agentId')=?1",
        [agent],
    )?;
    tx.execute("UPDATE agent_chats SET payload_json=json_remove(payload_json,'$.summary.nativeSessionId','$.summary.nativeCwd') WHERE agent_id=?1",[agent])?;
    tx.commit()?;
    Ok(())
}

pub fn delete(root: &Path, id: &str) -> Result<bool> {
    validate_chat_id(id)?;
    if reader(root)?.is_none() {
        return Ok(false);
    }
    let mut db = writer(root)?;
    Ok(in_tx(&mut db, |tx| {
        match storage::load_chat(tx, &local(), id) {
            Ok(_) => {
                storage::delete_chat_tx(tx, &local(), id)?;
                Ok(true)
            }
            Err(CodialError::NotFound(_)) => Ok(false),
            Err(e) => Err(e),
        }
    })?)
}
#[cfg(test)]
mod tests {
    use super::*;

    fn sample_record(id: &str, title: &str, updated_at: u64) -> ChatRecord {
        ChatRecord {
            summary: ChatSummary {
                id: id.into(),
                title: title.into(),
                agent_id: "codex".into(),
                agent_name: "Codex".into(),
                scope: "workspace".into(),
                profile: None,
                project_id: None,
                module_id: None,
                created_at: updated_at,
                updated_at,
                message_count: 1,
                last_preview: "hello".into(),
                native_session_id: None,
                native_cwd: None,
            },
            messages: vec![ChatMessageRecord {
                agent_id: Some("codex".into()),
                id: "m1".into(),
                role: "user".into(),
                text: "hello".into(),
                thought: None,
                tool_calls: vec![],
                diffs: vec![],
                created_at: updated_at,
            }],
        }
    }

    #[test]
    fn saves_lists_renames_and_deletes_chats() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        save(root, &sample_record("chat-1", "First", 100)).unwrap();
        save(root, &sample_record("chat-2", "Second", 200)).unwrap();

        let items = list(root).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "chat-2");
        assert_eq!(items[1].id, "chat-1");

        let renamed = rename(root, "chat-1", "Renamed Title").unwrap();
        assert_eq!(renamed.title, "Renamed Title");
        let loaded = get(root, "chat-1").unwrap().unwrap();
        assert_eq!(loaded.summary.title, "Renamed Title");

        assert!(delete(root, "chat-2").unwrap());
        let after = list(root).unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, "chat-1");
    }

    #[test]
    fn purge_only_selected_agent() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut other = sample_record("chat_other", "other", 2);
        other.summary.agent_id = "other".into();
        save(root, &sample_record("chat_selected", "test", 1)).unwrap();
        save(root, &other).unwrap();
        clear_agent(root, "codex").unwrap();
        assert_eq!(list(root).unwrap().len(), 2);
        assert_eq!(get(root, "chat_other").unwrap().unwrap(), other);
    }

    #[test]
    fn rewriting_history_invalidates_children_and_memory_but_rename_does_not() {
        use super::super::chat_sync::{child, commit_turn, revision};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut record = sample_record("chat_a", "Original", 1);
        save(root, &record).unwrap();
        commit_turn(root, &record, "alpha", "a1", root, "plan", true).unwrap();
        commit_turn(root, &record, "beta", "b1", root, "plan", true).unwrap();
        let db = writer(root).unwrap();
        db.execute("UPDATE agent_chat_state SET memory='{}'", [])
            .unwrap();
        rename(root, "chat_a", "Renamed").unwrap();
        assert_eq!(revision(&db, "chat_a").unwrap(), 1);
        clear_agent(root, "alpha").unwrap();
        assert!(child(root, &record, "alpha", "plan").unwrap().is_none());
        assert_eq!(
            child(root, &record, "beta", "plan")
                .unwrap()
                .unwrap()
                .native,
            "b1"
        );
        record.messages[0].text = "Changed".into();
        save(root, &record).unwrap();
        assert_eq!(revision(&db, "chat_a").unwrap(), 2);
        assert!(child(root, &record, "beta", "plan").unwrap().is_none());
        assert!(db
            .query_row("SELECT memory IS NULL FROM agent_chat_state", [], |r| r
                .get::<_, bool>(0))
            .unwrap());
    }

    #[test]
    fn rejects_path_traversal_chat_ids() {
        let dir = tempfile::tempdir().unwrap();
        assert!(get(dir.path(), "../evil").is_err());
        assert!(delete(dir.path(), "a/b").is_err());
    }
}

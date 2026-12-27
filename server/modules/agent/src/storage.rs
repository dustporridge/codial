use crate::domain::{validate_chat_id, ChatRecord, ChatSummary, SessionBinding};
use codial_shared::{
    sqlite::{
        bump_workspace_revision, init_meta_table,
        rusqlite::{params, Connection, OptionalExtension, Transaction},
    },
    CodialError, Result, WorkspaceId,
};

pub fn init_tables(conn: &Connection) -> Result<()> {
    init_meta_table(conn)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS agent_chat_state (
            workspace_id TEXT NOT NULL, chat_id TEXT NOT NULL,
            revision INTEGER NOT NULL DEFAULT 1, memory TEXT,
            PRIMARY KEY(workspace_id,chat_id)
        );
        CREATE TABLE IF NOT EXISTS agent_chat_children (
            workspace_id TEXT NOT NULL, chat_id TEXT NOT NULL, agent_id TEXT NOT NULL,
            native_id TEXT NOT NULL, cwd TEXT NOT NULL, profile TEXT NOT NULL,
            synced INTEGER NOT NULL, revision INTEGER NOT NULL,
            PRIMARY KEY(workspace_id,chat_id,agent_id)
        );
        CREATE TABLE IF NOT EXISTS agent_sync_records (
            id INTEGER PRIMARY KEY, chat_id TEXT NOT NULL, agent_id TEXT NOT NULL,
            finished INTEGER NOT NULL, status TEXT NOT NULL, details TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS agent_sync_history ON agent_sync_records(chat_id,id);
        CREATE TABLE IF NOT EXISTS agent_turns (
            request_id TEXT PRIMARY KEY, chat_id TEXT NOT NULL, digest TEXT NOT NULL,
            state TEXT NOT NULL, updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS agent_turn_chat ON agent_turns(chat_id);
        CREATE TABLE IF NOT EXISTS agent_sync_jobs (
            token TEXT PRIMARY KEY, chat_id TEXT NOT NULL UNIQUE, expires INTEGER NOT NULL, payload TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS agent_chats (
            chat_id TEXT NOT NULL,
            workspace_id TEXT NOT NULL,
            title TEXT NOT NULL,
            agent_id TEXT NOT NULL,
            updated_at INTEGER NOT NULL,
            payload_json TEXT NOT NULL,
            PRIMARY KEY(workspace_id,chat_id)
        );
        CREATE TABLE IF NOT EXISTS agent_session_bindings (
            chat_id TEXT NOT NULL,
            workspace_id TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            PRIMARY KEY(workspace_id,chat_id)
        );",
    )
    .map_err(|e| CodialError::internal(format!("failed to init agent tables: {e}")))
}

pub fn save_chat_tx(
    tx: &Transaction<'_>,
    workspace_id: &WorkspaceId,
    record: &ChatRecord,
) -> Result<()> {
    validate_chat_id(&record.summary.id)?;
    let key = [workspace_id.as_str(), record.summary.id.as_str()];
    tx.execute(
        "INSERT OR IGNORE INTO agent_chat_state(workspace_id,chat_id) VALUES(?1,?2)",
        key,
    )
    .map_err(|e| CodialError::internal(e.to_string()))?;
    match load_chat(tx, workspace_id, &record.summary.id) {
        Ok(old) if !record.messages.starts_with(&old.messages) => {
            tx.execute("UPDATE agent_chat_state SET revision=revision+1,memory=NULL WHERE workspace_id=?1 AND chat_id=?2",key)
              .map_err(|e|CodialError::internal(e.to_string()))?;
            tx.execute(
                "DELETE FROM agent_chat_children WHERE workspace_id=?1 AND chat_id=?2",
                key,
            )
            .map_err(|e| CodialError::internal(e.to_string()))?;
        }
        Ok(_) | Err(CodialError::NotFound(_)) => {}
        Err(e) => return Err(e),
    }
    let payload = serde_json::to_string(record)
        .map_err(|e| CodialError::internal(format!("serialize chat record: {e}")))?;
    tx.execute(
        "INSERT INTO agent_chats (chat_id, workspace_id, title, agent_id, updated_at, payload_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(workspace_id,chat_id) DO UPDATE SET
           title = excluded.title,
           agent_id = excluded.agent_id,
           updated_at = excluded.updated_at,
           payload_json = excluded.payload_json",
        params![
            record.summary.id,
            workspace_id.as_str(),
            record.summary.title,
            record.summary.agent_id,
            record.summary.updated_at as i64,
            payload
        ],
    )
    .map_err(|e| CodialError::internal(format!("upsert agent chat: {e}")))?;
    bump_workspace_revision(tx)?;
    Ok(())
}

pub fn load_chat(
    conn: &Connection,
    workspace_id: &WorkspaceId,
    chat_id: &str,
) -> Result<ChatRecord> {
    validate_chat_id(chat_id)?;
    let raw: Option<String> = conn
        .query_row(
            "SELECT payload_json FROM agent_chats WHERE chat_id = ?1 AND workspace_id = ?2",
            params![chat_id, workspace_id.as_str()],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("load agent chat: {e}")))?;
    let Some(raw) = raw else {
        return Err(CodialError::not_found(format!("会话不存在：{chat_id}")));
    };
    serde_json::from_str(&raw)
        .map_err(|e| CodialError::internal(format!("corrupted agent chat json: {e}")))
}

pub fn list_chats(conn: &Connection, workspace_id: &WorkspaceId) -> Result<Vec<ChatSummary>> {
    let mut stmt = conn
        .prepare(
            "SELECT json_extract(payload_json,'$.summary') FROM agent_chats WHERE workspace_id = ?1 ORDER BY updated_at DESC,chat_id",
        )
        .map_err(|e| CodialError::internal(format!("list agent chats: {e}")))?;
    let rows = stmt
        .query_map([workspace_id.as_str()], |r| r.get::<_, String>(0))
        .map_err(|e| CodialError::internal(format!("iterate agent chats: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        let raw = row.map_err(|e| CodialError::internal(format!("decode chat row: {e}")))?;
        let rec: ChatSummary = serde_json::from_str(&raw)
            .map_err(|e| CodialError::internal(format!("corrupted chat json: {e}")))?;
        out.push(rec);
    }
    Ok(out)
}

pub fn delete_chat_tx(
    tx: &Transaction<'_>,
    workspace_id: &WorkspaceId,
    chat_id: &str,
) -> Result<()> {
    validate_chat_id(chat_id)?;
    for sql in [
        "DELETE FROM agent_chat_children WHERE chat_id=?1 AND workspace_id=?2",
        "DELETE FROM agent_chat_state WHERE chat_id=?1 AND workspace_id=?2",
    ] {
        tx.execute(sql, [chat_id, workspace_id.as_str()])
            .map_err(|e| CodialError::internal(e.to_string()))?;
    }
    tx.execute("DELETE FROM agent_sync_records WHERE chat_id=?1", [chat_id])
        .map_err(|e| CodialError::internal(e.to_string()))?;
    tx.execute("DELETE FROM agent_turns WHERE chat_id=?1", [chat_id])
        .map_err(|e| CodialError::internal(e.to_string()))?;
    tx.execute("DELETE FROM agent_sync_jobs WHERE chat_id=?1", [chat_id])
        .map_err(|e| CodialError::internal(e.to_string()))?;
    tx.execute(
        "DELETE FROM agent_chats WHERE chat_id = ?1 AND workspace_id = ?2",
        params![chat_id, workspace_id.as_str()],
    )
    .map_err(|e| CodialError::internal(format!("delete agent chat: {e}")))?;
    tx.execute(
        "DELETE FROM agent_session_bindings WHERE chat_id = ?1 AND workspace_id = ?2",
        params![chat_id, workspace_id.as_str()],
    )
    .map_err(|e| CodialError::internal(format!("delete session binding: {e}")))?;
    bump_workspace_revision(tx)?;
    Ok(())
}

pub fn save_binding_tx(tx: &Transaction<'_>, binding: &SessionBinding) -> Result<()> {
    validate_chat_id(&binding.chat_id)?;
    let payload = serde_json::to_string(binding)
        .map_err(|e| CodialError::internal(format!("serialize binding: {e}")))?;
    tx.execute(
        "INSERT INTO agent_session_bindings (chat_id, workspace_id, payload_json)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(workspace_id,chat_id) DO UPDATE SET payload_json = excluded.payload_json",
        params![binding.chat_id, binding.workspace_id.as_str(), payload],
    )
    .map_err(|e| CodialError::internal(format!("upsert session binding: {e}")))?;
    Ok(())
}

pub fn load_binding(
    conn: &Connection,
    workspace_id: &WorkspaceId,
    chat_id: &str,
) -> Result<Option<SessionBinding>> {
    validate_chat_id(chat_id)?;
    let raw: Option<String> = conn
        .query_row(
            "SELECT payload_json FROM agent_session_bindings WHERE chat_id = ?1 AND workspace_id = ?2",
            params![chat_id, workspace_id.as_str()],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("load session binding: {e}")))?;
    raw.map(|s| {
        serde_json::from_str(&s)
            .map_err(|e| CodialError::internal(format!("corrupted binding json: {e}")))
    })
    .transpose()
}

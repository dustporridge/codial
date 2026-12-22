use crate::domain::{KnowledgeDoc, KnowledgeProposal};
use codial_foundation::{
    sqlite::{
        bump_workspace_revision, init_meta_table,
        rusqlite::{params, Connection, OptionalExtension, Transaction},
    },
    CodialError, NodeRef, ProjectId, Result, Revision,
};

pub fn init_tables(conn: &Connection) -> Result<()> {
    init_meta_table(conn)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS knowledge_docs (
            node_key TEXT PRIMARY KEY,
            revision INTEGER NOT NULL,
            mirror_pending INTEGER NOT NULL DEFAULT 0,
            payload_json TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS knowledge_versions (
            node_key TEXT NOT NULL,
            revision INTEGER NOT NULL,
            payload_json TEXT NOT NULL,
            created_at TEXT NOT NULL,
            PRIMARY KEY (node_key, revision)
        );
        CREATE TABLE IF NOT EXISTS knowledge_proposals (
            proposal_id TEXT PRIMARY KEY,
            node_key TEXT NOT NULL,
            status TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );",
    )
    .map_err(|e| CodialError::internal(format!("failed to init knowledge tables: {e}")))
}

pub fn load_doc(conn: &Connection, node_key: &str) -> Result<Option<KnowledgeDoc>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT payload_json FROM knowledge_docs WHERE node_key = ?1",
            [node_key],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("load knowledge doc: {e}")))?;
    raw.map(|s| {
        serde_json::from_str(&s)
            .map_err(|e| CodialError::internal(format!("corrupted knowledge doc: {e}")))
    })
    .transpose()
}

pub fn list_docs(conn: &Connection) -> Result<Vec<KnowledgeDoc>> {
    let mut stmt = conn
        .prepare("SELECT payload_json FROM knowledge_docs ORDER BY node_key ASC")
        .map_err(|e| CodialError::internal(format!("list knowledge docs: {e}")))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| CodialError::internal(format!("iterate knowledge docs: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        let raw = row.map_err(|e| CodialError::internal(format!("decode knowledge doc: {e}")))?;
        let doc: KnowledgeDoc = serde_json::from_str(&raw)
            .map_err(|e| CodialError::internal(format!("corrupted knowledge doc: {e}")))?;
        out.push(doc);
    }
    Ok(out)
}

pub fn upsert_doc_tx(
    tx: &Transaction<'_>,
    doc: &KnowledgeDoc,
    expected_revision: Option<Revision>,
) -> Result<()> {
    let existing = load_doc(tx, &doc.node_key)?;
    if let Some(exp) = expected_revision {
        let cur = existing.as_ref().map(|d| d.revision).unwrap_or(Revision(0));
        if cur != exp {
            return Err(CodialError::conflict(format!(
                "节点 {} 状态文档版本冲突：期望 {}，当前 {}",
                doc.node_key,
                exp.value(),
                cur.value()
            )));
        }
    }
    let payload = serde_json::to_string(doc)
        .map_err(|e| CodialError::internal(format!("serialize knowledge doc: {e}")))?;
    tx.execute(
        "INSERT INTO knowledge_docs (node_key, revision, mirror_pending, payload_json, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(node_key) DO UPDATE SET
           revision = excluded.revision,
           mirror_pending = excluded.mirror_pending,
           payload_json = excluded.payload_json,
           updated_at = excluded.updated_at",
        params![
            doc.node_key,
            doc.revision.value() as i64,
            if doc.mirror_pending { 1i64 } else { 0i64 },
            payload,
            doc.updated_at
        ],
    )
    .map_err(|e| CodialError::internal(format!("upsert knowledge doc: {e}")))?;
    tx.execute(
        "INSERT OR REPLACE INTO knowledge_versions (node_key, revision, payload_json, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            doc.node_key,
            doc.revision.value() as i64,
            payload,
            doc.updated_at
        ],
    )
    .map_err(|e| CodialError::internal(format!("insert knowledge version: {e}")))?;
    bump_workspace_revision(tx)?;
    Ok(())
}

pub fn mark_mirror_synced_tx(tx: &Transaction<'_>, node_key: &str) -> Result<()> {
    if let Some(mut doc) = load_doc(tx, node_key)? {
        doc.mirror_pending = false;
        let payload = serde_json::to_string(&doc)
            .map_err(|e| CodialError::internal(format!("serialize knowledge doc: {e}")))?;
        tx.execute(
            "UPDATE knowledge_docs SET mirror_pending = 0, payload_json = ?1 WHERE node_key = ?2",
            params![payload, node_key],
        )
        .map_err(|e| CodialError::internal(format!("clear knowledge mirror_pending: {e}")))?;
    }
    Ok(())
}

pub fn upsert_proposal_tx(tx: &Transaction<'_>, proposal: &KnowledgeProposal) -> Result<()> {
    let payload = serde_json::to_string(proposal)
        .map_err(|e| CodialError::internal(format!("serialize proposal: {e}")))?;
    let status = serde_json::to_string(&proposal.status).unwrap_or_default();
    tx.execute(
        "INSERT INTO knowledge_proposals (proposal_id, node_key, status, payload_json, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(proposal_id) DO UPDATE SET
           status = excluded.status,
           payload_json = excluded.payload_json,
           updated_at = excluded.updated_at",
        params![
            proposal.id,
            proposal.node_key,
            status,
            payload,
            proposal.updated_at
        ],
    )
    .map_err(|e| CodialError::internal(format!("upsert proposal: {e}")))?;
    bump_workspace_revision(tx)?;
    Ok(())
}

pub fn load_proposal(conn: &Connection, proposal_id: &str) -> Result<KnowledgeProposal> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT payload_json FROM knowledge_proposals WHERE proposal_id = ?1",
            [proposal_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("load proposal: {e}")))?;
    let Some(raw) = raw else {
        return Err(CodialError::not_found(format!("提案不存在：{proposal_id}")));
    };
    serde_json::from_str(&raw)
        .map_err(|e| CodialError::internal(format!("corrupted proposal: {e}")))
}

pub fn list_proposals(conn: &Connection) -> Result<Vec<KnowledgeProposal>> {
    let mut stmt = conn
        .prepare("SELECT payload_json FROM knowledge_proposals ORDER BY updated_at DESC, proposal_id ASC")
        .map_err(|e| CodialError::internal(format!("list proposals: {e}")))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| CodialError::internal(format!("iterate proposals: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        let raw = row.map_err(|e| CodialError::internal(format!("decode proposal: {e}")))?;
        let p: KnowledgeProposal = serde_json::from_str(&raw)
            .map_err(|e| CodialError::internal(format!("corrupted proposal: {e}")))?;
        out.push(p);
    }
    Ok(out)
}

/// Marks docs referencing a removed project as invalid without deleting historical content.
pub fn mark_project_invalid_tx(
    tx: &Transaction<'_>,
    project_id: &ProjectId,
    now: &str,
) -> Result<()> {
    for mut doc in list_docs(tx)? {
        let matches = match &doc.node {
            NodeRef::Project { project_id: pid } => pid == project_id,
            NodeRef::Module {
                project_id: pid, ..
            } => pid == project_id,
            _ => false,
        };
        if matches && !doc.invalid_ref {
            let prev = doc.revision;
            doc.invalid_ref = true;
            doc.revision = prev.next();
            doc.updated_at = now.to_owned();
            upsert_doc_tx(tx, &doc, Some(prev))?;
        }
    }
    Ok(())
}

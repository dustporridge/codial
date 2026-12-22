use crate::domain::ReviewDecision;
use codial_engine::model::{Analysis, BindingIndex, FileFacts, ProjectIndex};
use codial_foundation::{
    sqlite::{
        bump_workspace_revision, init_meta_table,
        rusqlite::{params, Connection, OptionalExtension, Transaction},
    },
    CodialError, ProjectId, Result, Revision,
};
use std::collections::BTreeMap;

pub fn init_tables(conn: &Connection) -> Result<()> {
    init_meta_table(conn)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS analysis_state (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            revision INTEGER NOT NULL DEFAULT 0
        );
        INSERT OR IGNORE INTO analysis_state (id, revision) VALUES (1, 0);

        CREATE TABLE IF NOT EXISTS analysis_project_snapshots (
            project_id TEXT PRIMARY KEY,
            source_identity TEXT NOT NULL,
            signature TEXT NOT NULL,
            analysis_json TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS analysis_file_facts (
            project_id TEXT NOT NULL,
            file TEXT NOT NULL,
            body_json TEXT NOT NULL,
            PRIMARY KEY (project_id, file)
        ) WITHOUT ROWID;

        CREATE TABLE IF NOT EXISTS analysis_binding_index (
            project_id TEXT PRIMARY KEY,
            body_json TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS analysis_review_decisions (
            target_key TEXT PRIMARY KEY,
            project_id TEXT NOT NULL,
            decision_json TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS analysis_review_history (
            id TEXT PRIMARY KEY,
            target_key TEXT NOT NULL,
            action TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            created_at TEXT NOT NULL
        );",
    )
    .map_err(|e| CodialError::internal(format!("failed to init analysis tables: {e}")))
}

pub fn current_revision(conn: &Connection) -> Result<Revision> {
    let rev: i64 = conn
        .query_row(
            "SELECT revision FROM analysis_state WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("failed to read analysis revision: {e}")))?
        .unwrap_or(0);
    Ok(Revision(rev.max(0) as u64))
}

fn bump_revision_tx(tx: &Transaction<'_>, expected: Option<Revision>) -> Result<Revision> {
    let cur = current_revision(tx)?;
    if let Some(exp) = expected {
        if cur != exp {
            return Err(CodialError::conflict(format!(
                "分析复核版本冲突：期望 {}，当前 {}",
                exp.value(),
                cur.value()
            )));
        }
    }
    let next = cur.next();
    tx.execute(
        "UPDATE analysis_state SET revision = ?1 WHERE id = 1",
        [next.value() as i64],
    )
    .map_err(|e| CodialError::internal(format!("failed to bump analysis revision: {e}")))?;
    bump_workspace_revision(tx)?;
    Ok(next)
}

/// Loads per-project incremental file cache. Corrupted JSON rows are skipped gracefully
/// so the scanner can rebuild them from source without failing.
pub fn load_project_index(
    conn: &Connection,
    project_id: &ProjectId,
    expected_source_identity: &str,
) -> Result<ProjectIndex> {
    let saved_identity: Option<String> = conn
        .query_row(
            "SELECT source_identity FROM analysis_project_snapshots WHERE project_id = ?1",
            [project_id.as_str()],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("failed to check source identity: {e}")))?;

    if saved_identity.as_deref() != Some(expected_source_identity) {
        return Ok(ProjectIndex::default());
    }

    let mut index = ProjectIndex::default();
    let mut stmt = conn
        .prepare("SELECT file, body_json FROM analysis_file_facts WHERE project_id = ?1")
        .map_err(|e| CodialError::internal(format!("failed to query file_facts: {e}")))?;
    let rows = stmt
        .query_map([project_id.as_str()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| CodialError::internal(format!("failed to iterate file_facts: {e}")))?;
    for row in rows {
        let (file, body) = row
            .map_err(|e| CodialError::internal(format!("failed to decode file_facts row: {e}")))?;
        if let Ok(facts) = serde_json::from_str::<FileFacts>(&body) {
            index.files.insert(file, facts);
        }
    }

    if let Some(binding_raw) = conn
        .query_row(
            "SELECT body_json FROM analysis_binding_index WHERE project_id = ?1",
            [project_id.as_str()],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("failed to read binding_index: {e}")))?
    {
        if let Ok(bindings) = serde_json::from_str::<BindingIndex>(&binding_raw) {
            index.bindings = bindings;
        }
    }

    Ok(index)
}

pub fn commit_project_scan_tx(
    tx: &Transaction<'_>,
    project_id: &ProjectId,
    source_identity: &str,
    signature: &str,
    analysis: &Analysis,
    index: &ProjectIndex,
    now: &str,
) -> Result<Revision> {
    let analysis_json = serde_json::to_string(analysis)
        .map_err(|e| CodialError::internal(format!("failed to serialize analysis: {e}")))?;
    tx.execute(
        "INSERT INTO analysis_project_snapshots (project_id, source_identity, signature, analysis_json, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(project_id) DO UPDATE SET
           source_identity = excluded.source_identity,
           signature = excluded.signature,
           analysis_json = excluded.analysis_json,
           updated_at = excluded.updated_at",
        params![
            project_id.as_str(),
            source_identity,
            signature,
            analysis_json,
            now
        ],
    )
    .map_err(|e| CodialError::internal(format!("failed to upsert project snapshot: {e}")))?;

    tx.execute(
        "DELETE FROM analysis_file_facts WHERE project_id = ?1",
        [project_id.as_str()],
    )
    .map_err(|e| CodialError::internal(format!("failed to clear old file_facts: {e}")))?;

    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO analysis_file_facts (project_id, file, body_json) VALUES (?1, ?2, ?3)",
            )
            .map_err(|e| {
                CodialError::internal(format!("failed to prepare file_facts insert: {e}"))
            })?;
        for (file, facts) in &index.files {
            let body = serde_json::to_string(facts).map_err(|e| {
                CodialError::internal(format!("failed to serialize FileFacts: {e}"))
            })?;
            stmt.execute(params![project_id.as_str(), file, body])
                .map_err(|e| CodialError::internal(format!("failed to insert FileFacts: {e}")))?;
        }
    }

    let binding_json = serde_json::to_string(&index.bindings)
        .map_err(|e| CodialError::internal(format!("failed to serialize BindingIndex: {e}")))?;
    tx.execute(
        "INSERT INTO analysis_binding_index (project_id, body_json)
         VALUES (?1, ?2)
         ON CONFLICT(project_id) DO UPDATE SET body_json = excluded.body_json",
        params![project_id.as_str(), binding_json],
    )
    .map_err(|e| CodialError::internal(format!("failed to upsert binding_index: {e}")))?;

    bump_revision_tx(tx, None)
}

pub fn purge_project_tx(tx: &Transaction<'_>, project_id: &ProjectId) -> Result<Revision> {
    tx.execute(
        "DELETE FROM analysis_project_snapshots WHERE project_id = ?1",
        [project_id.as_str()],
    )
    .map_err(|e| CodialError::internal(format!("failed to delete project snapshot: {e}")))?;
    tx.execute(
        "DELETE FROM analysis_file_facts WHERE project_id = ?1",
        [project_id.as_str()],
    )
    .map_err(|e| CodialError::internal(format!("failed to delete file_facts: {e}")))?;
    tx.execute(
        "DELETE FROM analysis_binding_index WHERE project_id = ?1",
        [project_id.as_str()],
    )
    .map_err(|e| CodialError::internal(format!("failed to delete binding_index: {e}")))?;
    tx.execute(
        "DELETE FROM analysis_review_decisions WHERE project_id = ?1",
        [project_id.as_str()],
    )
    .map_err(|e| CodialError::internal(format!("failed to delete project reviews: {e}")))?;
    bump_revision_tx(tx, None)
}

pub fn load_all_analyses(conn: &Connection) -> Result<Vec<(ProjectId, Analysis)>> {
    let mut stmt = conn
        .prepare("SELECT project_id, analysis_json FROM analysis_project_snapshots ORDER BY project_id ASC")
        .map_err(|e| CodialError::internal(format!("failed to query snapshots: {e}")))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| CodialError::internal(format!("failed to iterate snapshots: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        let (pid, raw) =
            row.map_err(|e| CodialError::internal(format!("failed to decode snapshot row: {e}")))?;
        let analysis: Analysis = serde_json::from_str(&raw)
            .map_err(|e| CodialError::internal(format!("corrupted snapshot for {pid}: {e}")))?;
        out.push((ProjectId::new(pid), analysis));
    }
    Ok(out)
}

pub fn load_decisions(conn: &Connection) -> Result<BTreeMap<String, ReviewDecision>> {
    let mut stmt = conn
        .prepare("SELECT target_key, decision_json FROM analysis_review_decisions")
        .map_err(|e| CodialError::internal(format!("failed to query review decisions: {e}")))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| CodialError::internal(format!("failed to iterate review decisions: {e}")))?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (key, raw) =
            row.map_err(|e| CodialError::internal(format!("failed to decode decision row: {e}")))?;
        let d: ReviewDecision = serde_json::from_str(&raw)
            .map_err(|e| CodialError::internal(format!("corrupted decision {key}: {e}")))?;
        out.insert(key, d);
    }
    Ok(out)
}

pub fn upsert_decision_tx(
    tx: &Transaction<'_>,
    project_id: &ProjectId,
    decision: &ReviewDecision,
    expected_revision: Revision,
    now: &str,
) -> Result<Revision> {
    let key = decision.target.key();
    let existing: Option<ReviewDecision> = tx
        .query_row(
            "SELECT decision_json FROM analysis_review_decisions WHERE target_key = ?1",
            [&key],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("failed to read existing decision: {e}")))?
        .map(|s| serde_json::from_str(&s))
        .transpose()
        .map_err(|e| CodialError::internal(format!("corrupted existing decision: {e}")))?;

    if let Some(prev) = &existing {
        if !decision.can_replace(prev) {
            return Err(CodialError::conflict("人工锁定裁决不可被 Agent 覆盖"));
        }
    }

    let next_rev = bump_revision_tx(tx, Some(expected_revision))?;
    let raw = serde_json::to_string(decision)
        .map_err(|e| CodialError::internal(format!("failed to serialize decision: {e}")))?;
    tx.execute(
        "INSERT INTO analysis_review_decisions (target_key, project_id, decision_json)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(target_key) DO UPDATE SET decision_json = excluded.decision_json",
        params![key, project_id.as_str(), raw],
    )
    .map_err(|e| CodialError::internal(format!("failed to upsert decision: {e}")))?;

    let history_payload = serde_json::json!({
        "previous": existing,
        "next": decision,
    })
    .to_string();
    tx.execute(
        "INSERT INTO analysis_review_history (id, target_key, action, payload_json, created_at)
         VALUES (?1, ?2, 'submit', ?3, ?4)",
        params![decision.id, key, history_payload, now],
    )
    .map_err(|e| CodialError::internal(format!("failed to append review history: {e}")))?;

    Ok(next_rev)
}

pub fn undo_decision_tx(
    tx: &Transaction<'_>,
    target_key: &str,
    expected_revision: Revision,
    now: &str,
) -> Result<Revision> {
    let existing: Option<String> = tx
        .query_row(
            "SELECT decision_json FROM analysis_review_decisions WHERE target_key = ?1",
            [target_key],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("failed to read decision for undo: {e}")))?;
    let Some(prev_raw) = existing else {
        return Err(CodialError::not_found("未找到可撤销的复核裁决"));
    };

    let next_rev = bump_revision_tx(tx, Some(expected_revision))?;
    tx.execute(
        "DELETE FROM analysis_review_decisions WHERE target_key = ?1",
        [target_key],
    )
    .map_err(|e| CodialError::internal(format!("failed to delete decision: {e}")))?;

    let undo_id = format!(
        "undo-{}",
        &blake3::hash(format!("{target_key}|{now}|{}", next_rev.value()).as_bytes()).to_hex()[..12]
    );
    tx.execute(
        "INSERT INTO analysis_review_history (id, target_key, action, payload_json, created_at)
         VALUES (?1, ?2, 'undo', ?3, ?4)",
        params![undo_id, target_key, prev_raw, now],
    )
    .map_err(|e| CodialError::internal(format!("failed to log undo history: {e}")))?;

    Ok(next_rev)
}

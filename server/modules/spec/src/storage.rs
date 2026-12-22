use crate::domain::SpecRecord;
use codial_foundation::{
    sqlite::{
        bump_workspace_revision, init_meta_table,
        rusqlite::{params, Connection, OptionalExtension, Transaction},
    },
    CodialError, NodeRef, ProjectId, Result, Revision, SpecId,
};

pub fn init_tables(conn: &Connection) -> Result<()> {
    init_meta_table(conn)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS spec_records (
            spec_id TEXT PRIMARY KEY,
            idempotency_key TEXT UNIQUE,
            stage TEXT NOT NULL,
            revision INTEGER NOT NULL,
            mirror_pending INTEGER NOT NULL DEFAULT 0,
            payload_json TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS spec_versions (
            spec_id TEXT NOT NULL,
            revision INTEGER NOT NULL,
            payload_json TEXT NOT NULL,
            created_at TEXT NOT NULL,
            PRIMARY KEY (spec_id, revision)
        );",
    )
    .map_err(|e| CodialError::internal(format!("failed to init spec tables: {e}")))
}

pub fn find_by_idempotency_key(conn: &Connection, key: &str) -> Result<Option<SpecRecord>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT payload_json FROM spec_records WHERE idempotency_key = ?1",
            [key],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("lookup idempotency_key: {e}")))?;
    raw.map(|s| {
        serde_json::from_str(&s)
            .map_err(|e| CodialError::internal(format!("corrupted spec json: {e}")))
    })
    .transpose()
}

pub fn load_spec(conn: &Connection, spec_id: &SpecId) -> Result<SpecRecord> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT payload_json FROM spec_records WHERE spec_id = ?1",
            [spec_id.as_str()],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("load spec: {e}")))?;
    let Some(raw) = raw else {
        return Err(CodialError::not_found(format!("Spec 不存在：{spec_id}")));
    };
    serde_json::from_str(&raw)
        .map_err(|e| CodialError::internal(format!("corrupted spec json: {e}")))
}

pub fn list_specs(conn: &Connection) -> Result<Vec<SpecRecord>> {
    let mut stmt = conn
        .prepare("SELECT payload_json FROM spec_records ORDER BY updated_at DESC, spec_id ASC")
        .map_err(|e| CodialError::internal(format!("list specs: {e}")))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| CodialError::internal(format!("iterate specs: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        let raw = row.map_err(|e| CodialError::internal(format!("decode spec row: {e}")))?;
        let rec: SpecRecord = serde_json::from_str(&raw)
            .map_err(|e| CodialError::internal(format!("corrupted spec json: {e}")))?;
        out.push(rec);
    }
    Ok(out)
}

pub fn insert_spec_tx(
    tx: &Transaction<'_>,
    record: &SpecRecord,
    idempotency_key: Option<&str>,
) -> Result<()> {
    let payload = serde_json::to_string(record)
        .map_err(|e| CodialError::internal(format!("serialize spec: {e}")))?;
    let stage = serde_json::to_string(&record.stage).unwrap_or_default();
    tx.execute(
        "INSERT INTO spec_records (spec_id, idempotency_key, stage, revision, mirror_pending, payload_json, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            record.id.as_str(),
            idempotency_key,
            stage,
            record.revision.value() as i64,
            if record.mirror_pending { 1i64 } else { 0i64 },
            payload,
            record.updated_at
        ],
    )
    .map_err(|e| CodialError::internal(format!("insert spec: {e}")))?;
    tx.execute(
        "INSERT INTO spec_versions (spec_id, revision, payload_json, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            record.id.as_str(),
            record.revision.value() as i64,
            payload,
            record.updated_at
        ],
    )
    .map_err(|e| CodialError::internal(format!("insert spec version: {e}")))?;
    bump_workspace_revision(tx)?;
    Ok(())
}

pub fn update_spec_tx(
    tx: &Transaction<'_>,
    record: &SpecRecord,
    expected_revision: Revision,
) -> Result<()> {
    let payload = serde_json::to_string(record)
        .map_err(|e| CodialError::internal(format!("serialize spec: {e}")))?;
    let stage = serde_json::to_string(&record.stage).unwrap_or_default();
    let updated = tx
        .execute(
            "UPDATE spec_records
             SET stage = ?1, revision = ?2, mirror_pending = ?3, payload_json = ?4, updated_at = ?5
             WHERE spec_id = ?6 AND revision = ?7",
            params![
                stage,
                record.revision.value() as i64,
                if record.mirror_pending { 1i64 } else { 0i64 },
                payload,
                record.updated_at,
                record.id.as_str(),
                expected_revision.value() as i64
            ],
        )
        .map_err(|e| CodialError::internal(format!("update spec: {e}")))?;
    if updated != 1 {
        return Err(CodialError::conflict(format!(
            "Spec {} 版本冲突，请刷新后重试",
            record.id
        )));
    }
    tx.execute(
        "INSERT OR REPLACE INTO spec_versions (spec_id, revision, payload_json, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            record.id.as_str(),
            record.revision.value() as i64,
            payload,
            record.updated_at
        ],
    )
    .map_err(|e| CodialError::internal(format!("insert spec version: {e}")))?;
    bump_workspace_revision(tx)?;
    Ok(())
}

pub fn mark_mirror_synced_tx(tx: &Transaction<'_>, spec_id: &SpecId) -> Result<()> {
    let mut rec = load_spec(tx, spec_id)?;
    rec.mirror_pending = false;
    let payload = serde_json::to_string(&rec)
        .map_err(|e| CodialError::internal(format!("serialize spec: {e}")))?;
    tx.execute(
        "UPDATE spec_records SET mirror_pending = 0, payload_json = ?1 WHERE spec_id = ?2",
        params![payload, spec_id.as_str()],
    )
    .map_err(|e| CodialError::internal(format!("clear mirror_pending: {e}")))?;
    Ok(())
}

/// Marks node bindings belonging to a removed project as invalid while preserving history.
pub fn mark_project_invalid_tx(
    tx: &Transaction<'_>,
    project_id: &ProjectId,
    now: &str,
) -> Result<()> {
    for mut rec in list_specs(tx)? {
        let mut changed = false;
        for b in &mut rec.nodes {
            let matches_project = match &b.node {
                NodeRef::Project { project_id: pid } => pid == project_id,
                NodeRef::Module {
                    project_id: pid, ..
                } => pid == project_id,
                _ => false,
            };
            if matches_project && !b.invalid {
                b.invalid = true;
                changed = true;
            }
        }
        if changed {
            let prev = rec.revision;
            rec.revision = prev.next();
            rec.updated_at = now.to_owned();
            update_spec_tx(tx, &rec, prev)?;
        }
    }
    Ok(())
}

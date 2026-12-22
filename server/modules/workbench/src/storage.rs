use crate::types::{BusinessDomain, BusinessModule};
use codial_foundation::{
    sqlite::{
        bump_workspace_revision, init_meta_table,
        rusqlite::{params, Connection, OptionalExtension, Transaction},
    },
    CodialError, ProjectId, Result, Revision,
};

pub fn init_tables(conn: &Connection) -> Result<()> {
    init_meta_table(conn)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS workbench_state (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            revision INTEGER NOT NULL DEFAULT 0
        );
        INSERT OR IGNORE INTO workbench_state (id, revision) VALUES (1, 0);

        CREATE TABLE IF NOT EXISTS workbench_modules (
            module_id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL,
            locked INTEGER NOT NULL DEFAULT 0,
            payload_json TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS workbench_domains (
            domain_id TEXT PRIMARY KEY,
            dirty INTEGER NOT NULL DEFAULT 0,
            payload_json TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );",
    )
    .map_err(|e| CodialError::internal(format!("failed to init workbench tables: {e}")))
}

pub fn current_revision(conn: &Connection) -> Result<Revision> {
    let rev: i64 = conn
        .query_row(
            "SELECT revision FROM workbench_state WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("failed to read workbench revision: {e}")))?
        .unwrap_or(0);
    Ok(Revision(rev.max(0) as u64))
}

fn bump_revision_tx(tx: &Transaction<'_>, expected: Option<Revision>) -> Result<Revision> {
    let cur = current_revision(tx)?;
    if let Some(exp) = expected {
        if cur != exp {
            return Err(CodialError::conflict(format!(
                "工作台规划版本冲突：期望 {}，当前 {}",
                exp.value(),
                cur.value()
            )));
        }
    }
    let next = cur.next();
    tx.execute(
        "UPDATE workbench_state SET revision = ?1 WHERE id = 1",
        [next.value() as i64],
    )
    .map_err(|e| CodialError::internal(format!("failed to bump workbench revision: {e}")))?;
    bump_workspace_revision(tx)?;
    Ok(next)
}

pub fn list_modules(conn: &Connection) -> Result<Vec<BusinessModule>> {
    let mut stmt = conn
        .prepare(
            "SELECT payload_json FROM workbench_modules ORDER BY project_id ASC, module_id ASC",
        )
        .map_err(|e| CodialError::internal(format!("failed to query workbench_modules: {e}")))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| CodialError::internal(format!("failed to iterate workbench_modules: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        let raw = row.map_err(|e| CodialError::internal(format!("decode module row: {e}")))?;
        let m: BusinessModule = serde_json::from_str(&raw)
            .map_err(|e| CodialError::internal(format!("corrupted module json: {e}")))?;
        out.push(m);
    }
    Ok(out)
}

pub fn upsert_module_tx(
    tx: &Transaction<'_>,
    module: &BusinessModule,
    expected_revision: Revision,
    force_override_lock: bool,
    now: &str,
) -> Result<Revision> {
    if !force_override_lock {
        let existing_locked: Option<i64> = tx
            .query_row(
                "SELECT locked FROM workbench_modules WHERE module_id = ?1",
                [module.id.as_str()],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| CodialError::internal(format!("failed to check module lock: {e}")))?;
        if existing_locked == Some(1) {
            return Err(CodialError::conflict(format!(
                "业务模块 {} 已被人工锁定，无法自动覆盖",
                module.id
            )));
        }
    }
    let next_rev = bump_revision_tx(tx, Some(expected_revision))?;
    let payload = serde_json::to_string(module)
        .map_err(|e| CodialError::internal(format!("failed to serialize module: {e}")))?;
    tx.execute(
        "INSERT INTO workbench_modules (module_id, project_id, locked, payload_json, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(module_id) DO UPDATE SET
           project_id = excluded.project_id,
           locked = excluded.locked,
           payload_json = excluded.payload_json,
           updated_at = excluded.updated_at",
        params![
            module.id,
            module.project_id.as_str(),
            if module.locked { 1i64 } else { 0i64 },
            payload,
            now
        ],
    )
    .map_err(|e| CodialError::internal(format!("failed to upsert module: {e}")))?;
    Ok(next_rev)
}

pub fn list_domains(conn: &Connection) -> Result<Vec<BusinessDomain>> {
    let mut stmt = conn
        .prepare("SELECT payload_json FROM workbench_domains ORDER BY domain_id ASC")
        .map_err(|e| CodialError::internal(format!("failed to query workbench_domains: {e}")))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| CodialError::internal(format!("failed to iterate workbench_domains: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        let raw = row.map_err(|e| CodialError::internal(format!("decode domain row: {e}")))?;
        let d: BusinessDomain = serde_json::from_str(&raw)
            .map_err(|e| CodialError::internal(format!("corrupted domain json: {e}")))?;
        out.push(d);
    }
    Ok(out)
}

pub fn upsert_domain_tx(
    tx: &Transaction<'_>,
    domain: &BusinessDomain,
    expected_revision: Revision,
    now: &str,
) -> Result<Revision> {
    if domain.id.trim().is_empty() || domain.name.trim().is_empty() {
        return Err(CodialError::invalid_input("业务域 ID 和名称不能为空"));
    }
    let next_rev = bump_revision_tx(tx, Some(expected_revision))?;
    let payload = serde_json::to_string(domain)
        .map_err(|e| CodialError::internal(format!("failed to serialize domain: {e}")))?;
    tx.execute(
        "INSERT INTO workbench_domains (domain_id, dirty, payload_json, updated_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(domain_id) DO UPDATE SET
           dirty = excluded.dirty,
           payload_json = excluded.payload_json,
           updated_at = excluded.updated_at",
        params![
            domain.id,
            if domain.dirty { 1i64 } else { 0i64 },
            payload,
            now
        ],
    )
    .map_err(|e| CodialError::internal(format!("failed to upsert domain: {e}")))?;
    Ok(next_rev)
}

/// Removes active modules belonging to `project_id` and marks referencing business domains dirty
/// while preserving historical invalid references for inspection.
pub fn purge_project_tx(
    tx: &Transaction<'_>,
    project_id: &ProjectId,
    now: &str,
) -> Result<Revision> {
    tx.execute(
        "DELETE FROM workbench_modules WHERE project_id = ?1",
        [project_id.as_str()],
    )
    .map_err(|e| CodialError::internal(format!("failed to delete project modules: {e}")))?;

    let domains = list_domains(tx)?;
    for mut d in domains {
        let mut affected = false;
        for m in &mut d.members {
            if m.project_id == project_id.as_str() && !m.invalid {
                m.invalid = true;
                affected = true;
            }
        }
        if affected {
            d.dirty = true;
            let payload = serde_json::to_string(&d)
                .map_err(|e| CodialError::internal(format!("serialize dirty domain: {e}")))?;
            tx.execute(
                "UPDATE workbench_domains SET dirty = 1, payload_json = ?1, updated_at = ?2 WHERE domain_id = ?3",
                params![payload, now, d.id],
            )
            .map_err(|e| CodialError::internal(format!("mark domain dirty: {e}")))?;
        }
    }

    bump_revision_tx(tx, None)
}

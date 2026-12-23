use super::{note_key, Decision, Reviews};
use anyhow::{ensure, Result};
use codial_shared::sqlite::rusqlite::{params, Connection, TransactionBehavior};
use serde_json::Value;
use std::path::Path;

pub fn has(db: &Connection, name: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?)",
        [name],
        |r| r.get(0),
    )?)
}

pub fn load(root: &Path) -> Result<Reviews> {
    let store = Reviews::default();
    if root.as_os_str().is_empty() {
        return Ok(store);
    }
    let path = codial_shared::sqlite::state_path(root);
    if !path.try_exists()? {
        return Ok(store);
    }
    let mut db = codial_shared::sqlite::open_ro(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
    let tx = db.transaction()?;
    load_tx(&tx)
}
fn load_tx(tx: &codial_shared::sqlite::rusqlite::Transaction<'_>) -> Result<Reviews> {
    let mut store = Reviews::default();
    if !has(tx, "review_state")? {
        return Ok(store);
    }
    store.revision = tx.query_row("SELECT revision FROM review_state WHERE id=1", [], |r| {
        r.get(0)
    })?;
    let tables = ["review_decisions", "review_notes", "review_history"];
    for (index, table) in tables.iter().enumerate() {
        if !has(tx, table)? {
            continue;
        }
        for row in read_rows(tx, table)? {
            match index {
                0 => {
                    let d: Decision = serde_json::from_value(row)?;
                    store.decisions.insert(d.target.key(), d);
                }
                1 => {
                    store.notes.insert(note_key(&row["target"]), row);
                }
                _ => store.history.push(row),
            }
        }
    }
    Ok(store)
}

pub fn save(root: &Path, store: &Reviews) -> Result<()> {
    let mut db = codial_shared::sqlite::open_rw(&codial_shared::sqlite::state_path(root))
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    save_tx(&tx, store)?;
    tx.commit()?;
    Ok(())
}
fn save_tx(tx: &codial_shared::sqlite::rusqlite::Transaction<'_>, store: &Reviews) -> Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS review_state(id INTEGER PRIMARY KEY,revision INTEGER NOT NULL);
        INSERT OR IGNORE INTO review_state VALUES(1,0);
        CREATE TABLE IF NOT EXISTS review_decisions(key TEXT PRIMARY KEY,raw_json TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS review_notes(key TEXT PRIMARY KEY,raw_json TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS review_history(id TEXT PRIMARY KEY,raw_json TEXT NOT NULL);",
    )?;
    ensure!(
        tx.execute(
            "UPDATE review_state SET revision=revision+1 WHERE id=1 AND revision=?",
            [store.revision]
        )? == 1,
        "复核数据已更新，请重试"
    );
    tx.execute_batch("DELETE FROM review_decisions;DELETE FROM review_notes;")?;
    for (key, decision) in &store.decisions {
        tx.execute(
            "INSERT INTO review_decisions VALUES(?,?)",
            params![key, serde_json::to_string(decision)?],
        )?;
    }
    for (key, note) in &store.notes {
        tx.execute(
            "INSERT INTO review_notes VALUES(?,?)",
            params![key, note.to_string()],
        )?;
    }
    let start = if store.revision == 0 {
        0
    } else {
        store.history.len().saturating_sub(1)
    };
    for row in &store.history[start..] {
        if let Some(id) = row.get("id").and_then(Value::as_str) {
            tx.execute(
                "INSERT OR IGNORE INTO review_history VALUES(?,?)",
                params![id, row.to_string()],
            )?;
        }
    }

    Ok(())
}

fn read_rows(conn: &Connection, table: &str) -> Result<Vec<Value>> {
    let mut stmt = conn.prepare(&format!("SELECT raw_json FROM {table}"))?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(serde_json::from_str(&row?)?);
    }
    Ok(out)
}

pub fn purge_project_tx(
    tx: &codial_shared::sqlite::rusqlite::Transaction<'_>,
    project_id: &str,
) -> Result<bool> {
    let mut store = load_tx(tx)?;
    let prefix = format!("{project_id}:");
    let before_decisions = store.decisions.len();
    store
        .decisions
        .retain(|_, d| !d.target.unit_id.starts_with(&prefix));
    let before_notes = store.notes.len();
    store.notes.retain(|_, note| {
        let id = note["target"]["id"].as_str().unwrap_or_default();
        id != project_id
            && !id.starts_with(&prefix)
            && !id.starts_with(&format!("fc:{prefix}"))
            && !id.starts_with(&format!("auto:{prefix}"))
    });
    let changed = store.decisions.len() != before_decisions || store.notes.len() != before_notes;
    if changed {
        save_tx(tx, &store)?;
    }
    Ok(changed)
}

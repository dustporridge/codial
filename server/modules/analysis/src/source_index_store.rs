//! Private SQLite index. Missing or incompatible cache rows are ordinary misses.
use crate::snapshot_store::ProjectSourceSpec;
use anyhow::Result;
use codial_engine::model::{FileFacts, ProjectIndex};
use codial_foundation::sqlite::rusqlite::{self, params, OptionalExtension, Transaction};
use std::{collections::HashMap, path::Path};

pub fn load(root: &Path, project: &ProjectSourceSpec) -> Result<ProjectIndex> {
    let path = root.join("codial/analysis.sqlite3");
    let mut index = ProjectIndex::default();
    if !path.try_exists()? {
        return Ok(index);
    }
    let mut db = codial_foundation::sqlite::open_ro(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
    let tx = db.transaction()?;
    if !crate::review::sqlite_store::has(&tx, "file_facts")?
        || !crate::snapshot_store::has_sources(&tx)?
    {
        return Ok(index);
    }
    let id = &project.id;
    let source: Option<String> = tx
        .query_row(
            "SELECT source FROM project_signatures WHERE project_id=?",
            [id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten();
    if source.as_deref() != Some(crate::snapshot_store::source(project)?.as_str()) {
        return Ok(index);
    }
    let mut stmt = tx.prepare("SELECT file,body FROM file_facts WHERE project_id=?")?;
    let mut rows = stmt.query([id])?;
    while let Some(row) = rows.next()? {
        if let Ok(file) = serde_json::from_str::<FileFacts>(&row.get::<_, String>(1)?) {
            index.files.insert(row.get(0)?, file);
        }
    }
    if crate::review::sqlite_store::has(&tx, "binding_index")? {
        if let Some(body) = tx
            .query_row(
                "SELECT body FROM binding_index WHERE project_id=?",
                [id],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            index.bindings = serde_json::from_str(&body).unwrap_or_default();
        }
    }
    Ok(index)
}

pub(super) fn save(tx: &Transaction, id: &str, index: &ProjectIndex) -> Result<()> {
    let mut old = tx
        .prepare("SELECT file,hash FROM file_facts WHERE project_id=?")?
        .query_map([id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    let mut upsert =
        tx.prepare("INSERT OR REPLACE INTO file_facts(project_id,file,hash,body) VALUES(?,?,?,?)")?;
    for (file, raw) in &index.files {
        let Some(first) = raw.declarations.first() else {
            continue;
        };
        if old.remove(file).as_ref() != Some(&first.source_hash) || index.reparsed.contains(file) {
            upsert.execute(params![
                id,
                file,
                first.source_hash,
                serde_json::to_string(raw)?
            ])?;
        }
    }
    for file in old.keys() {
        tx.execute(
            "DELETE FROM file_facts WHERE project_id=? AND file=?",
            params![id, file],
        )?;
    }
    tx.execute("INSERT INTO binding_index(project_id,body) VALUES(?,?) ON CONFLICT(project_id) DO UPDATE SET body=excluded.body WHERE body!=excluded.body",params![id,serde_json::to_string(&index.bindings)?])?;
    Ok(())
}

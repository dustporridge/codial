use anyhow::{ensure, Context, Result};
pub struct ProjectSourceSpec {
    pub id: String,
    pub source_key: String,
}

use codial_foundation::sqlite::rusqlite::{self, params, Connection, TransactionBehavior};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

const SECTIONS: [&str; 5] = ["units", "entries", "chains", "links", "methodEdges"];

// An ID can be reused after removal. Only reuse units from the same source and scan settings.
pub fn source(project: &ProjectSourceSpec) -> Result<String> {
    Ok(project.source_key.clone())
}

pub fn has_sources(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('project_signatures') WHERE name='source')",
        [],
        |r| r.get(0),
    )?)
}

pub fn load(mut db: Connection) -> Result<Value> {
    let tx = db.transaction()?;
    let raw: String = tx.query_row("SELECT metadata FROM snapshot_meta WHERE id=1", [], |r| {
        r.get(0)
    })?;
    let mut value: Value = serde_json::from_str(&raw)?;
    ensure!(value["version"] == 4, "Incompatible Rust snapshot");
    let mut stmt = tx.prepare(
        "SELECT body FROM analysis_rows WHERE section=? AND project_id=? ORDER BY ordinal",
    )?;
    for section in SECTIONS {
        let mut values = Vec::new();
        for project in value["projectConfig"]
            .as_array()
            .context("Missing project list")?
        {
            let mut rows = stmt.query(params![section, project["id"].as_str()])?;
            while let Some(row) = rows.next()? {
                values.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
            }
        }
        value[section] = Value::Array(values);
    }
    value["modules"] = json!([]);
    value["tables"] = json!([]);
    Ok(value)
}

pub fn commit(
    mut db: Connection,
    data: &Value,
    projects: &[ProjectSourceSpec],
    project_config_json: &Value,
    signatures: &BTreeMap<String, String>,
    indexes: &BTreeMap<String, codial_engine::model::ProjectIndex>,
) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS snapshot_meta(id INTEGER PRIMARY KEY,metadata TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS project_signatures(project_id TEXT PRIMARY KEY,digest TEXT NOT NULL,source TEXT);
        CREATE TABLE IF NOT EXISTS file_facts(project_id TEXT NOT NULL,file TEXT NOT NULL,hash TEXT NOT NULL,body TEXT NOT NULL,PRIMARY KEY(project_id,file)) WITHOUT ROWID;
        CREATE TABLE IF NOT EXISTS binding_index(project_id TEXT PRIMARY KEY,body TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS analysis_rows(
            project_id TEXT NOT NULL,section TEXT NOT NULL,ordinal INTEGER NOT NULL,entity_id TEXT,
            category TEXT,layer TEXT,body TEXT NOT NULL,PRIMARY KEY(project_id,section,ordinal)
        ) WITHOUT ROWID;
        CREATE INDEX IF NOT EXISTS by_project ON analysis_rows(section,project_id,category,layer);
        CREATE INDEX IF NOT EXISTS by_entity ON analysis_rows(section,entity_id);"
    )?;
    if !has_sources(&tx)? {
        // Earlier Rust previews did not record source identity. A NULL source forces a cache miss.
        tx.execute("ALTER TABLE project_signatures ADD COLUMN source TEXT", [])?;
    }
    let sources = projects
        .iter()
        .map(|p| Ok((p.id.as_str(), source(p)?)))
        .collect::<Result<HashMap<_, _>>>()?;
    let mut keep = HashSet::new();
    {
        let mut old = tx.prepare("SELECT project_id,digest,source FROM project_signatures")?;
        let previous: Vec<(String, String, Option<String>)> = old
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, digest, saved_source) in previous {
            if signatures.get(&id) == Some(&digest)
                && sources.get(id.as_str()) == saved_source.as_ref()
            {
                keep.insert(id);
            } else {
                if !signatures.contains_key(&id)
                    || sources.get(id.as_str()) != saved_source.as_ref()
                {
                    tx.execute("DELETE FROM file_facts WHERE project_id=?", [&id])?;
                    tx.execute("DELETE FROM binding_index WHERE project_id=?", [&id])?;
                }
                tx.execute("DELETE FROM analysis_rows WHERE project_id=?", [&id])?;
                tx.execute("DELETE FROM project_signatures WHERE project_id=?", [&id])?;
            }
        }
    }
    for (id, digest) in signatures {
        if !keep.contains(id) {
            tx.execute(
                "INSERT INTO project_signatures(project_id,digest,source) VALUES(?,?,?)",
                params![
                    id,
                    digest,
                    sources.get(id.as_str()).context("Missing project source")?
                ],
            )?;
        }
    }
    for (project, index) in indexes {
        crate::source_index_store::save(&tx, project, index)?;
    }
    let mut meta = json!({});
    for (key, value) in data.as_object().context("Invalid facts")? {
        if !SECTIONS.contains(&key.as_str()) && !matches!(key.as_str(), "tables" | "modules") {
            meta[key] = value.clone();
        }
    }
    meta["projectConfig"] = project_config_json.clone();
    tx.execute(
        "INSERT OR REPLACE INTO snapshot_meta(id,metadata) VALUES(1,?1)",
        [meta.to_string()],
    )?;
    if keep.len() < signatures.len() {
        let owners: HashMap<_, _> = data["units"]
            .as_array()
            .context("Missing units")?
            .iter()
            .filter_map(|u| Some((u["id"].as_str()?, u["projectId"].as_str()?)))
            .collect();
        let mut insert=tx.prepare("INSERT INTO analysis_rows(project_id,section,ordinal,entity_id,category,layer,body) VALUES(?,?,?,?,?,?,?)")?;
        for section in SECTIONS {
            for (index, row) in data[section]
                .as_array()
                .context("Missing analysis rows")?
                .iter()
                .enumerate()
            {
                let project = row["projectId"]
                    .as_str()
                    .or_else(|| {
                        let source = row["from"].as_str()?;
                        let id = if section == "methodEdges" {
                            source.rsplit_once('#')?.0
                        } else {
                            source
                        };
                        owners.get(id).copied()
                    })
                    .context("Cannot resolve project for analysis row")?;
                if keep.contains(project) {
                    continue;
                }
                insert.execute(params![
                    project,
                    section,
                    index,
                    row["id"].as_str(),
                    row["role"]["category"].as_str(),
                    row["role"]["layer"].as_str(),
                    row.to_string()
                ])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn purge_project(mut db: Connection, project_id: &str) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let has_rows: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='analysis_rows')",
        [],
        |r| r.get(0),
    )?;
    for table in ["file_facts", "binding_index"] {
        if crate::review::sqlite_store::has(&tx, table)? {
            tx.execute(
                &format!("DELETE FROM {table} WHERE project_id=?"),
                [project_id],
            )?;
        }
    }
    if has_rows {
        tx.execute("DELETE FROM analysis_rows WHERE project_id=?", [project_id])?;
    }
    let has_sigs: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='project_signatures')",
        [],
        |r| r.get(0),
    )?;
    if has_sigs {
        tx.execute(
            "DELETE FROM project_signatures WHERE project_id=?",
            [project_id],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// A skipped project retains its complete static projection, including registration
/// links and diagnostics. Never rebuild it from the effective, reviewed view.
pub fn preserve(
    root: &std::path::Path,
    project: &ProjectSourceSpec,
) -> Result<codial_engine::model::Analysis> {
    let mut result = codial_engine::model::Analysis::default();
    let path = root.join("codial/analysis.sqlite3");
    if !path.try_exists()? {
        return Ok(result);
    }
    let mut db = codial_foundation::sqlite::open_ro(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
    let tx = db.transaction()?;
    if !has_sources(&tx)? {
        return Ok(result);
    }
    let id = &project.id;
    let same: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_signatures WHERE project_id=? AND source=?)",
        params![id, source(project)?],
        |r| r.get(0),
    )?;
    if !same {
        return Ok(result);
    }
    let mut stmt = tx.prepare(
        "SELECT section,body FROM analysis_rows WHERE project_id=? ORDER BY section,ordinal",
    )?;
    let mut rows = stmt.query([id])?;
    while let Some(row) = rows.next()? {
        let body = row.get::<_, String>(1)?;
        match row.get::<_, String>(0)?.as_str() {
            "units" => result.units.push(serde_json::from_str(&body)?),
            "entries" => result.entries.push(serde_json::from_str(&body)?),
            "chains" => result.chains.push(serde_json::from_str(&body)?),
            "links" => result.links.push(serde_json::from_str(&body)?),
            "methodEdges" => result.method_edges.push(serde_json::from_str(&body)?),
            _ => {}
        }
    }
    let meta: String = tx.query_row("SELECT metadata FROM snapshot_meta WHERE id=1", [], |r| {
        r.get(0)
    })?;
    let data: Value = serde_json::from_str(&meta)?;
    for issue in data["parseIssues"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["projectId"] == *id)
    {
        result
            .parse_issues
            .push(serde_json::from_value(issue.clone())?);
    }
    result.reused = result.units.len();
    Ok(result)
}

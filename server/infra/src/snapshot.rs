use anyhow::{ensure, Context, Result};
use codial_domain::workspace::{ProjectConfig, WorkspaceConfig};
use rusqlite::{params, Connection, TransactionBehavior};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

const SECTIONS: [&str; 5] = ["units", "entries", "chains", "links", "methodEdges"];

// An ID can be reused after removal. Only reuse units from the same source and scan settings.
pub fn source(project: &ProjectConfig) -> Result<String> {
    Ok(serde_json::to_string(&(
        &project.path,
        &project.scan,
        project.extra.get("stacks"),
    ))?)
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
    config: &WorkspaceConfig,
    signatures: &BTreeMap<String, String>,
) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS snapshot_meta(id INTEGER PRIMARY KEY,metadata TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS project_signatures(project_id TEXT PRIMARY KEY,digest TEXT NOT NULL,source TEXT);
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
    let sources = config
        .projects
        .iter()
        .map(|p| Ok((p.id.0.as_str(), source(p)?)))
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
    let mut meta = json!({});
    for (key, value) in data.as_object().context("Invalid facts")? {
        if !SECTIONS.contains(&key.as_str()) && !matches!(key.as_str(), "tables" | "modules") {
            meta[key] = value.clone();
        }
    }
    meta["projectConfig"] = serde_json::to_value(&config.projects)?;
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

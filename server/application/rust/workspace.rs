use anyhow::{bail, ensure, Context, Result};
use codial_engine::scan;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub struct Workspace {
    pub(crate) config: Value,
    pub root: PathBuf,
    pub name: String,
    pub projects: Vec<Value>,
}

pub fn init(root: &Path, projects: &[PathBuf]) -> Result<()> {
    let mut rows = Vec::new();
    for (i, dir) in projects.iter().enumerate() {
        ensure!(dir.is_dir(), "Not a project directory: {}", dir.display());
        let absolute = std::path::absolute(dir)?;
        rows.push(json!({"id":format!("project-{}",i+1),"name":dir.file_name().unwrap_or_default().to_string_lossy(),
            "path":absolute,"scan":{"stacks":["java","vue"]}}));
    }
    let folder = root.join("codial");
    fs::create_dir_all(&folder)?;
    let payload = json!({"version":1,"name":root.file_name().unwrap_or_default().to_string_lossy(),
        "projects":rows,"modules":[],"databases":[],"standards":[],"staleDays":14});
    let mut file = fs::File::create_new(folder.join("workspace.json"))?;
    file.write_all(&serde_json::to_vec_pretty(&payload)?)?;
    Ok(())
}

fn read_rows(db: &Connection, table: &str) -> Result<Vec<Value>> {
    let mut stmt = db.prepare(&format!("SELECT raw_json FROM {table} ORDER BY rowid"))?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        out.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
    }
    Ok(out)
}

impl Workspace {
    pub fn open(root: PathBuf) -> Result<Self> {
        let path = root.join("codial/workspace.json");
        let cfg: Value =
            serde_json::from_slice(&fs::read(&path).with_context(|| path.display().to_string())?)?;
        Self::from_config(root, cfg)
    }

    pub(crate) fn from_config(root: PathBuf, cfg: Value) -> Result<Self> {
        let name = cfg["name"].as_str().unwrap_or("Codial").to_owned();
        let mut projects = Vec::new();
        let mut ids = HashSet::new();
        for p in cfg["projects"].as_array().context("Missing projects")? {
            let id = p["id"].as_str().context("Missing project ID")?;
            ensure!(
                !id.is_empty() && ids.insert(id),
                "Invalid or duplicate project ID"
            );
            let absolute = root.join(p["path"].as_str().context("Missing project path")?);
            let stacks = p
                .pointer("/scan/stacks")
                .or_else(|| p.get("stacks"))
                .cloned()
                .unwrap_or(json!([]));
            projects.push(
                json!({"id":id,"name":p["name"],"path":p["path"],"absolutePath":absolute,
                "exists":absolute.is_dir(),"stacks":stacks}),
            );
        }
        Ok(Self {
            root,
            name,
            projects,
            config: cfg,
        })
    }

    pub(crate) fn empty(&self) -> Value {
        json!({"version":4,"project":{"name":self.name,"path":self.root},"projects":[],"units":[],
            "entries":[],"chains":[],"tables":[],"modules":[],"links":[],"methodEdges":[]})
    }

    fn snapshot_path(&self) -> PathBuf {
        self.root.join("codial/rust-preview.db")
    }

    pub(crate) fn reconcile(&self, facts: &mut Value) {
        let ids: HashSet<&str> = self
            .projects
            .iter()
            .filter_map(|p| p["id"].as_str())
            .collect();
        for key in ["units", "entries", "chains"] {
            if let Some(rows) = facts[key].as_array_mut() {
                rows.retain(|item| {
                    item["projectId"]
                        .as_str()
                        .is_some_and(|id| ids.contains(id))
                });
            }
        }
        let units: HashSet<String> = facts["units"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|u| u["id"].as_str().map(str::to_owned))
            .collect();
        for key in ["links", "methodEdges"] {
            if let Some(rows) = facts[key].as_array_mut() {
                rows.retain(|edge| {
                    ["from", "to"].iter().all(|field| {
                        edge[*field].as_str().is_some_and(|id| {
                            units.contains(id.split('#').next().unwrap_or_default())
                        })
                    })
                });
            }
        }
        facts["projects"] = self.status(facts)["projects"].take();
    }

    pub fn load(&self, original: bool) -> Result<Value> {
        let read = OpenFlags::SQLITE_OPEN_READ_ONLY;
        if !original && self.snapshot_path().try_exists()? {
            let db = Connection::open_with_flags(self.snapshot_path(), read)?;
            let text: String =
                db.query_row("SELECT data FROM snapshots WHERE id=1", [], |r| r.get(0))?;
            let mut data: Value = serde_json::from_str(&text)?;
            ensure!(data["version"] == 4, "Incompatible Rust snapshot");
            if let Some(saved) = data
                .as_object_mut()
                .and_then(|obj| obj.remove("projectConfig"))
            {
                if saved != self.config["projects"] {
                    let previous: std::collections::HashMap<_, _> = saved
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|p| Some((p["id"].as_str()?, p)))
                        .collect();
                    // Do not show stale results if a removed ID was reused for another source root.
                    let valid: HashSet<_> = self.config["projects"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|p| {
                            let id = p["id"].as_str()?;
                            let prior = previous.get(id)?;
                            (p["path"] == prior["path"] && p["scan"] == prior["scan"]).then_some(id)
                        })
                        .collect();
                    for key in ["units", "entries", "chains"] {
                        if let Some(rows) = data[key].as_array_mut() {
                            rows.retain(|row| {
                                row["projectId"]
                                    .as_str()
                                    .is_some_and(|id| valid.contains(id))
                            });
                        }
                    }
                    self.reconcile(&mut data);
                }
            }
            return Ok(data);
        }
        let path = self.root.join("codial/codial.db");
        let mut facts = self.empty();
        if path.try_exists()? {
            let mut db = Connection::open_with_flags(path, read)?;
            let tx = db.transaction()?;
            // Read both metadata entries under one snapshot, just like the TS store.
            let meta = |key: &str| -> Result<Option<Value>> {
                let raw: Option<String> = tx
                    .query_row("SELECT value FROM meta WHERE key=?1", [key], |row| {
                        row.get(0)
                    })
                    .optional()?;
                Ok(raw
                    .map(|text| serde_json::from_str::<Value>(&text))
                    .transpose()?)
            };
            if let Some(mut saved) = meta("facts_json")? {
                ensure!(saved["version"] == 4, "Unsupported original facts version");
                if let Some(links) = meta("links_json")? {
                    ensure!(links.is_array(), "Invalid links_json");
                    saved["links"] = links;
                    if !original {
                        self.reconcile(&mut saved);
                    }
                    return Ok(saved);
                }
                facts = saved;
            } else {
                for (key, table) in [
                    ("units", "units"),
                    ("entries", "entries"),
                    ("chains", "raw_chains"),
                    ("modules", "modules"),
                    ("tables", "db_tables"),
                ] {
                    facts[key] = Value::Array(read_rows(&tx, table)?);
                }
            }
            let mut stmt = tx.prepare("SELECT from_id,to_id,kind,via,confidence,table_key,note FROM code_links ORDER BY id")?;
            let links = stmt.query_map([], |r| Ok(json!({"from":r.get::<_,String>(0)?,"to":r.get::<_,String>(1)?,
                "kind":r.get::<_,String>(2)?,"via":r.get::<_,Option<String>>(3)?,"confidence":r.get::<_,f64>(4)?,
                "tableKey":r.get::<_,Option<String>>(5)?,"note":r.get::<_,Option<String>>(6)?})))?;
            facts["links"] = Value::Array(links.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        if !original {
            self.reconcile(&mut facts);
        }
        facts["projects"] = self.status(&facts)["projects"].take();
        Ok(facts)
    }

    pub fn scan(&self) -> Result<Value> {
        let mut data = self.empty();
        for p in &self.projects {
            let stacks: Vec<String> = serde_json::from_value(p["stacks"].clone())?;
            if stacks.iter().any(|s| !matches!(s.as_str(), "java" | "vue")) {
                bail!(
                    "Native scan currently supports java and vue only: {}",
                    p["id"]
                );
            }
            let result = scan::project(
                p["id"].as_str().unwrap(),
                Path::new(p["absolutePath"].as_str().unwrap()),
                &stacks,
            )?;
            for (key, values) in [
                ("units", result.units),
                ("entries", result.entries),
                ("links", result.links),
                ("chains", result.chains),
            ] {
                data[key].as_array_mut().unwrap().extend(values);
            }
        }
        data["projects"] = self.status(&data)["projects"].take();
        data["generatedAt"] = json!(chrono::Utc::now().to_rfc3339());
        let mut db = Connection::open(self.snapshot_path())?;
        let tx = db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS snapshots(id INTEGER PRIMARY KEY,data TEXT NOT NULL)",
        )?;
        data["projectConfig"] = self.config["projects"].clone();
        tx.execute(
            "INSERT OR REPLACE INTO snapshots(id,data) VALUES(1,?1)",
            [serde_json::to_string(&data)?],
        )?;
        tx.commit()?;
        data.as_object_mut().unwrap().remove("projectConfig");
        Ok(data)
    }

    pub fn status(&self, data: &Value) -> Value {
        let count = |key: &str| data[key].as_array().map_or(0, Vec::len);
        let mut projects = self.projects.clone();
        for (key, field) in [("units", "unitCount"), ("entries", "entryCount")] {
            let mut counts = std::collections::HashMap::new();
            for item in data[key].as_array().into_iter().flatten() {
                if let Some(id) = item["projectId"].as_str() {
                    *counts.entry(id).or_insert(0usize) += 1;
                }
            }
            for p in &mut projects {
                p[field] = json!(counts
                    .get(p["id"].as_str().unwrap_or_default())
                    .copied()
                    .unwrap_or_default());
            }
        }
        for p in &mut projects {
            p["routeCount"] = p["entryCount"].clone();
            p["tableCount"] = json!(0);
        }
        json!({"project":self.name,"projects":projects,"modules":data["modules"],"totals":{
            "projects":self.projects.len(),"units":count("units"),"routes":count("entries"),
            "tables":count("tables"),"modules":count("modules")}})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loads_v4_metadata_and_keeps_the_original_accessible() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        init(tmp.path(), &[])?;
        let ws = Workspace::open(tmp.path().to_owned())?;
        let db = Connection::open(tmp.path().join("codial/codial.db"))?;
        db.execute_batch("CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL)")?;
        let facts =
            json!({"version":4,"units":[{"id":"original"}],"methodEdges":[{"from":"a","to":"b"}]});
        db.execute(
            "INSERT INTO meta VALUES('facts_json',?1)",
            [facts.to_string()],
        )?;
        db.execute("INSERT INTO meta VALUES('links_json','[]')", [])?;
        let original = ws.load(true)?;
        assert_eq!(original["methodEdges"], facts["methodEdges"]);
        ws.scan()?;
        assert_eq!(ws.load(false)?["units"], json!([]));
        assert_eq!(ws.load(true)?, original);
        db.execute("UPDATE meta SET value='{}' WHERE key='facts_json'", [])?;
        assert!(ws.load(true).is_err());
        Ok(())
    }

    #[test]
    fn snapshots_are_isolated_and_failed_scans_do_not_replace_them() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let app = tmp.path().join("app");
        fs::create_dir(&app)?;
        fs::write(app.join("Order.java"), "class Order {}")?;
        init(tmp.path(), std::slice::from_ref(&app))?;
        assert!(init(tmp.path(), &[]).is_err());
        let ws = Workspace::open(tmp.path().to_owned())?;
        let data = ws.scan()?;
        assert_eq!(data["units"][0]["file"], "Order.java");
        fs::remove_dir_all(app)?;
        assert!(ws.scan().is_err());
        assert_eq!(data, ws.load(false)?);
        assert!(!tmp.path().join("codial/codial.db").exists());
        Ok(())
    }
}

pub mod agent;
use anyhow::{ensure, Context, Result};
use codial_application::{AnalysisStore, DatabaseRepo, RegistryRepo, ReviewRepo, WorkspaceRepo};
use codial_domain::workspace::WorkspaceConfig;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::{fs, io::Write, path::Path};
use tempfile::NamedTempFile;

pub struct LocalStore;

pub fn default_workspace() -> Result<std::path::PathBuf> {
    Ok(registry::home()?.join("default"))
}

pub use agent::acp_chats;
pub use agent::acp_config;
pub use agent::agent_install;
pub use agent::agent_versions;
pub use agent::capabilities;
mod credentials;
mod database;
pub mod files;
#[cfg(windows)]
pub mod process_tree;
mod registry;
mod reviews;
use codial_domain::registry::Index;
use codial_domain::review::Reviews;
impl DatabaseRepo for LocalStore {
    fn database_read(&self, root: &Path, key: &str, id: &str) -> Result<Value> {
        database::read(root, key, id)
    }
    fn database_write(&self, root: &Path, action: &str, id: &str, data: &Value) -> Result<()> {
        database::write(root, action, id, data)
    }
    fn inspect_tables(&self, root: &Path, profile: &Value, options: &Value) -> Result<Value> {
        database::inspect(root, profile, options)
    }
}

impl ReviewRepo for LocalStore {
    fn create_asset(&self, root: &Path, folder: &str, stem: &str, content: &str) -> Result<String> {
        files::create_asset(root, folder, stem, content)
    }
    fn reviews(&self, root: &Path) -> Result<Reviews> {
        reviews::load(root)
    }
    fn save_reviews(&self, root: &Path, store: &Reviews) -> Result<()> {
        reviews::save(root, store)
    }
}

impl RegistryRepo for LocalStore {
    fn index(&self) -> Result<Index> {
        registry::load()
    }
    fn save_index(&self, previous: &Index, next: &Index) -> Result<()> {
        registry::save(previous, next)
    }
    fn workspace_base(&self) -> Result<std::path::PathBuf> {
        registry::base()
    }
}

impl WorkspaceRepo for LocalStore {
    fn create(&self, root: &Path, config: &WorkspaceConfig) -> Result<()> {
        let folder = root.join("codial");
        fs::create_dir_all(&folder)?;
        let mut file = NamedTempFile::new_in(&folder)?;
        serde_json::to_writer_pretty(&mut file, config)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(folder.join("workspace.json"))?;
        Ok(())
    }
    fn read(&self, root: &Path) -> Result<WorkspaceConfig> {
        let path = root.join("codial/workspace.json");
        Ok(serde_json::from_slice(
            &fs::read(&path).with_context(|| path.display().to_string())?,
        )?)
    }
    fn save(&self, root: &Path, previous: &WorkspaceConfig, next: &WorkspaceConfig) -> Result<()> {
        let folder = root.join("codial");
        let path = folder.join("workspace.json");
        let mut tmp = NamedTempFile::new_in(&folder)?;
        serde_json::to_writer_pretty(&mut tmp, next)?;
        tmp.write_all(b"\n")?;
        tmp.as_file()
            .set_permissions(fs::metadata(&path)?.permissions())?;
        tmp.as_file().sync_all()?;
        ensure!(
            &self.read(root)? == previous,
            "工作区配置已由其他进程更新，请重新加载"
        );
        tmp.persist(path)?;
        Ok(())
    }
}

impl AnalysisStore for LocalStore {
    fn preserved_project(
        &self,
        root: &Path,
        project: &codial_domain::workspace::ProjectConfig,
    ) -> Result<codial_domain::analysis::Analysis> {
        snapshot::preserve(root, project)
    }
    fn source_index(
        &self,
        root: &Path,
        project: &codial_domain::workspace::ProjectConfig,
    ) -> Result<codial_domain::analysis::ProjectIndex> {
        source_index::load(root, project)
    }
    fn cached_units(
        &self,
        root: &Path,
        project: &codial_domain::workspace::ProjectConfig,
    ) -> Result<std::collections::HashMap<String, codial_domain::analysis::CodeUnit>> {
        let mut cache = std::collections::HashMap::new();
        let path = root.join("codial/analysis.sqlite3");
        if !path.try_exists()? {
            return Ok(cache);
        }
        let db = open_sqlite_readonly(&path)?;
        if snapshot::has_sources(&db)? {
            let mut query = db.prepare(
                "SELECT body FROM analysis_rows JOIN project_signatures USING (project_id)
                          WHERE project_id=? AND section='units' AND source=?",
            )?;
            let mut rows =
                query.query(rusqlite::params![project.id.0, snapshot::source(project)?])?;
            while let Some(row) = rows.next()? {
                // 跳过不兼容的历史解析缓存，下一次扫描会重新生成。
                if let Ok(unit) = serde_json::from_str::<codial_domain::analysis::CodeUnit>(
                    &row.get::<_, String>(0)?,
                ) {
                    // One source file may declare several types.
                    cache.insert(unit.id.clone(), unit);
                }
            }
        }
        Ok(cache)
    }

    fn load(&self, root: &Path, empty: Value) -> Result<Value> {
        let path = root.join("codial/analysis.sqlite3");
        if path.try_exists()? {
            let db = open_sqlite_readonly(&path)?;
            if reviews::has(&db, "snapshot_meta")? {
                return snapshot::load(db);
            }
        }
        Ok(empty)
    }
    fn commit(
        &self,
        root: &Path,
        data: &Value,
        config: &WorkspaceConfig,
        signatures: &std::collections::BTreeMap<String, String>,
        indexes: &std::collections::BTreeMap<String, codial_domain::analysis::ProjectIndex>,
    ) -> Result<()> {
        snapshot::commit(
            open_sqlite_rw(&root.join("codial/analysis.sqlite3"))?,
            data,
            config,
            signatures,
            indexes,
        )
    }
    fn purge_project(&self, root: &Path, project_id: &str) -> Result<()> {
        let path = root.join("codial/analysis.sqlite3");
        if !path.try_exists()? {
            return Ok(());
        }
        snapshot::purge_project(open_sqlite_rw(&path)?, project_id)
    }
}

pub(crate) fn open_sqlite_readonly(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(db)
}

pub(crate) fn open_sqlite_rw(path: &Path) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    let _ = db.pragma_update(None, "journal_mode", "WAL");
    let _ = db.pragma_update(None, "synchronous", "NORMAL");
    Ok(db)
}
mod snapshot;
mod source_index;
fn read_rows(db: &Connection, table: &str) -> Result<Vec<Value>> {
    let mut stmt = db.prepare(&format!("SELECT raw_json FROM {table} ORDER BY rowid"))?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        out.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
    }
    Ok(out)
}

/// Detect changes made by another local process without opening the database.
pub fn revision(root: &Path) -> [Option<(std::time::SystemTime, u64)>; 2] {
    ["codial/workspace.json", "codial/analysis.sqlite3"].map(|file| {
        let meta = fs::metadata(root.join(file)).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use codial_application::{
        projects::{AddProject, Change},
        workspace::init,
        Workspace,
    };
    use serde_json::json;
    use std::sync::Arc;
    #[test]
    fn file_facts_survive_restart_and_never_store_resolved_calls() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let app = tmp.path().join("src");
        fs::create_dir(&app)?;
        fs::write(app.join("a.py"), "def one(): pass\ndef two(): one()")?;
        fs::write(app.join("bad.py"), "def broken(:")?;
        init(&LocalStore, tmp.path(), &[app.clone()])?;
        let ws = Workspace::open(tmp.path().to_owned(), Arc::new(LocalStore))?;
        let cold = ws.scan()?;
        assert_eq!(cold["parseIssues"].as_array().unwrap().len(), 1);
        let project = &ws.config.projects[0];
        let cache = LocalStore.source_index(tmp.path(), project)?;
        assert!(cache.files["a.py"].declarations[0]
            .methods
            .iter()
            .flat_map(|m| &m.calls)
            .all(|c| c.resolution.is_none()));
        let warm = ws.reopen()?.scan()?;
        assert_eq!(warm["units"], cold["units"]);
        assert_eq!(warm["parseIssues"], cold["parseIssues"]);
        assert_eq!(warm["analysisCache"]["reusedCallTargets"], 1);
        fs::remove_file(app.join("bad.py"))?;
        ws.scan()?;
        assert_eq!(LocalStore.source_index(tmp.path(), project)?.files.len(), 1);
        LocalStore.purge_project(tmp.path(), &project.id.0)?;
        assert!(LocalStore
            .source_index(tmp.path(), project)?
            .files
            .is_empty());
        Ok(())
    }
    #[test]
    fn partial_scan_keeps_skipped_diagnostics_and_repairs_unreadable_facts() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        fs::create_dir(&a)?;
        fs::create_dir(&b)?;
        fs::write(a.join("first.py"), "def bad(:")?;
        fs::write(b.join("second.py"), "def work(): pass")?;
        init(&LocalStore, tmp.path(), &[a, b])?;
        let ws = Workspace::open(tmp.path().to_owned(), Arc::new(LocalStore))?;
        let cold = ws.scan()?;
        let partial = ws.scan_with(codial_domain::workspace::ScanOptions {
            projects: vec![ws.config.projects[1].id.0.clone()],
            ..Default::default()
        })?;
        assert_eq!(partial["parseIssues"], cold["parseIssues"]);
        assert_eq!(partial["units"], cold["units"]);
        let db = open_sqlite_rw(&tmp.path().join("codial/analysis.sqlite3"))?;
        db.execute(
            "UPDATE file_facts SET body='not json' WHERE file='first.py'",
            [],
        )?;
        db.execute("UPDATE binding_index SET body='not json'", [])?;
        let repaired = ws.scan()?;
        assert_eq!(repaired["parseIssues"], cold["parseIssues"]);
        assert_eq!(repaired["scanStats"]["parsed"], 1);
        assert_eq!(ws.scan()?["scanStats"]["parsed"], 0);
        Ok(())
    }
    #[test]
    fn starts_with_an_empty_native_store() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        init(&LocalStore, tmp.path(), &[])?;
        let ws = Workspace::open(tmp.path().to_owned(), Arc::new(LocalStore))?;
        fs::write(tmp.path().join("codial/codial.db"), "unrelated")?;
        assert_eq!(ws.load()?["units"], json!([]));
        ws.scan()?;
        assert!(tmp.path().join("codial/analysis.sqlite3").is_file());
        assert_eq!(
            fs::read_to_string(tmp.path().join("codial/codial.db"))?,
            "unrelated"
        );
        Ok(())
    }
    #[test]
    fn snapshots_are_isolated_and_failed_scans_do_not_replace_them() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let app = tmp.path().join("app");
        fs::create_dir(&app)?;
        fs::write(app.join("Order.java"), "class Order {}")?;
        init(&LocalStore, tmp.path(), std::slice::from_ref(&app))?;
        assert!(init(&LocalStore, tmp.path(), &[]).is_err());
        let ws = Workspace::open(tmp.path().to_owned(), Arc::new(LocalStore))?;
        let data = ws.scan()?;
        assert_eq!(data["units"][0]["file"], "Order.java");
        fs::remove_dir_all(app)?;
        assert!(ws.scan().is_err());
        assert_eq!(data, ws.load()?);
        assert!(!tmp.path().join("codial/codial.db").exists());
        Ok(())
    }
    #[test]
    fn partial_scan_does_not_restore_another_directory_with_the_same_project_id() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let input = |name: &str, id: &str| -> Result<AddProject> {
            let path = tmp.path().join(name);
            fs::create_dir(&path)?;
            fs::write(
                path.join(format!("{name}.java")),
                format!("class {name} {{}}"),
            )?;
            Ok(AddProject {
                path: path.to_string_lossy().into_owned(),
                id: Some(id.into()),
                name: None,
                stacks: None,
            })
        };
        init(&LocalStore, tmp.path(), &[])?;
        let ws = Workspace::open(tmp.path().to_owned(), Arc::new(LocalStore))?;
        let (ws, _) = ws.import_project(input("Old", "same")?)?;
        let ws = ws.update_projects(Change::Remove(
            codial_application::projects::RemoveProject { id: "same".into() },
        ))?;
        let ws = ws.update_projects(Change::Add(input("New", "same")?))?;
        assert_eq!(ws.load()?["units"], json!([]));
        let (ws, facts) = ws.import_project(input("Other", "other")?)?;
        assert_eq!(facts["units"].as_array().unwrap().len(), 1);
        assert_eq!(facts["units"][0]["file"], "Other.java");
        assert_eq!(ws.reopen()?.load()?["units"], facts["units"]);
        let scanned = ws.scan()?;
        assert_eq!(scanned["units"][0]["file"], "New.java");
        assert_eq!(scanned["scanStats"], json!({"parsed":1,"reused":1}));
        Ok(())
    }
    #[test]
    fn preserves_unknown_settings_and_rejects_stale_edits() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let config = tmp.path().join("codial/workspace.json");
        fs::create_dir(tmp.path().join("codial"))?;
        fs::write(
            &config,
            r#"{"name":"demo","projects":[],"profiles":{"custom":true}}"#,
        )?;
        let ws = Workspace::open(tmp.path().to_owned(), Arc::new(LocalStore))?;
        let mut next = ws.clone();
        for folder in ["a", "b"] {
            let dir = tmp.path().join(folder).join("订单 API");
            fs::create_dir_all(&dir)?;
            fs::write(dir.join("Service.java"), "class Service {}")?;
            let change = || {
                Change::Add(AddProject {
                    path: dir.to_string_lossy().into_owned(),
                    name: None,
                    id: None,
                    stacks: None,
                })
            };
            next = next.update_projects(change())?;
            assert!(next.update_projects(change()).is_err());
            assert!(ws.update_projects(change()).is_err());
        }
        let reopened = Workspace::open(tmp.path().to_owned(), Arc::new(LocalStore))?;
        assert_eq!(reopened.config.extra["profiles"]["custom"], true);
        assert_eq!(reopened.projects[1].id.0, "订单-api-2");
        assert_eq!(reopened.projects[1].stacks, vec!["java"]);
        Ok(())
    }
}

pub mod spec;

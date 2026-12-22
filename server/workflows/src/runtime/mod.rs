//! Cross-module runtime facade & storage coordination built purely on the 6 business modules.
pub mod actions;
pub mod business_domains;
pub mod digest;
pub mod impact;
pub mod knowledge;
pub mod module_plan;
pub mod projects;
pub mod registry;
pub mod review_ops;
pub mod scan;
pub mod settings;
pub mod snapshot;
pub mod spec_bridge;
pub mod sync_state;
pub mod workbench_view;
pub mod workspace;

pub use codial_analysis::query;
pub use codial_workbench::navigation;
pub use codial_workbench::relations;
pub use workspace::Workspace;

use anyhow::{ensure, Context, Result};
use codial_analysis::{
    engine_facade::{Analysis, CodeUnit, ProjectIndex, UnitCache},
    review::{sqlite_store as review_sqlite, Reviews},
    snapshot_store::{self, ProjectSourceSpec},
    source_index_store,
};
use codial_foundation::sqlite::{open_ro, open_rw};
use codial_workspace::{
    config::{ProjectConfig, WorkspaceConfig},
    files,
    index::Index,
    user_registry,
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub trait WorkspaceRepo: Send + Sync {
    fn create(&self, root: &Path, config: &WorkspaceConfig) -> Result<()>;
    fn read(&self, root: &Path) -> Result<WorkspaceConfig>;
    fn save(&self, root: &Path, previous: &WorkspaceConfig, next: &WorkspaceConfig) -> Result<()>;
}

pub trait AnalysisStore: Send + Sync {
    fn preserved_project(&self, root: &Path, project: &ProjectConfig) -> Result<Analysis>;
    fn source_index(&self, root: &Path, project: &ProjectConfig) -> Result<ProjectIndex>;
    fn cached_units(&self, root: &Path, project: &ProjectConfig) -> Result<UnitCache>;
    fn load(&self, root: &Path, empty: Value) -> Result<Value>;
    fn commit(
        &self,
        root: &Path,
        data: &Value,
        config: &WorkspaceConfig,
        signatures: &BTreeMap<String, String>,
        indexes: &BTreeMap<String, ProjectIndex>,
    ) -> Result<()>;
    fn purge_project(&self, _root: &Path, _project_id: &str) -> Result<()> {
        Ok(())
    }
}

pub trait ReviewRepo: Send + Sync {
    fn reviews(&self, root: &Path) -> Result<Reviews>;
    fn save_reviews(&self, root: &Path, store: &Reviews) -> Result<()>;
    fn create_asset(&self, root: &Path, folder: &str, stem: &str, content: &str) -> Result<String>;
}

pub trait RegistryRepo: Send + Sync {
    fn index(&self) -> Result<Index>;
    fn save_index(&self, previous: &Index, next: &Index) -> Result<()>;
}

pub trait Repository:
    WorkspaceRepo + AnalysisStore + ReviewRepo + RegistryRepo + Send + Sync
{
}

impl<T> Repository for T where
    T: WorkspaceRepo + AnalysisStore + ReviewRepo + RegistryRepo + Send + Sync
{
}

pub struct LocalStore;

pub fn default_workspace() -> Result<PathBuf> {
    Ok(user_registry::home()?.join("default"))
}

pub fn revision(root: &Path) -> u64 {
    let mut h = blake3::Hasher::new();
    for rel in [
        "codial/workspace.json",
        "codial/analysis.sqlite3",
        "codial/analysis.sqlite3-wal",
        ".codial/state.sqlite3",
        ".codial/state.sqlite3-wal",
        ".codial/specs.sqlite3",
        ".codial/specs.sqlite3-wal",
    ] {
        if let Ok(meta) = fs::metadata(root.join(rel)) {
            h.update(rel.as_bytes());
            h.update(&meta.len().to_le_bytes());
            if let Ok(modified) = meta.modified() {
                if let Ok(d) = modified.duration_since(std::time::UNIX_EPOCH) {
                    h.update(&d.as_nanos().to_le_bytes());
                }
            }
        }
    }
    let bytes = h.finalize();
    u64::from_le_bytes(bytes.as_bytes()[..8].try_into().unwrap_or([0; 8]))
}

fn project_spec(p: &ProjectConfig) -> Result<ProjectSourceSpec> {
    let source_key = serde_json::to_string(&(&p.path, &p.scan, p.extra.get("stacks")))?;
    Ok(ProjectSourceSpec {
        id: p.id.0.clone(),
        source_key,
    })
}

impl ReviewRepo for LocalStore {
    fn create_asset(&self, root: &Path, folder: &str, stem: &str, content: &str) -> Result<String> {
        files::create_asset(root, folder, stem, content)
    }
    fn reviews(&self, root: &Path) -> Result<Reviews> {
        review_sqlite::load(root)
    }
    fn save_reviews(&self, root: &Path, store: &Reviews) -> Result<()> {
        review_sqlite::save(root, store)
    }
}

impl RegistryRepo for LocalStore {
    fn index(&self) -> Result<Index> {
        user_registry::load()
    }
    fn save_index(&self, previous: &Index, next: &Index) -> Result<()> {
        user_registry::save(previous, next)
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
    fn preserved_project(&self, root: &Path, project: &ProjectConfig) -> Result<Analysis> {
        let spec = project_spec(project)?;
        snapshot_store::preserve(root, &spec)
    }
    fn source_index(&self, root: &Path, project: &ProjectConfig) -> Result<ProjectIndex> {
        let spec = project_spec(project)?;
        source_index_store::load(root, &spec)
    }
    fn cached_units(&self, root: &Path, project: &ProjectConfig) -> Result<UnitCache> {
        let mut cache = HashMap::new();
        let path = root.join("codial/analysis.sqlite3");
        if !path.try_exists()? {
            return Ok(cache);
        }
        let db = open_ro(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
        if !review_sqlite::has(&db, "analysis_rows")? {
            return Ok(cache);
        }
        let mut stmt =
            db.prepare("SELECT body FROM analysis_rows WHERE section='units' AND project_id=?")?;
        let rows = stmt.query_map([project.id.0.as_str()], |r| r.get::<_, String>(0))?;
        for row in rows {
            if let Ok(unit) = serde_json::from_str::<CodeUnit>(&row?) {
                cache.insert(unit.id.clone(), unit);
            }
        }
        Ok(cache)
    }
    fn load(&self, root: &Path, empty: Value) -> Result<Value> {
        let path = root.join("codial/analysis.sqlite3");
        if !path.try_exists()? {
            return Ok(empty);
        }
        let db = open_ro(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
        if !review_sqlite::has(&db, "snapshot_meta")? {
            return Ok(empty);
        }
        snapshot_store::load(db)
    }
    fn commit(
        &self,
        root: &Path,
        data: &Value,
        config: &WorkspaceConfig,
        signatures: &BTreeMap<String, String>,
        indexes: &BTreeMap<String, ProjectIndex>,
    ) -> Result<()> {
        let path = root.join("codial/analysis.sqlite3");
        let db = open_rw(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
        let specs: Vec<ProjectSourceSpec> = config
            .projects
            .iter()
            .map(project_spec)
            .collect::<Result<_>>()?;
        let proj_json = serde_json::to_value(&config.projects)?;
        snapshot_store::commit(db, data, &specs, &proj_json, signatures, indexes)
    }
    fn purge_project(&self, root: &Path, project_id: &str) -> Result<()> {
        let path = root.join("codial/analysis.sqlite3");
        if !path.try_exists()? {
            return Ok(());
        }
        let db = open_rw(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
        for table in [
            "analysis_rows",
            "file_facts",
            "binding_index",
            "project_signatures",
        ] {
            if review_sqlite::has(&db, table)? {
                db.execute(
                    &format!("DELETE FROM {table} WHERE project_id=?"),
                    [project_id],
                )?;
            }
        }
        Ok(())
    }
}

/// Converts a `WorkspaceConfig` into the pure `WorkbenchInput` snapshot for `codial-workbench`.
pub fn workbench_input(config: &WorkspaceConfig) -> codial_workbench::WorkbenchInput {
    codial_workbench::WorkbenchInput {
        projects: config
            .projects
            .iter()
            .map(|p| codial_workbench::ProjectDescriptor {
                id: p.id.clone(),
                name: p.name.clone().unwrap_or_else(|| p.id.0.clone()),
                services: p
                    .extra
                    .get("services")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
            })
            .collect(),
        service_bindings: config
            .extra
            .get("serviceBindings")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    }
}

/// Derives L2 functional chains (via `codial-analysis`) and L3/L4 workbench projections (via `codial-workbench`).
pub fn derive_views(data: &mut Value, config: &WorkspaceConfig) {
    let input = workbench_input(config);
    let _ = codial_workbench::projection::derive_all(data, &input, config.extra.get("modules"));
    if let Some(proposals) = config.extra.get("domainProposals") {
        data["domains"]["proposals"] = proposals.clone();
    }
}

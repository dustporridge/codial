mod boundaries;
pub mod database;
pub mod navigation;
pub mod projects;
pub mod query;
pub mod registry;
pub mod review;
pub mod settings;
pub mod views;
use codial_domain::review::Reviews;
pub mod relations;
pub mod workspace;
use anyhow::Result;
use codial_domain::registry::Index;
use codial_domain::workspace::WorkspaceConfig;
use serde_json::Value;
use std::path::Path;
pub use workspace::Workspace;

pub trait Repository: Send + Sync {
    fn database_read(&self, root: &Path, key: &str, id: &str) -> Result<Value>;
    fn database_write(&self, root: &Path, action: &str, id: &str, data: &Value) -> Result<()>;
    fn inspect_tables(&self, root: &Path, profile: &Value, options: &Value) -> Result<Value>;
    fn create_asset(&self, root: &Path, folder: &str, stem: &str, content: &str) -> Result<String>;
    fn cached_units(
        &self,
        root: &Path,
        project: &codial_domain::workspace::ProjectConfig,
    ) -> Result<codial_engine::scan::UnitCache>;
    fn reviews(&self, root: &Path) -> Result<Reviews>;
    fn save_reviews(&self, root: &Path, store: &Reviews) -> Result<()>;
    fn index(&self) -> Result<Index>;
    fn save_index(&self, previous: &Index, next: &Index) -> Result<()>;
    fn workspace_base(&self) -> Result<std::path::PathBuf>;
    fn create(&self, root: &Path, config: &WorkspaceConfig) -> Result<()>;
    fn read(&self, root: &Path) -> Result<WorkspaceConfig>;
    fn save(&self, root: &Path, previous: &WorkspaceConfig, next: &WorkspaceConfig) -> Result<()>;
    fn load(&self, root: &Path, empty: Value) -> Result<Value>;
    fn commit(
        &self,
        root: &Path,
        data: &Value,
        config: &WorkspaceConfig,
        signatures: &std::collections::BTreeMap<String, String>,
    ) -> Result<()>;
}

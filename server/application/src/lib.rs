pub mod agent;
pub mod analysis;
pub mod business;
pub mod portfolio;
pub(crate) use portfolio::boundaries;
pub mod database;
pub mod navigation;
pub mod projects;
pub mod query;
pub mod registry;
pub use portfolio::relations;
pub mod review;
pub mod settings;
pub mod sync_state;
pub use analysis::classify;
pub use analysis::digest;
pub use analysis::facts;
pub use analysis::views;
pub use business::business_domains;
pub use portfolio::workbench;
pub mod workspace;

use anyhow::Result;
use codial_domain::registry::Index;
use codial_domain::review::Reviews;
use codial_domain::workspace::{ProjectConfig, WorkspaceConfig};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use workspace::Workspace;

/// 工作区配置文件读写端口。
pub trait WorkspaceRepo: Send + Sync {
    fn create(&self, root: &Path, config: &WorkspaceConfig) -> Result<()>;
    fn read(&self, root: &Path) -> Result<WorkspaceConfig>;
    fn save(&self, root: &Path, previous: &WorkspaceConfig, next: &WorkspaceConfig) -> Result<()>;
}

/// 静态分析快照与增量缓存端口。
pub trait AnalysisStore: Send + Sync {
    fn preserved_project(
        &self,
        root: &Path,
        project: &ProjectConfig,
    ) -> Result<codial_domain::analysis::Analysis>;
    fn source_index(
        &self,
        root: &Path,
        project: &ProjectConfig,
    ) -> Result<codial_domain::analysis::ProjectIndex>;
    fn cached_units(
        &self,
        root: &Path,
        project: &ProjectConfig,
    ) -> Result<codial_engine::scan::UnitCache>;
    fn load(&self, root: &Path, empty: Value) -> Result<Value>;
    fn commit(
        &self,
        root: &Path,
        data: &Value,
        config: &WorkspaceConfig,
        signatures: &BTreeMap<String, String>,
        indexes: &BTreeMap<String, codial_domain::analysis::ProjectIndex>,
    ) -> Result<()>;
    fn purge_project(&self, _root: &Path, _project_id: &str) -> Result<()> {
        Ok(())
    }
}

/// 分类复核、标注与知识资产持久化端口。
pub trait ReviewRepo: Send + Sync {
    fn reviews(&self, root: &Path) -> Result<Reviews>;
    fn save_reviews(&self, root: &Path, store: &Reviews) -> Result<()>;
    fn create_asset(&self, root: &Path, folder: &str, stem: &str, content: &str) -> Result<String>;
}

/// 数据库连接与表结构快照端口。
pub trait DatabaseRepo: Send + Sync {
    fn database_read(&self, root: &Path, key: &str, id: &str) -> Result<Value>;
    fn database_write(&self, root: &Path, action: &str, id: &str, data: &Value) -> Result<()>;
    fn inspect_tables(&self, root: &Path, profile: &Value, options: &Value) -> Result<Value>;
}

/// 本机工作区注册表端口。
pub trait RegistryRepo: Send + Sync {
    fn index(&self) -> Result<Index>;
    fn save_index(&self, previous: &Index, next: &Index) -> Result<()>;
    fn workspace_base(&self) -> Result<PathBuf>;
}

/// 组合持久化门面：任何实现上述五个聚合端口的类型自动实现 `Repository`。
pub trait Repository:
    WorkspaceRepo + AnalysisStore + ReviewRepo + DatabaseRepo + RegistryRepo + Send + Sync
{
}

impl<T> Repository for T where
    T: WorkspaceRepo + AnalysisStore + ReviewRepo + DatabaseRepo + RegistryRepo + Send + Sync
{
}

pub mod knowledge;
pub mod spec;
pub mod spec_agent;

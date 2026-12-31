use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    path::PathBuf,
};

pub use codial_shared::ProjectId;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProjectConfig {
    pub id: ProjectId,
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan: Option<ScanSettings>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ScanSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stacks: Option<Vec<String>>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StatusDocAutoUpdate {
    #[serde(default = "default_true")]
    pub workspace: bool,
    #[serde(default = "default_true")]
    pub project: bool,
    #[serde(default)]
    pub module: bool,
}

fn default_true() -> bool {
    true
}

impl Default for StatusDocAutoUpdate {
    fn default() -> Self {
        Self {
            workspace: true,
            project: true,
            module: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorkspaceConfig {
    pub name: String,
    pub projects: Vec<ProjectConfig>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// 面向应用层与 HTTP API 的强类型工程摘要视图。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub id: ProjectId,
    pub name: Option<String>,
    pub path: PathBuf,
    pub absolute_path: PathBuf,
    pub exists: bool,
    pub stacks: Vec<String>,
}

/// 附带统计计数的工程状态摘要。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectStatusSummary {
    #[serde(flatten)]
    pub summary: ProjectSummary,
    pub unit_count: usize,
    pub entry_count: usize,
    pub route_count: usize,
    pub table_count: usize,
}

#[derive(Debug, PartialEq)]
pub enum ProjectError {
    EmptyId,
    EmptyPath,
    Duplicate(String),
    Retired(String),
    Missing(String),
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyId => write!(f, "工程 ID 不能为空"),
            Self::EmptyPath => write!(f, "工程路径不能为空"),
            Self::Retired(id) => write!(f, "工程 ID {id} 已移除，请使用新的 ID 以保护历史关联"),
            Self::Duplicate(id) => write!(f, "工程 id 已存在：{id}"),
            Self::Missing(id) => write!(f, "工程不存在：{id}"),
        }
    }
}
impl std::error::Error for ProjectError {}

impl WorkspaceConfig {
    pub fn status_doc_auto_update(&self) -> StatusDocAutoUpdate {
        self.extra
            .get("statusDocs")
            .and_then(|v| serde_json::from_value::<StatusDocAutoUpdate>(v.clone()).ok())
            .unwrap_or_default()
    }

    pub fn validate(&self) -> Result<(), ProjectError> {
        let mut ids = HashSet::new();
        for p in &self.projects {
            if p.id.0.trim().is_empty() {
                return Err(ProjectError::EmptyId);
            }
            if p.path.as_os_str().is_empty() {
                return Err(ProjectError::EmptyPath);
            }
            if self.retired(&p.id.0) {
                return Err(ProjectError::Retired(p.id.0.clone()));
            }
            if !ids.insert(&p.id) {
                return Err(ProjectError::Duplicate(p.id.0.clone()));
            }
        }
        Ok(())
    }

    fn retired(&self, id: &str) -> bool {
        self.extra
            .get("retiredProjectIds")
            .and_then(Value::as_array)
            .is_some_and(|ids| ids.iter().any(|v| v == id))
    }

    pub fn derive_id(&self, name: &str) -> String {
        let slug = name
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let base = if slug.is_empty() { "project" } else { &slug };
        let mut candidate = base.to_owned();
        let mut n = 2;
        while self.retired(&candidate) || self.projects.iter().any(|p| p.id.0 == candidate) {
            candidate = format!("{base}-{n}");
            n += 1;
        }
        candidate
    }

    pub fn remove(&mut self, id: &str) -> Result<(), ProjectError> {
        let index = self
            .projects
            .iter()
            .position(|p| p.id.0 == id)
            .ok_or_else(|| ProjectError::Missing(id.to_string()))?;
        self.projects.remove(index);
        let retired = self
            .extra
            .entry("retiredProjectIds".to_owned())
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Some(ids) = retired.as_array_mut() {
            ids.push(Value::String(id.to_owned()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_identity_survives_roundtrip() {
        let raw = serde_json::json!({"name":"w","projects":[{"id":"api","path":"app","scan":{"roots":[]}}],"profiles":{"a":true}});
        let mut config: WorkspaceConfig = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(serde_json::to_value(&config).unwrap(), raw);
        assert_eq!(config.derive_id("Api"), "api-2");
        config.projects.push(config.projects[0].clone());
        assert_eq!(
            config.validate(),
            Err(ProjectError::Duplicate("api".into()))
        );
    }
}

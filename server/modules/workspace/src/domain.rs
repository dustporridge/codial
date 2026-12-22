use codial_foundation::{CodialError, ProjectId, Result, Revision, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// Immutable context obtained when opening a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceContext {
    pub workspace_id: WorkspaceId,
    pub root: PathBuf,
    pub db_path: PathBuf,
    pub readonly: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceInfo {
    pub workspace_id: WorkspaceId,
    pub name: String,
    pub root: PathBuf,
    pub revision: Revision,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectScanConfig {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stacks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRecord {
    pub id: ProjectId,
    pub name: String,
    pub path: PathBuf,
    pub absolute_path: PathBuf,
    pub exists: bool,
    pub scan: ProjectScanConfig,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profiles: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone)]
pub struct RegisterProjectInput {
    pub path: PathBuf,
    pub name: Option<String>,
    pub stacks: Vec<String>,
    pub expected_revision: Revision,
}

#[derive(Debug, Clone)]
pub struct CreateEmptyProjectInput {
    pub name: String,
    pub expected_revision: Revision,
}

/// Validates a subdirectory name for creating a new empty project inside the workspace root.
pub fn validate_empty_project_name(name: &str) -> Result<&str> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(CodialError::invalid_input("工程目录名不能为空"));
    }
    let is_single_component =
        Path::new(trimmed).file_name().and_then(|s| s.to_str()) == Some(trimmed);
    let has_forbidden_chars = trimmed.contains(['/', '\\', ':'])
        || trimmed.ends_with('.')
        || trimmed.chars().any(char::is_control);
    let is_reserved = matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "codial" | ".codial" | ".git" | "." | ".."
    );
    if !is_single_component || has_forbidden_chars || is_reserved {
        return Err(CodialError::invalid_input(
            "请填写一个有效的工程目录名，不能包含路径或使用工作区保留目录",
        ));
    }
    Ok(trimmed)
}

/// Generates a fresh, non-reusable `ProjectId` from a slug and monotonic sequence counter.
/// Re-creating a project with the same name after deletion always gets a new ID.
pub fn next_project_id(name: &str, seq: u64) -> ProjectId {
    let slug = name
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let base = if slug.is_empty() { "project" } else { &slug };
    if seq <= 1 {
        ProjectId::new(base.to_owned())
    } else {
        ProjectId::new(format!("{base}-{seq}"))
    }
}

pub fn generate_workspace_id(root: &Path, now_rfc3339: &str) -> WorkspaceId {
    let mut hasher = blake3::Hasher::new();
    hasher.update(root.to_string_lossy().as_bytes());
    hasher.update(b"|");
    hasher.update(now_rfc3339.as_bytes());
    let hex = hasher.finalize().to_hex();
    WorkspaceId::new(format!("ws-{}", &hex[..16]))
}

use codial_foundation::{atomic_write, CodialError, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecentWorkspace {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_opened_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRegistry {
    pub version: u32,
    pub workspaces: Vec<RecentWorkspace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_id: Option<String>,
}

impl Default for WorkspaceRegistry {
    fn default() -> Self {
        Self {
            version: 1,
            workspaces: Vec::new(),
            active_id: None,
        }
    }
}

impl WorkspaceRegistry {
    pub fn register(&mut self, path: &Path, name: &str, now: String) -> &mut RecentWorkspace {
        if let Some(pos) = self.workspaces.iter().position(|r| r.path == path) {
            self.workspaces[pos].name = name.to_owned();
            return &mut self.workspaces[pos];
        }
        let slug = name
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let base = if slug.is_empty() { "workspace" } else { &slug };
        let mut id = base.to_owned();
        let mut suffix = 2;
        while self.workspaces.iter().any(|r| r.id == id) {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        self.workspaces.push(RecentWorkspace {
            id,
            name: name.to_owned(),
            path: path.to_owned(),
            created_at: now,
            last_opened_at: None,
        });
        self.workspaces.last_mut().unwrap()
    }

    pub fn reorder(&mut self, ids: &[String]) {
        let mut positions = HashMap::new();
        for (i, id) in ids.iter().enumerate() {
            positions.entry(id.as_str()).or_insert(i);
        }
        self.workspaces
            .sort_by_key(|r| positions.get(r.id.as_str()).copied().unwrap_or(usize::MAX));
    }

    pub fn load_from(file: &Path) -> Result<Self> {
        if !file.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read(file)
            .map_err(|e| CodialError::internal(format!("failed to read registry: {e}")))?;
        let reg: Self = serde_json::from_slice(&raw)
            .map_err(|e| CodialError::internal(format!("failed to parse registry: {e}")))?;
        if reg.version != 1 {
            return Err(CodialError::conflict("工作区注册表版本不兼容"));
        }
        Ok(reg)
    }

    pub fn save_to(&self, file: &Path) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| CodialError::internal(format!("failed to serialize registry: {e}")))?;
        atomic_write(file, &bytes)
    }
}

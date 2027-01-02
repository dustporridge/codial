use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_opened_at: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Index {
    pub version: u32,
    pub workspaces: Vec<Record>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_project_dir: Option<PathBuf>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}
impl Default for Index {
    fn default() -> Self {
        Self {
            version: 2,
            workspaces: Vec::new(),
            active_id: None,
            default_project_dir: None,
            extra: BTreeMap::new(),
        }
    }
}
impl Index {
    pub fn allocate_id(&self, name: &str) -> String {
        let slug = name
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let base = if slug.is_empty() {
            "workspace"
        } else {
            slug.as_str()
        };
        let mut id = base.to_string();
        let mut suffix = 2;
        while self.workspaces.iter().any(|r| r.id == id) {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        id
    }

    pub fn register_managed(
        &mut self,
        id: String,
        path: PathBuf,
        name: &str,
        now: String,
    ) -> &mut Record {
        if let Some(pos) = self.workspaces.iter().position(|r| r.id == id) {
            return &mut self.workspaces[pos];
        }
        self.workspaces.push(Record {
            id,
            name: name.to_owned(),
            path,
            created_at: now,
            last_opened_at: None,
            extra: BTreeMap::new(),
        });
        self.workspaces.last_mut().unwrap()
    }

    pub fn register(&mut self, path: &Path, name: &str, now: String) -> &mut Record {
        if let Some(pos) = self.workspaces.iter().position(|r| r.path == path) {
            return &mut self.workspaces[pos];
        }
        let id = self.allocate_id(name);
        self.workspaces.push(Record {
            id,
            name: name.to_owned(),
            path: path.to_owned(),
            created_at: now,
            last_opened_at: None,
            extra: BTreeMap::new(),
        });
        self.workspaces.last_mut().unwrap()
    }

    pub fn reorder(&mut self, ids: &[String]) {
        let mut positions = HashMap::new();
        for (i, id) in ids.iter().enumerate() {
            positions.entry(id).or_insert(i);
        }
        self.workspaces
            .sort_by_key(|r| positions.get(&r.id).copied().unwrap_or(usize::MAX));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_unknown_records_and_ignores_duplicates() {
        let mut idx = Index::default();
        for path in ["a", "b", "c", "a"] {
            idx.register(Path::new(path), "demo", String::new());
        }
        idx.reorder(&["demo-2".into(), "unknown".into(), "demo-2".into()]);
        assert_eq!(
            idx.workspaces
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            ["demo-2", "demo", "demo-3"]
        );
    }
}

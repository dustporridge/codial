use super::Workspace;
use anyhow::{anyhow, ensure, Context, Result};
use codial_found::index::{Index, Record};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub struct Update {
    pub response: Value,
    pub active: Option<(Workspace, Value)>,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}
fn config(path: &Path) -> PathBuf {
    codial_shared::sqlite::state_path(path)
}
fn available(root: &Path) -> bool {
    config(root).is_file()
}
fn record(r: &Record) -> Value {
    json!({"id":r.id,"name":r.name,"path":r.path,"hasWorkspace":available(&r.path)})
}
fn required<'a>(body: &'a Value, key: &str) -> Result<&'a str> {
    body[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("缺少 {key}"))
}

fn create_managed_workspace(index: &mut Index, preferred_id: Option<&str>, name: &str) -> Result<(Workspace, String)> {
    let label = name.trim();
    ensure!(!label.is_empty(), "工作区名称不能为空");
    let id = match preferred_id {
        Some(fixed) if !index.workspaces.iter().any(|r| r.id == fixed) => fixed.to_string(),
        _ => index.allocate_id(label),
    };
    let root = codial_found::user_registry::workspaces_dir()?.join(&id);
    std::fs::create_dir_all(&root)?;
    if !config(&root).try_exists()? {
        let cfg = serde_json::from_value(
            json!({"version":1,"name":label,"projects":[],"databases":[],"modules":[],"standards":[],"staleDays":14}),
        )?;
        codial_found::registration::initialize(&root, &cfg)?;
    }
    let ws = Workspace::open(root.clone())?;
    let ts = now();
    let saved = index.register_managed(id.clone(), root, &ws.name, ts.clone());
    saved.name.clone_from(&ws.name);
    saved.last_opened_at = Some(ts);
    index.active_id = Some(id.clone());
    Ok((ws, id))
}

pub fn recent() -> Result<Option<PathBuf>> {
    let index = codial_found::user_registry::load()?;
    Ok(index
        .workspaces
        .into_iter()
        .find(|r| Some(&r.id) == index.active_id.as_ref() && config(&r.path).is_file())
        .map(|r| r.path))
}

/// Ensures there is always an active managed workspace under `~/.codial/workspaces/`.
pub fn ensure_default_workspace() -> Result<PathBuf> {
    let previous = codial_found::user_registry::load()?;
    if let Some(active) = previous
        .workspaces
        .iter()
        .find(|r| Some(&r.id) == previous.active_id.as_ref() && config(&r.path).is_file())
    {
        return Ok(active.path.clone());
    }
    let mut index = previous.clone();
    if let Some(first) = index
        .workspaces
        .iter()
        .find(|r| config(&r.path).is_file())
        .cloned()
    {
        index.active_id = Some(first.id.clone());
        codial_found::user_registry::save(&previous, &index)?;
        return Ok(first.path);
    }
    let (ws, _) = create_managed_workspace(&mut index, Some("default"), "默认工作区")?;
    codial_found::user_registry::save(&previous, &index)?;
    Ok(ws.root)
}

impl Workspace {
    fn index_with_current(&self, mut index: Index) -> Index {
        if !self.root.as_os_str().is_empty()
            && !index.workspaces.iter().any(|r| r.path == self.root)
        {
            if let Ok(managed_dir) = codial_found::user_registry::workspaces_dir() {
                if self.root.starts_with(&managed_dir) {
                    let id = self
                        .root
                        .file_name()
                        .and_then(|s| s.to_str())
                        .map(str::to_owned)
                        .unwrap_or_else(|| index.allocate_id(&self.name));
                    let saved =
                        index.register_managed(id, self.root.clone(), &self.name, now());
                    index.active_id = Some(saved.id.clone());
                }
            }
        }
        index
    }
    pub fn registered(&self) -> Result<Value> {
        let index = self.index_with_current(codial_found::user_registry::load()?);
        Ok(Value::Array(index.workspaces.iter().map(record).collect()))
    }

    pub fn manage(&self, action: &str, body: Value) -> Result<Update> {
        let previous = codial_found::user_registry::load()?;
        let mut index = self.index_with_current(previous.clone());
        let mut active = None;
        let name = body["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let response = match action {
            "create" => {
                let label = name.context("工作区名称不能为空")?;
                let (next, id) = create_managed_workspace(&mut index, None, label)?;
                let root = next.root.clone();
                let facts = next.load()?;
                active = Some((next, facts));
                json!({"id": id, "name": label, "root": root})
            }
            "switch" => {
                let target_id = body["id"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let target_root = body["root"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let row = index
                    .workspaces
                    .iter_mut()
                    .find(|r| {
                        target_id.is_some_and(|id| r.id == id)
                            || target_root.is_some_and(|p| r.path == Path::new(p))
                    })
                    .context("工作区不存在")?;
                ensure!(available(&row.path), "工作区数据不存在或已损坏");
                let root = row.path.clone();
                let next = Self::open(root.clone())?;
                row.last_opened_at = Some(now());
                index.active_id = Some(row.id.clone());
                active = Some((next.clone(), next.load()?));
                json!({"id": row.id, "root": root})
            }
            "update" | "rename" => {
                let name = name.context("工作区名称不能为空")?;
                let row = index
                    .workspaces
                    .iter_mut()
                    .find(|r| {
                        if action == "rename" {
                            r.path == self.root
                        } else {
                            Some(r.id.as_str()) == body["id"].as_str()
                        }
                    })
                    .context("工作区不存在")?;
                let current = Self::open(row.path.clone())?;
                let mut cfg = current.config.clone();
                cfg.name = name.to_string();
                let next = Self::from_config(row.path.clone(), cfg)?;
                if row.path == self.root {
                    let mut facts = next.load()?;
                    facts["project"]["name"] = json!(name);
                    active = Some((next.clone(), facts));
                }
                codial_found::registration::save(&row.path, &current.config, &next.config)?;
                row.name = name.to_owned();
                if action == "rename" {
                    json!(next.config)
                } else {
                    record(row)
                }
            }
            "reorder" => {
                let ids: Vec<String> = serde_json::from_value(body["ids"].clone())?;
                index.reorder(&ids);
                json!(index)
            }
            "remove" => {
                let id = required(&body, "id").or_else(|_| required(&body, "path"))?;
                let pos = index
                    .workspaces
                    .iter()
                    .position(|w| w.id == id || w.path == Path::new(id))
                    .context("工作区不存在")?;
                let removed = index.workspaces.remove(pos);
                if let Ok(managed_dir) = codial_found::user_registry::workspaces_dir() {
                    if removed.path.starts_with(&managed_dir) && removed.path.is_dir() {
                        let _ = std::fs::remove_dir_all(&removed.path);
                    }
                }
                if removed.path == self.root || index.active_id.as_deref() == Some(removed.id.as_str()) {
                    let next = if let Some(row) =
                        index.workspaces.iter().find(|r| config(&r.path).is_file())
                    {
                        index.active_id = Some(row.id.clone());
                        let next = Self::open(row.path.clone())?;
                        let facts = next.load()?;
                        (next, facts)
                    } else {
                        let (next, _) =
                            create_managed_workspace(&mut index, Some("default"), "默认工作区")?;
                        let facts = next.load()?;
                        (next, facts)
                    };
                    active = Some(next);
                }
                json!({"ok":true})
            }
            _ => anyhow::bail!("不支持的工作区操作"),
        };
        codial_found::user_registry::save(&previous, &index)?;
        Ok(Update { active, response })
    }
}

pub fn closed_workspace() -> Result<Workspace> {
    Workspace::from_config(
        PathBuf::new(),
        serde_json::from_value(json!({"name":"","projects":[]}))?,
    )
}

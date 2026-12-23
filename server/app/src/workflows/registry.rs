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
    config(root).is_file() || root.join("codial/workspace.json").is_file()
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

pub fn recent() -> Result<Option<PathBuf>> {
    let index = codial_found::user_registry::load()?;
    Ok(index
        .workspaces
        .into_iter()
        .find(|r| Some(&r.id) == index.active_id.as_ref() && config(&r.path).is_file())
        .map(|r| r.path))
}

impl Workspace {
    fn index_with_current(&self, mut index: Index) -> Index {
        if !self.root.as_os_str().is_empty() {
            let id = index.register(&self.root, &self.name, now()).id.clone();
            index.active_id = Some(id);
        }
        index
    }
    pub fn registered(&self) -> Result<Value> {
        let index = self.index_with_current(codial_found::user_registry::load()?);
        Ok(Value::Array(index.workspaces.iter().map(record).collect()))
    }

    fn prepare_root(&self, root: PathBuf, name: Option<&str>) -> Result<Workspace> {
        if !config(&root).try_exists()? {
            let fallback = root.file_name().unwrap_or_default().to_string_lossy();
            let label = name.unwrap_or(&fallback);
            ensure!(!label.is_empty(), "工作区名称为空");
            let cfg = serde_json::from_value(
                json!({"version":1,"name":label,"projects":[],"databases":[],"modules":[],"standards":[],"staleDays":14}),
            )?;
            codial_found::registration::initialize(&root, &cfg)?;
        }
        Self::open(root)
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
            "create" | "register" | "switch" => {
                let root = if action == "create" && body.get("root").is_none() {
                    let parent = std::path::absolute(required(&body, "baseDir")?)?;
                    let leaf = name.unwrap_or("workspace");
                    ensure!(
                        Path::new(leaf).file_name().and_then(|s| s.to_str()) == Some(leaf)
                            && !leaf.contains(['/', '\\']),
                        "工作区名称不能包含路径"
                    );
                    let mut root = parent.join(leaf);
                    let mut n = 2;
                    while root.try_exists()? {
                        root = parent.join(format!("{leaf}-{n}"));
                        n += 1;
                    }
                    root
                } else {
                    let root = required(&body, "root")?;
                    ensure!(Path::new(root).is_absolute(), "请指定工作区的绝对路径");
                    std::path::absolute(root)?
                };
                if action == "switch" && body["initialize"] != true {
                    ensure!(available(&root), "工作区已移动或不存在，请重新选择目录");
                }
                let next = self.prepare_root(root.clone(), name)?;
                let saved = index.register(&root, &next.name, now());
                saved.name.clone_from(&next.name);
                if action == "switch" {
                    saved.last_opened_at = Some(now());
                    index.active_id = Some(saved.id.clone());
                    active = Some((next.clone(), next.load()?));
                    json!({"root":root})
                } else if action == "create" {
                    json!({"id":saved.id,"name":saved.name,"root":root})
                } else {
                    record(saved)
                }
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
                if removed.path == self.root {
                    let next = if let Some(row) =
                        index.workspaces.iter().find(|r| config(&r.path).is_file())
                    {
                        index.active_id = Some(row.id.clone());
                        let next = Self::open(row.path.clone())?;
                        let facts = next.load()?;
                        (next, facts)
                    } else {
                        index.active_id = None;
                        let closed = closed_workspace()?;
                        let facts = closed.empty();
                        (closed, facts)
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

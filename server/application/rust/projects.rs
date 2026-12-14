use crate::Workspace;
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path};
use tempfile::NamedTempFile;

#[derive(Deserialize, clap::Args)]
pub struct AddProject {
    path: String,
    #[arg(long)]
    id: Option<String>,
    #[arg(long)]
    name: Option<String>,
    #[arg(long, value_delimiter = ',')]
    stacks: Option<Vec<String>>,
}

#[derive(Deserialize, clap::Args)]
pub struct RemoveProject {
    id: String,
}

pub enum Change {
    Add(AddProject),
    Remove(RemoveProject),
}

fn derive_id(name: &str, projects: &[Value]) -> String {
    let slug = name
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let base = if slug.is_empty() { "project" } else { &slug };
    let mut candidate = base.to_owned();
    let mut n = 2;
    while projects.iter().any(|p| p["id"] == candidate) {
        candidate = format!("{base}-{n}");
        n += 1;
    }
    candidate
}

fn add(root: &Path, projects: &mut Vec<Value>, input: AddProject) -> Result<()> {
    let raw = input.path.trim();
    ensure!(!raw.is_empty(), "工程目录路径不能为空");
    let path = if raw == "~" || raw.starts_with("~/") || raw.starts_with("~\\") {
        std::env::home_dir()
            .context("找不到用户主目录")?
            .join(raw.get(2..).unwrap_or_default())
    } else {
        std::path::absolute(raw)?
    };
    ensure!(path.is_dir(), "工程目录不存在：{}", path.display());
    let canonical = path.canonicalize()?;
    for p in projects.iter() {
        let existing = root.join(p["path"].as_str().context("缺少工程路径")?);
        ensure!(
            existing.canonicalize().ok().as_ref() != Some(&canonical),
            "该目录已添加"
        );
    }
    let base = path.file_name().unwrap_or_default().to_string_lossy();
    let id = input
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| derive_id(&base, projects));
    ensure!(
        !projects.iter().any(|p| p["id"] == id),
        "工程 id 已存在：{id}"
    );
    let name = input
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&base);
    let stacks = match input.stacks {
        Some(s) if !s.is_empty() => s,
        _ => codial_engine::scan::detect_stacks(&path)?,
    };
    ensure!(
        stacks.iter().all(|s| matches!(s.as_str(), "java" | "vue")),
        "原生扫描当前仅支持 Java 和 Vue"
    );
    let stored = path.strip_prefix(root).unwrap_or(&path);
    let stored = if stored.as_os_str().is_empty() {
        Path::new(".")
    } else {
        stored
    };
    projects.push(json!({"id":id,"name":name,"path":stored,"scan":{"stacks":stacks}}));
    Ok(())
}

impl Workspace {
    pub fn update_projects(&self, change: Change) -> Result<Self> {
        let mut cfg = self.config.clone();
        let rows = cfg["projects"].as_array_mut().context("缺少工程列表")?;
        match change {
            Change::Add(input) => add(&self.root, rows, input)?,
            Change::Remove(input) => {
                let i = rows
                    .iter()
                    .position(|p| p["id"] == input.id)
                    .context("工程不存在")?;
                rows.remove(i);
            }
        }
        let next = Self::from_config(self.root.clone(), cfg)?;
        let folder = self.root.join("codial");
        let path = folder.join("workspace.json");
        let mut tmp = NamedTempFile::new_in(&folder)?;
        serde_json::to_writer_pretty(&mut tmp, &next.config)?;
        tmp.write_all(b"\n")?;
        tmp.as_file()
            .set_permissions(fs::metadata(&path)?.permissions())?;
        tmp.as_file().sync_all()?;
        let current: Value = serde_json::from_slice(&fs::read(&path)?)?;
        ensure!(
            current == self.config,
            "工作区配置已由其他进程更新，请重新加载"
        );
        tmp.persist(path)?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_unknown_settings_and_rejects_stale_edits() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let config = tmp.path().join("codial/workspace.json");
        fs::create_dir(tmp.path().join("codial"))?;
        fs::write(
            &config,
            r#"{"name":"demo","projects":[],"profiles":{"custom":true}}"#,
        )?;
        let ws = Workspace::open(tmp.path().to_owned())?;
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
        let reopened = Workspace::open(tmp.path().to_owned())?;
        assert_eq!(reopened.config["profiles"]["custom"], true);
        assert_eq!(reopened.projects[1]["id"], "订单-api-2");
        assert_eq!(reopened.projects[1]["stacks"], json!(["java"]));
        Ok(())
    }
}

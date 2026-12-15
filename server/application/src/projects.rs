use crate::Workspace;
use anyhow::{ensure, Context, Result};
use codial_domain::workspace::{ProjectConfig, ProjectId, ScanSettings};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct AddProject {
    pub path: String,
    pub id: Option<String>,
    pub name: Option<String>,
    pub stacks: Option<Vec<String>>,
}
#[derive(Deserialize)]
pub struct RemoveProject {
    pub id: String,
}
pub enum Change {
    Add(AddProject),
    Remove(RemoveProject),
}

impl Workspace {
    fn build_project(&self, input: AddProject) -> Result<ProjectConfig> {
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
        for existing in &self.config.projects {
            ensure!(
                self.root.join(&existing.path).canonicalize().ok().as_ref() != Some(&canonical),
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
            .unwrap_or_else(|| self.config.derive_id(&base));
        let name = input
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&base)
            .to_string();
        let stacks = match input.stacks {
            Some(s) if !s.is_empty() => s,
            _ => codial_engine::scan::detect_stacks(&path)?,
        };
        ensure!(
            stacks
                .iter()
                .all(|s| matches!(s.as_str(), "java" | "vue" | "react" | "python")),
            "原生扫描当前支持 Java、Vue、React 和 Python"
        );
        let mut stored = path.strip_prefix(&self.root).unwrap_or(&path).to_path_buf();
        if stored.as_os_str().is_empty() {
            stored.push(".");
        }
        Ok(ProjectConfig {
            id: ProjectId(id),
            name: Some(name),
            path: stored,
            scan: Some(ScanSettings {
                stacks: Some(stacks),
                ..Default::default()
            }),
            extra: Default::default(),
        })
    }
    pub fn update_projects(&self, change: Change) -> Result<Self> {
        ensure!(!self.root.as_os_str().is_empty(), "请先打开工作区");
        let mut cfg = self.config.clone();
        match change {
            Change::Add(input) => cfg.projects.push(self.build_project(input)?),
            Change::Remove(input) => cfg.remove(&input.id)?,
        }
        let next = Self::from_config(self.root.clone(), cfg, self.repo.clone())?;
        self.repo.save(&self.root, &self.config, &next.config)?;
        Ok(next)
    }
}

use crate::config::{ProjectConfig, ProjectId, ScanSettings, WorkspaceConfig};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};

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
    Create {
        name: String,
        parent_dir: Option<PathBuf>,
    },
    Remove(RemoveProject),
}

pub fn build_project(
    root: &Path,
    config: &WorkspaceConfig,
    input: AddProject,
    detect: impl FnOnce(&Path) -> Result<Vec<String>>,
    supported: impl Fn(&str) -> bool,
) -> Result<ProjectConfig> {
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
    for existing in &config.projects {
        ensure!(
            root.join(&existing.path).canonicalize().ok().as_ref() != Some(&canonical),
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
        .unwrap_or_else(|| config.derive_id(&base));
    let name = input
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&base)
        .to_string();
    let stacks = match input.stacks {
        Some(s) if !s.is_empty() => s,
        _ => detect(&path)?,
    };
    ensure!(
        stacks.iter().all(|s| supported(s)),
        "扫描配置包含未注册的技术栈"
    );
    let mut stored = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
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

pub fn create_empty(
    root: &Path,
    parent_dir: &Path,
    config: &WorkspaceConfig,
    name: &str,
) -> Result<(PathBuf, WorkspaceConfig)> {
    let name = name.trim();
    ensure!(
        std::path::Path::new(name)
            .file_name()
            .and_then(|s| s.to_str())
            == Some(name)
            && !name.contains(['/', '\\', ':'])
            && !name.ends_with('.')
            && !name.chars().any(char::is_control)
            && !matches!(
                name.to_ascii_lowercase().as_str(),
                "codial" | ".codial" | ".git"
            ),
        "请填写一个有效的工程目录名，不能包含路径或使用保留目录名"
    );
    let parent = std::path::absolute(parent_dir)?;
    std::fs::create_dir_all(&parent)
        .with_context(|| format!("无法创建工程父目录：{}", parent.display()))?;
    let path = parent.join(name);
    ensure!(
        !config.projects.iter().any(|p| root.join(&p.path) == path),
        "该工程已经登记"
    );
    let mut cfg = config.clone();
    cfg.projects.push(ProjectConfig {
        id: ProjectId(cfg.derive_id(name)),
        name: Some(name.to_owned()),
        path: path.clone(),
        // An empty stack list lets the scanner detect the language when source files arrive.
        scan: None,
        extra: Default::default(),
    });
    std::fs::create_dir(&path).with_context(|| {
        format!(
            "无法新建目录 {}，已有目录请使用「导入工程」",
            path.display()
        )
    })?;
    Ok((path, cfg))
}

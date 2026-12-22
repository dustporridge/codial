use super::Workspace;
use anyhow::{ensure, Context, Result};
use codial_workspace::config::{ProjectConfig, ProjectId, ScanSettings, WorkspaceConfig};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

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
    Create(String),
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
            _ => codial_analysis::engine_facade::scan::detect_stacks(&path)?,
        };
        ensure!(
            stacks.iter().all(|s| codial_analysis::supported(s)),
            "扫描配置包含未注册的技术栈"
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
    pub fn import_project(&self, input: AddProject) -> Result<(Self, serde_json::Value)> {
        let next = self.update_projects(Change::Add(input))?;
        let new_id = next
            .config
            .projects
            .last()
            .context("未登记工程")?
            .id
            .0
            .clone();
        let options = codial_analysis::engine_facade::ScanOptions {
            projects: vec![new_id],
            ..Default::default()
        };
        match next.scan_with(options) {
            Ok(facts) => Ok((next, facts)),
            Err(scan_error) => {
                // Only undo our registration if no other process edited the configuration.
                self.repo
                    .save(&self.root, &next.config, &self.config)
                    .with_context(|| {
                        format!("首次扫描失败，工作区配置已变化，请重新加载。{scan_error:#}")
                    })?;
                Err(scan_error.context("首次扫描失败，已撤销本次工程登记"))
            }
        }
    }
    fn create_empty_project(&self, name: &str) -> Result<Self> {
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
            "请填写一个有效的工程目录名，不能包含路径或使用工作区保留目录"
        );
        let path = self.root.join(name);
        ensure!(
            !self.projects.iter().any(|p| p.absolute_path == path),
            "该工程已经登记"
        );
        let mut cfg = self.config.clone();
        cfg.projects.push(ProjectConfig {
            id: ProjectId(cfg.derive_id(name)),
            name: Some(name.to_owned()),
            path: name.into(),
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
        let result = (|| {
            let next = Self::from_config(self.root.clone(), cfg, self.repo.clone())?;
            self.repo.save(&self.root, &self.config, &next.config)?;
            Ok(next)
        })();
        if result.is_err() {
            // Roll back only the directory we created, and only while it is still empty.
            let _ = std::fs::remove_dir(path);
        }
        result
    }

    pub fn update_projects(&self, change: Change) -> Result<Self> {
        ensure!(!self.root.as_os_str().is_empty(), "请先打开工作区");
        let mut cfg = self.config.clone();
        let removed_id = match change {
            Change::Create(name) => return self.create_empty_project(&name),
            Change::Add(input) => {
                cfg.projects.push(self.build_project(input)?);
                None
            }
            Change::Remove(input) => {
                cfg.remove(&input.id)?;
                prune_workspace_config(&mut cfg);
                Some(input.id)
            }
        };
        let next = Self::from_config(self.root.clone(), cfg, self.repo.clone())?;
        self.repo.save(&self.root, &self.config, &next.config)?;
        if let Some(pid) = removed_id {
            let _ = next.purge_project_reviews(&pid);
            let _ = self.repo.purge_project(&self.root, &pid);
        }
        Ok(next)
    }

    /// Clean up orphaned references (modules, drafts, business domains, reviews)
    /// left behind by previously removed projects, persisting to disk if changed.
    pub fn heal_orphans(&mut self) -> Result<bool> {
        if self.root.as_os_str().is_empty() {
            return Ok(false);
        }
        let mut cfg = self.config.clone();
        let config_changed = prune_workspace_config(&mut cfg);
        if config_changed {
            let next = Self::from_config(self.root.clone(), cfg, self.repo.clone())?;
            self.repo.save(&self.root, &self.config, &next.config)?;
            self.config = next.config;
            self.projects = next.projects;
        }
        let valid_projects: HashSet<&str> = self
            .config
            .projects
            .iter()
            .map(|p| p.id.0.as_str())
            .collect();
        let reviews_changed = self.prune_orphan_reviews(&valid_projects).unwrap_or(false);
        Ok(config_changed || reviews_changed)
    }

    fn purge_project_reviews(&self, project_id: &str) -> Result<bool> {
        let mut store = self.repo.reviews(&self.root)?;
        let prefix = format!("{project_id}:");
        let before_decisions = store.decisions.len();
        store
            .decisions
            .retain(|_, d| !d.target.unit_id.starts_with(&prefix));
        let before_notes = store.notes.len();
        store.notes.retain(|_, note| {
            let id = note["target"]["id"].as_str().unwrap_or_default();
            id != project_id
                && !id.starts_with(&prefix)
                && !id.starts_with(&format!("fc:{prefix}"))
                && !id.starts_with(&format!("auto:{prefix}"))
        });
        let changed =
            store.decisions.len() != before_decisions || store.notes.len() != before_notes;
        if changed {
            self.repo.save_reviews(&self.root, &store)?;
        }
        Ok(changed)
    }

    fn prune_orphan_reviews(&self, valid_projects: &HashSet<&str>) -> Result<bool> {
        let mut store = self.repo.reviews(&self.root)?;
        let before_decisions = store.decisions.len();
        store
            .decisions
            .retain(|_, d| match d.target.unit_id.split_once(':') {
                Some((pid, _)) => valid_projects.contains(pid),
                None => true,
            });
        let changed = store.decisions.len() != before_decisions;
        if changed {
            self.repo.save_reviews(&self.root, &store)?;
        }
        Ok(changed)
    }
}

/// Deterministically remove L3 modules, module drafts, domain proposals, and L5
/// business-domain references belonging to projects no longer in `cfg.projects`.
pub fn prune_workspace_config(cfg: &mut WorkspaceConfig) -> bool {
    let valid_projects: HashSet<String> = cfg.projects.iter().map(|p| p.id.0.clone()).collect();
    let valid_refs: HashSet<&str> = valid_projects.iter().map(String::as_str).collect();
    let mut changed = false;

    if let Some(modules) = cfg.extra.get_mut("modules").and_then(Value::as_array_mut) {
        let before = modules.len();
        modules.retain(|m| {
            m["projectId"]
                .as_str()
                .is_some_and(|pid| valid_refs.contains(pid))
        });
        if modules.len() != before {
            changed = true;
        }
    }

    if let Some(drafts) = cfg
        .extra
        .get_mut("moduleDrafts")
        .and_then(Value::as_object_mut)
    {
        let before = drafts.len();
        drafts.retain(|pid, _| valid_refs.contains(pid.as_str()));
        if drafts.len() != before {
            changed = true;
        }
    }

    if let Some(proposals) = cfg
        .extra
        .get_mut("domainProposals")
        .and_then(Value::as_array_mut)
    {
        let before = proposals.len();
        proposals.retain(|p| {
            p["projectId"]
                .as_str()
                .is_some_and(|pid| valid_refs.contains(pid))
        });
        if proposals.len() != before {
            changed = true;
        }
    }

    if super::business_domains::prune_projects(cfg, &valid_refs) {
        changed = true;
    }

    changed
}

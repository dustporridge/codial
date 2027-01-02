use super::Workspace;
use anyhow::{ensure, Result};
use codial_found::config::{ProjectConfig, WorkspaceConfig};

use serde_json::Value;
use std::collections::HashSet;

pub use codial_found::projects::{AddProject, Change, RemoveProject};
impl Workspace {
    fn build_project(&self, input: AddProject) -> Result<ProjectConfig> {
        codial_found::projects::build_project(
            &self.root,
            &self.config,
            input,
            codial_classifier::scan::detect_stacks,
            codial_classifier::supported,
        )
    }
    pub fn discover_projects(&self, path: &str) -> Result<codial_found::discovery::DiscoveryResult> {
        ensure!(!self.root.as_os_str().is_empty(), "请先打开工作区");
        codial_found::discovery::discover_projects(
            &self.root,
            &self.config,
            path,
            codial_classifier::scan::detect_stacks,
        )
    }
    pub fn import_projects(
        &self,
        inputs: Vec<AddProject>,
        scan: bool,
    ) -> Result<(Self, Option<serde_json::Value>)> {
        ensure!(!self.root.as_os_str().is_empty(), "请先打开工作区");
        ensure!(!inputs.is_empty(), "请至少选择一个工程");
        let mut cfg = self.config.clone();
        let mut new_ids = Vec::with_capacity(inputs.len());
        for input in inputs {
            let project = codial_found::projects::build_project(
                &self.root,
                &cfg,
                input,
                codial_classifier::scan::detect_stacks,
                codial_classifier::supported,
            )?;
            new_ids.push(project.id.0.clone());
            cfg.projects.push(project);
        }
        let next = Self::from_config(self.root.clone(), cfg)?;
        if scan {
            let options = codial_classifier::ScanOptions {
                projects: new_ids,
                ..Default::default()
            };
            let facts = next.scan_and_commit(options, &self.config)?;
            Ok((next, Some(facts)))
        } else {
            codial_found::registration::save(&self.root, &self.config, &next.config)?;
            Ok((next, None))
        }
    }
    pub fn import_project(&self, input: AddProject) -> Result<(Self, serde_json::Value)> {
        let project = self.build_project(input)?;
        let options = codial_classifier::ScanOptions {
            projects: vec![project.id.0.clone()],
            ..Default::default()
        };
        let mut cfg = self.config.clone();
        cfg.projects.push(project);
        let next = Self::from_config(self.root.clone(), cfg)?;
        let facts = next.scan_and_commit(options, &self.config)?;
        Ok((next, facts))
    }
    fn create_empty_project(
        &self,
        name: &str,
        parent_dir: Option<std::path::PathBuf>,
    ) -> Result<Self> {
        let resolved_parent = match parent_dir {
            Some(dir) if !dir.as_os_str().is_empty() => {
                let raw = dir.to_string_lossy();
                if raw == "~" || raw.starts_with("~/") || raw.starts_with("~\\") {
                    std::env::home_dir()
                        .ok_or_else(|| anyhow::anyhow!("找不到用户主目录"))?
                        .join(raw.get(2..).unwrap_or_default())
                } else {
                    std::path::absolute(dir)?
                }
            }
            _ => codial_found::user_registry::current_default_project_dir()?,
        };
        let (path, cfg) = codial_found::projects::create_empty(
            &self.root,
            &resolved_parent,
            &self.config,
            name,
        )?;
        let result = (|| {
            let next = Self::from_config(self.root.clone(), cfg)?;
            codial_found::registration::save(&self.root, &self.config, &next.config)?;
            let _ = codial_found::user_registry::remember_default_project_dir(&resolved_parent);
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
            Change::Create { name, parent_dir } => return self.create_empty_project(&name, parent_dir),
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
        let next = Self::from_config(self.root.clone(), cfg)?;
        if let Some(pid) = removed_id {
            super::remove_project(&self.root, &self.config, &next.config, &pid)?;
        } else {
            codial_found::registration::save(&self.root, &self.config, &next.config)?;
        }
        Ok(next)
    }

    /// Clean up orphaned references (modules, drafts, reviews)
    /// left behind by previously removed projects, persisting to disk if changed.
    pub fn heal_orphans(&mut self) -> Result<bool> {
        if self.root.as_os_str().is_empty() {
            return Ok(false);
        }
        let mut cfg = self.config.clone();
        let config_changed = prune_workspace_config(&mut cfg);
        if config_changed {
            let next = Self::from_config(self.root.clone(), cfg)?;
            codial_found::registration::save(&self.root, &self.config, &next.config)?;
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

    fn prune_orphan_reviews(&self, valid_projects: &HashSet<&str>) -> Result<bool> {
        let mut store = codial_classifier::storage::reviews::load(&self.root)?;
        let before_decisions = store.decisions.len();
        store
            .decisions
            .retain(|_, d| match d.target.unit_id.split_once(':') {
                Some((pid, _)) => valid_projects.contains(pid),
                None => true,
            });
        let changed = store.decisions.len() != before_decisions;
        if changed {
            codial_classifier::storage::reviews::save(&self.root, &store)?;
        }
        Ok(changed)
    }
}

/// Deterministically remove L3 modules, module drafts, and domain proposals
/// belonging to projects no longer in `cfg.projects`.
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

    changed
}

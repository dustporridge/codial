use anyhow::{ensure, Result};
use codial_classifier::scan;
use codial_found::config::{ProjectStatusSummary, ProjectSummary, WorkspaceConfig};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
#[derive(Clone)]
pub struct Workspace {
    pub config: WorkspaceConfig,
    pub root: PathBuf,
    pub name: String,
    pub projects: Vec<ProjectSummary>,
}

pub fn init(root: &Path, projects: &[PathBuf]) -> Result<()> {
    let mut rows = Vec::new();
    for (i, dir) in projects.iter().enumerate() {
        ensure!(dir.is_dir(), "Not a project directory: {}", dir.display());
        let absolute = std::path::absolute(dir)?;
        rows.push(json!({"id":format!("project-{}",i+1),"name":dir.file_name().unwrap_or_default().to_string_lossy(),
            "path":absolute,"scan":{"stacks":scan::detect_stacks(dir)?}}));
    }
    let payload = json!({"version":1,"name":root.file_name().unwrap_or_default().to_string_lossy(),
        "projects":rows,"modules":[],"databases":[],"standards":[],"staleDays":14});

    codial_found::registration::create(root, &serde_json::from_value(payload)?)
}
impl Workspace {
    pub fn target_info(&self) -> codial_agent::managed::context::WorkspaceTargetInfo {
        codial_agent::managed::context::WorkspaceTargetInfo {
            root: self.root.clone(),
            name: self.name.clone(),
            projects: self
                .config
                .projects
                .iter()
                .map(|p| codial_agent::managed::context::ProjectPathInfo {
                    id: p.id.0.clone(),
                    path: p.path.clone(),
                })
                .collect(),
            default_project_dir: codial_found::user_registry::current_default_project_dir().ok(),
        }
    }
    pub fn open(root: PathBuf) -> Result<Self> {
        let config = codial_found::registration::read(&root)?;
        Self::from_config(root, config)
    }
    pub fn reopen(&self) -> Result<Self> {
        Self::open(self.root.clone())
    }
    pub(crate) fn from_config(root: PathBuf, config: WorkspaceConfig) -> Result<Self> {
        config.validate()?;
        let mut projects = Vec::new();
        for p in &config.projects {
            let absolute_path = root.join(&p.path);
            let stacks = match p.scan.as_ref().and_then(|scan| scan.stacks.as_ref()) {
                Some(values) => values.clone(),
                None => p
                    .extra
                    .get("stacks")
                    .and_then(|v| serde_json::from_value::<Vec<String>>(v.clone()).ok())
                    .unwrap_or_default(),
            };
            projects.push(ProjectSummary {
                id: p.id.clone(),
                name: p.name.clone(),
                path: p.path.clone(),
                exists: absolute_path.is_dir(),
                absolute_path,
                stacks,
            });
        }
        Ok(Self {
            name: config.name.clone(),
            config,
            root,
            projects,
        })
    }
    pub(crate) fn empty(&self) -> Value {
        json!({"version":4,"project":{"name":self.name,"path":self.root},"projects":[],"units":[],
            "entries":[],"chains":[],"tables":[],"modules":[],"links":[],"methodEdges":[]})
    }

    pub fn reconcile(&self, facts: &mut Value) {
        let ids: HashSet<&str> = self.projects.iter().map(|p| p.id.0.as_str()).collect();
        for key in ["units", "entries", "chains"] {
            if let Some(rows) = facts[key].as_array_mut() {
                rows.retain(|item| {
                    item["projectId"]
                        .as_str()
                        .is_some_and(|id| ids.contains(id))
                });
            }
        }
        let units: HashSet<String> = facts["units"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|u| u["id"].as_str().map(str::to_owned))
            .collect();
        for key in ["links", "methodEdges"] {
            if let Some(rows) = facts[key].as_array_mut() {
                rows.retain(|edge| {
                    ["from", "to"].iter().all(|field| {
                        edge[*field].as_str().is_some_and(|id| {
                            units.contains(id.split('#').next().unwrap_or_default())
                        })
                    })
                });
            }
        }
        facts["projects"] = self.status(facts)["projects"].take();
    }

    pub fn load(&self) -> Result<Value> {
        if self.root.as_os_str().is_empty() {
            return Ok(self.empty());
        }
        super::snapshot::StaticSnapshot::new(self.raw()?).project(
            self,
            &codial_classifier::storage::reviews::load(&self.root)?,
        )
    }
    pub(crate) fn raw(&self) -> Result<Value> {
        if self.root.as_os_str().is_empty() {
            return Ok(self.empty());
        }
        let mut data = codial_classifier::storage::load(&self.root, self.empty())?;
        {
            let cfg = serde_json::to_value(&self.config)?;
            if let Some(saved) = data
                .as_object_mut()
                .and_then(|obj| obj.remove("projectConfig"))
            {
                if saved != cfg["projects"] {
                    let previous: std::collections::HashMap<_, _> = saved
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|p| Some((p["id"].as_str()?, p)))
                        .collect();
                    // Do not show stale results if a removed ID was reused for another source root.
                    let valid: HashSet<_> = cfg["projects"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|p| {
                            let id = p["id"].as_str()?;
                            let prior = previous.get(id)?;
                            (p["path"] == prior["path"]
                                && p["scan"] == prior["scan"]
                                && p["stacks"] == prior["stacks"])
                                .then_some(id)
                        })
                        .collect();
                    for key in ["units", "entries", "chains"] {
                        if let Some(rows) = data[key].as_array_mut() {
                            rows.retain(|row| {
                                row["projectId"]
                                    .as_str()
                                    .is_some_and(|id| valid.contains(id))
                            });
                        }
                    }
                }
            }

            self.reconcile(&mut data);
        }
        Ok(data)
    }
    pub fn sync_state(&self, data: &Value, project_id: Option<&str>) -> Result<Value> {
        let reviews = codial_classifier::storage::reviews::load(&self.root)?;
        let mut state = super::sync_state::summarize(
            data,
            &self.config,
            &reviews,
            project_id,
        );
        let mut outdated = Vec::new();
        let mut scan = Vec::new();
        for p in &self.projects {
            let id = &p.id.0;
            if project_id.is_some_and(|v| v != id) { continue; }
            let stale = source_stamp(&p.absolute_path).map_or(true, |stamp| data["sourceStamps"][id] != stamp);
            if stale { outdated.push(id); }
            if stale || state["parserOutdatedProjects"].as_array().is_some_and(|a| a.iter().any(|v| v == id)) {
                scan.push(id);
            }
        }
        for row in state["projects"].as_array_mut().into_iter().flatten() {
            row["needsScan"] = json!(scan.iter().any(|id| row["projectId"] == **id));
            if row["needsScan"] == true { row["recommendedAction"] = json!("scan"); }
        }
        state["sourceOutdatedProjects"] = json!(outdated);
        state["needsScan"] = json!(!scan.is_empty());
        state["scanProjects"] = json!(scan);
        if !scan.is_empty() { state["recommendedAction"] = json!("scan"); }
        Ok(state)
    }

    /// Return project IDs whose cached units were produced by an older parser version
    /// and whose source directories currently exist on disk.
    pub fn outdated_parser_projects(&self, data: &Value) -> Vec<String> {
        let existing: HashSet<&str> = self
            .projects
            .iter()
            .filter(|p| p.exists)
            .map(|p| p.id.0.as_str())
            .collect();
        let mut outdated = std::collections::BTreeSet::new();
        for u in data["units"].as_array().into_iter().flatten() {
            let Some(pid) = u["projectId"].as_str() else {
                continue;
            };
            if !existing.contains(pid) {
                continue;
            }
            let hash = u["sourceHash"].as_str().unwrap_or_default();
            if !scan::cache_current(u["stack"].as_str().unwrap_or_default(), hash) {
                outdated.insert(pid.to_owned());
            }
        }
        outdated.into_iter().collect()
    }
    pub fn status(&self, data: &Value) -> Value {
        let count = |key: &str| data[key].as_array().map_or(0, Vec::len);
        let mut unit_counts = std::collections::HashMap::<&str, usize>::new();
        let mut entry_counts = std::collections::HashMap::<&str, usize>::new();
        let mut table_sets: std::collections::HashMap<&str, std::collections::HashSet<&str>> =
            std::collections::HashMap::new();
        for item in data["units"].as_array().into_iter().flatten() {
            if let Some(id) = item["projectId"].as_str() {
                *unit_counts.entry(id).or_insert(0) += 1;
                if let Some(tables) = item["tables"].as_array() {
                    let set = table_sets.entry(id).or_default();
                    for t in tables {
                        if let Some(key) = t["key"].as_str().filter(|s| !s.is_empty()) {
                            set.insert(key);
                        }
                    }
                }
            }
        }
        for item in data["entries"].as_array().into_iter().flatten() {
            if let Some(id) = item["projectId"].as_str() {
                *entry_counts.entry(id).or_insert(0) += 1;
            }
        }
        let projects: Vec<ProjectStatusSummary> = self
            .projects
            .iter()
            .map(|summary| {
                let id = summary.id.0.as_str();
                let entry_count = entry_counts.get(id).copied().unwrap_or_default();
                let table_count = table_sets.get(id).map_or(0, |s| s.len());
                ProjectStatusSummary {
                    summary: summary.clone(),
                    unit_count: unit_counts.get(id).copied().unwrap_or_default(),
                    entry_count,
                    route_count: entry_count,
                    table_count,
                }
            })
            .collect();
        let total_tables: usize = projects.iter().map(|p| p.table_count).sum();
        json!({
            "project": self.name,
            "projects": projects,
            "modules": data["modules"],
            "totals": {
                "projects": self.projects.len(),
                "units": count("units"),
                "routes": count("entries"),
                "tables": total_tables.max(count("tables")),
                "modules": count("modules")
            }
        })
    }
}

/// A lightweight poll detects creates, renames and deletes without reading every source.
pub use codial_classifier::source_stamp;

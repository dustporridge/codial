use crate::{Repository, WorkspaceRepo};
use anyhow::{ensure, Result};
use codial_domain::workspace::{ProjectStatusSummary, ProjectSummary, WorkspaceConfig};
use codial_engine::scan;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};
#[derive(Clone)]
pub struct Workspace {
    pub config: WorkspaceConfig,
    pub root: PathBuf,
    pub name: String,
    pub projects: Vec<ProjectSummary>,
    pub(crate) repo: Arc<dyn Repository>,
}

pub fn init(repo: &dyn WorkspaceRepo, root: &Path, projects: &[PathBuf]) -> Result<()> {
    let mut rows = Vec::new();
    for (i, dir) in projects.iter().enumerate() {
        ensure!(dir.is_dir(), "Not a project directory: {}", dir.display());
        let absolute = std::path::absolute(dir)?;
        rows.push(json!({"id":format!("project-{}",i+1),"name":dir.file_name().unwrap_or_default().to_string_lossy(),
            "path":absolute,"scan":{"stacks":scan::detect_stacks(dir)?}}));
    }
    let payload = json!({"version":1,"name":root.file_name().unwrap_or_default().to_string_lossy(),
        "projects":rows,"modules":[],"databases":[],"standards":[],"staleDays":14});

    repo.create(root, &serde_json::from_value(payload)?)
}
impl Workspace {
    pub fn open(root: PathBuf, repo: Arc<dyn Repository>) -> Result<Self> {
        let config = repo.read(&root)?;
        Self::from_config(root, config, repo)
    }
    pub fn reopen(&self) -> Result<Self> {
        Self::open(self.root.clone(), self.repo.clone())
    }
    pub(crate) fn from_config(
        root: PathBuf,
        config: WorkspaceConfig,
        repo: Arc<dyn Repository>,
    ) -> Result<Self> {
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
            repo,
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
        crate::analysis::StaticSnapshot::new(self.raw()?).project(self,&self.repo.reviews(&self.root)?)
    }
    pub(crate) fn raw(&self) -> Result<Value> {
        if self.root.as_os_str().is_empty() {
            return Ok(self.empty());
        }
        let mut data = self.repo.load(&self.root, self.empty())?;
        data["tables"] = self.tables()?;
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
    pub fn workbench_sync_state(&self, data: &Value, project_id: Option<&str>, workbench_id: Option<&str>) -> Result<Value> {
        let Some(id) = workbench_id else {return self.sync_state(data, project_id)};
        let graph = crate::portfolio::boards::select(crate::workbench::project(data, &self.config), id)?;
        let reviews = self.repo.reviews(&self.root)?;
        Ok(crate::sync_state::summarize_graph(data, &self.config, &reviews, project_id, graph))
    }

    pub fn sync_state(&self, data: &Value, project_id: Option<&str>) -> Result<Value> {
        let reviews = self.repo.reviews(&self.root)?;
        Ok(crate::sync_state::summarize(
            data,
            &self.config,
            &reviews,
            project_id,
        ))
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
            if !scan::cache_current(u["stack"].as_str().unwrap_or_default(),hash) {
                outdated.insert(pid.to_owned());
            }
        }
        outdated.into_iter().collect()
    }
    pub fn status(&self, data: &Value) -> Value {
        let count = |key: &str| data[key].as_array().map_or(0, Vec::len);
        let mut unit_counts = std::collections::HashMap::<&str, usize>::new();
        let mut entry_counts = std::collections::HashMap::<&str, usize>::new();
        for item in data["units"].as_array().into_iter().flatten() {
            if let Some(id) = item["projectId"].as_str() {
                *unit_counts.entry(id).or_insert(0) += 1;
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
                ProjectStatusSummary {
                    summary: summary.clone(),
                    unit_count: unit_counts.get(id).copied().unwrap_or_default(),
                    entry_count,
                    route_count: entry_count,
                    table_count: 0,
                }
            })
            .collect();
        json!({
            "project": self.name,
            "projects": projects,
            "modules": data["modules"],
            "totals": {
                "projects": self.projects.len(),
                "units": count("units"),
                "routes": count("entries"),
                "tables": count("tables"),
                "modules": count("modules")
            }
        })
    }
}

/// A lightweight poll detects creates, renames and deletes without reading every source.
pub fn source_stamp(root:&Path)->Result<String>{
 let mut hash=blake3::Hasher::new();
 for entry in scan::source_files(root){
    let entry=entry?;
    if !entry.file_type().is_file() || !matches!(entry.path().extension().and_then(|s|s.to_str()),Some("java"|"xml"|"ts"|"tsx"|"js"|"jsx"|"vue"|"py")){continue;}
    let meta=entry.metadata()?;
    hash.update(entry.path().as_os_str().as_encoded_bytes());
    hash.update(&meta.len().to_le_bytes());
    hash.update(&meta.modified()?.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos().to_le_bytes());
 }
 Ok(hash.finalize().to_hex().to_string())
}

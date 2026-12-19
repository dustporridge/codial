use crate::{Repository, WorkspaceRepo};
use anyhow::{bail, ensure, Result};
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
        let mut data = self.raw()?;
        crate::review::overlay(&mut data, &self.repo.reviews(&self.root)?)?;
        crate::views::derive(&mut data, &self.config);
        Ok(data)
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
    pub fn scan(&self) -> Result<Value> {
        self.scan_with(Default::default())
    }
    pub fn scan_with(&self, options: codial_domain::workspace::ScanOptions) -> Result<Value> {
        ensure!(
            options
                .projects
                .iter()
                .all(|id| self.config.projects.iter().any(|p| p.id.0 == *id)),
            "指定的工程不存在"
        );
        ensure!(
            options
                .stacks
                .iter()
                .all(|s| matches!(s.as_str(), "java" | "vue" | "react" | "python")),
            "技术栈不可用"
        );
        let profiles = match options.profiles {
            Some(p) => p,
            None => self.profiles()?,
        };
        ensure!(!self.root.as_os_str().is_empty(), "请先打开工作区");
        let mut data = self.empty();
        data["tables"] = self.tables()?;
        let mut analysis = codial_domain::analysis::Analysis::default();
        let mut signatures = std::collections::BTreeMap::new();
        let analyze = |p: &codial_domain::workspace::ProjectConfig| -> Result<_> {
            let stacks = match p.scan.as_ref().and_then(|s| s.stacks.clone()) {
                Some(s) => s,
                None => {
                    serde_json::from_value(p.extra.get("stacks").cloned().unwrap_or(json!([])))?
                }
            };
            if stacks
                .iter()
                .any(|s: &String| !matches!(s.as_str(), "java" | "vue" | "react" | "python"))
            {
                bail!("不支持的工程技术栈，工程 ID 为 {}", p.id.0);
            }
            let cached = self.repo.cached_units(&self.root, p)?;
            let result = if !options.projects.is_empty() && !options.projects.contains(&p.id.0) {
                let mut units: Vec<_> = cached.into_values().collect();
                scan::sort_units(&mut units);
                let mut a = scan::rebuild(units, &Default::default());
                a.reused = a.units.len();
                a
            } else {
                scan::scan_selected(
                    &p.id.0,
                    &self.root.join(&p.path),
                    &stacks,
                    cached,
                    &profiles,
                    &options.stacks,
                )?
            };
            let digest = scan::signature(&result.units);
            Ok((p.id.0.clone(), digest, result))
        };
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
        for batch in self.config.projects.chunks(workers) {
            let results = std::thread::scope(|scope| {
                let jobs: Vec<_> = batch.iter().map(|p| scope.spawn(|| analyze(p))).collect();
                jobs.into_iter()
                    .map(|t| t.join().map_err(|_| anyhow::anyhow!("工程扫描线程中止"))?)
                    .collect::<Result<Vec<_>>>()
            })?;
            for (pid, digest, result) in results {
                signatures.insert(pid, digest);
                analysis.reused += result.reused;
                analysis.method_edges.extend(result.method_edges);
                analysis.units.extend(result.units);
                analysis.entries.extend(result.entries);
                analysis.chains.extend(result.chains);
                analysis.links.extend(result.links);
                analysis.parse_issues.extend(result.parse_issues);
            }
        }
        data["scanStats"] =
            json!({"reused":analysis.reused,"parsed":analysis.units.len()-analysis.reused});
        data["methodEdges"] = serde_json::to_value(analysis.method_edges)?;
        data["units"] = Value::Array(
            analysis
                .units
                .into_iter()
                .map(|u| {
                    let source = u.role_source();
                    let mut row = json!(u);
                    row["role"]["roleSource"] = json!(source);
                    row
                })
                .collect(),
        );
        data["entries"] = serde_json::to_value(analysis.entries)?;
        data["chains"] = serde_json::to_value(analysis.chains)?;
        data["parseIssues"] = serde_json::to_value(analysis.parse_issues)?;
        data["links"] = serde_json::to_value(analysis.links)?;
        data["projects"] = self.status(&data)["projects"].take();
        data["generatedAt"] = json!(chrono::Utc::now().to_rfc3339());
        let reviews = self.repo.reviews(&self.root)?;
        self.repo
            .commit(&self.root, &data, &self.config, &signatures)?;
        crate::review::overlay(&mut data, &reviews)?;
        crate::views::derive(&mut data, &self.config);
        Ok(data)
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
        let prefix = format!("{}:", scan::PARSER_VERSION);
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
            if !hash.starts_with(&prefix) {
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

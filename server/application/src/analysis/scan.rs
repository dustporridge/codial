use crate::Workspace;
use anyhow::{bail, ensure, Result};
use codial_engine::scan;
use serde_json::{json, Value};
impl Workspace {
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
                .all(|s| codial_engine::registry::supported(s)),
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
        let mut indexes = std::collections::BTreeMap::new();
        let analyze = |p: &codial_domain::workspace::ProjectConfig| -> Result<_> {
            let stacks = match p.scan.as_ref().and_then(|s| s.stacks.clone()) {
                Some(s) => s,
                None => {
                    serde_json::from_value(p.extra.get("stacks").cloned().unwrap_or(json!([])))?
                }
            };
            if stacks
                .iter()
                .any(|s: &String| !codial_engine::registry::supported(s))
            {
                bail!("不支持的工程技术栈，工程 ID 为 {}", p.id.0);
            }
            let mut index = None;
            let result = if !options.projects.is_empty() && !options.projects.contains(&p.id.0) {
                self.repo.preserved_project(&self.root, p)?
            } else {
                let cached = if options.stacks.is_empty() {
                    Default::default()
                } else {
                    self.repo.cached_units(&self.root, p)?
                };
                let source = index.insert(self.repo.source_index(&self.root, p)?);
                scan::indexed_project(
                    &p.id.0,
                    &self.root.join(&p.path),
                    &stacks,
                    &profiles,
                    &options.stacks,
                    cached,
                    source,
                )?
            };
            let digest = scan::signature(&result.units);
            Ok((p.id.0.clone(), digest, result, index))
        };
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
        for batch in self.config.projects.chunks(workers) {
            let results = std::thread::scope(|scope| {
                let jobs: Vec<_> = batch.iter().map(|p| scope.spawn(|| analyze(p))).collect();
                jobs.into_iter()
                    .map(|t| t.join().map_err(|_| anyhow::anyhow!("工程扫描线程中止"))?)
                    .collect::<Result<Vec<_>>>()
            })?;
            for (pid, digest, result, index) in results {
                if let Some(index) = index {
                    indexes.insert(pid.clone(), index);
                }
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
        data["analysisCache"] =
            json!({"reusedCallTargets":indexes.values().map(|v|v.hits).sum::<usize>()});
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
        let baseline = super::StaticSnapshot::new(data);
        baseline.persist(self, &signatures, &indexes)?;
        baseline.project(self, &reviews)
    }
}

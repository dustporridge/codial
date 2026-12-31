use super::Workspace;
use anyhow::{ensure, Result};
use codial_classifier::scans::{analyze, ScanOutput, ScanProject};
use serde_json::{json, Value};
impl Workspace {
    pub fn scan(&self) -> Result<Value> {
        self.scan_with(Default::default())
    }
    pub fn scan_with(&self, options: codial_classifier::ScanOptions) -> Result<Value> {
        self.scan_and_commit(options, &self.config)
    }
    pub(super) fn scan_and_commit(
        &self,
        options: codial_classifier::ScanOptions,
        previous: &codial_found::config::WorkspaceConfig,
    ) -> Result<Value> {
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
                .all(|s| codial_classifier::supported(s)),
            "技术栈不可用"
        );
        let profiles = match options.profiles.clone() {
            Some(p) => p,
            None => self.profiles()?,
        };
        ensure!(!self.root.as_os_str().is_empty(), "请先打开工作区");
        let mut data = self.empty();
        let projects = self
            .config
            .projects
            .iter()
            .zip(&self.projects)
            .map(|(config, summary)| {
                Ok(ScanProject {
                    source: super::project_spec(config)?,
                    path: summary.absolute_path.clone(),
                    stacks: summary.stacks.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let old = self.raw()?;
        // Sample before reading sources. A concurrent edit must never become the
        // baseline for facts already parsed from an older file.
        data["sourceStamps"] = json!({});
        for p in &projects {
            let id = &p.source.id;
            if !options.projects.is_empty() && !options.projects.contains(id) {
                data["sourceStamps"][id] = old["sourceStamps"][id].clone();
            } else if options.stacks.is_empty() || p.stacks.iter().all(|s| options.stacks.contains(s)) {
                data["sourceStamps"][id] = json!(super::workspace::source_stamp(&p.path)?);
            }
        }
        let ScanOutput {
            signatures,
            indexes,
        } = analyze(&self.root, &projects, &options, &profiles, &mut data)?;
        data["projects"] = self.status(&data)["projects"].take();
        data["generatedAt"] = json!(chrono::Utc::now().to_rfc3339());
        let mut reviews = codial_classifier::storage::reviews::load(&self.root)?;
        use codial_classifier::incremental::legacy;
        if legacy::needed(&self.config.extra) {
            if old["legacyPlans"].is_object() {
                data["legacyPlans"] = old["legacyPlans"].clone();
            } else if old["generatedAt"].is_string() {
                let prior =
                    super::snapshot::StaticSnapshot::new(old.clone()).project(self, &reviews)?;
                let graph = super::workbench_view::project(&prior, &self.config);
                data["legacyPlans"] = legacy::capture(&prior, &graph, &self.config.extra);
            }
        }
        let upgraded =
            codial_classifier::incremental::fingerprint::Evidence::new(&old).upgrade(&mut reviews);
        let migrated =
            codial_classifier::incremental::identity::reconcile(&old, &mut data, &mut reviews);
        if let Some(version) = self.config.extra.get("referenceVersion").and_then(Value::as_u64) {
            if let Some(log) = data["identity"]["referenceLog"].as_array_mut() {
                log.retain(|step| step["version"].as_u64().is_some_and(|v| v > version));
            }
        }
        let upgraded = upgraded || migrated;
        let baseline = super::snapshot::StaticSnapshot::new(data);
        if previous == &self.config && !upgraded {
            baseline.persist(self, previous, &signatures, &indexes, None)?;
            return baseline.project(self, &reviews);
        }
        let projected = baseline.clone().project(self, &reviews)?;
        baseline.persist(
            self,
            previous,
            &signatures,
            &indexes,
            upgraded.then_some(&reviews),
        )?;
        Ok(projected)
    }
}

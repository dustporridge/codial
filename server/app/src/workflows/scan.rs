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
        let ScanOutput {
            signatures,
            indexes,
        } = analyze(&self.root, &projects, &options, &profiles, &mut data)?;
        data["projects"] = self.status(&data)["projects"].take();
        data["generatedAt"] = json!(chrono::Utc::now().to_rfc3339());
        let mut reviews = codial_classifier::storage::reviews::load(&self.root)?;
        let upgraded = if reviews
            .decisions
            .values()
            .any(|d| !d.extra.contains_key("reviewFp"))
        {
            let old = self.raw()?;
            codial_classifier::incremental::fingerprint::Evidence::new(&old).upgrade(&mut reviews)
        } else {
            false
        };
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

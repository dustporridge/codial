use super::Workspace;
use anyhow::{ensure, Context, Result};
use serde_json::Value;
impl Workspace {
    pub fn module_plan(&self, op: &str, args: &Value) -> Result<Value> {
        let project = args["projectId"].as_str().context("请指定 projectId")?;
        ensure!(
            self.config.projects.iter().any(|p| p.id.0 == project),
            "未知工程：{project}"
        );
        let facts = self.load()?;
        let mut cfg = super::projected_config(&facts, &self.config).into_owned();
        let response =
            codial_classifier::planning::modules::plan(project, &facts, &mut cfg.extra, op, args)?;
        if op != "module_plan_context" && cfg != self.config {
            codial_found::registration::save(&self.root, &self.config, &cfg)?;
        }
        Ok(response)
    }
}

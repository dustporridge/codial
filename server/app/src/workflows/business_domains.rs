use codial_classifier::planning::domains;
use codial_found::config::WorkspaceConfig;
pub use domains::context;
use serde_json::Value;
use std::collections::HashSet;

pub fn prune_projects(cfg: &mut WorkspaceConfig, valid: &HashSet<&str>) -> bool {
    domains::prune_projects(&mut cfg.extra, valid)
}
pub fn decorate(graph: Value, cfg: &WorkspaceConfig) -> Value {
    domains::decorate(graph, &cfg.extra, cfg.projects.is_empty())
}
pub fn update(
    cfg: &mut WorkspaceConfig,
    facts: &Value,
    op: &str,
    args: &Value,
) -> anyhow::Result<Value> {
    let graph = super::workbench_view::project(facts, cfg);
    codial_classifier::incremental::identity::project_references(facts, &mut cfg.extra);
    domains::update(&mut cfg.extra, graph, op, args)
}

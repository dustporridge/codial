//! Present classifier change counts without loading detailed review or planning pages.
use super::{query::items, workbench_view as workbench};
use codial_classifier::{incremental::ChangeSet, review::Reviews};
use codial_found::config::WorkspaceConfig;
use serde_json::{json, Value};

fn action(l1: usize, responsibilities: usize, cleanup: usize, l3: usize) -> &'static str {
    if l1 > 0 {
        "classify_incremental"
    } else if responsibilities > 0 {
        "review_responsibility"
    } else if cleanup > 0 {
        "module_plan_cleanup"
    } else if l3 > 0 {
        "module_incremental"
    } else {
        "none"
    }
}

pub fn summarize(
    facts: &Value,
    config: &WorkspaceConfig,
    reviews: &Reviews,
    project_filter: Option<&str>,
) -> Value {
    let wb = workbench::project(facts, config);
    let config = super::projected_config(facts, config);
    let changes = ChangeSet::evaluate(facts, &wb, reviews, &config.extra, project_filter);
    let outdated: std::collections::HashSet<_> = items(facts, "units")
        .iter()
        .filter_map(|u| {
            let pid = u["projectId"].as_str()?;
            (changes.projects.contains_key(pid)
                && !codial_classifier::scan::cache_current(
                    u["stack"].as_str().unwrap_or_default(),
                    u["sourceHash"].as_str().unwrap_or_default(),
                ))
            .then_some(pid)
        })
        .collect();
    let mut outdated_projects = Vec::new();
    let mut projects = Vec::new();
    let (mut l1, mut l3, mut inherited) = (0, 0, 0);
    let (mut reused, mut moved, mut orphaned) = (0, 0, 0);
    let (mut drifted, mut changed, mut missing) = (0, 0, 0);
    let (mut confirmed, mut automatic) = (0, 0);
    let (mut responsibilities, mut cleanup) = (0, 0);
    let mut human = 0;
    for project in &config.projects {
        let pid = project.id.0.as_str();
        let Some(p) = changes.projects.get(pid) else {
            continue;
        };
        if outdated.contains(pid) {
            outdated_projects.push(pid);
        }
        l1 += p.l1.pending;
        l3 += p.l3.pending;
        reused += p.l1.reused_decisions;
        moved += p.l1.inherited_decisions;
        orphaned += p.l1.orphan_decisions;
        drifted += p.l3.drifted_chains;
        changed += p.l3.changed_chains;
        missing += p.l3.stale_module_chains;
        inherited += p.l3.auto_inherited_chains;
        confirmed += p.l3.confirmed_modules;
        automatic += p.l3.auto_modules;
        let reviews = p
            .responsibility_reviews
            .iter()
            .filter(|r| r["locked"] != true)
            .count();
        responsibilities += reviews;
        cleanup += p.l3.cleanup_pending;
        let manual =
            p.l1.human_pending + p.l3.human_pending + p.responsibility_reviews.len() - reviews;
        human += manual;
        let next = action(p.l1.pending, reviews, p.l3.cleanup_pending, p.l3.pending);
        projects.push(json!({
            "projectId":pid,"name":project.name.as_deref().unwrap_or(pid),
            "l1":p.l1,"l3":p.l3,"responsibilityReviews":p.responsibility_reviews,
            "needsAgent":next!="none","needsHuman":manual>0,"recommendedAction":next
        }));
    }
    let next = action(l1, responsibilities, cleanup, l3);
    json!({
        "revision":wb["revision"],
        "parserVersion":codial_classifier::scan::PARSER_VERSION,
        "graphVersion":codial_classifier::scan::GRAPH_REVISION,
        "parserOutdated":!outdated_projects.is_empty(),
        "parserOutdatedProjects":outdated_projects,
        "needsAgent":next!="none","needsHuman":human>0,"recommendedAction":next,
        "summary":{
            "l1Pending":l1,"responsibilityPending":responsibilities,"cleanupPending":cleanup,"l3Pending":l3,"l3AutoInherited":inherited,
            "l1Reused":reused,"l1Inherited":moved,"orphanDecisions":orphaned,
            "l3Drifted":drifted,"l3Changed":changed,"staleModuleChains":missing,
            "humanPending":human,
            "totalConfirmedModules":confirmed,"totalAutoModules":automatic
        },
        "projects":projects
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::projects::prune_workspace_config;
    use codial_found::config::{ProjectConfig, ProjectId};
    use std::path::PathBuf;

    fn proj(id: &str) -> ProjectConfig {
        ProjectConfig {
            id: ProjectId(id.into()),
            name: Some(id.into()),
            path: PathBuf::from(id),
            scan: None,
            extra: Default::default(),
        }
    }

    #[test]
    fn prune_workspace_config_removes_deleted_project_modules_and_drafts() {
        let mut cfg = WorkspaceConfig {
            name: "ws".into(),
            projects: vec![proj("backend"), proj("frontend")],
            extra: Default::default(),
        };
        cfg.extra.insert(
            "modules".into(),
            json!([
                {"id": "backend:auth", "projectId": "backend", "chainIds": []},
                {"id": "idbackend:eval", "projectId": "idbackend", "chainIds": []}
            ]),
        );
        cfg.extra.insert(
            "moduleDrafts".into(),
            json!({"idbackend": {"proposalId": "p1"}, "backend": {"proposalId": "p2"}}),
        );
        cfg.extra.insert(
            "businessDomains".into(),
            json!([{"id": "legacy:domain", "name": "历史域", "members": []}]),
        );

        assert!(prune_workspace_config(&mut cfg));
        assert_eq!(cfg.extra["modules"].as_array().unwrap().len(), 1);
        assert!(cfg.extra["moduleDrafts"].get("idbackend").is_none());
        assert!(cfg.extra["moduleDrafts"].get("backend").is_some());
        assert!(cfg.extra["businessDomains"].is_array());
    }

    #[test]
    fn summarize_requires_evidence_for_same_anchor_l3_modules() {
        let mut cfg = WorkspaceConfig {
            name: "ws".into(),
            projects: vec![proj("backend")],
            extra: Default::default(),
        };
        cfg.extra.insert(
            "modules".into(),
            json!([
                {
                    "id": "backend:stock",
                    "projectId": "backend",
                    "name": "股票行情",
                    "status": "confirmed",
                    "chainIds": [{"chainId": "fc:backend:kline#list", "name": "查询K线", "belong": "primary"}]
                }
            ]),
        );
        let mut facts = json!({
            "units": [
                {"id": "backend:kline", "projectId": "backend", "symbol": "KlineService", "kind": "class", "file": "KlineService.java", "role": {"category": "component", "layer": "function", "roleSource": "annotation"}}
            ],
            "chains": [
                {"id": "c1", "projectId": "backend", "stack": "java", "layers": [{"unitId": "backend:kline", "layer": "function", "method": {"name": "list"}}]},
                {"id": "c2", "projectId": "backend", "stack": "java", "layers": [{"unitId": "backend:kline", "layer": "function", "method": {"name": "summary"}}]}
            ],
            "links": [],
            "entries": []
        });
        crate::workflows::derive_views(&mut facts, &cfg);
        let state = summarize(&facts, &cfg, &Reviews::default(), None);
        assert_eq!(state["summary"]["l1Pending"], 0);
        assert_eq!(state["summary"]["l3Pending"], 1);
        assert_eq!(state["summary"]["l3AutoInherited"], 0);
        assert!(state["summary"].get("l5Pending").is_none());
        assert_eq!(state["recommendedAction"], "module_incremental");
    }
}

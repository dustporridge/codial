//! Project the selected node independently of the editable knowledge note.
use super::{query::items, workbench_view as workbench, Workspace};

use codial_shared::{Scope, Target};

use serde_json::{json, Value};
use std::collections::BTreeSet;

pub fn snapshot(ws: &Workspace, facts: &Value, target: &Target) -> Value {
    let graph = workbench::project(facts, &ws.config);
    let domain = items(&graph, "businessDomains")
        .iter()
        .find(|d| matches!(&target.scope,Scope::Domain{domain_id} if d["id"]==*domain_id));
    let modules: Vec<_> = items(&graph, "modules")
        .iter()
        .filter(|m| match &target.scope {
            Scope::Workspace => true,
            Scope::Project { project_id } => m["projectId"] == *project_id,
            Scope::Domain { .. } => domain.is_some_and(|d| {
                items(d, "members")
                    .iter()
                    .any(|a| a["projectId"] == m["projectId"] && a["moduleId"] == m["id"])
            }),
            Scope::Module {
                project_id,
                module_id,
            } => m["projectId"] == *project_id && m["id"] == *module_id,
        })
        .collect();
    let ids: BTreeSet<_> = modules
        .iter()
        .flat_map(|m| items(m, "features"))
        .filter_map(|f| f["id"].as_str())
        .collect();
    let edges: Vec<_> = items(&graph, "edges")
        .iter()
        .filter(|e| {
            ["from", "to"]
                .iter()
                .any(|k| e[*k].as_str().is_some_and(|id| ids.contains(id)))
        })
        .collect();
    let include_project = |pid: &Value| match &target.scope {
        Scope::Workspace => true,
        Scope::Project { project_id } => pid == project_id,
        _ => modules.iter().any(|m| &m["projectId"] == pid),
    };
    let versions: std::collections::BTreeMap<_, _> = items(&graph, "projects")
        .iter()
        .filter(|p| include_project(&p["id"]))
        .filter_map(|p| p["id"].as_str())
        .map(|id| (id, &facts["projectVersions"][id]))
        .collect();
    let mut v = json!({"target":target,"domain":domain,"modules":modules,"features":ids.len(),"edges":edges});
    v["versions"] = json!(versions);
    if matches!(target.scope, Scope::Project { .. } | Scope::Workspace) {
        let mut stacks = std::collections::BTreeMap::new();
        for unit in items(facts, "units")
            .iter()
            .filter(|u| include_project(&u["projectId"]))
        {
            *stacks
                .entry(unit["stack"].as_str().unwrap_or("unknown"))
                .or_insert(0usize) += 1;
        }
        let chains = items(facts, "functionalChains")
            .iter()
            .filter(|c| include_project(&c["projectId"]))
            .collect::<Vec<_>>();
        v["analysis"] = json!({"unitCountByStack":stacks,"chainCount":chains.len(),"chainExamples":chains.iter().take(30).map(|c|&c["label"]).collect::<Vec<_>>()});
    }
    if matches!(target.scope, Scope::Workspace) {
        v["projects"] = graph["projects"].clone();
        v["businessDomains"] = graph["businessDomains"].clone()
    }
    v
}

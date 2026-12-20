//! Read-only projection. Chain ids are shared with module featureFocus.
use crate::query::items;
use codial_domain::{
    hierarchy::{
        WorkbenchEdge, WorkbenchFeatureItem, WorkbenchGraph, WorkbenchModuleCard,
        WorkbenchProjectLane,
    },
    workspace::WorkspaceConfig,
};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

pub fn project(data: &Value, config: &WorkspaceConfig) -> Value {
    let projects: Vec<_> = config
        .projects
        .iter()
        .map(|p| WorkbenchProjectLane {
            id: p.id.clone(),
            name: p.name.clone().unwrap_or_else(|| p.id.0.clone()),
        })
        .collect();
    let chains: HashMap<_, _> = items(data, "functionalChains")
        .iter()
        .map(|c| (s(c, "id"), c))
        .collect();
    let mut owners = HashMap::new();
    let mut modules = vec![];
    for m in items(&data["domains"], "domains") {
        let mut features = vec![];
        let mut entries = BTreeSet::new();
        let mut exits = BTreeSet::new();
        for link in items(m, "chainIds") {
            let id = s(link, "chainId");
            let Some(c) = chains.get(id) else { continue };
            if c["projectId"] != m["projectId"]
                || link["belong"] == "secondary"
                || owners.contains_key(id)
            {
                continue;
            }
            owners.insert(id, m);
            for e in items(c, "entries").iter().filter(|e| e["indirect"] != true) {
                entries.insert(e.to_string());
            }
            let key = if c["directExitPointIds"].is_array() {
                "directExitPointIds"
            } else {
                "exitPointIds"
            };
            exits.extend(items(c, key).iter().filter_map(Value::as_str));
            let label = link["name"]
                .as_str()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or(s(c, "label"));
            features.push(WorkbenchFeatureItem {
                id: id.to_owned(),
                name: label.to_owned(),
            });
        }
        modules.push(WorkbenchModuleCard {
            id: s(m, "id").to_owned(),
            project_id: s(m, "projectId").to_owned(),
            name: s(m, "name").to_owned(),
            summary: s(m, "summary").to_owned(),
            features,
            entries: entries.len(),
            exits: exits.len(),
        });
    }
    let mut edges = vec![];
    let mut seen = BTreeSet::new();
    let mut link = |from: &str, to: &str, contract: Option<&Value>| {
        let (Some(a), Some(b)) = (owners.get(from), owners.get(to)) else {
            return;
        };
        if from == to {
            return;
        }
        let (kind, label, candidate, exit, entry) = match contract {
            Some(c) => (
                "http",
                format!("{} {}", s(c, "method"), s(c, "path")),
                c["ambiguous"] == true || c["status"] != "matched",
                s(c, "exitId"),
                s(c, "entryId"),
            ),
            None => ("call", "方法调用".to_string(), false, "", ""),
        };
        let id = serde_json::to_string(&(kind, from, to, exit, entry, &label)).unwrap();
        if seen.insert(id.clone()) {
            edges.push(WorkbenchEdge {
                id,
                from: from.to_owned(),
                to: to.to_owned(),
                source_module_id: s(a, "id").to_owned(),
                target_module_id: s(b, "id").to_owned(),
                kind: kind.to_owned(),
                label,
                candidate,
                exit_id: exit.to_owned(),
                entry_id: entry.to_owned(),
            });
        }
    };
    for c in items(data, "functionalChains") {
        for to in items(c, "calledChainIds").iter().filter_map(Value::as_str) {
            link(s(c, "id"), to, None);
        }
    }
    for c in items(&data["domains"], "contracts") {
        link(s(c, "fromChainId"), s(c, "toChainId"), Some(c));
    }
    let graph = WorkbenchGraph {
        version: 1,
        projects,
        modules,
        edges,
    };
    crate::business_domains::decorate(
        serde_json::to_value(graph).expect("WorkbenchGraph serializes"),
        config,
    )
}

#[test]
fn projects_only_owned_chains_and_preserves_ambiguous_evidence() {
    use serde_json::json;
    let data = json!({
 "functionalChains":[{"projectId":"web","id":"login","label":"login","calledChainIds":["local","local","gone"]},{"projectId":"web","id":"local"},{"projectId":"api","id":"verify"}],
 "domains":{"domains":[
 {"projectId":"web","id":"a","chainIds":[{"chainId":"login","name":"登录"},{"chainId":"local","belong":"secondary"}]},
 {"projectId":"web","id":"b","chainIds":[{"chainId":"local"}]},
 {"projectId":"api","id":"c","chainIds":[{"chainId":"verify"}]}],
 "contracts":[{"fromChainId":"login","toChainId":"verify","status":"candidate","method":"POST","path":"/login"}]}});
    let graph = project(
        &data,
        &WorkspaceConfig {
            name: "test".into(),
            projects: vec![],
            extra: Default::default(),
        },
    );
    assert_eq!(
        graph["modules"][0]["features"],
        json!([{"id":"login","name":"登录"}])
    );
    assert_eq!(items(&graph, "edges").len(), 2);
    assert_eq!(graph["edges"][0]["targetModuleId"], "b");
    assert_eq!(graph["edges"][1]["candidate"], true);
    assert_eq!(graph["edges"][1]["label"], "POST /login");
}

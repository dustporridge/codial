//! Read-only projection. Chain ids are shared with module featureFocus.
use crate::query::items;
use codial_domain::{
    hierarchy::{
        HierarchyLineage, LineageDomainRef, LineageFeatureRef, LineageModuleRef, WorkbenchEdge,
        WorkbenchFeatureItem, WorkbenchGraph, WorkbenchModuleCard, WorkbenchProjectLane,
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
    let graph = crate::business_domains::decorate(
        serde_json::to_value(graph).expect("WorkbenchGraph serializes"),
        config,
    );
    super::boards::catalog(graph, config)
}

/// Resolves 4-tier upward lineage (Unit -> Features -> Modules -> Domains) for any selected entity.
pub fn resolve_lineage(
    data: &Value,
    config: &WorkspaceConfig,
    kind: &str,
    id: &str,
) -> HierarchyLineage {
    let graph = project(data, config);
    let mut feature_owner: HashMap<&str, (&str, &str, &str)> = HashMap::new();
    let mut module_meta: HashMap<&str, (&str, &str)> = HashMap::new();
    for m in items(&data["domains"], "domains") {
        let mid = s(m, "id");
        let pid = s(m, "projectId");
        let name = s(m, "name");
        module_meta.insert(mid, (pid, name));
        for link in items(m, "chainIds") {
            let cid = s(link, "chainId");
            if link["belong"] == "secondary" || feature_owner.contains_key(cid) {
                continue;
            }
            feature_owner.insert(cid, (mid, pid, name));
        }
    }

    let mut module_domains: HashMap<(&str, &str), Vec<LineageDomainRef>> = HashMap::new();
    for d in items(&graph, "businessDomains") {
        let did = s(d, "id");
        let dname = s(d, "name");
        for mem in items(d, "members") {
            let pid = s(mem, "projectId");
            let mid = s(mem, "moduleId");
            let role = mem["role"].as_str().unwrap_or("core");
            let list = module_domains.entry((pid, mid)).or_default();
            if !list.iter().any(|x| x.id == did) {
                list.push(LineageDomainRef {
                    id: did.to_owned(),
                    name: dname.to_owned(),
                    role: role.to_owned(),
                });
            }
        }
    }

    let mut features = Vec::new();
    let mut modules = Vec::new();
    let mut seen_modules = BTreeSet::new();
    let mut domains = Vec::new();
    let mut seen_domains = BTreeSet::new();

    let push_module = |mid: &str,
                       pid: &str,
                       name: &str,
                       modules: &mut Vec<LineageModuleRef>,
                       seen_modules: &mut BTreeSet<String>,
                       domains: &mut Vec<LineageDomainRef>,
                       seen_domains: &mut BTreeSet<String>| {
        if seen_modules.insert(mid.to_owned()) {
            modules.push(LineageModuleRef {
                id: mid.to_owned(),
                project_id: pid.to_owned(),
                name: name.to_owned(),
            });
        }
        if let Some(ds) = module_domains.get(&(pid, mid)) {
            for d in ds {
                if seen_domains.insert(d.id.clone()) {
                    domains.push(d.clone());
                }
            }
        }
    };

    match kind {
        "unit" => {
            let base_id = id.split('#').next().unwrap_or(id);
            for fc in items(data, "functionalChains") {
                let fcid = s(fc, "id");
                let role = if s(fc, "anchorUnitId") == base_id {
                    Some("anchor")
                } else if items(fc, "unitIds")
                    .iter()
                    .any(|u| u.as_str() == Some(base_id))
                    || items(fc, "methodIds").iter().any(|m| {
                        m.as_str()
                            .and_then(|s| s.split('#').next())
                            == Some(base_id)
                    })
                {
                    Some("core")
                } else if items(fc, "supportUnits")
                    .iter()
                    .any(|u| s(u, "unitId") == base_id)
                {
                    Some("support")
                } else if items(fc, "dataUnits")
                    .iter()
                    .any(|u| s(u, "unitId") == base_id)
                {
                    Some("data")
                } else {
                    None
                };
                if let Some(role) = role {
                    features.push(LineageFeatureRef {
                        id: fcid.to_owned(),
                        project_id: s(fc, "projectId").to_owned(),
                        label: s(fc, "label").to_owned(),
                        role: role.to_owned(),
                    });
                    if let Some(&(mid, pid, name)) = feature_owner.get(fcid) {
                        push_module(
                            mid,
                            pid,
                            name,
                            &mut modules,
                            &mut seen_modules,
                            &mut domains,
                            &mut seen_domains,
                        );
                    }
                }
            }
        }
        "feature" => {
            if let Some(&(mid, pid, name)) = feature_owner.get(id) {
                push_module(
                    mid,
                    pid,
                    name,
                    &mut modules,
                    &mut seen_modules,
                    &mut domains,
                    &mut seen_domains,
                );
            }
        }
        "module" => {
            if let Some(&(pid, name)) = module_meta.get(id) {
                push_module(
                    id,
                    pid,
                    name,
                    &mut modules,
                    &mut seen_modules,
                    &mut domains,
                    &mut seen_domains,
                );
            }
        }
        "domain" => {
            for d in items(&graph, "businessDomains") {
                if s(d, "id") == id {
                    domains.push(LineageDomainRef {
                        id: id.to_owned(),
                        name: s(d, "name").to_owned(),
                        role: "core".to_owned(),
                    });
                    for mem in items(d, "members") {
                        let mid = s(mem, "moduleId");
                        if let Some(&(pid, name)) = module_meta.get(mid) {
                            if seen_modules.insert(mid.to_owned()) {
                                modules.push(LineageModuleRef {
                                    id: mid.to_owned(),
                                    project_id: pid.to_owned(),
                                    name: name.to_owned(),
                                });
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }

    HierarchyLineage {
        kind: kind.to_owned(),
        id: id.to_owned(),
        features,
        modules,
        domains,
    }
}

#[test]
fn resolve_lineage_traces_unit_to_feature_module_and_domain() {
    use codial_domain::workspace::{ProjectConfig, ProjectId};
    use serde_json::json;
    let data = json!({
        "functionalChains": [
            {"id": "fc:api:OrderSvc#create", "projectId": "api", "anchorUnitId": "api:OrderSvc", "label": "OrderSvc.create", "unitIds": ["api:OrderSvc", "api:OrderRepo"]}
        ],
        "domains": {
            "domains": [
                {"id": "mod:order", "projectId": "api", "name": "订单模块", "chainIds": [{"chainId": "fc:api:OrderSvc#create"}]}
            ]
        }
    });
    let mut extra = std::collections::BTreeMap::new();
    extra.insert(
        "businessDomains".into(),
        json!([
            {"id": "domain:trade", "name": "交易域", "members": [{"projectId": "api", "moduleId": "mod:order", "scope": "module", "role": "core"}]}
        ]),
    );
    let cfg = WorkspaceConfig {
        name: "test".into(),
        projects: vec![ProjectConfig {
            id: ProjectId("api".into()),
            path: "api".into(),
            name: Some("api".into()),
            scan: None,
            extra: Default::default(),
        }],
        extra,
    };
    let unit_lin = resolve_lineage(&data, &cfg, "unit", "api:OrderRepo");
    assert_eq!(unit_lin.features.len(), 1);
    assert_eq!(unit_lin.features[0].role, "core");
    assert_eq!(unit_lin.modules.len(), 1);
    assert_eq!(unit_lin.modules[0].id, "mod:order");
    assert_eq!(unit_lin.domains.len(), 1);
    assert_eq!(unit_lin.domains[0].id, "domain:trade");

    let feat_lin = resolve_lineage(&data, &cfg, "feature", "fc:api:OrderSvc#create");
    assert_eq!(feat_lin.modules[0].name, "订单模块");
    assert_eq!(feat_lin.domains[0].name, "交易域");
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

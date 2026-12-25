use super::{HierarchyLineage, LineageDomainRef, LineageFeatureRef, LineageModuleRef};
use crate::model::records::items;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

/// Resolves 4-tier upward lineage (Unit -> Features -> Modules -> Domains) for any selected entity.
pub fn resolve_lineage(data: &Value, graph: &Value, kind: &str, id: &str) -> HierarchyLineage {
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
    for d in items(graph, "businessDomains") {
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
                    || items(fc, "methodIds")
                        .iter()
                        .any(|m| m.as_str().and_then(|s| s.split('#').next()) == Some(base_id))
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
            for d in items(graph, "businessDomains") {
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

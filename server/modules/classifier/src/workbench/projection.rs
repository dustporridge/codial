//! L3 module grouping & L4/L5 workbench canvas projection.
use crate::workbench::{
    boundaries,
    types::{
        WorkbenchEdge, WorkbenchFeatureItem, WorkbenchGraph, WorkbenchInput, WorkbenchModuleCard,
        WorkbenchProjectLane,
    },
};
use crate::{
    query::items,
    views::{derive_features, spring_module_name},
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

fn add(row: &mut Value, key: &str, value: Value) {
    if let Some(values) = row[key].as_array_mut() {
        if !values.contains(&value) {
            values.push(value);
        }
    }
}

fn module_name<'a>(fc: &'a Value, unit: &'a Value) -> &'a str {
    let mut symbol = text(unit, "symbol");
    for suffix in [
        "Impl",
        "Controller",
        "Service",
        "Facade",
        "Manager",
        "Page",
        "View",
        "List",
    ] {
        if let Some(s) = symbol.strip_suffix(suffix).filter(|s| !s.is_empty()) {
            symbol = s;
        }
    }
    if !matches!(
        symbol.to_lowercase().as_str(),
        "index" | "main" | "router" | "app" | "default"
    ) {
        return symbol;
    }
    for entry in items(fc, "entries") {
        if let Some(part) = text(entry, "path").split('/').find(|s| {
            !s.is_empty()
                && *s != "api"
                && !s.starts_with([':', '{'])
                && !s
                    .strip_prefix('v')
                    .is_some_and(|v| v.parse::<usize>().is_ok())
        }) {
            return part;
        }
    }
    symbol
}

pub fn group_modules(
    data: &Value,
    units: &HashMap<&str, &Value>,
    features: &[Value],
    saved_modules: Option<&Value>,
) -> Value {
    let chains: HashMap<_, _> = items(data, "chains")
        .iter()
        .map(|c| (text(c, "id"), c))
        .collect();
    let mut groups = BTreeMap::new();
    let mut decisions = json!({});
    let mut assignments = HashMap::new();
    for module in saved_modules
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for link in items(module, "chainIds") {
            assignments.insert(text(link, "chainId"), module);
        }
    }
    let mut anchor_owners: HashMap<(&str, &str), Option<&Value>> = HashMap::new();
    for fc in features {
        let project = text(fc, "projectId");
        let anchor = text(fc, "anchorUnitId");
        if anchor.is_empty() {
            continue;
        }
        let Some(module) = assignments
            .get(text(fc, "id"))
            .copied()
            .filter(|m| m["projectId"] == project && !text(m, "id").starts_with("auto:"))
        else {
            continue;
        };
        anchor_owners
            .entry((project, anchor))
            .and_modify(|slot| {
                if slot.is_some_and(|prev| prev["id"] != module["id"]) {
                    *slot = None;
                }
            })
            .or_insert(Some(module));
    }
    let roots: HashSet<_> = features
        .iter()
        .filter(|fc| fc["stack"] == "java")
        .filter_map(|fc| {
            let u = units.get(text(fc, "anchorUnitId"))?;
            Some((text(fc, "projectId"), module_name(fc, u)))
        })
        .collect();
    let mut members = HashSet::new();
    for fc in features {
        let Some(unit) = units.get(text(fc, "anchorUnitId")) else {
            continue;
        };
        let project = text(fc, "projectId");
        let base = module_name(fc, unit);
        let (name, evidence) = spring_module_name(fc, unit, base, &roots);
        let explicit = assignments
            .get(text(fc, "id"))
            .copied()
            .filter(|m| m["projectId"] == project);
        let inherited = if explicit.is_none() {
            anchor_owners
                .get(&(project, text(fc, "anchorUnitId")))
                .copied()
                .flatten()
        } else {
            None
        };
        let saved = explicit.or(inherited);
        let id = saved
            .map(|m| text(m, "id").to_owned())
            .unwrap_or_else(|| format!("auto:{project}:{}", name.to_lowercase()));
        let group = groups.entry(id.clone()).or_insert_with(|| {
            let mut r = saved.cloned().unwrap_or_else(
                || json!({"id": id, "name": name, "projectId": project, "status": "automatic"}),
            );
            r["chainIds"] = json!([]);
            r["members"] = json!([]);
            r["routes"] = json!([]);
            r
        });
        let (source, reason) = if explicit.is_some() {
            ("confirmed", "已确认的功能归属")
        } else if inherited.is_some() {
            ("inherited", "同锚点类已有唯一确认模块，自动继承归属")
        } else {
            ("anchor", evidence)
        };
        decisions[text(fc, "id")] = json!({
            "moduleId": id,
            "evidence": [format!("{} {}", source, text(fc, "label"))],
            "reason": reason
        });
        let assignment = explicit
            .and_then(|m| {
                items(m, "chainIds")
                    .iter()
                    .find(|c| c["chainId"] == fc["id"])
            })
            .cloned()
            .unwrap_or_else(|| {
                if inherited.is_some() {
                    json!({"chainId": fc["id"], "belong": "primary", "inherited": true})
                } else {
                    json!({"chainId": fc["id"], "belong": "primary"})
                }
            });
        group["chainIds"].as_array_mut().unwrap().push(assignment);
        if fc["unitIds"].is_array() {
            let owned: HashSet<_> = items(fc, "ownedUnitIds")
                .iter()
                .filter_map(Value::as_str)
                .collect();
            for uid in items(fc, "unitIds").iter().filter_map(Value::as_str) {
                let Some(u) = units.get(uid) else { continue };
                let primary = owned.contains(uid);
                let rows = group["members"].as_array_mut().unwrap();
                if members.insert((id.clone(), uid)) {
                    rows.push(json!({
                        "unitId": uid,
                        "file": u["file"],
                        "stack": u["stack"],
                        "projectId": project,
                        "role": u["role"],
                        "belong": if primary { "primary" } else { "secondary" }
                    }));
                } else if primary {
                    if let Some(row) = rows.iter_mut().find(|m| m["unitId"] == uid) {
                        row["belong"] = json!("primary");
                    }
                }
            }
            for entry in items(fc, "entries")
                .iter()
                .filter(|e| e["indirect"] != true)
            {
                add(
                    group,
                    "routes",
                    json!({"path": entry["path"], "method": entry["method"]}),
                );
            }
            continue;
        }
        for source in items(fc, "sourceChainIds") {
            let Some(c) = chains.get(source.as_str().unwrap_or_default()) else {
                continue;
            };
            add(
                group,
                "routes",
                json!({"path": c["path"], "method": c["method"]}),
            );
            for node in items(c, "layers") {
                let uid = text(node, "unitId");
                if members.insert((id.clone(), uid)) {
                    if let Some(u) = units.get(uid) {
                        group["members"].as_array_mut().unwrap().push(json!({
                            "unitId": uid,
                            "file": u["file"],
                            "stack": u["stack"],
                            "projectId": project,
                            "role": u["role"],
                            "belong": "primary"
                        }));
                    }
                }
            }
        }
    }
    json!({"version": 1, "domains": groups.into_values().collect::<Vec<_>>(), "decisions": decisions})
}

/// Derives L2 functional chains (via `codial-classifier`) and L3/L4 workbench projections.
pub fn derive_all(
    data: &mut Value,
    input: &WorkbenchInput,
    saved_modules: Option<&Value>,
) -> WorkbenchGraph {
    let features = derive_features(data);
    let units: HashMap<_, _> = items(data, "units")
        .iter()
        .map(|u| (text(u, "id"), u))
        .collect();
    let mut index = group_modules(data, &units, &features, saved_modules);
    let (boundaries_val, contracts) = boundaries::derive(data, &features, input);
    index["contracts"] = contracts;
    data["boundaries"] = boundaries_val;
    data["modules"] = Value::Array(
        items(&index, "domains")
            .iter()
            .map(|d| json!({"id": d["id"], "name": d["name"], "routes": d["routes"], "projectId": d["projectId"]}))
            .collect(),
    );
    data["domains"] = index;
    project_workbench(data, input)
}

pub fn project_workbench(data: &Value, input: &WorkbenchInput) -> WorkbenchGraph {
    let projects: Vec<_> = input
        .projects
        .iter()
        .map(|p| WorkbenchProjectLane {
            id: p.id.clone(),
            name: p.name.clone(),
        })
        .collect();
    let chains: HashMap<_, _> = items(data, "functionalChains")
        .iter()
        .map(|c| (text(c, "id"), c))
        .collect();
    let mut owners = HashMap::new();
    let mut modules = vec![];
    for m in items(&data["domains"], "domains") {
        let mut features = vec![];
        let mut entries = BTreeSet::new();
        let mut exits = BTreeSet::new();
        for link in items(m, "chainIds") {
            let id = text(link, "chainId");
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
                .unwrap_or(text(c, "label"));
            features.push(WorkbenchFeatureItem {
                id: id.to_owned(),
                name: label.to_owned(),
            });
        }
        modules.push(WorkbenchModuleCard {
            id: text(m, "id").to_owned(),
            project_id: text(m, "projectId").to_owned(),
            name: text(m, "name").to_owned(),
            summary: text(m, "summary").to_owned(),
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
        let (kind, label, exit, entry) = match contract {
            Some(c) => {
                if c["ambiguous"] == true || c["status"] != "matched" {
                    return;
                }
                (
                    "http",
                    format!("{} {}", text(c, "method"), text(c, "path")),
                    text(c, "exitId"),
                    text(c, "entryId"),
                )
            }
            None => ("call", "方法调用".to_string(), "", ""),
        };
        let id = serde_json::to_string(&(kind, from, to, exit, entry, &label)).unwrap();
        if seen.insert(id.clone()) {
            edges.push(WorkbenchEdge {
                id,
                from: from.to_owned(),
                to: to.to_owned(),
                source_module_id: text(a, "id").to_owned(),
                target_module_id: text(b, "id").to_owned(),
                kind: kind.to_owned(),
                label,
                exit_id: exit.to_owned(),
                entry_id: entry.to_owned(),
            });
        }
    };
    for c in items(data, "functionalChains") {
        for to in items(c, "calledChainIds").iter().filter_map(Value::as_str) {
            link(text(c, "id"), to, None);
        }
    }
    for c in items(&data["domains"], "contracts") {
        link(text(c, "fromChainId"), text(c, "toChainId"), Some(c));
    }
    WorkbenchGraph {
        version: 1,
        projects,
        modules,
        edges,
    }
}

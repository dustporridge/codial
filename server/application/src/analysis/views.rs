use crate::query::{items, method_key};
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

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
fn tag(u: &Value) -> Value {
    json!({"unitId":u["id"],"file":u["file"],"label":u["symbol"],"kind":u["kind"]})
}
#[path = "responsibilities.rs"]
mod responsibilities;
#[path = "spring.rs"]
mod spring;

fn functional(data: &Value, units: &HashMap<&str, &Value>) -> Vec<Value> {
    let points: HashMap<_, _> = units
        .values()
        .flat_map(|u| items(u, "exitPoints"))
        .map(|p| (text(p, "id"), p))
        .collect();
    let mut outgoing = HashMap::<_, Vec<_>>::new();
    for link in items(data, "links") {
        outgoing
            .entry(text(link, "from"))
            .or_default()
            .push(text(link, "to"));
    }
    let mut grouped = spring::features(data, units, &outgoing);
    for chain in items(data, "chains") {
        let layers = items(chain, "layers");
        let Some(anchor) = layers
            .iter()
            .find(|n| n["layer"] == "function")
            .or_else(|| layers.first())
        else {
            continue;
        };
        let uid = text(anchor, "unitId");
        let Some(unit) = units.get(uid) else { continue };
        let method = text(&anchor["method"], "name");
        let id = format!("fc:{uid}#{method}");
        if chain["stack"] == "java"
            && (grouped.contains_key(&id)
                || items(chain, "methodEdges")
                    .iter()
                    .any(|e| grouped.contains_key(&format!("fc:{}", text(e, "to")))))
        {
            continue;
        }
        let label = if method.is_empty() {
            text(unit, "symbol").into()
        } else {
            format!("{}.{}", text(unit, "symbol"), method)
        };
        let row=grouped.entry(id.clone()).or_insert_with(||{
            let mut r=json!({"id":id,"anchorUnitId":uid,"anchorKind":anchor["layer"],"anchorFile":unit["file"],
                "label":label,"projectId":chain["projectId"],"stack":chain["stack"],"sourceChainIds":[],"entries":[],
                "foundations":[],"exitPointIds":[],"requests":[],"tables":[],"dataUnits":[],"supportUnits":[],"helperMethodIds":[],"calledChainIds":[]});
            if !method.is_empty(){r["anchorMethod"]=json!(method);}
            r
        });
        if !row["methodIds"].is_array() {
            row["methodIds"] = json!([]);
        }
        add(row, "sourceChainIds", chain["id"].clone());
        add(row, "entries", chain["trigger"].clone());
        let legacy = chain.get("exitPointIds").is_none();
        for id in items(chain, "exitPointIds") {
            let Some(p) = id.as_str().and_then(|k| points.get(k)) else {
                continue;
            };
            add(row, "exitPointIds", id.clone());
            let Some(target) = p["target"].as_str() else {
                continue;
            };
            match text(p, "kind") {
                "http" => add(
                    row,
                    "requests",
                    json!({"method":p["operation"],"path":target}),
                ),
                "table" => add(
                    row,
                    "tables",
                    json!(target.rsplit('.').next().unwrap_or(target)),
                ),
                _ => (),
            }
        }
        for support in items(chain, "supportUnitIds") {
            if let Some(u) = support.as_str().and_then(|id| units.get(id)) {
                add(row, "supportUnits", tag(u));
                for request in items(u, "requests").iter().filter(|_| legacy) {
                    add(row, "requests", request.clone());
                }
            }
        }
        for node in layers {
            let current = text(node, "unitId");
            if let Some(mid) = node["method"]["id"].as_str() {
                add(row, "methodIds", json!(mid));
            }
            for key in items(node, "additionalMethods")
                .iter()
                .filter_map(Value::as_str)
            {
                add(row, "methodIds", json!(format!("{current}#{key}")));
            }
            if let Some(u) = units.get(current).filter(|_| legacy) {
                // A public API file or mapper often implements unrelated operations.
                // Use file totals only for nodes reached without a specific method.
                if let Some(main) = node["method"]["name"].as_str() {
                    for m in items(u, "methods").iter().filter(|m| {
                        let key = method_key(m);
                        key == main || items(node, "additionalMethods").iter().any(|v| v == key)
                    }) {
                        for r in items(m, "requests") {
                            add(row, "requests", r.clone());
                        }
                        for t in items(m, "tables") {
                            add(row, "tables", t["key"].clone());
                        }
                    }
                } else {
                    for r in items(u, "requests") {
                        add(row, "requests", r.clone());
                    }
                    for t in items(u, "tables") {
                        add(row, "tables", t["key"].clone());
                    }
                }
            }
            if node["layer"] == "foundation" {
                if let Some(u) = units.get(current) {
                    add(row, "foundations", tag(u));
                }
            }
            for to in outgoing.get(current).into_iter().flatten() {
                let Some(target) = units.get(to) else {
                    continue;
                };
                match text(&target["role"], "category") {
                    "data" => add(row, "dataUnits", tag(target)),
                    // Frontend support was collected from actual calls and renders above.
                    "support"
                        if chain["stack"]
                            .as_str()
                            .is_some_and(codial_engine::registry::is_web) => {}
                    "support" => add(row, "supportUnits", tag(target)),
                    _ => (),
                }
            }
        }
        for edge in items(chain, "methodEdges") {
            for key in ["from", "to"] {
                if edge[key].is_string() {
                    add(row, "methodIds", edge[key].clone());
                }
            }
        }
    }
    responsibilities::assign(&mut grouped, units, items(data, "responsibilityReviews"));
    grouped.into_values().collect()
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
fn group(
    data: &Value,
    units: &HashMap<&str, &Value>,
    features: &[Value],
    saved: Option<&Value>,
) -> Value {
    let chains: HashMap<_, _> = items(data, "chains")
        .iter()
        .map(|c| (text(c, "id"), c))
        .collect();
    let mut groups = BTreeMap::new();
    let mut decisions = json!({});
    let mut assignments = HashMap::new();
    for module in saved.and_then(Value::as_array).into_iter().flatten() {
        for link in items(module, "chainIds") {
            assignments.insert(text(link, "chainId"), module);
        }
    }
    // Deterministic L3 inheritance: if every confirmed chain anchored on a class
    // belongs to a single confirmed module, newly added chains on the same anchor
    // class automatically inherit that module without invoking an Agent.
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
        let (name, evidence) = spring::module(fc, unit, base, &roots);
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
            let mut r = saved.map(|m| m.clone()).unwrap_or_else(
                || json!({"id":id,"name":name,"projectId":project,"status":"automatic"}),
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
        decisions[text(fc, "id")] = json!({"moduleId":id,"evidence":[format!("{} {}",source,text(fc,"label"))],"reason":reason});
        let assignment = explicit
            .and_then(|m| {
                items(m, "chainIds")
                    .iter()
                    .find(|c| c["chainId"] == fc["id"])
            })
            .cloned()
            .unwrap_or_else(|| {
                if inherited.is_some() {
                    json!({"chainId":fc["id"],"belong":"primary","inherited":true})
                } else {
                    json!({"chainId":fc["id"],"belong":"primary"})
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
                    rows.push(
                        json!({"unitId":uid,"file":u["file"],"stack":u["stack"],"projectId":project,
                        "role":u["role"],"belong":if primary {"primary"} else {"secondary"}}),
                    );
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
                    json!({"path":entry["path"],"method":entry["method"]}),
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
                json!({"path":c["path"],"method":c["method"]}),
            );
            for node in items(c, "layers") {
                let uid = text(node, "unitId");
                if members.insert((id.clone(), uid)) {
                    if let Some(u) = units.get(uid) {
                        group["members"].as_array_mut().unwrap().push(json!({"unitId":uid,"file":u["file"],"stack":u["stack"],"projectId":project,"role":u["role"],"belong":"primary"}));
                    }
                }
            }
        }
    }
    json!({"version":1,"domains":groups.into_values().collect::<Vec<_>>(),"decisions":decisions})
}

// Resolve display ownership after classification overrides. Conflicting roles
// stay separate in the tree rather than changing an implementation's role.
fn align_interfaces(data: &mut Value) {
    let mut roles = HashMap::<String, Option<Value>>::new();
    for unit in items(data, "units") {
        let role = &unit["role"];
        if role["category"] == "unclassified" {
            continue;
        }
        for binding in items(&unit["signals"], "serviceContracts") {
            let id = text(binding, "unitId");
            roles
                .entry(id.to_owned())
                .and_modify(|prev| {
                    if prev.as_ref().is_some_and(|r| {
                        r["category"] != role["category"] || r["layer"] != role["layer"]
                    }) {
                        *prev = None;
                    }
                })
                .or_insert_with(|| Some(role.clone()));
        }
    }
    for u in data["units"].as_array_mut().into_iter().flatten() {
        if let Some(Some(role)) = roles.get(text(u, "id")) {
            u["role"]["category"] = role["category"].clone();
            if let Some(layer) = role.get("layer") {
                u["role"]["layer"] = layer.clone();
            } else if let Some(source) = u["role"].as_object_mut() {
                source.remove("layer");
            }
        }
    }
}

pub fn derive(data: &mut Value, config: &codial_domain::workspace::WorkspaceConfig) {
    align_interfaces(data);
    let units: HashMap<_, _> = items(data, "units")
        .iter()
        .map(|u| (text(u, "id"), u))
        .collect();
    let features = functional(data, &units);
    let mut index = group(data, &units, &features, config.extra.get("modules"));
    let (boundaries, contracts) = crate::boundaries::derive(data, &features, config);
    index["contracts"] = contracts;
    data["boundaries"] = boundaries;
    if let Some(proposals) = config.extra.get("domainProposals") {
        index["proposals"] = proposals.clone();
    }
    data["modules"]=Value::Array(items(&index,"domains").iter().map(|d|json!({"id":d["id"],"name":d["name"],"routes":d["routes"],"projectId":d["projectId"]})).collect());
    data["domains"] = index;
    data["functionalChains"] = Value::Array(features);
}

pub fn taxonomy(data: &Value, dimension: &str) -> Result<Value> {
    ensure!(
        matches!(
            dimension,
            "cluster" | "stack" | "module" | "layer" | "package" | "unclassified"
        ),
        "未知分类维度"
    );
    let mut groups = BTreeMap::new();
    let mut membership = HashMap::new();
    for module in items(&data["domains"], "domains") {
        for member in items(module, "members")
            .iter()
            .filter(|m| m["belong"] != "secondary")
        {
            membership
                .entry(text(member, "unitId"))
                .or_insert(text(module, "name"));
        }
    }
    for u in items(data, "units") {
        let role = &u["role"];
        let level = role["layer"].as_str().unwrap_or(text(role, "category"));
        let project = text(u, "projectId");
        let label = match dimension {
            "module" | "cluster" => membership.get(text(u, "id")).copied().unwrap_or("未归类"),
            "layer" => level,
            "stack" => text(u, "stack"),
            "unclassified" if level != "unclassified" => continue,
            "unclassified" => "未归类",
            _ => text(u, "file").rsplit_once('/').map_or(".", |(dir, _)| dir),
        };
        let id = format!("{project}/{dimension}/{label}");
        let group=groups.entry(id.clone()).or_insert_with(||json!({"id":id,"label":label,"path":label,"dimension":dimension,"projectId":project,"breakdown":{},"unitIds":[],"unitCount":0,"routeCount":0,"tableCount":0}));
        group["unitIds"]
            .as_array_mut()
            .unwrap()
            .push(u["id"].clone());
        group["unitCount"] = json!(items(group, "unitIds").len());
        group["routeCount"] =
            json!(group["routeCount"].as_u64().unwrap_or(0) + items(u, "routes").len() as u64);
        group["breakdown"][level] = json!(group["breakdown"][level].as_u64().unwrap_or(0) + 1);
    }
    Ok(
        json!({"version":1,"dimension":dimension,"groups":groups.into_values().collect::<Vec<_>>(),"dimensions":[{"id":dimension,"label":dimension,"primary":true}]}),
    )
}

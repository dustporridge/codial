use crate::model::records::{items, method_key};
use codial_shared::{CodialError, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

mod responsibilities;
mod spring;

pub(crate) fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

pub(crate) fn add(row: &mut Value, key: &str, value: Value) {
    if let Some(values) = row[key].as_array_mut() {
        if !values.contains(&value) {
            values.push(value);
        }
    }
}

pub(crate) fn tag(u: &Value) -> Value {
    json!({"unitId":u["id"],"file":u["file"],"label":u["symbol"],"kind":u["kind"]})
}

/// Expose Spring module naming heuristic for Workbench L3 projection.
pub fn spring_module_name<'a>(
    fc: &'a Value,
    unit: &'a Value,
    base: &'a str,
    roots: &HashSet<(&str, &str)>,
) -> (&'a str, &'static str) {
    spring::module(fc, unit, base, roots)
}

/// Resolve display ownership of interfaces after classification overrides.
pub fn align_interfaces(data: &mut Value) {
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

/// Derives L2 functional chains (`functionalChains`) from L0/L1 analysis facts.
/// Purely within `codial-classifier` (no module/domain/workbench config dependency).
pub fn derive_features(data: &mut Value) -> Vec<Value> {
    align_interfaces(data);
    let units: HashMap<_, _> = items(data, "units")
        .iter()
        .map(|u| (text(u, "id"), u))
        .collect();
    let mut features = functional(data, &units);
    crate::incremental::chains::annotate(data, &mut features);
    data["functionalChains"] = Value::Array(features.clone());
    features
}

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
        let row = grouped.entry(id.clone()).or_insert_with(|| {
            let mut r = json!({"id":id,"anchorUnitId":uid,"anchorKind":anchor["layer"],"anchorFile":unit["file"],
                "label":label,"projectId":chain["projectId"],"stack":chain["stack"],"sourceChainIds":[],"entries":[],
                "foundations":[],"exitPointIds":[],"requests":[],"tables":[],"dataUnits":[],"supportUnits":[],"helperMethodIds":[],"calledChainIds":[]});
            if !method.is_empty() {
                r["anchorMethod"] = json!(method);
            }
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
                    "support"
                        if chain["stack"]
                            .as_str()
                            .is_some_and(crate::analysis::registry::is_web) => {}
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

pub fn taxonomy(data: &Value, dimension: &str) -> Result<Value> {
    if !matches!(
        dimension,
        "cluster" | "stack" | "module" | "layer" | "package" | "unclassified"
    ) {
        return Err(CodialError::invalid_input("未知分类维度"));
    }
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
        let group = groups.entry(id.clone()).or_insert_with(|| {
            json!({"id":id,"label":label,"path":label,"dimension":dimension,"projectId":project,"breakdown":{},"unitIds":[],"unitCount":0,"routeCount":0,"tableCount":0})
        });
        group["unitIds"]
            .as_array_mut()
            .unwrap()
            .push(u["id"].clone());
        group["unitCount"] = json!(items(group, "unitIds").len());
        group["routeCount"] =
            json!(group["routeCount"].as_u64().unwrap_or(0) + items(u, "routes").len() as u64);
        group["breakdown"][level] = json!(group["breakdown"][level].as_u64().unwrap_or(0) + 1);
    }
    Ok(json!({
        "version": 1,
        "dimension": dimension,
        "groups": groups.into_values().collect::<Vec<_>>(),
        "dimensions": [{"id": dimension, "label": dimension, "primary": true}]
    }))
}

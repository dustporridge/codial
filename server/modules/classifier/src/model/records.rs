//! Read-only access to snapshot records shared by planning, review and API views.
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
pub type Filters = HashMap<String, String>;
pub fn items<'a>(facts: &'a Value, key: &str) -> &'a [Value] {
    facts[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

pub fn method_key(method: &Value) -> &str {
    method["key"]
        .as_str()
        .or_else(|| method["name"].as_str())
        .unwrap_or_default()
}

pub fn format_signature(m: &Value) -> String {
    let vis = m["visibility"].as_str().unwrap_or("public");
    let ret = m["returns"].as_str().unwrap_or("");
    let name = m["name"].as_str().unwrap_or_default();
    let params: Vec<String> = items(m, "params")
        .iter()
        .map(|p| {
            let ty = p["type"].as_str().unwrap_or("");
            let pn = p["name"].as_str().unwrap_or("");
            if ty.is_empty() {
                pn.to_owned()
            } else if pn.is_empty() {
                ty.to_owned()
            } else {
                format!("{ty} {pn}")
            }
        })
        .collect();
    if ret.is_empty() {
        format!("{vis} {name}({})", params.join(", "))
    } else {
        format!("{vis} {ret} {name}({})", params.join(", "))
    }
}

pub fn method_compact(m: &Value) -> Value {
    let mut obj = json!({
        "key": method_key(m),
        "signature": format_signature(m),
        "helper": m["helper"] == true,
    });
    if let Some(origin) = m["origin"].as_str() {
        obj["origin"] = json!(origin);
    }
    if let Some(doc) = m["doc"].as_str().filter(|s| !s.is_empty()) {
        obj["doc"] = json!(doc);
    }
    let anns = items(m, "annotations");
    if !anns.is_empty() {
        obj["annotations"] = json!(anns);
    }
    if !m["size"].is_null() {
        obj["size"] = m["size"].clone();
    }
    let tables: Vec<&str> = items(m, "tables")
        .iter()
        .filter_map(|t| t["key"].as_str())
        .collect();
    if !tables.is_empty() {
        obj["tables"] = json!(tables);
    }
    let requests: Vec<String> = items(m, "requests")
        .iter()
        .map(|r| {
            format!(
                "{} {}",
                r["method"].as_str().unwrap_or(""),
                r["path"].as_str().unwrap_or("")
            )
        })
        .collect();
    if !requests.is_empty() {
        obj["requests"] = json!(requests);
    }
    obj
}

/// Unit ID to the sampled neighbors and their total count.
pub type NeighborIndex = HashMap<String, (Vec<Value>, usize)>;
pub fn unit_neighbors(data: &Value) -> (NeighborIndex, NeighborIndex) {
    let units: HashMap<&str, &Value> = items(data, "units")
        .iter()
        .filter_map(|u| Some((u["id"].as_str()?, u)))
        .collect();
    let mut incoming: HashMap<String, (Vec<Value>, usize)> = HashMap::new();
    let mut outgoing: HashMap<String, (Vec<Value>, usize)> = HashMap::new();
    let mut seen = HashSet::new();
    let brief = |id: &str| -> Value {
        if let Some(u) = units.get(id) {
            json!({
                "unitId": id,
                "symbol": u["symbol"],
                "role": u["role"]
            })
        } else {
            json!({ "unitId": id })
        }
    };
    for link in items(data, "methodEdges") {
        if let (Some(a), Some(b)) = (link["from"].as_str(), link["to"].as_str()) {
            let (Some((a, _)), Some((b, _))) = (a.rsplit_once('#'), b.rsplit_once('#')) else {
                continue;
            };
            if a == b || !seen.insert((a, b)) {
                continue;
            }
            let (inc, inc_total) = incoming.entry(b.to_owned()).or_default();
            *inc_total += 1;
            if inc.len() < 12 {
                inc.push(brief(a));
            }
            let (out, out_total) = outgoing.entry(a.to_owned()).or_default();
            *out_total += 1;
            if out.len() < 12 {
                out.push(brief(b));
            }
        }
    }
    (incoming, outgoing)
}

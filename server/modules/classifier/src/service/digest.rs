//! Structured L0/L1 digests and compact neighbor helpers.
use crate::query::{items, method_key};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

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

pub fn method_digest(unit: &Value, unit_id: &str, m: &Value, offset: usize, limit: usize) -> Value {
    let calls: Vec<Value> = items(m, "calls")
        .iter()
        .enumerate().skip(offset)
        .take(limit)
        .map(|(ordinal,c)| {
            let target = match (c["receiver"].as_str(), c["owner"].as_str()) {
                (Some(r), _) if !r.is_empty() => {
                    format!("{r}.{}", c["target"].as_str().unwrap_or(""))
                }
                (_, Some(o)) if !o.is_empty() => {
                    format!("{o}.{}", c["target"].as_str().unwrap_or(""))
                }
                _ => c["target"].as_str().unwrap_or("").to_owned(),
            };
            let mut entry = json!({
                "target": target,
                "resolution": c["resolution"].as_str().unwrap_or("unknown"),
                "ruleTrace":crate::diagnostics::call_trace(unit,Some(method_key(m)),ordinal,c,c["resolution"].as_str().unwrap_or("unknown")),
                "resolvedMethodId":c["resolvedMethodId"],
                "line":c["line"]
            });
            let cands = items(c, "candidates");
            if !cands.is_empty() {
                entry["candidates"] = json!(cands);
            }
            if let Some(reason) = c["reason"].as_str() {
                entry["reason"] = json!(reason);
            }
            entry
        })
        .collect();
    let mkey = method_key(m);
    let mname = m["name"].as_str().unwrap_or_default();
    let mut tables: Vec<&str> = items(m, "tables")
        .iter()
        .filter_map(|t| t["key"].as_str())
        .collect();
    let mut requests: Vec<String> = items(m, "requests")
        .iter()
        .map(|r| {
            format!(
                "{} {}",
                r["method"].as_str().unwrap_or(""),
                r["path"].as_str().unwrap_or("")
            )
        })
        .collect();
    if tables.is_empty() || requests.is_empty() {
        for ep in items(unit, "exitPoints") {
            let ep_m = ep["method"].as_str().unwrap_or_default();
            if ep_m != mkey && ep_m != mname {
                continue;
            }
            match ep["kind"].as_str() {
                Some("table") if tables.is_empty() => {
                    if let Some(t) = ep["target"].as_str() {
                        tables.push(t);
                    }
                }
                Some("http") if requests.is_empty() => {
                    if let Some(t) = ep["target"].as_str() {
                        requests.push(format!("{} {}", ep["operation"].as_str().unwrap_or(""), t));
                    }
                }
                _ => {}
            }
        }
    }
    let total = items(m, "calls").len();
    let end = offset.min(total) + calls.len();
    let mut obj = json!({
        "evidenceRef":{"kind":"method","id":format!("{unit_id}#{}",method_key(m))},
        "totalCalls":total,"callsTruncated":calls.len()<total,
        "nextCallOffset":(end<total).then_some(end),
        "key": method_key(m),
        "signature": format_signature(m),
        "helper": m["helper"] == true,
    });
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
    if !calls.is_empty() {
        obj["calls"] = json!(calls);
    }
    if !tables.is_empty() {
        obj["tables"] = json!(tables);
    }
    if !requests.is_empty() {
        obj["requests"] = json!(requests);
    }
    let throws = items(m, "throws");
    if !throws.is_empty() {
        obj["throws"] = json!(throws);
    }
    let literals = items(m, "literals");
    if !literals.is_empty() {
        obj["literals"] = json!(literals);
    }
    obj
}

pub fn method_compact(m: &Value) -> Value {
    let mut obj = json!({
        "key": method_key(m),
        "signature": format_signature(m),
        "helper": m["helper"] == true,
    });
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

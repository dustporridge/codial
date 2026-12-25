//! Structured L0/L1 digests and compact neighbor helpers.
pub use crate::model::records::{format_signature, method_compact, unit_neighbors, NeighborIndex};
use crate::query::{items, method_key};
use serde_json::{json, Value};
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

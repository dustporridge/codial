//! Bootstrap pre-fingerprint plans once from the last persisted facts.
//! Keep this metadata in the scan transaction until the plan is next saved.
use super::{chains, domains::DomainIndex, text};
use crate::model::records::items;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
type Extra = BTreeMap<String, Value>;

pub fn needed(extra: &Extra) -> bool {
    let unversioned = extra
        .get("modules")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|m| items(m, "chainIds"))
        .any(|l| !l["boundaryFp"].is_string());
    unversioned
        || extra
            .get("businessDomains")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|d| {
                extra
                    .get("domainBaselines")
                    .and_then(|s| s.get(text(d, "id")))
                    .is_none()
            })
}

pub fn capture(old: &Value, graph: &Value, extra: &Extra) -> Value {
    let mut stamps = json!({});
    let fcs: HashMap<_, _> = items(old, "functionalChains")
        .iter()
        .map(|c| (text(c, "id"), c))
        .collect();
    for m in extra
        .get("modules")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for l in items(m, "chainIds") {
            let id = text(l, "chainId");
            if let Some(fc) = fcs.get(id).filter(|_| !l["boundaryFp"].is_string()) {
                chains::stamp(&mut stamps["modules"][text(m, "id")][id], fc);
            }
        }
    }
    let index = DomainIndex::new(graph);
    for d in items(graph, "businessDomains") {
        let id = text(d, "id");
        if extra
            .get("domainBaselines")
            .and_then(|s| s.get(id))
            .is_none()
        {
            stamps["domains"][id] = index.baseline(d);
        }
    }
    stamps
}

pub fn restore(stamps: &Value, extra: &mut Extra) {
    for m in extra
        .get_mut("modules")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        let links = &stamps["modules"][text(m, "id")];
        for l in m["chainIds"].as_array_mut().into_iter().flatten() {
            if !l["boundaryFp"].is_string() {
                let snapshot = &links[text(l, "chainId")];
                chains::stamp(l, snapshot);
            }
        }
    }
    for (id, baseline) in stamps["domains"].as_object().into_iter().flatten() {
        let stored = extra
            .entry("domainBaselines".into())
            .or_insert_with(|| json!({}));
        if stored.get(id).is_none() {
            stored[id] = baseline.clone();
        }
    }
}

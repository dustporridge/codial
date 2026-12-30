//! Chain shape is useful diagnostics. Only a change to the business boundary
//! invalidates the owning module's decision.
use super::{
    fingerprint::{digest, exit, select, sorted},
    text,
};
use crate::model::records::items;
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn annotate(facts: &Value, chains: &mut [Value]) {
    let exits: HashMap<_, _> = items(facts, "units")
        .iter()
        .flat_map(|u| items(u, "exitPoints"))
        .map(|e| (text(e, "id"), exit(e)))
        .collect();
    let paths: HashMap<_, _> = items(facts, "chains")
        .iter()
        .map(|c| (text(c, "id"), c))
        .collect();
    let canonical = |id: &Value| {
        id.as_str()
            .map(|s| json!(super::identity::stable(facts, s)))
            .unwrap_or_else(|| id.clone())
    };
    for fc in chains {
        let stable = super::identity::stable(facts, text(fc, "id")).to_owned();
        let anchor = stable
            .strip_prefix("fc:")
            .and_then(|s| s.rsplit_once('#'))
            .map(|(u, m)| json!([u, m]))
            .unwrap_or_else(|| json!([fc["anchorUnitId"], fc["anchorMethod"]]));
        let set = |field: &str| sorted(items(fc, field).iter().map(canonical));
        let io = |field: &str| {
            sorted(items(fc, field).iter().map(|id| {
                exits
                    .get(id.as_str().unwrap_or_default())
                    .unwrap_or(id)
                    .clone()
            }))
        };
        let routes = |direct: bool| {
            sorted(
                items(fc, "entries")
                    .iter()
                    .filter(|e| !direct || e["indirect"] != true)
                    .map(|e| select(e, &["kind", "method", "path", "service", "indirect"])),
            )
        };
        let edges = items(fc, "sourceChainIds")
            .iter()
            .filter_map(|id| paths.get(id.as_str()?))
            .flat_map(|path| items(path, "methodEdges"))
            .chain(items(fc, "methodEdges"))
            .chain(items(fc, "callEdges"))
            .map(|edge| {
                if edge.is_array() {
                    json!([canonical(&edge[0]), canonical(&edge[1])])
                } else {
                    json!([canonical(&edge["from"]), canonical(&edge["to"])])
                }
            });
        let topology = digest(
            "topo1",
            &json!([
                anchor[0],
                anchor[1],
                set("methodIds"),
                sorted(edges),
                routes(false),
                io("exitPointIds"),
                set("calledChainIds")
            ]),
        );
        let boundary = digest(
            "boundary1",
            &json!([
                anchor[0],
                anchor[1],
                fc["anchorKind"],
                routes(true),
                set("coreMethodIds"),
                set("calledChainIds"),
                set(if fc["directTables"].is_array() {
                    "directTables"
                } else {
                    "tables"
                }),
                io(if fc["directExitPointIds"].is_array() {
                    "directExitPointIds"
                } else {
                    "exitPointIds"
                }),
                sorted(
                    items(fc, "requests")
                        .iter()
                        .map(|r| select(r, &["method", "path", "service"]))
                )
            ]),
        );
        fc["stableId"] = json!(stable);
        fc["topologyFp"] = json!(topology);
        fc["boundaryFp"] = json!(boundary);
    }
}

pub fn stamp(link: &mut Value, chain: &Value) {
    for field in ["topologyFp", "boundaryFp"] {
        if chain[field].is_string() {
            link[field] = chain[field].clone();
        }
    }
}

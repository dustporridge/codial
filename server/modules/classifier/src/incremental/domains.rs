//! Domain baselines belong to the server. Keep them out of the strict proposal
//! schema and never rebase a domain as a side effect of viewing its graph.
use super::{
    fingerprint::{digest, sorted},
    text,
};
use crate::model::records::items;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

type Extra = BTreeMap<String, Value>;

/// Extend workbench cards after serialization so existing clients can still
/// submit the original editable module/member schema.
pub fn annotate(graph: &mut Value, facts: &Value) {
    let chains: HashMap<_, _> = items(facts, "functionalChains")
        .iter()
        .map(|f| (text(f, "id"), f))
        .collect();
    for m in graph["modules"].as_array_mut().into_iter().flatten() {
        for f in m["features"].as_array_mut().into_iter().flatten() {
            if let Some(fc) = chains
                .get(text(f, "id"))
                .filter(|fc| fc["boundaryFp"].is_string())
            {
                f["boundaryFp"] = fc["boundaryFp"].clone();
                f["stableId"] = fc["stableId"].clone();
            }
        }
        let (members, boundary) = module_fps(items(m, "features").iter());
        m["memberFp"] = json!(members);
        m["boundaryFp"] = json!(boundary);
    }
}

fn stable(v: &Value) -> &str {
    v["stableId"].as_str().unwrap_or_else(|| text(v, "id"))
}
fn module_fps<'a>(features: impl Iterator<Item = &'a Value> + Clone) -> (String, String) {
    let ids = sorted(features.clone().map(|f| json!(stable(f))));
    let boundaries = sorted(features.map(|f| json!([stable(f), f["boundaryFp"]])));
    (
        digest("members1", &json!(ids)),
        digest("module1", &json!(boundaries)),
    )
}

pub struct DomainIndex<'a> {
    modules: HashMap<(&'a str, &'a str), &'a Value>,
    stable: HashMap<&'a str, &'a str>,
    edges: HashMap<&'a str, Vec<&'a Value>>,
}

impl<'a> DomainIndex<'a> {
    pub fn new(graph: &'a Value) -> Self {
        let modules = items(graph, "modules");
        let mut edges = HashMap::<_, Vec<_>>::new();
        for e in items(graph, "edges") {
            for k in ["from", "to"] {
                edges.entry(text(e, k)).or_default().push(e);
            }
        }
        Self {
            modules: modules
                .iter()
                .map(|m| ((text(m, "projectId"), text(m, "id")), m))
                .collect(),
            stable: modules
                .iter()
                .flat_map(|m| items(m, "features"))
                .map(|f| (text(f, "id"), stable(f)))
                .collect(),
            edges,
        }
    }

    pub fn baseline(&self, domain: &Value) -> Value {
        let mut members = BTreeMap::new();
        for member in items(domain, "members") {
            let pid = text(member, "projectId");
            let mid = text(member, "moduleId");
            let scope = text(member, "scope");
            let selected: HashSet<_> = items(member, "chainIds")
                .iter()
                .filter_map(Value::as_str)
                .collect();
            let module = self.modules.get(&(pid, mid));
            let features = module
                .into_iter()
                .flat_map(|m| items(m, "features"))
                .filter(|f| scope != "selected" || selected.contains(text(f, "id")));
            let (member_fp, boundary_fp) = module_fps(features.clone());
            let missing = module.is_none()
                || (scope == "selected"
                    && (selected.is_empty() || features.clone().count() != selected.len()));
            let endpoints =
                features.flat_map(|f| self.edges.get(text(f, "id")).into_iter().flatten());
            let contracts = sorted(endpoints.map(|e| {
                let endpoint = |key: &str| {
                    self.stable
                        .get(text(e, key))
                        .copied()
                        .unwrap_or_else(|| text(e, key))
                };
                json!([
                    e["kind"],
                    e["sourceModuleId"],
                    e["targetModuleId"],
                    endpoint("from"),
                    endpoint("to"),
                    e["label"]
                ])
            }));
            members.insert(
                json!([pid, mid]).to_string(),
                json!({
                    "scope":scope,"role":member["role"].as_str().unwrap_or("core"),
                    "memberFp":member_fp,"boundaryFp":boundary_fp,
                    "contractFp":digest("contract1",&json!(contracts)), "missing":missing
                }),
            );
        }
        json!({"domainFp":digest("domain1",&json!(members)),"members":members})
    }
}

pub fn detect(graph: &mut Value, extra: &Extra) {
    let index = DomainIndex::new(graph);
    let mut reasons = BTreeMap::new();
    for d in items(graph, "businessDomains") {
        let id = text(d, "id");
        let live = index.baseline(d);
        let saved = extra.get("domainBaselines").and_then(|x| x.get(id));
        let mut why = std::collections::BTreeSet::new();
        for (key, row) in live["members"].as_object().unwrap() {
            if row["missing"] == true {
                why.insert("missing-member");
            }
            let Some(previous) = saved else { continue };
            let old = &previous["members"][key];
            for (field, reason) in [
                ("scope", "scope"),
                ("role", "role"),
                ("memberFp", "members"),
                ("boundaryFp", "boundary"),
                ("contractFp", "contract"),
            ] {
                if row[field] != old[field] {
                    why.insert(reason);
                }
            }
        }
        if saved.is_some_and(|s| s["domainFp"] != live["domainFp"]) && why.is_empty() {
            why.insert("members");
        }
        if !why.is_empty() {
            reasons.insert(id.to_owned(), why);
        }
    }
    graph["domainChanges"] = json!(reasons);
}

/// Persist only touched decisions. An empty patch, draft or unrelated save
/// must not acknowledge outstanding changes elsewhere.
pub fn confirm(extra: &mut Extra, graph: &Value, op: &str, args: &Value) {
    let mut touched = HashSet::new();
    let rows = match op {
        "save" => std::slice::from_ref(&args["domain"]),
        "propose" if args["apply"] == true => items(args, "domains"),
        "apply" | "approve" => items(&graph["pending"], "domains"),
        "patch" => {
            for m in items(args, "addMembers")
                .iter()
                .chain(items(args, "removeMembers"))
            {
                touched.insert(text(m, "domainId"));
            }
            items(args, "upsertDomains")
        }
        "delete" => &[],
        _ => return,
    };
    touched.extend(rows.iter().map(|d| text(d, "id")));
    let index = DomainIndex::new(graph);
    let mut stamps = extra.remove("domainBaselines").unwrap_or_else(|| json!({}));
    let mut live = HashSet::new();
    for d in extra
        .get("businessDomains")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = text(d, "id");
        live.insert(id);
        if touched.contains(id) {
            let mut baseline = index.baseline(d);
            if op == "patch" && !rows.iter().any(|r| r["id"] == id) && stamps[id]["members"].is_object() {
                let checked: HashSet<_> = items(args,"addMembers").iter()
                    .filter(|m|m["domainId"] == id)
                    .map(|m|json!([m["member"]["projectId"],m["member"]["moduleId"]]).to_string()).collect();
                for (key,row) in baseline["members"].as_object_mut().unwrap() {
                    if !checked.contains(key) {
                        if let Some(old) = stamps[id]["members"].get(key) { *row = old.clone(); }
                    }
                }
                baseline["domainFp"] = json!(digest("domain1",&baseline["members"]));
            }
            stamps[id] = baseline;
        }
    }
    if let Some(entries) = stamps.as_object_mut() {
        entries.retain(|k, _| live.contains(k.as_str()));
    }
    extra.insert("domainBaselines".into(), stamps);
}

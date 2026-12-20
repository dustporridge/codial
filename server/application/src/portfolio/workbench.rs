//! Read-only projection. Chain ids are shared with module featureFocus.
use crate::query::items;
use codial_domain::workspace::WorkspaceConfig;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

pub fn project(data: &Value, config: &WorkspaceConfig) -> Value {
    let projects: Vec<_> = config
        .projects
        .iter()
        .map(|p| json!({"id":p.id,"name":p.name.as_ref().unwrap_or(&p.id.0)}))
        .collect();
    let chains: HashMap<_, _> = items(data, "functionalChains")
        .iter()
        .map(|c| (s(c, "id"), c))
        .collect();
    let mut owners = HashMap::new();
    let mut modules = vec![];
    for m in items(&data["domains"], "domains") {
        let mut features = vec![];
        let mut entries = BTreeSet::new();
        let mut exits = BTreeSet::new();
        for link in items(m, "chainIds") {
            let id = s(link, "chainId");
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
                .unwrap_or(s(c, "label"));
            features.push(json!({"id":id,"name":label}));
        }
        modules.push(json!({"id":m["id"],"projectId":m["projectId"],"name":m["name"],"summary":m["summary"],"features":features,"entries":entries.len(),"exits":exits.len()}));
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
        let (kind, label, candidate, exit, entry) = match contract {
            Some(c) => (
                "http",
                format!("{} {}", s(c, "method"), s(c, "path")),
                c["ambiguous"] == true || c["status"] != "matched",
                s(c, "exitId"),
                s(c, "entryId"),
            ),
            None => ("call", "方法调用".to_string(), false, "", ""),
        };
        let id = serde_json::to_string(&(kind, from, to, exit, entry, &label)).unwrap();
        if seen.insert(id.clone()) {
            edges.push(json!({"id":id,"from":from,"to":to,"sourceModuleId":a["id"],"targetModuleId":b["id"],"kind":kind,"label":label,"candidate":candidate,"exitId":exit,"entryId":entry}));
        }
    };
    for c in items(data, "functionalChains") {
        for to in items(c, "calledChainIds").iter().filter_map(Value::as_str) {
            link(s(c, "id"), to, None);
        }
    }
    for c in items(&data["domains"], "contracts") {
        link(s(c, "fromChainId"), s(c, "toChainId"), Some(c));
    }
    crate::business_domains::decorate(
        json!({"version":1,"projects":projects,"modules":modules,"edges":edges}),
        config,
    )
}

#[test]
fn projects_only_owned_chains_and_preserves_ambiguous_evidence() {
    let data = json!({
 "functionalChains":[{"projectId":"web","id":"login","label":"login","calledChainIds":["local","local","gone"]},{"projectId":"web","id":"local"},{"projectId":"api","id":"verify"}],
 "domains":{"domains":[
 {"projectId":"web","id":"a","chainIds":[{"chainId":"login","name":"登录"},{"chainId":"local","belong":"secondary"}]},
 {"projectId":"web","id":"b","chainIds":[{"chainId":"local"}]},
 {"projectId":"api","id":"c","chainIds":[{"chainId":"verify"}]}],
 "contracts":[{"fromChainId":"login","toChainId":"verify","status":"candidate","method":"POST","path":"/login"}]}});
    let graph = project(
        &data,
        &WorkspaceConfig {
            name: "test".into(),
            projects: vec![],
            extra: Default::default(),
        },
    );
    assert_eq!(
        graph["modules"][0]["features"],
        json!([{"id":"login","name":"登录"}])
    );
    assert_eq!(items(&graph, "edges").len(), 2);
    assert_eq!(graph["edges"][0]["targetModuleId"], "b");
    assert_eq!(graph["edges"][1]["candidate"], true);
    assert_eq!(graph["edges"][1]["label"], "POST /login");
}

//! Project boundaries are a projection of a single workspace snapshot.
//! Never infer a provider from a file name, a module label or a URL prefix.
use crate::query::{items, Filters};
use anyhow::{Context, Result};
use codial_domain::workspace::WorkspaceConfig;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

#[derive(Default)]
struct Trace<'a> {
    chains: BTreeSet<&'a str>,
    features: BTreeSet<&'a str>,
    sources: BTreeSet<&'a str>,
}
#[derive(Default)]
struct Profile<'a> {
    entries: usize,
    cores: usize,
    exits: usize,
    resources: usize,
    upstream: BTreeSet<&'a str>,
    downstream: BTreeSet<&'a str>,
    matched: usize,
    candidates: usize,
    unmatched: usize,
    unresolved: usize,
}
struct Provider<'a> {
    entry: &'a Value,
    feature: &'a str,
}
type Index<'a> = HashMap<String, Vec<Provider<'a>>>;

/// Keep default development routes separate from explicit workspace bindings.
#[derive(Default)]
struct LocalRoutes<'a> {
    listeners: HashMap<u64, BTreeSet<&'a str>>,
    rules: HashMap<&'a str, Vec<(&'a str, u64)>>,
}
impl<'a> LocalRoutes<'a> {
    fn collect(data: &'a Value) -> Self {
        let mut routes = Self::default();
        for unit in items(data, "units") {
            let id = s(unit, "projectId");
            let facts = &unit["signals"];
            if let Some(port) = facts["serverPort"].as_u64() {
                routes.listeners.entry(port).or_default().insert(id);
            }
            if let Some(map) = facts["proxyPorts"].as_object() {
                for (key, port) in map {
                    if let Some(port) = port.as_u64() {
                        routes.rules.entry(id).or_default().push((key, port));
                    }
                }
            }
        }
        routes
    }
    fn target(&self, source: &str, path: &str) -> Option<&'a str> {
        let rules = self.rules.get(source)?;
        let hits = rules.iter().filter(|(key, _)| {
            path.strip_prefix(key)
                .is_some_and(|tail| tail.is_empty() || tail.starts_with('/') || key.ends_with('/'))
        });
        let longest = hits.clone().map(|(key, _)| key.len()).max()?;
        let mut ports = hits
            .filter(|(key, _)| key.len() == longest)
            .map(|(_, port)| port);
        let first = ports.next()?;
        if ports.any(|port| port != first) {
            return None;
        }
        let ids = self.listeners.get(first)?;
        if ids.len() != 1 || ids.contains(source) {
            return None;
        }
        ids.first().copied()
    }
}

fn split_url(value: &str) -> (&str, &str) {
    if let Some(rest) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
        .or_else(|| value.strip_prefix("//"))
    {
        let pos = rest.find('/').unwrap_or(rest.len());
        (&rest[..pos], &rest[pos..])
    } else {
        ("", value)
    }
}

fn resolve<'a>(
    point: &Value,
    source: &str,
    index: &'a Index<'_>,
    config: &WorkspaceConfig,
    local: &LocalRoutes<'_>,
) -> (&'static str, &'static str, Vec<&'a Provider<'a>>) {
    let op = s(point, "operation");
    let target = s(point, "target").split(['?', '#']).next().unwrap_or("");
    if target.is_empty()
        || !matches!(
            op,
            "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "HEAD" | "OPTIONS"
        )
    {
        return ("unresolved", "dynamic", vec![]);
    }
    let (origin, path) = split_url(target);
    let service = s(point, "service");
    let service = if !origin.is_empty() {
        origin
    } else if service.contains("://") {
        split_url(service).0
    } else {
        service
    };
    if service.contains('$') || service.contains('{') || path.contains('*') {
        return ("unresolved", "dynamic", vec![]);
    }
    let mut scopes = Vec::new();
    let mut longest = 0;
    for b in config
        .extra
        .get("serviceBindings")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if s(b, "sourceProjectId") != source
            || !s(b, "service").eq_ignore_ascii_case(service)
            || s(b, "targetProjectId").is_empty()
        {
            continue;
        }
        let prefix = s(b, "prefix").trim_end_matches('/');
        let Some(rest) = path.strip_prefix(prefix) else {
            continue;
        };
        if !rest.is_empty() && !rest.starts_with('/') || prefix.len() < longest {
            continue;
        }
        if prefix.len() > longest {
            scopes.clear();
            longest = prefix.len()
        }
        let rewrite = b["replacePrefix"]
            .as_str()
            .unwrap_or(prefix)
            .trim_end_matches('/');
        scopes.push((s(b, "targetProjectId"), format!("{rewrite}{rest}")));
    }
    let mut reason = "binding";
    if scopes.is_empty() {
        if service.is_empty() {
            if let Some(id) = local.target(source, path) {
                reason = "proxyDefault";
                scopes.push((id, path.to_owned()));
            } else {
                reason = "pathOnly";
                scopes.push(("", path.to_owned()));
            }
        } else {
            reason = "service";
            for p in &config.projects {
                if p.id.0.eq_ignore_ascii_case(service)
                    || p.extra
                        .get("services")
                        .and_then(Value::as_array)
                        .is_some_and(|names| {
                            names.iter().any(|v| {
                                v.as_str().is_some_and(|n| n.eq_ignore_ascii_case(service))
                            })
                        })
                {
                    scopes.push((&p.id.0, path.to_owned()));
                }
            }
            if scopes.is_empty() {
                return ("unmatched", "unknownService", vec![]);
            }
        }
    }
    let mut candidates = Vec::new();
    let mut seen = BTreeSet::new();
    for (scope, path) in scopes {
        for key in [
            codial_engine::http_key(op, &path),
            codial_engine::http_key("ANY", &path),
        ] {
            for provider in index.get(&key).into_iter().flatten() {
                let id = s(provider.entry, "projectId");
                if id != source
                    && (scope.is_empty() || scope == id)
                    && seen.insert(s(provider.entry, "id"))
                {
                    candidates.push(provider);
                }
            }
        }
    }
    match candidates.len() {
        0 => ("unmatched", "noEntry", candidates),
        1 if reason != "pathOnly" => ("matched", reason, candidates),
        1 => ("candidate", reason, candidates),
        _ => ("candidate", "multiple", candidates),
    }
}

pub(crate) fn derive(data: &Value, features: &[Value], config: &WorkspaceConfig) -> (Value, Value) {
    let local = LocalRoutes::collect(data);
    let mut profiles: HashMap<&str, Profile> = config
        .projects
        .iter()
        .map(|p| (p.id.0.as_str(), Profile::default()))
        .collect();
    let mut traces = HashMap::<&str, Trace>::new();
    let mut index = Index::new();
    for e in items(data, "entries") {
        profiles.entry(s(e, "projectId")).or_default().entries += 1;
    }
    for chain in items(data, "chains") {
        for id in items(chain, "exitPointIds")
            .iter()
            .filter_map(Value::as_str)
        {
            let trace = traces.entry(id).or_default();
            trace.chains.insert(s(chain, "id"));
            trace.sources.extend(
                items(&chain["exitSources"], id)
                    .iter()
                    .filter_map(Value::as_str),
            );
        }
    }
    for fc in features {
        for id in items(fc, "exitPointIds").iter().filter_map(Value::as_str) {
            traces.entry(id).or_default().features.insert(s(fc, "id"));
        }
        for entry in items(fc, "entries")
            .iter()
            .filter(|e| e["kind"] == "http" && e["indirect"] != true)
        {
            index
                .entry(codial_engine::http_key(
                    s(entry, "method"),
                    s(entry, "path"),
                ))
                .or_default()
                .push(Provider {
                    entry,
                    feature: s(fc, "id"),
                });
        }
    }
    let callers: std::collections::HashSet<_> = items(data, "methodEdges")
        .iter()
        .filter_map(|e| e["to"].as_str())
        .chain(
            items(data, "units")
                .iter()
                .flat_map(|u| items(&u["signals"], "setupCalls"))
                .filter_map(|c| c["resolvedMethodId"].as_str()),
        )
        .collect();
    let mut points = Vec::new();
    let mut matches = Vec::new();
    let mut contracts = Vec::new();
    for unit in items(data, "units") {
        let source = s(unit, "projectId");
        if unit["role"]["layer"] == "function" {
            profiles.entry(source).or_default().cores += 1;
        }
        for p in items(unit, "exitPoints") {
            let trace = traces.remove(s(p, "id")).unwrap_or_default();
            let mut point = p.clone();
            point["projectId"] = json!(source);
            point["unitId"] = unit["id"].clone();
            point["chainIds"] = json!(trace.chains);
            point["functionalChainIds"] = json!(trace.features);
            point["sourceMethodIds"] = json!(trace.sources);
            let profile = profiles.entry(source).or_default();
            profile.exits += 1;
            if p["kind"] == "http" {
                let (status, reason, targets) = resolve(p, source, &index, config, &local);
                match status {
                    "matched" => profile.matched += 1,
                    "candidate" => profile.candidates += 1,
                    "unmatched" => profile.unmatched += 1,
                    _ => profile.unresolved += 1,
                }
                let mut candidates = Vec::new();
                for provider in &targets {
                    let entry = provider.entry;
                    let dest = s(entry, "projectId");
                    if status == "matched" {
                        profiles.entry(source).or_default().downstream.insert(dest);
                        profiles.entry(dest).or_default().upstream.insert(source);
                    }
                    candidates.push(json!({"entryId":entry["id"],"projectId":dest,"chainId":provider.feature,
                        "unitId":entry["ownerUnitId"],"method":entry["method"],"path":entry["path"],"handler":entry["handler"]}));
                    for fc in &trace.features {
                        contracts.push(json!({"fromChainId":fc,"toChainId":provider.feature,"method":p["operation"],
                          "path":p["target"],"ambiguous":targets.len()>1,"status":status,"exitId":p["id"],"entryId":entry["id"]}));
                    }
                }
                point["linkedToFeature"] = json!(!trace.features.is_empty());
                if trace.features.is_empty() {
                    point["linkReason"] = json!(if !trace.chains.is_empty() {
                        "missing_feature_projection"
                    } else if s(p, "method").is_empty() {
                        "no_method_binding"
                    } else if callers
                        .contains(format!("{}#{}", s(unit, "id"), s(p, "method")).as_str())
                    {
                        "no_entry_trace"
                    } else {
                        "no_resolved_caller"
                    });
                }
                point["status"] = json!(status);
                point["reason"] = json!(reason);
                point["candidates"] = Value::Array(candidates);
                // Store a reference rather than duplicating each point in the snapshot.
                matches.push(points.len());
            } else {
                profile.resources += 1;
            }
            points.push(point);
        }
    }
    let summaries:Value=profiles.into_iter().map(|(id,p)|(id.to_owned(),json!({
        "projectId":id,"entryCount":p.entries,"coreCount":p.cores,"exitCount":p.exits,"resourceCount":p.resources,
        "matchedCount":p.matched,"candidateCount":p.candidates,"unmatchedCount":p.unmatched,"unresolvedCount":p.unresolved,
        "upstreamProjectIds":p.upstream,"downstreamProjectIds":p.downstream
    }))).collect();
    let mut boundaries = json!({"profiles":summaries,"http":matches});
    boundaries["points"] = Value::Array(points);
    (boundaries, Value::Array(contracts))
}

pub(crate) fn query(data: &Value, op: &str, q: &Filters) -> Result<Value> {
    let view = &data["boundaries"];
    if op == "project-profile" {
        let id = q.get("projectId").context("需要工程 ID")?;
        return view["profiles"].get(id).cloned().context("工程不存在");
    }
    let number = |k: &str, default| -> Result<usize> {
        Ok(q.get(k)
            .map(|v| v.parse())
            .transpose()
            .context("分页参数无效")?
            .unwrap_or(default))
    };
    let limit = number("limit", 100)?.clamp(1, 500);
    let offset = number("offset", 0)?;
    let points = items(view, "points");
    let rows: Box<dyn Iterator<Item = &Value>> = if op == "contract-matches" {
        Box::new(
            items(view, "http")
                .iter()
                .filter_map(|i| points.get(i.as_u64()? as usize)),
        )
    } else {
        Box::new(points.iter())
    };
    let mut total = 0;
    let mut page = Vec::new();
    for p in rows {
        if ["projectId", "unitId", "status", "kind", "method"]
            .iter()
            .any(|k| q.get(*k).is_some_and(|v| p[*k] != *v))
            || q.get("exitId").is_some_and(|v| p["id"] != *v)
            || q.get("chainId").is_some_and(|v| {
                !["chainIds", "functionalChainIds"]
                    .iter()
                    .any(|k| items(p, k).iter().any(|id| id == v))
            })
            || q.get("sourceMethodId")
                .is_some_and(|v| !items(p, "sourceMethodIds").iter().any(|id| id == v))
            || q.get("targetProjectId")
                .is_some_and(|v| !items(p, "candidates").iter().any(|t| t["projectId"] == *v))
            || q.get("entryId")
                .is_some_and(|v| !items(p, "candidates").iter().any(|t| t["entryId"] == *v))
        {
            continue;
        }
        if total >= offset && page.len() < limit {
            page.push(p);
        }
        total += 1;
    }
    Ok(json!({"items":page,"total":total,"limit":limit,"offset":offset}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use codial_domain::workspace::{ProjectConfig, ProjectId};

    fn project(id: &str) -> ProjectConfig {
        ProjectConfig {
            id: ProjectId(id.into()),
            name: Some(id.into()),
            path: id.into(),
            scan: Default::default(),
            extra: Default::default(),
        }
    }

    #[test]
    fn proxy_scope_prefers_explicit_bindings_and_does_not_guess_between_listeners() {
        let mut config = WorkspaceConfig {
            name: "dev".into(),
            projects: vec![project("web"), project("mid"), project("other")],
            extra: Default::default(),
        };
        let mut data = json!({"units":[
            {"projectId":"web","signals":{"proxyPorts":{"/api":9000}},"exitPoints":[{"id":"x","kind":"http","operation":"GET","target":"/api/list"}]},
            {"projectId":"mid","signals":{"serverPort":9000}},
            {"projectId":"other","signals":{}}
        ]});
        let features = vec![
            json!({"id":"call","exitPointIds":["x"]}),
            json!({"id":"a","entries":[{"id":"one","projectId":"mid","kind":"http","method":"GET","path":"/api/list"}]}),
            json!({"id":"b","entries":[{"id":"two","projectId":"other","kind":"http","method":"GET","path":"/api/list"}]}),
        ];
        let (view, edges) = derive(&data, &features, &config);
        assert_eq!(view["points"][0]["reason"], "proxyDefault");
        assert_eq!(edges[0]["toChainId"], "a");
        config.extra.insert(
            "serviceBindings".into(),
            json!([{"sourceProjectId":"web","targetProjectId":"other","prefix":"/api"}]),
        );
        assert_eq!(derive(&data, &features, &config).1[0]["toChainId"], "b");
        config.extra.clear();
        data["units"][2]["signals"]["serverPort"] = json!(9000);
        let (view, edges) = derive(&data, &features, &config);
        assert_eq!(view["points"][0]["status"], "candidate");
        assert_eq!(edges.as_array().unwrap().len(), 2);
    }

    #[test]
    fn cancel_order_cross_project_matches_disambiguates_and_handles_removal() {
        let data = json!({
            "entries": [
                {"id": "web:route:/orders", "projectId": "web", "kind": "frontend-route"},
                {"id": "order:http:POST /orders/{id}/cancel", "projectId": "order-svc", "kind": "http"},
                {"id": "inv:http:ANY /stock/release", "projectId": "inventory-svc", "kind": "http"}
            ],
            "chains": [
                {
                    "id": "chain:web:/orders",
                    "exitPointIds": ["exit:web:cancel"],
                    "exitSources": {"exit:web:cancel": ["web:OrderList#onCancel"]}
                },
                {
                    "id": "chain:order:cancel",
                    "exitPointIds": ["exit:order:release"],
                    "exitSources": {"exit:order:release": ["order-svc:OrderService#cancel"]}
                }
            ],
            "units": [
                {
                    "id": "web:api",
                    "projectId": "web",
                    "role": {"layer": "foundation"},
                    "exitPoints": [{
                        "id": "exit:web:cancel",
                        "kind": "http",
                        "operation": "POST",
                        "target": "/api/orders/${id}/cancel",
                        "via": "axios",
                        "file": "src/api/orders.ts",
                        "line": 10
                    }]
                },
                {
                    "id": "order:feign",
                    "projectId": "order-svc",
                    "role": {"layer": "foundation"},
                    "exitPoints": [{
                        "id": "exit:order:release",
                        "kind": "http",
                        "operation": "POST",
                        "target": "/stock/release",
                        "service": "inventory-svc",
                        "via": "feign",
                        "file": "InventoryClient.java",
                        "line": 8
                    }]
                }
            ]
        });
        let features = vec![
            json!({
                "id": "fc:web:orders",
                "exitPointIds": ["exit:web:cancel"],
                "entries": []
            }),
            json!({
                "id": "fc:order:cancel",
                "exitPointIds": ["exit:order:release"],
                "entries": [{
                    "id": "order:http:POST /orders/{id}/cancel",
                    "projectId": "order-svc",
                    "kind": "http",
                    "method": "POST",
                    "path": "/orders/{id}/cancel",
                    "ownerUnitId": "order:ctrl",
                    "handler": "cancel"
                }]
            }),
            json!({
                "id": "fc:inv:release",
                "exitPointIds": [],
                "entries": [{
                    "id": "inv:http:ANY /stock/release",
                    "projectId": "inventory-svc",
                    "kind": "http",
                    "method": "ANY",
                    "path": "/stock/release",
                    "ownerUnitId": "inv:ctrl",
                    "handler": "release"
                }]
            }),
        ];

        // With explicit gateway rewrite binding from web /api -> order-svc and Feign service name -> inventory-svc:
        let mut config = WorkspaceConfig {
            name: "cancel-order-demo".into(),
            projects: vec![
                project("web"),
                project("order-svc"),
                project("inventory-svc"),
            ],
            extra: Default::default(),
        };
        config.extra.insert(
            "serviceBindings".into(),
            json!([{
                "sourceProjectId": "web",
                "service": "",
                "prefix": "/api",
                "replacePrefix": "",
                "targetProjectId": "order-svc"
            }]),
        );
        let (boundaries, contracts) = derive(&data, &features, &config);
        let pts = boundaries["points"].as_array().unwrap();
        let web_pt = pts.iter().find(|p| p["id"] == "exit:web:cancel").unwrap();
        let order_pt = pts
            .iter()
            .find(|p| p["id"] == "exit:order:release")
            .unwrap();
        assert_eq!(web_pt["status"], "matched");
        assert_eq!(web_pt["candidates"][0]["projectId"], "order-svc");
        // ANY method on inventory-svc matches POST from Feign.
        assert_eq!(order_pt["status"], "matched");
        assert_eq!(order_pt["candidates"][0]["projectId"], "inventory-svc");
        assert_eq!(contracts.as_array().unwrap().len(), 2);
        assert_eq!(
            boundaries["profiles"]["order-svc"]["upstreamProjectIds"],
            json!(["web"])
        );
        assert_eq!(
            boundaries["profiles"]["order-svc"]["downstreamProjectIds"],
            json!(["inventory-svc"])
        );

        // Removing inventory-svc leaves the second hop unmatched without breaking the first hop.
        config.projects.retain(|p| p.id.0 != "inventory-svc");
        let features_without_inv: Vec<_> = features
            .into_iter()
            .filter(|f| f["id"] != "fc:inv:release")
            .collect();
        let (b2, _) = derive(&data, &features_without_inv, &config);
        let pts2 = b2["points"].as_array().unwrap();
        assert_eq!(
            pts2.iter().find(|p| p["id"] == "exit:web:cancel").unwrap()["status"],
            "matched"
        );
        assert_eq!(
            pts2.iter()
                .find(|p| p["id"] == "exit:order:release")
                .unwrap()["status"],
            "unmatched"
        );
    }
}

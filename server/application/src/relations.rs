use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};

use super::query::items as list;

const MAX_FRONTEND_ASSEMBLY_DEPTH: usize = 3;
fn is_assembly_member(u: &Value) -> bool {
    u["signals"]["component"].is_object()
        || matches!(
            u["kind"].as_str(),
            Some(
                "component"
                    | "composable"
                    | "store"
                    | "api"
                    | "dto"
                    | "barrel"
                    | "support"
                    | "shared-ui"
            )
        )
        || u["role"]["category"] == "data"
        || u["role"]["layer"] == "foundation"
}

fn assembly_link(link: &Value, target: &Value) -> bool {
    // Keep type dependencies. Executable dependencies must have a resolved
    // render, route or call edge to participate in a page's assembly.
    link["via"] != "import" || target["role"]["category"] == "data"
}

fn should_continue_assembly(u: &Value) -> bool {
    u["kind"] != "shared-ui"
        && u["role"]["category"] != "data"
        && (u["signals"]["component"].is_object()
            || matches!(
                u["kind"].as_str(),
                Some("component" | "composable" | "store" | "barrel" | "api" | "support")
            ))
}

/// Return the centered class graph; never invent method-to-method edges.
pub fn project(data: &Value, id: &str) -> Option<Value> {
    let units: HashMap<_, _> = list(data, "units")
        .iter()
        .filter_map(|u| Some((u["id"].as_str()?, u)))
        .collect();
    let id = id.strip_prefix("entry:").unwrap_or(id);
    let features = list(data, "functionalChains");
    if let Some(module_id) = id.strip_prefix("module:") {
        let module = list(&data["domains"], "domains")
            .iter()
            .find(|m| m["id"] == module_id)?;
        let ids: HashSet<_> = list(module, "chainIds")
            .iter()
            .filter_map(|m| m["chainId"].as_str())
            .collect();
        let selected: Vec<_> = features
            .iter()
            .filter(|f| f["id"].as_str().is_some_and(|k| ids.contains(k)))
            .collect();
        return method_projection(&units, &selected, true);
    }
    let feature = features.iter().find(|f| f["id"] == id);
    let entry = list(data, "entries").iter().find(|e| e["id"] == id);
    let (uid, method) = if let Some(f) = feature {
        (f["anchorUnitId"].as_str()?, f["anchorMethod"].as_str())
    } else if units.contains_key(id) {
        (id, None)
    } else if let Some(e) = entry {
        (
            e["ownerUnitId"].as_str()?,
            if e["kind"] == "frontend-route" {
                e["path"].as_str()
            } else {
                e["handler"].as_str()
            },
        )
    } else {
        let (uid, m) = id.rsplit_once('#')?;
        (uid, m.split('@').next())
    };
    let center = units.get(uid)?;
    if center["stack"] == "java" {
        if let Some(key) = method {
            let fc_id = format!("fc:{uid}#{key}");
            if let Some(fc) = features
                .iter()
                .find(|f| f["id"] == fc_id && f["methodIds"].is_array())
            {
                return method_projection(&units, &[fc], false);
            }
        }
    }
    let frontend = matches!(center["stack"].as_str(), Some("vue" | "react"));
    let overview = center["kind"] == "router" && method.is_none() && entry.is_none();
    let mut selected = HashSet::from([uid]);
    let mut related = Vec::new();
    let mut resolved = HashMap::new();
    let mut entries = Vec::new();
    if let Some(m) = method {
        resolved.insert(uid, m);
    }
    for chain in list(data, "chains") {
        if entry.is_some() && chain["entryId"] != id {
            continue;
        }
        let layers = list(chain, "layers");
        if let Some(fc) = feature {
            if !list(fc, "sourceChainIds").contains(&chain["id"]) {
                continue;
            }
        }
        let Some(layer) = layers.iter().find(|l| l["unitId"] == uid) else {
            continue;
        };
        if let Some(m) = method {
            let expected = format!("{uid}#{m}");
            let matches = layer["method"]["name"] == m
                || chain["exitSources"].as_object().is_some_and(|sources| {
                    sources.values().any(|ids| {
                        ids.as_array()
                            .is_some_and(|ids| ids.iter().any(|id| id == &expected))
                    })
                })
                || list(layer, "additionalMethods").iter().any(|key| key == m)
                || (chain["trigger"]["ownerUnitId"] == uid
                    && (chain["trigger"]["handler"] == m || chain["trigger"]["path"] == m))
                || list(chain, "methodEdges")
                    .iter()
                    .any(|e| e["from"] == expected || e["to"] == expected);
            if !matches {
                continue;
            }
        }
        entries.push(&chain["trigger"]);
        for l in layers {
            if let (Some(id), Some(m)) = (l["unitId"].as_str(), l["method"]["name"].as_str()) {
                resolved.entry(id).or_insert(m);
            }
        }
        related.push(json!({"id":chain["id"],"label":chain["label"],"entryId":chain["entryId"]}));
        if overview {
            continue;
        }
        selected.extend(layers.iter().filter_map(|l| l["unitId"].as_str()));
        selected.extend(
            list(chain, "supportUnitIds")
                .iter()
                .filter_map(Value::as_str),
        );
    }
    let links = list(data, "links");
    let mut up = HashSet::new();
    let scoped = (method.is_some() || entry.is_some() || feature.is_some()) && !related.is_empty();
    let selected_chain = selected.clone();
    let visible = |other: &str| {
        !scoped
            || units.get(other).is_some_and(|u| {
                u["role"]["category"] != "component"
                    && !(frontend
                        && (u["signals"]["component"].is_object()
                            || matches!(
                                u["kind"].as_str(),
                                Some("component" | "composable" | "layout")
                            )))
            })
            || selected_chain.contains(other)
    };
    for link in links {
        if frontend
            && link["via"] == "import"
            && (center["signals"]["component"].is_object() || center["kind"] == "router")
            && !link["to"]
                .as_str()
                .and_then(|t| units.get(t))
                .is_some_and(|u| assembly_link(link, u))
        {
            continue;
        }
        if link["from"] == uid {
            if let Some(other) = link["to"].as_str().filter(|v| visible(v)) {
                selected.insert(other);
            }
        } else if link["to"] == uid {
            if let Some(other) = link["from"].as_str().filter(|v| visible(v)) {
                selected.insert(other);
                up.insert(other);
            }
        }
    }

    // Frontend page assembly expansion: when inspecting a route-view page or a specific
    // frontend route, traverse downstream component/composable/store/api/data dependencies
    // up to MAX_FRONTEND_ASSEMBLY_DEPTH while stopping expansion at shared utilities.
    let page_seeds: Vec<&str> = if center["kind"] == "route-view" && method.is_none() {
        vec![uid]
    } else if center["kind"] == "router" && (method.is_some() || entry.is_some()) {
        selected
            .iter()
            .copied()
            .filter(|id| units.get(id).is_some_and(|u| u["kind"] == "route-view"))
            .collect()
    } else {
        Vec::new()
    };

    if !page_seeds.is_empty() {
        let mut outgoing: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut incoming: HashMap<&str, Vec<&str>> = HashMap::new();
        for link in links {
            if let (Some(a), Some(b)) = (link["from"].as_str(), link["to"].as_str()) {
                if !units.get(b).is_some_and(|u| assembly_link(link, u)) {
                    continue;
                }
                outgoing.entry(a).or_default().push(b);
                incoming.entry(b).or_default().push(a);
            }
        }

        let mut visited: HashSet<&str> = HashSet::new();
        let mut queue: VecDeque<(&str, usize)> = VecDeque::new();
        for &seed in &page_seeds {
            selected.insert(seed);
            visited.insert(seed);
            queue.push_back((seed, 0));

            if let Some(parents) = incoming.get(seed) {
                for &parent in parents {
                    if units
                        .get(parent)
                        .is_some_and(|u| matches!(u["kind"].as_str(), Some("router" | "layout")))
                    {
                        selected.insert(parent);
                        if parent != uid {
                            up.insert(parent);
                        }
                    }
                }
            }
        }

        while let Some((cur, depth)) = queue.pop_front() {
            if depth >= MAX_FRONTEND_ASSEMBLY_DEPTH {
                continue;
            }
            let Some(children) = outgoing.get(cur) else {
                continue;
            };
            for &child in children {
                let Some(u) = units.get(child) else {
                    continue;
                };
                if !is_assembly_member(u) {
                    continue;
                }
                selected.insert(child);
                if visited.insert(child) && should_continue_assembly(u) {
                    queue.push_back((child, depth + 1));
                }
            }
        }
    }
    let node = |u: &Value| make_node(u, uid, &resolved, &up, &HashSet::new());
    let nodes: Vec<_> = list(data, "units")
        .iter()
        .filter(|u| u["id"].as_str().is_some_and(|v| selected.contains(v)))
        .map(node)
        .collect();
    let edges:Vec<_> = links.iter().filter_map(|l|{
        let (a,b) = (l["from"].as_str()?,l["to"].as_str()?);
        if !selected.contains(a) || !selected.contains(b) || !units.contains_key(a) || !units.contains_key(b) {return None;}
        Some(json!({"from":a,"to":b,"kind":l["kind"],"via":l["via"],"direction":if b==uid {"in"} else {"out"}}))
    }).collect();
    Some(
        json!({"center":node(center),"nodes":nodes,"edges":edges,"groups":[],"entries":entries,"tables":[],"relatedChains":related}),
    )
}

fn make_node(
    u: &Value,
    uid: &str,
    resolved: &HashMap<&str, &str>,
    up: &HashSet<&str>,
    visible: &HashSet<&str>,
) -> Value {
    let unit = u["id"].as_str().unwrap_or_default();
    let methods:Vec<_> = list(u,"methods").iter().enumerate().map(|(order,m)|{
            let name = crate::query::method_key(m);
            let arity = list(m,"params").len();
            json!({"id":format!("{unit}#{name}@{arity}"),"unitId":unit,"name":name,"order":order,
                "onChain":visible.contains(format!("{unit}#{name}").as_str()),"active":resolved.get(unit).copied()==Some(name),"helper":m["helper"]})
        }).collect();
    let label = u["symbol"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| u["fqn"].as_str())
        .unwrap_or_default();
    let mut role = u["role"].clone();
    if let Some(m) = resolved.get(unit) {
        let decision = &u["methodRoles"][*m];
        if decision["layer"].is_string() {
            role = json!({"category":"component","layer":decision["layer"],"roleSource":decision["roleSource"]});
        }
    }
    let mut n = json!({"id":unit,"kind":"unit","unitKind":u["kind"],"label":label,"fqn":u["fqn"],"file":u["file"],
            "role":role,"layer":role["layer"],"depth":if unit==uid {0} else {1},
            "fields":list(u,"fields"),"siblings":methods});
    if let Some(active) = list(&n, "siblings")
        .iter()
        .find(|m| m["active"] == true)
        .cloned()
    {
        n["method"] = active;
    }
    if unit != uid {
        n["direction"] = json!(if up.contains(unit) { "up" } else { "down" });
    }
    n
}

/// Merge class boxes once; the browser switches focus using the path index.
fn method_projection(
    units: &HashMap<&str, &Value>,
    features: &[&Value],
    module: bool,
) -> Option<Value> {
    let first = features.first()?;
    let uid = first["anchorUnitId"].as_str()?;
    let mut methods = HashSet::new();
    let mut nodes = std::collections::BTreeSet::new();
    let mut pairs = std::collections::BTreeSet::new();
    let mut focus = json!({});
    let mut resolved = HashMap::new();
    let mut up = HashSet::new();
    if !module {
        resolved.insert(uid, first["anchorMethod"].as_str()?);
    }
    for f in features {
        let mut path = std::collections::BTreeSet::new();
        nodes.insert(f["anchorUnitId"].as_str()?);
        nodes.extend(list(f, "unitIds").iter().filter_map(Value::as_str));
        methods.extend(list(f, "methodIds").iter().filter_map(Value::as_str));
        for edge in list(f, "callEdges") {
            let (a, _) = edge[0].as_str()?.rsplit_once('#')?;
            let (b, _) = edge[1].as_str()?.rsplit_once('#')?;
            if a != b {
                path.insert((a, b));
            }
        }
        if module {
            focus[f["id"].as_str()?] =
                json!({"nodes":f["unitIds"],"methods":f["methodIds"],"edges":path});
        }
        pairs.extend(path);
    }
    for (a, b) in &pairs {
        if *b == uid {
            up.insert(*a);
        }
    }
    let node = |u: &Value| make_node(u, uid, &resolved, &up, &methods);
    let boxes: Vec<_> = nodes
        .iter()
        .filter_map(|id| units.get(id))
        .map(|u| node(u))
        .collect();
    let edges:Vec<_>=pairs.iter().map(|(a,b)|json!({"from":a,"to":b,"kind":"code","via":"call","direction":if *b==uid {"in"} else {"out"}})).collect();
    let mut view = json!({"center":node(units.get(uid)?),"nodes":boxes,"edges":edges,"groups":[],"tables":[],"entries":[],"relatedChains":[]});
    if module {
        view["featureFocus"] = focus;
    } else {
        view["entries"] = first["entries"].clone();
        view["relatedChains"] = json!(list(first, "sourceChainIds")
            .iter()
            .map(|id| json!({"id":id,"core":true}))
            .collect::<Vec<_>>());
    }
    Some(view)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(id: &str, kind: &str, file: &str, category: &str, layer: Option<&str>) -> Value {
        let mut role = json!({"category": category, "roleSource": "fact"});
        if let Some(l) = layer {
            role["layer"] = json!(l);
        }
        json!({
            "id": id,
            "stack": "vue",
            "kind": kind,
            "fqn": file,
            "file": file,
            "role": role,
            "methods": [],
            "fields": []
        })
    }

    #[test]
    fn vue_page_expands_assembly_and_stops_at_shared_utilities() {
        let data = json!({
            "units": [
                unit("fe:router", "router", "src/router/routes.ts", "component", Some("entry")),
                unit("fe:layout", "layout", "src/layouts/Shell.vue", "support", None),
                unit("fe:page", "route-view", "src/features/account/AccountPage.vue", "component", Some("function")),
                unit("fe:sub", "component", "src/features/account/AccountCard.vue", "support", None),
                unit("fe:hook", "composable", "src/features/account/useAccountDensity.ts", "support", None),
                unit("fe:api", "api", "src/features/account/api.ts", "component", Some("foundation")),
                unit("fe:shared", "shared-ui", "src/arbitrary/BaseButton.vue", "support", None),
                unit("fe:shared-inner", "component", "src/shared/components/IconSvg.vue", "support", None)
            ],
            "entries": [],
            "chains": [],
            "functionalChains": [],
            "links": [
                {"from": "fe:router", "to": "fe:page", "kind": "code"},
                {"from": "fe:layout", "to": "fe:page", "kind": "code"},
                {"from": "fe:page", "to": "fe:sub", "kind": "code"},
                {"from": "fe:sub", "to": "fe:hook", "kind": "code"},
                {"from": "fe:hook", "to": "fe:api", "kind": "code"},
                {"from": "fe:page", "to": "fe:shared", "kind": "code"},
                {"from": "fe:shared", "to": "fe:shared-inner", "kind": "code"}
            ]
        });

        let view = project(&data, "fe:page").expect("page view");
        let ids: HashSet<&str> = view["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|n| n["id"].as_str())
            .collect();

        assert!(ids.contains("fe:router"));
        assert!(ids.contains("fe:layout"));
        assert!(ids.contains("fe:page"));
        assert!(ids.contains("fe:sub"));
        assert!(ids.contains("fe:hook"));
        assert!(ids.contains("fe:api"));
        assert!(ids.contains("fe:shared"));
        assert!(!ids.contains("fe:shared-inner"));

        let hook_node = view["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == "fe:hook")
            .unwrap();
        assert_eq!(hook_node["unitKind"], "composable");
    }

    #[test]
    fn vue_router_class_view_stays_overview_while_route_method_expands_page() {
        let data = json!({
            "units": [
                unit("fe:router", "router", "src/router/routes.ts", "component", Some("entry")),
                unit("fe:page", "route-view", "src/features/account/AccountPage.vue", "component", Some("function")),
                unit("fe:sub", "component", "src/features/account/AccountCard.vue", "support", None),
                unit("fe:hook", "composable", "src/features/account/useAccountDensity.ts", "support", None)
            ],
            "entries": [{
                "id": "fe:route:/account",
                "kind": "frontend-route",
                "ownerUnitId": "fe:router",
                "path": "/account"
            }],
            "chains": [{
                "id": "chain:1",
                "label": "/account",
                "entryId": "fe:route:/account",
                "trigger": {"ownerUnitId": "fe:router", "path": "/account"},
                "layers": [
                    {"unitId": "fe:router", "method": {"name": "/account"}},
                    {"unitId": "fe:page"}
                ],
                "supportUnitIds": [],
                "methodEdges": []
            }],
            "functionalChains": [],
            "links": [
                {"from": "fe:router", "to": "fe:page", "kind": "code"},
                {"from": "fe:page", "to": "fe:sub", "kind": "code"},
                {"from": "fe:sub", "to": "fe:hook", "kind": "code"}
            ]
        });

        let overview = project(&data, "fe:router").expect("router overview");
        let overview_ids: HashSet<&str> = overview["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|n| n["id"].as_str())
            .collect();
        assert!(overview_ids.contains("fe:router"));
        assert!(overview_ids.contains("fe:page"));
        assert!(!overview_ids.contains("fe:sub"));

        let route_view = project(&data, "fe:router#/account").expect("route view");
        let route_ids: HashSet<&str> = route_view["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|n| n["id"].as_str())
            .collect();
        assert!(route_ids.contains("fe:router"));
        assert!(route_ids.contains("fe:page"));
        assert!(route_ids.contains("fe:sub"));
        assert!(route_ids.contains("fe:hook"));
    }
}

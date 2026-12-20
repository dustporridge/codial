use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};

use crate::query::items as list;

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
        return method_projection(data, &units, &selected, true, None);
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
        if center["role"]["layer"] == "entry" {
            // Use only this handler's forward traversal, never another caller of its service.
            let mut routes = Vec::new();
            let mut has_contract = false;
            for chain in list(data, "chains").iter().filter(|c| {
                c["trigger"]["ownerUnitId"] == uid
                    && method.is_none_or(|key| c["trigger"]["handler"] == key)
                    && entry.is_none_or(|e| e["id"] == c["entryId"])
            }) {
                let mut ids = std::collections::BTreeSet::from([uid]);
                let mut mids = std::collections::BTreeSet::new();
                let mut calls = Vec::new();
                let mut resources = Vec::new();
                for e in list(chain, "methodEdges") {
                    let (a, b) = (e["from"].as_str()?, e["to"].as_str()?);
                    calls.push((a, b));
                    mids.extend([a, b]);
                }
                for mid in &mids {
                    let (owner, k) = mid.rsplit_once('#')?;
                    ids.insert(owner);
                    let Some(u) = units.get(owner) else { continue };
                    has_contract |= !bindings(u).is_empty() || is_contract(u);
                    for dest in list(&u["signals"]["foundationCalls"], k)
                        .iter()
                        .filter_map(Value::as_str)
                    {
                        ids.insert(dest);
                        resources.push((owner, dest));
                    }
                }
                routes.push(json!({"unitIds":ids,"methodIds":mids,"callEdges":calls,
                    "resourceEdges":resources,"entries":[chain["trigger"]],"sourceChainIds":[chain["id"]]}));
            }
            if has_contract {
                return method_projection(
                    data,
                    &units,
                    &routes.iter().collect::<Vec<_>>(),
                    false,
                    Some((uid, method)),
                );
            }
        }
        let contract = is_contract(center);
        if contract || (method.is_none() && !bindings(center).is_empty()) {
            let selected: Vec<_> = features
                .iter()
                .filter(|f| {
                    let Some(owner) = f["anchorUnitId"].as_str() else {
                        return false;
                    };
                    if !contract {
                        return owner == uid;
                    }
                    units.get(owner).is_some_and(|u| {
                        bindings(u).iter().any(|b| {
                            b["unitId"] == uid
                                && method.is_none_or(|m| {
                                    b["methods"][f["anchorMethod"].as_str().unwrap_or("")] == m
                                })
                        })
                    })
                })
                .collect();
            if !selected.is_empty() {
                return method_projection(data, &units, &selected, false, Some((uid, method)));
            }
        }
        if let Some(key) = method {
            let fc_id = format!("fc:{uid}#{key}");
            if let Some(fc) = features
                .iter()
                .find(|f| f["id"] == fc_id && f["methodIds"].is_array())
            {
                return method_projection(data, &units, &[fc], false, Some((uid, method)));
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
    // Class, repository and support views also need structural edges, even
    // when neither end has a business feature of its own.
    let mut implementations = std::collections::BTreeSet::new();
    if center["stack"] == "java" {
        for (&owner, u) in &units {
            for binding in bindings(u) {
                let Some(contract) = binding["unitId"].as_str() else {
                    continue;
                };
                if selected.contains(owner) || contract == uid {
                    implementations.insert((owner, contract));
                }
            }
        }
        for &(owner, contract) in &implementations {
            selected.extend([owner, contract]);
        }
    }
    let mut used_methods: HashSet<String> = HashSet::new();
    for e in list(data, "methodEdges") {
        let (Some(from), Some(to)) = (e["from"].as_str(), e["to"].as_str()) else {
            continue;
        };
        let (Some((from_u, _)), Some((to_u, _))) = (from.rsplit_once('#'), to.rsplit_once('#'))
        else {
            continue;
        };
        if selected.contains(from_u) && selected.contains(to_u) {
            used_methods.insert(from.to_owned());
            used_methods.insert(to.to_owned());
        }
    }
    let snapshot_used: Vec<String> = used_methods.iter().cloned().collect();
    for mid in snapshot_used {
        if let Some((owner, name)) = mid.rsplit_once('#') {
            if let Some(u) = units.get(owner) {
                for b in bindings(u) {
                    if let Some(c) = b["unitId"]
                        .as_str()
                        .filter(|id| selected.contains(id) && units.get(id).is_some_and(|cu| is_contract(cu)))
                    {
                        if let Some(ck) = b["methods"][name].as_str() {
                            used_methods.insert(format!("{c}#{ck}"));
                        }
                    }
                }
            }
        }
    }
    let visible_methods: HashSet<&str> = used_methods.iter().map(String::as_str).collect();
    let node = |u: &Value| make_node(u, uid, &resolved, &up, &visible_methods);
    let nodes: Vec<_> = list(data, "units")
        .iter()
        .filter(|u| u["id"].as_str().is_some_and(|v| selected.contains(v)))
        .map(node)
        .collect();
    let mut edges:Vec<_> = links.iter().filter_map(|l|{
        let (a,b) = (l["from"].as_str()?,l["to"].as_str()?);
        if implementations.contains(&(a,b)) || !selected.contains(a) || !selected.contains(b) || !units.contains_key(a) || !units.contains_key(b) {return None;}
        Some(json!({"from":a,"to":b,"kind":l["kind"],"via":l["via"],"direction":if b==uid {"in"} else {"out"}}))
    }).collect();
    edges.extend(implementations.into_iter().map(|(a,b)| json!({
        "from":a,"to":b,"kind":"implements","via":"implements","direction":if b==uid {"in"}else{"out"}
    })));
    let visible_nodes: HashSet<&str> = nodes
        .iter()
        .filter_map(|n| n["id"].as_str())
        .collect();
    let method_focus = build_method_focus(data, &units, uid, &visible_nodes);
    Some(
        json!({"center":node(center),"nodes":nodes,"edges":edges,"groups":[],"entries":entries,"tables":[],"relatedChains":related,"featureFocus":method_focus}),
    )
}

/// Build per-method call-chain focus index (`unitId#methodKey -> {nodes, methods, edges}`)
/// for single-unit views so clicking a method in the inspector highlights its chain
/// in-place on the current canvas without switching center or resetting viewport.
fn build_method_focus(
    data: &Value,
    units: &HashMap<&str, &Value>,
    uid: &str,
    visible_nodes: &HashSet<&str>,
) -> Value {
    use std::collections::BTreeSet;
    let Some(center) = units.get(uid) else {
        return json!({});
    };
    let center_methods = list(center, "methods");
    if center_methods.is_empty() {
        return json!({});
    }

    let mut downstream: HashMap<&str, Vec<(&str, Option<&str>)>> = HashMap::new();
    let mut upstream: HashMap<&str, Vec<(&str, Option<&str>)>> = HashMap::new();
    for e in list(data, "methodEdges") {
        let (Some(from), Some(to)) = (e["from"].as_str(), e["to"].as_str()) else {
            continue;
        };
        let via = e["declaredContractId"]
            .as_str()
            .filter(|id| units.get(id).is_some_and(|u| is_contract(u)));
        downstream.entry(from).or_default().push((to, via));
        upstream.entry(to).or_default().push((from, via));
    }

    let mut focus = serde_json::Map::new();
    for m in center_methods {
        let mkey = crate::query::method_key(m);
        let seed = format!("{uid}#{mkey}");
        let mut f_nodes: BTreeSet<String> = BTreeSet::from([uid.to_owned()]);
        let mut f_methods: BTreeSet<String> = BTreeSet::from([seed.clone()]);
        let mut f_edges: BTreeSet<(String, String)> = BTreeSet::new();

        // Seed contract/impl method equivalents for the selected method
        let mut extra_seeds: Vec<String> = Vec::new();
        for b in bindings(center) {
            if let Some(c) = b["unitId"]
                .as_str()
                .filter(|id| visible_nodes.contains(id) && units.get(id).is_some_and(|u| is_contract(u)))
            {
                if let Some(ck) = b["methods"][mkey].as_str() {
                    let cmid = format!("{c}#{ck}");
                    f_nodes.insert(c.to_owned());
                    f_methods.insert(cmid.clone());
                    f_edges.insert((uid.to_owned(), c.to_owned()));
                    extra_seeds.push(cmid);
                }
            }
        }
        if is_contract(center) {
            for (&owner, u) in units {
                if !visible_nodes.contains(owner) {
                    continue;
                }
                for b in bindings(u) {
                    if b["unitId"] != uid {
                        continue;
                    }
                    if let Some(map) = b["methods"].as_object() {
                        for (impl_k, contract_k) in map {
                            if contract_k.as_str() == Some(mkey) {
                                let imid = format!("{owner}#{impl_k}");
                                f_nodes.insert(owner.to_owned());
                                f_methods.insert(imid.clone());
                                f_edges.insert((owner.to_owned(), uid.to_owned()));
                                extra_seeds.push(imid);
                            }
                        }
                    }
                }
            }
        }

        // Downstream BFS
        let mut seen_down: HashSet<String> = HashSet::new();
        let mut q_down: VecDeque<String> = VecDeque::new();
        for s in std::iter::once(seed.clone()).chain(extra_seeds.iter().cloned()) {
            if seen_down.insert(s.clone()) {
                q_down.push_back(s);
            }
        }
        while let Some(cur) = q_down.pop_front() {
            let Some((cur_u, _)) = cur.rsplit_once('#') else {
                continue;
            };
            let Some(outs) = downstream.get(cur.as_str()) else {
                continue;
            };
            for &(to, via) in outs {
                let Some((to_u, _)) = to.rsplit_once('#') else {
                    continue;
                };
                let dest_u = via.filter(|id| visible_nodes.contains(id)).unwrap_or(to_u);
                if !visible_nodes.contains(dest_u) && !visible_nodes.contains(to_u) {
                    continue;
                }
                if visible_nodes.contains(dest_u) {
                    f_nodes.insert(dest_u.to_owned());
                    if cur_u != dest_u {
                        f_edges.insert((cur_u.to_owned(), dest_u.to_owned()));
                    }
                }
                if visible_nodes.contains(to_u) {
                    f_nodes.insert(to_u.to_owned());
                    f_methods.insert(to.to_owned());
                    if via.is_some() && dest_u != to_u {
                        f_edges.insert((to_u.to_owned(), dest_u.to_owned()));
                    }
                }
                if seen_down.insert(to.to_owned()) {
                    q_down.push_back(to.to_owned());
                }
            }
        }

        // Upstream BFS
        let mut seen_up: HashSet<String> = HashSet::new();
        let mut q_up: VecDeque<String> = VecDeque::new();
        for s in std::iter::once(seed.clone()).chain(extra_seeds.into_iter()) {
            if seen_up.insert(s.clone()) {
                q_up.push_back(s);
            }
        }
        while let Some(cur) = q_up.pop_front() {
            let Some((cur_u, _)) = cur.rsplit_once('#') else {
                continue;
            };
            let Some(ins) = upstream.get(cur.as_str()) else {
                continue;
            };
            for &(from, via) in ins {
                let Some((from_u, _)) = from.rsplit_once('#') else {
                    continue;
                };
                if !visible_nodes.contains(from_u) {
                    continue;
                }
                let dest_u = via.filter(|id| visible_nodes.contains(id)).unwrap_or(cur_u);
                f_nodes.insert(from_u.to_owned());
                f_methods.insert(from.to_owned());
                if visible_nodes.contains(dest_u) {
                    f_nodes.insert(dest_u.to_owned());
                    if from_u != dest_u {
                        f_edges.insert((from_u.to_owned(), dest_u.to_owned()));
                    }
                    if via.is_some() && dest_u != cur_u {
                        f_edges.insert((cur_u.to_owned(), dest_u.to_owned()));
                    }
                }
                if seen_up.insert(from.to_owned()) {
                    q_up.push_back(from.to_owned());
                }
            }
        }

        // Also include matching contract method IDs for any reached impl methods
        let reached_methods: Vec<String> = f_methods.iter().cloned().collect();
        for mid in reached_methods {
            if let Some((owner, name)) = mid.rsplit_once('#') {
                if let Some(u) = units.get(owner) {
                    for b in bindings(u) {
                        if let Some(c) = b["unitId"]
                            .as_str()
                            .filter(|id| visible_nodes.contains(id) && units.get(id).is_some_and(|cu| is_contract(cu)))
                        {
                            if let Some(ck) = b["methods"][name].as_str() {
                                f_nodes.insert(c.to_owned());
                                f_methods.insert(format!("{c}#{ck}"));
                                f_edges.insert((owner.to_owned(), c.to_owned()));
                            }
                        }
                    }
                }
            }
        }

        let edges_arr: Vec<[String; 2]> = f_edges.into_iter().map(|(a, b)| [a, b]).collect();
        focus.insert(
            seed,
            json!({"nodes": f_nodes, "methods": f_methods, "edges": edges_arr}),
        );
    }
    Value::Object(focus)
}

fn bindings(u: &Value) -> &[Value] {
    list(&u["signals"], "serviceContracts")
}
fn is_contract(u: &Value) -> bool {
    u["stack"] == "java" && u["signals"]["interface"] == true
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
                "onChain":visible.contains(format!("{unit}#{name}").as_str()),"active":resolved.get(unit).copied()==Some(name),"helper":!is_contract(u) && m["helper"]==true})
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
    let mut n = json!({"id":unit,"kind":"unit","unitKind":if is_contract(u){json!("contract")}else{u["kind"].clone()},"label":label,"fqn":u["fqn"],"file":u["file"],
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
    data: &Value,
    units: &HashMap<&str, &Value>,
    features: &[&Value],
    module: bool,
    target: Option<(&str, Option<&str>)>,
) -> Option<Value> {
    use std::collections::BTreeSet;
    let (uid, key) = match target {
        Some(t) => t,
        None => (features.first()?["anchorUnitId"].as_str()?, None),
    };
    let mut resolved = HashMap::new();
    if let Some(k) = key {
        resolved.insert(uid, k);
    }
    let declared: HashMap<_, _> = list(data, "methodEdges")
        .iter()
        .filter_map(|e| {
            Some((
                (e["from"].as_str()?, e["to"].as_str()?),
                e["declaredContractId"].as_str()?,
            ))
        })
        .collect();
    let mut nodes = BTreeSet::from([uid]);
    let mut methods = BTreeSet::new();
    let mut pairs = BTreeSet::new();
    let mut focus = json!({});
    let mut entries = Vec::new();
    let mut related = BTreeSet::new();
    for f in features {
        let mut path = BTreeSet::new();
        let mut ids: BTreeSet<_> = list(f, "unitIds")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let mut mids: BTreeSet<_> = list(f, "methodIds")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        for edge in list(f, "resourceEdges") {
            path.insert((edge[0].as_str()?, edge[1].as_str()?, "code"));
        }
        for edge in list(f, "callEdges") {
            let (from, to) = (edge[0].as_str()?, edge[1].as_str()?);
            let (a, _) = from.rsplit_once('#')?;
            let (b, _) = to.rsplit_once('#')?;
            // Only project a declared dependency if the receiver was an interface.
            let via = declared
                .get(&(from, to))
                .copied()
                .filter(|id| units.get(id).is_some_and(|u| is_contract(u)));
            let dest = via.unwrap_or(b);
            if a != dest {
                path.insert((a, dest, "code"));
            }
            ids.insert(dest);
        }
        for &owner in &ids {
            if let Some(unit) = units.get(owner) {
                for binding in bindings(unit) {
                    if let Some(c) = binding["unitId"]
                        .as_str()
                        .filter(|id| units.contains_key(id))
                    {
                        nodes.insert(c);
                        pairs.insert((owner, c, "implements"));
                    }
                }
            }
        }
        for mid in list(f, "methodIds").iter().filter_map(Value::as_str) {
            let (owner, name) = mid.rsplit_once('#')?;
            for b in bindings(units.get(owner)?) {
                let Some(c) = b["unitId"]
                    .as_str()
                    .filter(|id| units.get(id).is_some_and(|u| is_contract(u)))
                else {
                    continue;
                };
                if let Some(k) = b["methods"][name].as_str() {
                    ids.insert(c);
                    path.insert((owner, c, "implements"));
                    mids.insert(format!("{c}#{k}"));
                }
            }
        }
        if module {
            let edges: BTreeSet<_> = path.iter().map(|(a, b, _)| (*a, *b)).collect();
            focus[f["id"].as_str()?] = json!({"nodes":ids,"methods":mids,"edges":edges});
        } else {
            for e in list(f, "entries") {
                if !entries.contains(&e) {
                    entries.push(e);
                }
            }
            related.extend(list(f, "sourceChainIds").iter().filter_map(Value::as_str));
        }
        nodes.extend(ids);
        methods.extend(mids);
        pairs.extend(path);
    }
    // Unresolved injection is evidence of a caller of the contract only.
    if is_contract(units.get(uid)?) {
        for (&id, u) in units {
            if bindings(u).iter().any(|b| {
                b["unitId"] == uid
                    && key.is_none_or(|m| {
                        b["methods"]
                            .as_object()
                            .is_some_and(|map| map.values().any(|v| v == m))
                    })
            }) {
                nodes.insert(id);
                pairs.insert((id, uid, "implements"));
            }
        }
        for edge in list(data, "methodEdges") {
            let Some((owner, m)) = edge["to"].as_str().and_then(|s| s.rsplit_once('#')) else {
                continue;
            };
            if owner != uid || key.is_some_and(|k| k != m) {
                continue;
            }
            let from = edge["from"].as_str()?;
            let (caller, _) = from.rsplit_once('#')?;
            nodes.insert(caller);
            methods.insert(from.to_owned());
            pairs.insert((caller, uid, "code"));
        }
    }
    let up = pairs
        .iter()
        .filter_map(|&(a, b, _)| (b == uid).then_some(a))
        .collect();
    let visible = methods.iter().map(String::as_str).collect();
    let node = |u: &Value| {
        let mut node = make_node(u, uid, &resolved, &up, &visible);
        if let [feature] = features {
            if let Some(rows) = node["siblings"].as_array_mut() {
                for m in rows.iter_mut() {
                    let id = format!(
                        "{}#{}",
                        u["id"].as_str().unwrap_or_default(),
                        m["name"].as_str().unwrap_or_default()
                    );
                    if let Some(r) = feature["methodResponsibilities"].get(&id) {
                        m["responsibility"] = r.clone();
                        m["helper"] = json!(r["role"] == "helper");
                    }
                }
                rows.sort_by_key(|m| m["helper"] == true);
                for (order, m) in rows.iter_mut().enumerate() {
                    m["order"] = json!(order);
                }
                if let Some(active) = rows.iter().find(|m| m["active"] == true).cloned() {
                    node["method"] = active;
                }
            }
        }
        node
    };
    let boxes: Vec<_> = nodes
        .iter()
        .filter_map(|id| units.get(id))
        .map(|u| node(u))
        .collect();
    let edges:Vec<_>=pairs.iter().map(|&(a,b,kind)|json!({"from":a,"to":b,"kind":kind,
        "via":if kind=="implements" {"implements"} else if units.get(b).is_some_and(|u|is_contract(u)) {"declared"} else {"call"},
        "direction":if b==uid {"in"} else {"out"}})).collect();
    let related: Vec<_> = related
        .iter()
        .map(|id| json!({"id":id,"core":true}))
        .collect();
    let mut view = json!({"center":node(units.get(uid)?),"nodes":boxes,"edges":edges,"groups":[],"tables":[],"entries":entries,"relatedChains":related});
    if module {
        view["featureFocus"] = focus;
    } else {
        let visible_nodes: HashSet<&str> = boxes
            .iter()
            .filter_map(|n| n["id"].as_str())
            .collect();
        view["featureFocus"] = build_method_focus(data, units, uid, &visible_nodes);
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

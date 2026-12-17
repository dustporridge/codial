//! Method-centred Spring projections. Walk each direction independently:
//! walking back down from a caller would add unrelated sibling calls.
use super::*;
use std::collections::BTreeSet;

type Adj<'a> = HashMap<&'a str, BTreeSet<&'a str>>;

fn walk<'a>(start: &'a str, graph: &Adj<'a>, stops: &HashSet<&str>) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    let mut stack = vec![start];
    while let Some(id) = stack.pop() {
        if seen.insert(id) && (id == start || !stops.contains(id)) {
            stack.extend(graph.get(id).into_iter().flatten().copied());
        }
    }
    seen
}

pub(super) fn features<'a>(
    data: &'a Value,
    units: &HashMap<&'a str, &'a Value>,
    links: &HashMap<&str, Vec<&str>>,
) -> BTreeMap<String, Value> {
    let mut methods = HashMap::new();
    for (&uid, &u) in units {
        if u["stack"] != "java" {
            continue;
        }
        for m in items(u, "methods") {
            let key = method_key(m);
            if !key.is_empty() {
                methods.insert(format!("{uid}#{key}"), (uid, u, m));
            }
        }
    }
    let anchors: HashSet<&str> = methods
        .iter()
        .filter_map(|(id, (_, u, m))| {
            let role = &u["methodRoles"][method_key(m)]["layer"];
            let layer = role.as_str().unwrap_or(text(&u["role"], "layer"));
            (layer == "function"
                && u["signals"]["interface"] != true
                && (m["helper"] != true || role == "function"))
                .then_some(id.as_str())
        })
        .collect();
    let mut forward = Adj::new();
    let mut reverse = Adj::new();
    for edge in items(data, "methodEdges").iter().chain(
        items(data, "chains")
            .iter()
            .flat_map(|c| items(c, "methodEdges")),
    ) {
        let (a, b) = (text(edge, "from"), text(edge, "to"));
        if let (Some((_, x, _)), Some((_, y, _))) = (methods.get(a), methods.get(b)) {
            if x["projectId"] == y["projectId"] {
                forward.entry(a).or_default().insert(b);
                reverse.entry(b).or_default().insert(a);
            }
        }
    }
    let mut sources = HashMap::<String, Vec<&Value>>::new();
    for chain in items(data, "chains")
        .iter()
        .filter(|c| c["stack"] == "java")
    {
        let trigger = &chain["trigger"];
        let key = chain["entryMethod"]["id"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| {
                format!(
                    "{}#{}",
                    text(trigger, "ownerUnitId"),
                    text(trigger, "handler")
                )
            });
        sources.entry(key).or_default().push(chain);
    }
    // A handler that directly uses a repository has no service anchor.
    let fallback: HashSet<_> = sources
        .keys()
        .map(String::as_str)
        .filter(|key| methods.contains_key(*key) && !anchors.contains(*key))
        .filter(|key| {
            walk(key, &forward, &anchors)
                .iter()
                .all(|m| !anchors.contains(m))
        })
        .collect();
    let mut result = BTreeMap::new();
    let empty = HashSet::new();
    for &anchor in anchors.iter().chain(&fallback) {
        let (uid, u, m) = methods[anchor];
        let key = method_key(m);
        let up = walk(anchor, &reverse, &empty);
        let down = walk(anchor, &forward, &empty);
        let direct = walk(anchor, &forward, &anchors);
        let origins = walk(anchor, &reverse, &anchors);
        let mut ids = BTreeSet::new();
        let mut edges = BTreeSet::new();
        let mut owned = BTreeSet::new();
        let mut resource_edges = BTreeSet::new();
        let id = format!("fc:{anchor}");
        let mut row = json!({"id":id,"anchorUnitId":uid,"anchorMethod":key,"anchorFile":u["file"],
            "anchorKind":if fallback.contains(anchor) {"entry"} else {"function"},"projectId":u["projectId"],"stack":"java",
            "label":format!("{}.{key}",text(u,"symbol")),"sourceChainIds":[],"entries":[],
            "foundations":[],"exitPointIds":[],"directExitPointIds":[],"requests":[],"tables":[],"directTables":[],
            "dataUnits":[],"supportUnits":[],"helperMethodIds":[],"calledChainIds":[]});
        for &mid in up.union(&down) {
            let (unit, owner, method) = methods[mid];
            ids.insert(unit);
            for &to in forward.get(mid).into_iter().flatten() {
                if (down.contains(mid) && down.contains(to))
                    || (up.contains(mid) && up.contains(to))
                {
                    edges.insert((mid, to));
                }
            }
            for chain in sources.get(mid).into_iter().flatten() {
                if !up.contains(mid) {
                    continue;
                }
                add(&mut row, "sourceChainIds", chain["id"].clone());
                let mut entry = chain["trigger"].clone();
                if !origins.contains(mid) {
                    entry["indirect"] = json!(true);
                } else {
                    owned.insert(unit);
                }
                add(&mut row, "entries", entry);
            }
            if !down.contains(mid) {
                continue;
            }
            let local = direct.contains(mid) && (mid == anchor || !anchors.contains(mid));
            if local {
                owned.insert(unit);
            } else if direct.contains(mid) {
                add(&mut row, "calledChainIds", json!(format!("fc:{mid}")));
            }
            if method["helper"] == true {
                add(&mut row, "helperMethodIds", json!(mid));
            }
            if owner["role"]["layer"] == "foundation" {
                add(&mut row, "foundations", tag(owner));
            }
            if owner["role"]["category"] == "support" {
                add(&mut row, "supportUnits", tag(owner));
            }
            for dest in items(&owner["signals"]["foundationCalls"], method_key(method))
                .iter()
                .filter_map(Value::as_str)
            {
                if let Some(resource) = units.get(dest) {
                    ids.insert(dest);
                    if local {
                        owned.insert(dest);
                    }
                    resource_edges.insert((unit, dest));
                    add(&mut row, "foundations", tag(resource));
                }
            }
            for point in items(owner, "exitPoints")
                .iter()
                .filter(|p| p["method"] == method_key(method))
            {
                add(&mut row, "exitPointIds", point["id"].clone());
                if local {
                    add(&mut row, "directExitPointIds", point["id"].clone());
                }
                if let Some(target) = point["target"].as_str() {
                    match text(point, "kind") {
                        "table" => {
                            let table = json!(target.rsplit('.').next());
                            add(&mut row, "tables", table.clone());
                            if local {
                                add(&mut row, "directTables", table);
                            }
                        }
                        "http" => add(
                            &mut row,
                            "requests",
                            json!({"method":point["operation"],"path":target}),
                        ),
                        _ => (),
                    }
                }
            }
        }
        for unit in &ids {
            for target in links.get(unit).into_iter().flatten() {
                if let Some(other) = units.get(target) {
                    if other["role"]["category"] == "data" {
                        add(&mut row, "dataUnits", tag(other));
                    }
                }
            }
        }
        row["unitIds"] = json!(ids);
        row["ownedUnitIds"] = json!(owned);
        row["methodIds"] = json!(up.union(&down).collect::<Vec<_>>());
        row["callEdges"] = json!(edges);
        if !resource_edges.is_empty() {
            row["resourceEdges"] = json!(resource_edges);
        }
        result.insert(id, row);
    }
    result
}

// Only collapse action suffixes when the project supplies independent evidence.
pub(super) fn module<'a>(
    fc: &Value,
    u: &Value,
    base: &'a str,
    roots: &HashSet<(&str, &str)>,
) -> (&'a str, &'static str) {
    if fc["stack"] == "java" {
        for suffix in [
            "Query", "Export", "Import", "Read", "Write", "Command", "Cancel", "Create",
        ] {
            if let Some(root) = base.strip_suffix(suffix).filter(|r| !r.is_empty()) {
                let matches = |s: &str| s.eq_ignore_ascii_case(root);
                if roots.contains(&(text(fc, "projectId"), root))
                    || text(u, "fqn").split('.').any(matches)
                    || items(fc, "entries")
                        .iter()
                        .filter(|e| e["indirect"] != true)
                        .any(|e| text(e, "path").split('/').any(matches))
                    || items(fc, "directTables").iter().any(|t| {
                        t.as_str()
                            .is_some_and(|s| matches(s) || s.strip_suffix('s').is_some_and(matches))
                    })
                {
                    return (root, "业务名称与同工程核心类、包路径、入口或直接访问表相符");
                }
            }
        }
    }
    (base, "按核心类或入口名称归纳")
}

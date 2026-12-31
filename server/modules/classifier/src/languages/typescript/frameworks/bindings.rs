//! Component responsibility follows calls. Reuse and ownership follow renders.
//! Neither a module import nor mounting a business child transfers its effects.
use crate::analysis::graph::{Graph, Position};
use crate::model::{CodeUnit, ComponentInfo, ExitKind};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

type Reasons = BTreeSet<&'static str>;

fn effects(graph: &Graph, units: &mut [CodeUnit]) -> HashMap<Position, Reasons> {
    let mut callers = HashMap::<Position, Vec<Position>>::new();
    for (&start, ends) in &graph.edges {
        if units[start.0].signals.frontend.is_none() {
            continue;
        }
        for &end in ends {
            // The target of a template, JSX or route edge has no method.
            if end.1.is_some() {
                callers.entry(end).or_default().push(start);
            }
        }
    }
    let mut pending = VecDeque::new();
    for (i, u) in units.iter_mut().enumerate() {
        let Some(f) = &u.signals.frontend else {
            continue;
        };
        u.exit_points.retain(|p| p.kind != ExitKind::Http);
        for p in &u.exit_points {
            if p.kind == ExitKind::Storage {
                pending.push_back((
                    (
                        i,
                        u.methods
                            .iter()
                            .position(|m| Some(&m.name) == p.method.as_ref()),
                    ),
                    "storage",
                ));
            }
        }
        // Requests through imported clients can appear or disappear when
        // only the exporting file changes. Rebuild from local sites each time.
        if !f.requests.is_empty() {
            u.requests.clear();
            for m in &mut u.methods {
                m.requests.clear();
            }
            let mut active = false;
            for (site, r) in f.requests.iter().enumerate() {
                if r.binding.is_some() && !graph.client_matches.contains_key(&(i, site)) {
                    continue;
                }
                active = true;
                let method = u.methods.iter().position(|m| m.name == r.method);
                pending.push_back(((i, method), "request"));
                let base = graph
                    .client_matches
                    .get(&(i, site))
                    .and_then(Option::as_ref)
                    .or_else(|| r.client.as_ref().and_then(|key| f.client_bases.get(key)));
                let mut request = r.endpoint.clone();
                let mut raw = None;
                if let (Some(base), Some(req)) = (base, &mut request) {
                    if !base.is_empty() && !req.path.starts_with("//") && !req.path.contains("://")
                    {
                        raw = Some(req.path.clone());
                        req.path = format!(
                            "{}/{}",
                            base.trim_end_matches('/'),
                            req.path.trim_start_matches('/')
                        );
                    }
                }
                let mut point = crate::analysis::exits::point(
                    ExitKind::Http,
                    "request",
                    &r.method,
                    &r.operation,
                    request.as_ref().map(|e| e.path.as_str()),
                    r.line,
                );
                point.raw_target = raw;
                u.exit_points.push(point);
                let Some(endpoint) = &request else {
                    continue;
                };
                if let Some(index) = method {
                    let requests = &mut u.methods[index].requests;
                    if !requests.contains(endpoint) {
                        requests.push(endpoint.clone());
                    }
                }
                if !u.requests.contains(endpoint) {
                    u.requests.push(endpoint.clone());
                }
            }
            if f.http_clients.is_empty() && matches!(u.kind.as_str(), "api" | "support") {
                u.kind = if active { "api" } else { "support" }.into();
            }
        }
        for name in &f.navigation {
            pending.push_back((
                (i, u.methods.iter().position(|m| m.name == *name)),
                "navigation",
            ));
        }
        if u.kind == "store" {
            for (m, method) in u.methods.iter().enumerate() {
                if f.store_actions.contains(&method.name) {
                    pending.push_back(((i, Some(m)), "store-action"));
                }
            }
        }
    }
    for &pos in &graph.writes {
        pending.push_back((pos, "store-write"));
    }
    let mut reached = HashMap::<Position, Reasons>::new();
    while let Some((pos, reason)) = pending.pop_front() {
        if !reached.entry(pos).or_default().insert(reason) {
            continue;
        }
        for &caller in callers.get(&pos).into_iter().flatten() {
            let via = if caller.0 == pos.0 {
                reason
            } else {
                match reason {
                    "request" => "api-call",
                    "store-action" | "store-write" => reason,
                    _ => "indirect",
                }
            };
            pending.push_back((caller, via));
        }
    }
    reached
}

// One visit per distinct (root component, rendered component) pair. Aliased
// routes to the same page count once. Ownership stops at the next core.
fn descendants(
    graph: &Graph,
    roots: &HashSet<usize>,
    include_boundary: bool,
) -> HashMap<usize, BTreeSet<usize>> {
    let mut result = HashMap::<usize, BTreeSet<usize>>::new();
    let mut queue: VecDeque<_> = roots.iter().map(|&r| (r, r)).collect();
    while let Some((root, parent)) = queue.pop_front() {
        for render in graph.renders.get(&parent).into_iter().flatten() {
            let child = render.target;
            if child == root || (!include_boundary && roots.contains(&child)) {
                continue;
            }
            if result.entry(child).or_default().insert(root) && !roots.contains(&child) {
                queue.push_back((root, child));
            }
        }
    }
    result
}

pub(crate) fn classify(graph: &Graph, units: &mut [CodeUnit]) {
    if !units.iter().any(|u| u.signals.frontend.is_some()) {
        return;
    }
    let mut pages: HashSet<_> = graph.pages.values().copied().collect();
    for (i, u) in units.iter().enumerate() {
        if u.signals
            .annotations
            .iter()
            .any(|a| a == "file-route-page")
        {
            pages.insert(i);
        }
    }
    let mut core = pages.clone();
    let mut reasons = HashMap::<usize, Reasons>::new();
    for ((i, _), why) in effects(graph, units) {
        if units[i]
            .signals
            .frontend
            .as_ref()
            .is_some_and(|f| f.component)
        {
            core.insert(i);
            reasons.entry(i).or_default().extend(why);
        }
    }
    let mut parents = HashMap::<usize, Vec<usize>>::new();
    for (&parent, children) in &graph.renders {
        for r in children {
            parents.entry(r.target).or_default().push(parent);
        }
    }
    // A passive wrapper remains support. Require two different core regions
    // plus coordination (data + events), or a route outlet hosting the regions.
    let mut pending: VecDeque<_> = core.iter().copied().collect();
    let mut contains_core = HashSet::new();
    while let Some(child) = pending.pop_front() {
        for &i in parents.get(&child).into_iter().flatten() {
            if contains_core.insert(i) {
                pending.push_back(i);
            }
            if core.contains(&i) {
                continue;
            }
            let Some(f) = &units[i].signals.frontend else {
                continue;
            };
            let children = &graph.renders[&i];
            let mut distinct = HashSet::new();
            let (mut bound, mut event) = (false, false);
            for r in children.iter().filter(|r| core.contains(&r.target)) {
                distinct.insert(r.target);
                bound |= r.bound;
                event |= r.event;
            }
            if f.component && distinct.len() >= 2 && (f.outlet || (bound && event)) {
                core.insert(i);
                reasons.entry(i).or_default().insert("coordination");
                pending.push_back(i);
            }
        }
    }
    let mut reuse = descendants(graph, &pages, false);
    let owners = descendants(graph, &core, true);
    for &i in &pages {
        reuse.entry(i).or_default().insert(i);
    }
    let ids: Vec<_> = units.iter().map(|u| u.id.clone()).collect();
    let collect = |indices: Option<&BTreeSet<usize>>| {
        let mut result: Vec<_> = indices
            .into_iter()
            .flatten()
            .map(|&i| ids[i].clone())
            .collect();
        result.sort();
        result
    };
    let mut hosts_outlet: HashSet<usize> = units
        .iter()
        .enumerate()
        .filter(|(_, u)| u.signals.frontend.as_ref().is_some_and(|f| f.outlet))
        .map(|(i, _)| i)
        .collect();
    let mut outlet_queue: VecDeque<usize> = hosts_outlet.iter().copied().collect();
    while let Some(child) = outlet_queue.pop_front() {
        for &parent in parents.get(&child).into_iter().flatten() {
            if hosts_outlet.insert(parent) {
                outlet_queue.push_back(parent);
            }
        }
    }
    for (i, u) in units.iter_mut().enumerate() {
        let Some(f) = u.signals.frontend.as_ref().filter(|f| f.component) else {
            continue;
        };
        let mut why = reasons.remove(&i).unwrap_or_default();
        let page_unit_ids = collect(reuse.get(&i));
        let owner_unit_ids = collect(owners.get(&i));
        let shared = page_unit_ids.len() > 1;
        let has_api_effect = why.contains("request") || why.contains("api-call");
        let kind = if pages.contains(&i) && !(hosts_outlet.contains(&i) && !has_api_effect) {
            why.insert("route");
            "route-view"
        } else if why.contains("coordination") {
            "coordinator"
        } else if hosts_outlet.contains(&i) && !has_api_effect {
            why.insert("outlet");
            "layout"
        } else if core.contains(&i) {
            "business-component"
        } else if f.unresolved || contains_core.contains(&i) {
            "component"
        } else if shared {
            "shared-ui"
        } else if !f.contracts.is_empty() || parents.contains_key(&i) {
            "presentation"
        } else {
            "component"
        };
        if shared {
            why.insert("multi-page");
        }
        if !owner_unit_ids.is_empty() {
            why.insert("rendered");
        }
        if f.unresolved {
            why.insert("unresolved");
        }
        u.signals.component = Some(ComponentInfo {
            evidence: why.into_iter().map(str::to_owned).collect(),
            owner_unit_ids,
            page_unit_ids,
            review: f.unresolved,
        });
        u.kind = kind.into();
    }
}

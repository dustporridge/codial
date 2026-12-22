use codial_domain::analysis::*;
use std::collections::{HashMap, HashSet, VecDeque};

pub(crate) type Position = (usize, Option<usize>);
type Edges = HashMap<Position, Vec<Position>>;

fn name(unit: &CodeUnit, method: &str) -> String {
    format!("{}#{method}", unit.id)
}
fn reference(unit: &CodeUnit, m: usize) -> MethodRef {
    let method = &unit.methods[m];
    MethodRef {
        id: name(unit, method.key()),
        unit_id: unit.id.clone(),
        name: method.key().into(),
        active: true,
    }
}
fn method_edge(u: &[CodeUnit], (a, i): Position, (b, j): Position) -> Option<MethodEdge> {
    Some(MethodEdge {
        declared_contract_id: None,
        from: name(&u[a], u[a].methods[i?].key()),
        to: name(&u[b], u[b].methods[j?].key()),
        confidence: 1.0,
        via: "resolved".into(),
    })
}
pub(crate) mod chains;
pub(crate) mod exits;
pub(crate) mod resolve;
pub(crate) mod trace;

#[derive(Clone, Copy)]
pub(crate) struct Render {
    pub(crate) target: usize,
    pub(crate) bound: bool,
    pub(crate) event: bool,
}

type CallCandidates = (Vec<(usize, usize)>, &'static str);
pub(crate) struct Graph {
    pub(crate) edges: Edges,
    pub(crate) pages: HashMap<(usize, usize), usize>,
    pub(crate) renders: HashMap<usize, Vec<Render>>,
    pub(crate) writes: HashSet<Position>,
    pub(crate) resolved_calls: HashMap<(Position, usize), (usize, usize)>,
    pub(crate) candidate_calls: HashMap<(Position, usize), CallCandidates>,
    pub(crate) unresolved_reasons: HashMap<(Position, usize), &'static str>,
    pub(crate) client_matches: HashMap<(usize, usize), Option<String>>,
}
pub(crate) fn graph(
    units: &[CodeUnit],
    links: &mut Vec<Link>,
    method_edges: &mut Vec<MethodEdge>,
    index: Option<&mut ProjectIndex>,
) -> Graph {
    let resolver = crate::resolve::Resolver::new(units);
    let mut memo = index.map(|index| crate::pipeline::bindings::Memo::new(units, index));
    let mut edges = Edges::new();
    let mut pages = HashMap::new();
    let mut renders = HashMap::<usize, Vec<Render>>::new();
    let mut writes = HashSet::new();
    let mut resolved_calls = HashMap::new();
    let mut candidate_calls = HashMap::new();
    let mut unresolved_reasons = HashMap::new();
    let mut client_matches = HashMap::new();
    for (i, u) in units.iter().enumerate() {
        let mut seen = HashSet::new();
        let mut link = |j: usize, via: &str| {
            if i == j || !seen.insert(j) {
                return;
            }
            links.push(Link {
                from: u.id.clone(),
                to: units[j].id.clone(),
                kind: "code".into(),
                via: via.into(),
                confidence: if via == "symbol" { 0.6 } else { 1.0 },
            });
        };
        if crate::registry::is_web(&u.stack) {
            for (r, route) in u.routes.iter().enumerate() {
                if let Some(j) = resolver.page(u, route) {
                    pages.insert((i, r), j);
                    link(j, "route");
                    if let Some(m) = u.methods.iter().position(|m| m.name == route.path) {
                        edges.entry((i, Some(m))).or_default().push((j, None));
                    }
                }
            }
            if let Some(f) = &u.signals.frontend {
                for (site, r) in f.requests.iter().enumerate() {
                    let Some(binding) = &r.binding else { continue };
                    let Some(import) = u.signals.imports.iter().find(|b| b.local == *binding)
                    else {
                        continue;
                    };
                    let Some(j) = resolver.module(u, &import.source) else {
                        continue;
                    };
                    let Some(provider) = units[j].signals.frontend.as_ref() else {
                        continue;
                    };
                    let export = if import.imported == "default" {
                        provider.default_export.as_deref().unwrap_or("default")
                    } else {
                        &import.imported
                    };
                    if provider.http_clients.iter().any(|c| c == export) {
                        client_matches
                            .insert((i, site), provider.client_bases.get(export).cloned());
                        link(j, "call");
                    }
                }
                for import in &u.signals.imports {
                    if u.signals.rendered.contains(&import.local) {
                        let Some(j) = resolver.component(u, &import.source, &import.imported)
                        else {
                            continue;
                        };
                        link(j, "render");
                        renders.entry(i).or_default().push(Render {
                            target: j,
                            bound: f.bound_children.contains(&import.local),
                            event: f.event_children.contains(&import.local),
                        });
                        edges.entry((i, None)).or_default().push((j, None));
                    }
                }
                for w in &f.writes {
                    if u.signals
                        .imports
                        .iter()
                        .find(|b| b.local == w.binding)
                        .and_then(|b| resolver.module(u, &b.source))
                        .is_some_and(|j| matches!(units[j].kind.as_str(), "store" | "state-store"))
                    {
                        writes.insert((i, u.methods.iter().position(|m| m.name == w.method)));
                    }
                }
            }
        } else {
            for sym in &u.referenced_symbols {
                if let Some(j) = resolver.symbol(u, sym) {
                    link(j, "symbol")
                }
            }
        }
        for (site, call) in u.signals.setup_calls.iter().enumerate() {
            match resolver.call_resolution(i, call) {
                crate::resolve::CallResolution::Resolved { unit, method } => {
                    let end = (unit, method);
                    if let Some(j) = method {
                        resolved_calls.insert(((i, None), site), (unit, j));
                    }
                    link(unit, "call");
                    edges.entry((i, None)).or_default().push(end);
                }
                crate::resolve::CallResolution::Candidate {
                    declared_unit,
                    candidates,
                    reason,
                } => {
                    if let Some(du) = declared_unit {
                        link(du, "call");
                    }
                    candidate_calls.insert(((i, None), site), (candidates, reason));
                }
                crate::resolve::CallResolution::Unresolved { reason } => {
                    unresolved_reasons.insert(((i, None), site), reason);
                }
            }
        }
        for (m, method) in u.methods.iter().enumerate() {
            let start = (i, Some(m));
            let mut targets = HashSet::new();
            for (site, call) in method.calls.iter().enumerate() {
                let compute = || resolver.method_call(i, &method.name, site, call);
                let resolution = match &mut memo {
                    Some(cache) => cache.resolve(i, m, site, call, compute),
                    None => compute(),
                };
                let end = match resolution {
                    crate::resolve::CallResolution::Resolved { unit, method } => (unit, method),
                    crate::resolve::CallResolution::Candidate {
                        declared_unit,
                        candidates,
                        reason,
                    } => {
                        if let Some(du) = declared_unit {
                            link(du, "call");
                            if reason == "multiple_implementations" && units[du].signals.interface {
                                if let Some(dm) =
                                    crate::resolve::method(&units[du], &call.target, call)
                                {
                                    let declared_end = (du, Some(dm));
                                    if start != declared_end && targets.insert(declared_end) {
                                        edges.entry(start).or_default().push(declared_end);
                                        if let Some(mut edge) =
                                            method_edge(units, start, declared_end)
                                        {
                                            edge.via = "declared".into();
                                            edge.declared_contract_id = Some(units[du].id.clone());
                                            method_edges.push(edge);
                                        }
                                    }
                                }
                            }
                        }
                        candidate_calls.insert((start, site), (candidates, reason));
                        continue;
                    }
                    crate::resolve::CallResolution::Unresolved { reason } => {
                        unresolved_reasons.insert((start, site), reason);
                        continue;
                    }
                };
                if let Some(j) = end.1 {
                    resolved_calls.insert((start, site), (end.0, j));
                }
                if start == end || !targets.insert(end) {
                    continue;
                }
                if crate::registry::language(&u.stack).is_some_and(|d| d.link_calls()) {
                    link(end.0, "call");
                }
                edges.entry(start).or_default().push(end);
                if let Some(mut edge) = method_edge(units, start, end) {
                    if !call.local {
                        edge.declared_contract_id = call
                            .receiver
                            .as_deref()
                            .and_then(|ty| {
                                crate::registry::language(&u.stack)?.contract(&resolver, u, ty)
                            })
                            .filter(|&ty| units[ty].signals.interface)
                            .map(|ty| units[ty].id.clone());
                    }
                    method_edges.push(edge)
                }
            }
        }
        if crate::registry::is_web(&u.stack) {
            for import in u.signals.imports.iter().chain(&u.signals.reexports) {
                if let Some(j) = resolver.module(u, &import.source) {
                    link(j, "import")
                }
            }
        }
    }
    Graph {
        edges,
        pages,
        renders,
        writes,
        client_matches,
        resolved_calls,
        candidate_calls,
        unresolved_reasons,
    }
}
pub(crate) fn annotate_sites(graph: &Graph, units: &mut [CodeUnit]) {
    // Keep individual sites even when recursive or collapsed into one graph edge.
    let targets: Vec<Vec<_>> = units
        .iter()
        .map(|u| u.methods.iter().map(|m| name(u, m.key())).collect())
        .collect();
    for (i, u) in units.iter_mut().enumerate() {
        let annotate = |owner: Option<usize>, calls: &mut [Call]| {
            for (site, call) in calls.iter_mut().enumerate() {
                let key = ((i, owner), site);
                if let Some(&(unit, method)) = graph.resolved_calls.get(&key) {
                    call.resolved_method_id = Some(targets[unit][method].clone());
                    call.resolution = Some("resolved".into());
                    call.candidates.clear();
                    call.reason = None;
                } else if let Some((cands, reason)) = graph.candidate_calls.get(&key) {
                    let mut ids: Vec<String> = cands
                        .iter()
                        .map(|&(unit, method)| targets[unit][method].clone())
                        .collect();
                    ids.sort();
                    ids.dedup();
                    call.resolved_method_id = None;
                    call.resolution = Some("candidate".into());
                    call.candidates = ids;
                    call.reason = Some((*reason).into());
                } else {
                    call.resolved_method_id = None;
                    call.resolution = Some("unresolved".into());
                    call.candidates.clear();
                    call.reason = graph.unresolved_reasons.get(&key).map(|r| (*r).to_string());
                }
            }
        };
        annotate(None, &mut u.signals.setup_calls);
        for (m, method) in u.methods.iter_mut().enumerate() {
            annotate(Some(m), &mut method.calls);
        }
    }
}

use codial_domain::analysis::*;
use std::collections::{HashMap, HashSet, VecDeque};

type Position = (usize, Option<usize>);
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
mod chains;
mod frontend;
mod python;
mod spring;
mod trace;

#[derive(Clone, Copy)]
struct Render {
    target: usize,
    bound: bool,
    event: bool,
}

struct Graph {
    edges: Edges,
    pages: HashMap<(usize, usize), usize>,
    renders: HashMap<usize, Vec<Render>>,
    writes: HashSet<Position>,
    resolved_calls: HashMap<(Position, usize), (usize, usize)>,
    candidate_calls: HashMap<(Position, usize), (Vec<(usize, usize)>, &'static str)>,
    unresolved_reasons: HashMap<(Position, usize), &'static str>,
    client_matches: HashMap<(usize, usize), Option<String>>,
}
fn graph(units: &[CodeUnit], links: &mut Vec<Link>, method_edges: &mut Vec<MethodEdge>) -> Graph {
    let resolver = crate::resolve::Resolver::new(units);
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
        if matches!(u.stack.as_str(), "vue" | "react") {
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
                        .is_some_and(|j| units[j].kind == "store")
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
                let end = match resolver.method_call(i, &method.name, site, call) {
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
                if u.signals.frontend.is_some() || u.stack == "python" {
                    link(end.0, "call");
                }
                edges.entry(start).or_default().push(end);
                if let Some(mut edge) = method_edge(units, start, end) {
                    if u.stack == "java" && !call.local {
                        edge.declared_contract_id = call
                            .receiver
                            .as_deref()
                            .and_then(|ty| resolver.java_type(u, ty))
                            .filter(|&ty| units[ty].signals.interface)
                            .map(|ty| units[ty].id.clone());
                    }
                    method_edges.push(edge)
                }
            }
        }
        if matches!(u.stack.as_str(), "vue" | "react") {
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
pub fn connect(result: &mut Analysis, overrides: &HashMap<String, Layer>, infer: bool) {
    if infer {
        spring::bind_generic_crud(&mut result.units);
    }
    spring::bind_java_relations(&mut result.units);
    let graph = graph(&result.units, &mut result.links, &mut result.method_edges);
    if infer {
        annotate_sites(&graph, &mut result.units);
        python::classify(&graph, &mut result.units, &mut result.links);
        graph.classify_functions(&mut result.units);
        frontend::classify(&graph, &mut result.units);
        for unit in &mut result.units {
            crate::exits::identify(unit);
        }
    }
    chains::project_chains(result, overrides, &graph);
}

fn annotate_sites(graph: &Graph, units: &mut [CodeUnit]) {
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

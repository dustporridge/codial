use crate::model::*;
use std::collections::{HashMap, HashSet};

pub(crate) type Position = (usize, Option<usize>);
pub(crate) type Edges = HashMap<Position, Vec<Position>>;

pub(crate) fn name(unit: &CodeUnit, method: &str) -> String {
    format!("{}#{method}", unit.id)
}
pub(crate) fn reference(unit: &CodeUnit, m: usize) -> MethodRef {
    let method = &unit.methods[m];
    MethodRef {
        id: name(unit, method.key()),
        unit_id: unit.id.clone(),
        name: method.key().into(),
        active: true,
    }
}
pub(crate) fn method_edge(
    u: &[CodeUnit],
    (a, i): Position,
    (b, j): Position,
) -> Option<MethodEdge> {
    Some(MethodEdge {
        declared_contract_id: None,
        from: name(&u[a], u[a].methods[i?].key()),
        to: name(&u[b], u[b].methods[j?].key()),
        confidence: 1.0,
        via: "resolved".into(),
    })
}
pub(crate) enum Relation {
    Symbol(usize),
    Page {
        route: usize,
        target: usize,
        handler: Option<usize>,
    },
    Client {
        site: usize,
        target: usize,
        base: Option<String>,
    },
    Render(Render),
    Write(Option<usize>),
}
pub(crate) mod resolve;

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
pub(crate) enum BindingSource<'a> {
    Scan(Option<&'a mut ProjectIndex>),
    Snapshot,
}

/// Only a review of the same immutable snapshot can replay call-site annotations.
/// Preserve duplicate sites. Ambiguous, missing or stale keys go through normal resolution.
#[derive(Default)]
struct ConfirmedTargets(HashMap<String, Option<(usize, usize)>>);
impl ConfirmedTargets {
    fn new(units: &[CodeUnit]) -> Self {
        let mut targets = Self::default();
        for (i, u) in units.iter().enumerate() {
            for (j, m) in u.methods.iter().enumerate() {
                targets
                    .0
                    .entry(name(u, m.key()))
                    .and_modify(|v| *v = None)
                    .or_insert(Some((i, j)));
            }
        }
        targets
    }
    fn lookup(&self, call: &Call) -> Option<resolve::CallResolution> {
        if call.resolution.as_deref() != Some("resolved") {
            return None;
        }
        let (unit, method) = (*self.0.get(call.resolved_method_id.as_ref()?)?)?;
        Some(resolve::CallResolution::Resolved {
            unit,
            method: Some(method),
        })
    }
}
pub(crate) fn graph(
    units: &[CodeUnit],
    links: &mut Vec<Link>,
    method_edges: &mut Vec<MethodEdge>,
    source: BindingSource,
) -> Graph {
    let resolver = crate::analysis::resolve::Resolver::new(units);
    let (index, confirmed) = match source {
        BindingSource::Scan(index) => (index, None),
        BindingSource::Snapshot => (None, Some(ConfirmedTargets::new(units))),
    };
    let replay = |call: &Call| confirmed.as_ref().and_then(|c| c.lookup(call));
    let mut memo = index.map(|index| crate::analysis::pipeline::bindings::Memo::new(units, index));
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
        let driver = crate::analysis::registry::language(&u.stack);
        if let Some(driver) = driver {
            driver.relations(&resolver, i, &mut |relation| match relation {
                Relation::Page {
                    route,
                    target,
                    handler,
                } => {
                    pages.insert((i, route), target);
                    link(target, "route");
                    if handler.is_some() {
                        edges.entry((i, handler)).or_default().push((target, None));
                    }
                }
                Relation::Client { site, target, base } => {
                    client_matches.insert((i, site), base);
                    link(target, "call");
                }
                Relation::Render(render) => {
                    link(render.target, "render");
                    edges
                        .entry((i, None))
                        .or_default()
                        .push((render.target, None));
                    renders.entry(i).or_default().push(render);
                }
                Relation::Write(method) => {
                    writes.insert((i, method));
                }
                Relation::Symbol(target) => link(target, "symbol"),
            });
        }
        for (site, call) in u.signals.setup_calls.iter().enumerate() {
            match replay(call).unwrap_or_else(|| resolver.call_resolution(i, call)) {
                crate::analysis::resolve::CallResolution::Resolved { unit, method } => {
                    let end = (unit, method);
                    if let Some(j) = method {
                        resolved_calls.insert(((i, None), site), (unit, j));
                    }
                    link(unit, "call");
                    edges.entry((i, None)).or_default().push(end);
                }
                crate::analysis::resolve::CallResolution::Candidate {
                    declared_unit,
                    candidates,
                    reason,
                } => {
                    if let Some(du) = declared_unit {
                        link(du, "call");
                    }
                    candidate_calls.insert(((i, None), site), (candidates, reason));
                }
                crate::analysis::resolve::CallResolution::Unresolved { reason } => {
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
                    None => replay(call).unwrap_or_else(compute),
                };
                let end = match resolution {
                    crate::analysis::resolve::CallResolution::Resolved { unit, method } => {
                        (unit, method)
                    }
                    crate::analysis::resolve::CallResolution::Candidate {
                        declared_unit,
                        candidates,
                        reason,
                    } => {
                        if let Some(du) = declared_unit {
                            link(du, "call");
                            if reason == "multiple_implementations" && units[du].signals.interface {
                                if let Some(dm) =
                                    crate::analysis::resolve::method(&units[du], &call.target, call)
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
                    crate::analysis::resolve::CallResolution::Unresolved { reason } => {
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
                if crate::analysis::registry::language(&u.stack).is_some_and(|d| d.link_calls()) {
                    link(end.0, "call");
                }
                edges.entry(start).or_default().push(end);
                if let Some(mut edge) = method_edge(units, start, end) {
                    if !call.local {
                        edge.declared_contract_id = call
                            .receiver
                            .as_deref()
                            .and_then(|ty| {
                                crate::analysis::registry::language(&u.stack)?
                                    .contract(&resolver, u, ty)
                            })
                            .filter(|&ty| units[ty].signals.interface)
                            .map(|ty| units[ty].id.clone());
                    }
                    method_edges.push(edge)
                }
            }
        }
        // Imports have lower precedence than concrete call links.
        if let Some(driver) = driver {
            driver.imports(&resolver, i, &mut |target| link(target, "import"));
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

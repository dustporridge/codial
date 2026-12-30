//! Project routes and reachable exits without changing the source graph.
mod trace;
use crate::{
    analysis::graph::{method_edge, reference, Graph, Position},
    model::*,
};
use std::collections::{HashMap, HashSet, VecDeque};
pub(crate) type Targets = VecDeque<(Position, Position)>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SupportTraversal {
    Ignore,
    Leaf,
    Follow,
}

/// Language-specific entry and traversal rules. Reachability and cycle handling stay here.
pub(crate) trait ChainPolicy: Sync {
    fn whole_unit(&self) -> bool {
        false
    }
    fn handler(&self, u: &CodeUnit, r: &Route) -> Option<usize> {
        u.methods.iter().position(|m| m.key() == r.handler)
    }
    fn kind(&self) -> &'static str {
        "http"
    }
    fn label(&self, r: &Route) -> String {
        format!("{} {}", r.method, r.path)
    }
    fn filter_targets(&self, _u: &CodeUnit, _units: &[CodeUnit], _next: &mut Targets) {}
    fn support(&self, _u: &CodeUnit) -> SupportTraversal {
        SupportTraversal::Ignore
    }
}
pub(crate) struct Direct;
impl ChainPolicy for Direct {}

impl Graph {
    fn outgoing(
        &self,
        units: &[CodeUnit],
        pos: Position,
        policy: &dyn ChainPolicy,
    ) -> VecDeque<(Position, Position)> {
        let (k, m) = pos;
        let u = &units[k];
        let pairs = |from| {
            self.edges
                .get(&from)
                .into_iter()
                .flatten()
                .map(move |&to| (from, to))
        };
        let mut next: VecDeque<_> = pairs(pos).collect();
        if policy.whole_unit() && m.is_none() {
            // A route initially selects the whole page. Keep the concrete
            // handler on each call so method navigation can find this chain.
            for n in 0..u.methods.len() {
                next.extend(pairs((k, Some(n))));
            }
        }
        if m.is_none() {
            policy.filter_targets(u, units, &mut next);
        }
        // A field/type reference is never evidence of invocation.
        next
    }
}
pub(crate) fn project_chains(
    units: &[CodeUnit],
    overrides: &HashMap<String, Layer>,
    graph: &Graph,
) -> (Vec<Entry>, Vec<Chain>) {
    let mut entries = Vec::new();
    let mut chains = Vec::new();
    let mut ids = HashSet::new();
    let layer = |(i, m): Position| crate::analysis::responsibility::layer(&units[i], m, overrides);
    for (i, unit) in units.iter().enumerate() {
        if unit.signals.scope == Some(SourceScope::Test) {
            continue;
        }
        let driver = crate::analysis::registry::language(&unit.stack);
        for (r, route) in unit.routes.iter().enumerate() {
            let policy =
                driver.map_or(&Direct as &dyn ChainPolicy, |d| d.chain_policy(unit, route));
            let handler = policy.handler(unit, route);
            let start = (i, handler);
            // Trigger registration survives review of the owning class.
            let chain_layer = |pos| {
                if pos == start {
                    Some(Layer::Entry)
                } else {
                    layer(pos)
                }
            };
            let kind = match route.method.as_str() {
                "GRPC" => "grpc",
                "STARTUP" => "startup",
                "EVENT" => "event",
                "SCRIPT" => "script",
                "SCHEDULE" => "scheduled",
                "MESSAGE" => "message",
                _ => policy.kind(),
            };
            let mut eid = format!(
                "{}:{kind}:{} {}",
                unit.project_id.0, route.method, route.path
            );
            if !ids.insert(eid.clone()) {
                eid = format!("{eid}@{}#{}", unit.id, route.handler);
                if !ids.insert(eid.clone()) {
                    continue;
                }
            }
            let label = policy.label(route);
            let entry = Entry {
                id: eid.clone(),
                project_id: unit.project_id.clone(),
                stack: unit.stack.clone(),
                kind: kind.into(),
                owner_unit_id: unit.id.clone(),
                label: label.clone(),
                route: route.clone(),
            };
            let mut layers: Vec<ChainNode> = Vec::new();
            let mut positions: HashMap<usize, usize> = HashMap::new();
            let mut queue = VecDeque::from([start]);
            let mut trace = trace::Trace::default();
            trace.visit(start);
            let mut visited = HashSet::from([start]);
            let mut method_edges = Vec::new();
            let mut support_unit_ids = Vec::new();
            let mut support_seen = HashSet::new();
            while let Some(pos @ (k, m)) = queue.pop_front() {
                let u = &units[k];
                let Some(current) = chain_layer(pos) else {
                    continue;
                };
                let index = *positions.entry(k).or_insert_with(|| {
                    layers.push(ChainNode {
                        unit_id: u.id.clone(),
                        layer: current,
                        file: u.file.clone(),
                        label: if u.symbol.is_empty() {
                            u.fqn.clone()
                        } else {
                            u.symbol.clone()
                        },
                        next: Vec::new(),
                        method: m.map(|n| reference(u, n)),
                        additional_methods: Vec::new(),
                    });
                    layers.len() - 1
                });
                if let Some(n) = m {
                    let key = u.methods[n].key();
                    if layers[index]
                        .method
                        .as_ref()
                        .is_some_and(|first| first.name != key)
                    {
                        layers[index].additional_methods.push(key.into());
                    }
                }
                let mut next: VecDeque<_> = if policy.whole_unit() && k == i {
                    graph
                        .pages
                        .get(&(i, r))
                        .map(|&j| (pos, (j, None)))
                        .into_iter()
                        .collect()
                } else {
                    graph.outgoing(units, pos, policy)
                };
                let mut through_support = HashSet::new();
                while let Some((from, end @ (j, _))) = next.pop_front() {
                    // A missing business role must not discard a concrete method call.
                    let through_code = end.1.is_some();
                    let support = policy.support(&units[j]);
                    if chain_layer(end).is_none()
                        && (support != SupportTraversal::Ignore || through_code)
                    {
                        trace.edge(from, end);
                        if let Some(edge) = method_edge(units, from, end) {
                            method_edges.push(edge);
                        }
                        if through_support.insert(end) {
                            if support_seen.insert(j) {
                                support_unit_ids.push(units[j].id.clone());
                            }
                            if through_code || support == SupportTraversal::Follow {
                                next.extend(graph.outgoing(units, end, policy));
                            }
                        }
                        continue;
                    }
                    if j != k
                        && end.1.is_none()
                        && !matches!(chain_layer(end), Some(Layer::Function | Layer::Foundation))
                    {
                        continue;
                    }
                    trace.edge(from, end);
                    if let Some(edge) = method_edge(units, from, end) {
                        method_edges.push(edge);
                    }
                    if j != k
                        && !layers[index].next.contains(&units[j].id)
                        && !positions.contains_key(&j)
                    {
                        layers[index].next.push(units[j].id.clone());
                    }
                    if visited.insert(end) {
                        queue.push_back(end);
                    }
                }
            }
            let exit_sources = trace.sources(units);
            chains.push(Chain {
                trigger_paths: if policy.whole_unit() {
                    trace.triggers(units, graph)
                } else {
                    vec![]
                },
                exit_point_ids: exit_sources.keys().cloned().collect(),
                exit_sources,
                id: format!("chain:{eid}"),
                project_id: unit.project_id.clone(),
                entry_id: eid,
                stack: unit.stack.clone(),
                label,
                path: route.path.clone(),
                method: route.method.clone(),
                trigger: entry.clone(),
                layers,
                support_unit_ids,
                entry_method: handler.map(|n| reference(unit, n)),
                method_edges,
            });
            entries.push(entry);
        }
    }
    (entries, chains)
}

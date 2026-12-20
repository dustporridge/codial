//! Project routes and reachable exits without changing the source graph.
use super::*;
impl Graph {
    fn outgoing(
        &self,
        units: &[CodeUnit],
        pos: Position,
        frontend: bool,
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
        if frontend && m.is_none() {
            // A route initially selects the whole page. Keep the concrete
            // handler on each call so method navigation can find this chain.
            for n in 0..u.methods.len() {
                next.extend(pairs((k, Some(n))));
            }
        }
        if u.stack == "vue" && m.is_none() {
            let actions: HashSet<_> = next
                .iter()
                .filter_map(|(_, (i, method))| {
                    (method.is_some() && units[*i].kind == "store").then_some(*i)
                })
                .collect();
            next.retain(|(_, (i, method))| method.is_some() || !actions.contains(i));
        }
        // A field/type reference is never evidence of invocation.
        next
    }
}
pub(crate) fn project_chains(
    result: &mut Analysis,
    overrides: &HashMap<String, Layer>,
    graph: &Graph,
) {
    let units = &result.units;
    let mut ids = HashSet::new();
    let layer = |(i, m): Position| {
        m.and_then(|m| {
            overrides
                .get(&name(&units[i], units[i].methods[m].key()))
                .copied()
        })
        .or_else(|| units[i].role.layer())
    };
    for (i, unit) in units.iter().enumerate() {
        let frontend = matches!(unit.stack.as_str(), "vue" | "react");
        for (r, route) in unit.routes.iter().enumerate() {
            let handler = if frontend {
                unit.methods.iter().position(|m| m.name == route.path)
            } else {
                unit.methods.iter().position(|m| m.key() == route.handler)
            };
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
                "SCRIPT" => "script",
                "SCHEDULE" => "scheduled",
                "MESSAGE" => "message",
                _ if frontend => "frontend-route",
                _ => "http",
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
            let label = if frontend {
                route.path.clone()
            } else {
                format!("{} {}", route.method, route.path)
            };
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
                let mut next: VecDeque<_> = if frontend && k == i {
                    graph
                        .pages
                        .get(&(i, r))
                        .map(|&j| (pos, (j, None)))
                        .into_iter()
                        .collect()
                } else {
                    graph.outgoing(units, pos, frontend)
                };
                let mut through_support = HashSet::new();
                while let Some((from, end @ (j, _))) = next.pop_front() {
                    // A missing business role must not discard a concrete method call.
                    let through_code = end.1.is_some();
                    let through_ui = frontend
                        && units[j].role == Role::Support
                        && units[j].signals.frontend.is_some();
                    if chain_layer(end).is_none() && (through_ui || through_code) {
                        trace.edge(from, end);
                        if let Some(edge) = method_edge(units, from, end) {
                            method_edges.push(edge);
                        }
                        if through_support.insert(end) {
                            if support_seen.insert(j) {
                                support_unit_ids.push(units[j].id.clone());
                            }
                            if through_code || units[j].kind != "shared-ui" {
                                next.extend(graph.outgoing(units, end, frontend));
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
            result.chains.push(Chain {
                trigger_paths: if frontend {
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
            result.entries.push(entry);
        }
    }
}

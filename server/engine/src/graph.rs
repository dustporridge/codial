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
        from: name(&u[a], u[a].methods[i?].key()),
        to: name(&u[b], u[b].methods[j?].key()),
        confidence: 1.0,
        via: "resolved".into(),
    })
}
pub fn identify_pages(units: &mut [CodeUnit]) {
    if !units
        .iter()
        .any(|u| matches!(u.stack.as_str(), "vue" | "react") && !u.routes.is_empty())
    {
        return;
    }
    let resolver = crate::resolve::Resolver::new(units);
    let pages: HashSet<_> = units
        .iter()
        .filter(|u| matches!(u.stack.as_str(), "vue" | "react"))
        .flat_map(|u| u.routes.iter().filter_map(|r| resolver.page(u, r)))
        .collect();
    for i in pages {
        let u = &mut units[i];
        if u.kind == "component" && u.role == Role::Support {
            u.kind = "route-view".into();
            u.role = Role::Component {
                layer: Layer::Function,
            };
        }
    }
}

struct Graph {
    files: Vec<Vec<usize>>,
    edges: Edges,
    pages: HashMap<(usize, usize), usize>,
}
fn graph(units: &[CodeUnit], links: &mut Vec<Link>, method_edges: &mut Vec<MethodEdge>) -> Graph {
    let resolver = crate::resolve::Resolver::new(units);
    let mut files = vec![vec![]; units.len()];
    let mut edges = Edges::new();
    let mut pages = HashMap::new();
    for (i, u) in units.iter().enumerate() {
        let mut seen = HashSet::new();
        let mut link = |j: usize, via: &str| {
            if i == j || !seen.insert(j) {
                return;
            }
            files[i].push(j);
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
            for import in u.signals.imports.iter().chain(&u.signals.reexports) {
                if let Some(j) = resolver.module(u, &import.source) {
                    if u.signals.rendered.contains(&import.local) {
                        link(j, "render");
                        edges.entry((i, None)).or_default().push((j, None));
                    } else {
                        link(j, "import")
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
        for call in &u.signals.setup_calls {
            if let Some(end) = resolver.call(i, call, &files[i]) {
                edges.entry((i, None)).or_default().push(end);
            }
        }
        for (m, method) in u.methods.iter().enumerate() {
            let start = (i, Some(m));
            let mut targets = HashSet::new();
            for call in &method.calls {
                let Some(end) = resolver.call(i, call, &files[i]) else {
                    continue;
                };
                if start == end || !targets.insert(end) {
                    continue;
                }
                edges.entry(start).or_default().push(end);
                if let Some(edge) = method_edge(units, start, end) {
                    method_edges.push(edge)
                }
            }
        }
    }
    Graph {
        files,
        edges,
        pages,
    }
}
impl Graph {
    // Require both resolved calls to meet at the very same method. An unrelated
    // DAO call in a sibling method is not evidence of orchestration.
    fn classify_functions(&self, units: &mut [CodeUnit]) {
        let mut matches = Vec::new();
        for (i, controller) in units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.stack == "java" && !u.routes.is_empty())
        {
            for (m, handler) in controller.methods.iter().enumerate() {
                if !controller.routes.iter().any(|r| r.handler == handler.key()) {
                    continue;
                }
                for &(j, method) in self.edges.get(&(i, Some(m))).into_iter().flatten() {
                    let Some(n) = method else { continue };
                    let u = &units[j];
                    if u.signals.interface
                        || !(u.role == Role::Unclassified
                            || u.role.layer() == Some(Layer::Function))
                    {
                        continue;
                    }
                    if self.edges.get(&(j, Some(n))).is_some_and(|edges| {
                        edges
                            .iter()
                            .any(|(k, _)| units[*k].role.layer() == Some(Layer::Foundation))
                    }) {
                        matches.push((j, n));
                    }
                }
            }
        }
        for (j, n) in matches {
            let u = &mut units[j];
            if u.role == Role::Unclassified {
                u.kind = "orchestration".into();
                u.role = Role::Component {
                    layer: Layer::Function,
                };
            }
            if u.signals.function_method.is_none() {
                u.signals.function_method = Some(u.methods[n].key().into());
            }
        }
    }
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
        if m.is_none() {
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
        if u.stack == "react" && m.is_none() {
            for &j in &self.files[k] {
                if next.iter().any(|(_, (target, _))| *target == j) {
                    continue;
                }
                // Templates and top-level setup expressions may have no enclosing method.
                if matches!(
                    units[j].kind.as_str(),
                    "component" | "composable" | "store" | "api"
                ) {
                    next.push_back((pos, (j, None)));
                }
            }
        } else if !frontend
            && (m.is_none()
                || (u.methods.len() == 1 && u.methods[0].calls.is_empty() && u.routes.len() == 1))
        {
            next.extend(self.files[k].iter().map(|&j| (pos, (j, None))));
        }
        next
    }
}
pub fn connect(result: &mut Analysis, overrides: &HashMap<String, Layer>, infer: bool) {
    let graph = graph(&result.units, &mut result.links, &mut result.method_edges);
    if infer {
        graph.classify_functions(&mut result.units);
    }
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
            if layer(start) != Some(Layer::Entry) {
                continue;
            }
            let kind = if frontend { "frontend-route" } else { "http" };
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
            let mut visited = HashSet::from([start]);
            let mut method_edges = Vec::new();
            let mut support_unit_ids = Vec::new();
            let mut support_seen = HashSet::new();
            while let Some(pos @ (k, m)) = queue.pop_front() {
                let u = &units[k];
                let Some(current) = layer(pos) else { continue };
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
                    if frontend
                        && units[j].role == Role::Support
                        && layer(end).is_none()
                        && matches!(units[j].kind.as_str(), "composable" | "component")
                    {
                        if through_support.insert(end) {
                            if support_seen.insert(j) {
                                support_unit_ids.push(units[j].id.clone());
                            }
                            if let Some(edge) = method_edge(units, from, end) {
                                method_edges.push(edge);
                            }
                            next.extend(graph.outgoing(units, end, true));
                        }
                        continue;
                    }
                    if j != k && !matches!(layer(end), Some(Layer::Function | Layer::Foundation)) {
                        continue;
                    }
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
            result.chains.push(Chain {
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

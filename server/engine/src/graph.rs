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
        id: name(unit, &method.name),
        unit_id: unit.id.clone(),
        name: method.name.clone(),
        active: true,
    }
}
fn method_edge(u: &[CodeUnit], (a, i): Position, (b, j): Position) -> Option<MethodEdge> {
    Some(MethodEdge {
        from: name(&u[a], &u[a].methods[i?].name),
        to: name(&u[b], &u[b].methods[j?].name),
        confidence: 1.0,
        via: "resolved".into(),
    })
}
fn unique<T: Copy>(values: Option<&Vec<T>>) -> Option<T> {
    if let Some([one]) = values.map(Vec::as_slice) {
        Some(*one)
    } else {
        None
    }
}
fn graph(
    units: &[CodeUnit],
    links: &mut Vec<Link>,
    method_edges: &mut Vec<MethodEdge>,
) -> (Vec<Vec<usize>>, Edges) {
    let mut symbols: HashMap<_, Vec<_>> = HashMap::new();
    let mut implementors: HashMap<_, Vec<_>> = HashMap::new();
    for (i, u) in units.iter().enumerate() {
        symbols
            .entry((u.stack.as_str(), u.symbol.as_str()))
            .or_default()
            .push(i);
        for ty in &u.signals.super_types {
            implementors
                .entry((u.stack.as_str(), ty.as_str()))
                .or_default()
                .push(i);
        }
    }
    let mut files = vec![vec![]; units.len()];
    let mut edges = Edges::new();
    for (i, u) in units.iter().enumerate() {
        let resolve = |symbol: &str| {
            let key = (u.stack.as_str(), symbol);
            let direct = unique(symbols.get(&key));
            if let Some(j) = direct {
                if let Some(k) = unique(implementors.get(&key)) {
                    if units[j].kind == "interface" || units[k].symbol.ends_with("Impl") {
                        return Some(k);
                    }
                }
            }
            direct
        };
        let mut seen = HashSet::new();
        for sym in &u.referenced_symbols {
            let Some(j) = resolve(sym) else { continue };
            if i == j || !seen.insert(j) {
                continue;
            }
            files[i].push(j);
            links.push(Link {
                from: u.id.clone(),
                to: units[j].id.clone(),
                kind: "code".into(),
                via: "symbol".into(),
                confidence: 0.6,
            });
        }
        for (m, method) in u.methods.iter().enumerate() {
            let start = (i, Some(m));
            let mut targets = HashSet::new();
            for call in &method.calls {
                let mut to = call
                    .receiver
                    .as_deref()
                    .and_then(|s| resolve(s.split('<').next()?.rsplit('.').next()?));
                if call.local && u.methods.iter().any(|x| x.name == call.target) {
                    to = Some(i);
                }
                if to.is_none() && u.stack != "java" {
                    let mut matches = files[i]
                        .iter()
                        .filter(|&&j| units[j].methods.iter().any(|x| x.name == call.target));
                    if let Some(&j) = matches.next() {
                        if matches.next().is_none() {
                            to = Some(j);
                        }
                    }
                }
                let Some(j) = to else { continue };
                let end = (
                    j,
                    units[j].methods.iter().position(|x| x.name == call.target),
                );
                if start == end || !targets.insert(end) {
                    continue;
                }
                edges.entry(start).or_default().push(end);
                if let Some(edge) = method_edge(units, start, end) {
                    method_edges.push(edge);
                }
            }
        }
    }
    (files, edges)
}
pub fn connect(result: &mut Analysis, overrides: &HashMap<String, Layer>) {
    let units = &result.units;
    let (files, edges) = graph(units, &mut result.links, &mut result.method_edges);
    let mut ids = HashSet::new();
    let layer = |(i, m): Position| {
        m.and_then(|m| {
            overrides
                .get(&name(&units[i], &units[i].methods[m].name))
                .copied()
        })
        .or_else(|| units[i].role.layer())
    };
    for (i, unit) in units.iter().enumerate() {
        let frontend = matches!(unit.stack.as_str(), "vue" | "react");
        for route in &unit.routes {
            let handler = unit.methods.iter().position(|m| m.name == route.handler);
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
                    });
                    layers.len() - 1
                });
                let mut next = edges.get(&pos).cloned().unwrap_or_default();
                // 对缺少可解析方法的文件保留降级链。已解析的方法只跟随其调用。
                if m.is_none()
                    || (u.methods.len() == 1
                        && u.methods[0].calls.is_empty()
                        && u.routes.len() == 1)
                {
                    for &j in &files[k] {
                        if frontend && k == i && units[j].symbol != route.handler {
                            continue;
                        }
                        next.push((j, None));
                    }
                    if m.is_none() {
                        for n in 0..u.methods.len() {
                            next.extend(edges.get(&(k, Some(n))).into_iter().flatten().copied());
                        }
                    }
                }
                for end @ (j, _) in next {
                    if j != k && !matches!(layer(end), Some(Layer::Function | Layer::Foundation)) {
                        continue;
                    }
                    if let Some(edge) = method_edge(units, pos, end) {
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
                entry_method: handler.map(|n| reference(unit, n)),
                method_edges,
            });
            result.entries.push(entry);
        }
    }
}

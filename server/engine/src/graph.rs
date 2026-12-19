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
mod frontend;
mod trace;

#[derive(Clone, Copy)]
struct Render {
    target: usize,
    bound: bool,
    event: bool,
}

struct Graph {
    files: Vec<Vec<usize>>,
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
    let mut files = vec![vec![]; units.len()];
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
                let end = match resolver.call_resolution(i, call) {
                    crate::resolve::CallResolution::Resolved { unit, method } => (unit, method),
                    crate::resolve::CallResolution::Candidate {
                        declared_unit,
                        candidates,
                        reason,
                    } => {
                        if let Some(du) = declared_unit {
                            link(du, "call");
                            if reason == "multiple_implementations" && units[du].signals.interface {
                                if let Some(dm) = units[du]
                                    .methods
                                    .iter()
                                    .position(|dm| dm.name == call.target)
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
        files,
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
        if !frontend
            && (m.is_none()
                || (u.methods.len() == 1 && u.methods[0].calls.is_empty() && u.routes.len() == 1))
        {
            next.extend(self.files[k].iter().map(|&j| (pos, (j, None))));
        }
        next
    }
}
fn crud_operation(name: &str) -> Option<&'static str> {
    if name.starts_with("select")
        || name.starts_with("find")
        || name.starts_with("exists")
        || name.starts_with("get")
        || name == "count"
    {
        Some("SELECT")
    } else if name.starts_with("insert") || name.starts_with("save") {
        Some("INSERT")
    } else if name.starts_with("update") {
        Some("UPDATE")
    } else if name.starts_with("delete") || name.starts_with("remove") {
        Some("DELETE")
    } else {
        None
    }
}

/// Bind generic MyBatis-Plus / Spring Data repository entity tables and
/// inherited CRUD operations (e.g. `BaseMapper<OrderEntity>` + `@TableName`).
fn bind_generic_crud(units: &mut [CodeUnit]) {
    for u in units.iter_mut().filter(|u| u.stack == "java") {
        u.exit_points.retain(|p| p.via != "crud");
    }
    let mut repo_tables: HashMap<usize, Vec<String>> = HashMap::new();
    let mut caller_exits: Vec<(usize, String, &'static str, String)> = Vec::new();
    {
        let resolver = crate::resolve::Resolver::new(units);
        for (i, u) in units.iter().enumerate() {
            if u.stack != "java" || u.signals.entity_types.is_empty() {
                continue;
            }
            let mut tables = Vec::new();
            for entity_ty in &u.signals.entity_types {
                if let Some(entity_idx) = resolver.java_type(u, entity_ty) {
                    for t in &units[entity_idx].tables {
                        if !tables.iter().any(|k| k == &t.key) {
                            tables.push(t.key.clone());
                        }
                    }
                }
            }
            if !tables.is_empty() {
                repo_tables.insert(i, tables);
            }
        }
        if repo_tables.is_empty() {
            return;
        }
        for (i, u) in units.iter().enumerate() {
            if u.stack != "java" {
                continue;
            }
            for m in &u.methods {
                for call in &m.calls {
                    let Some(receiver) = call.receiver.as_deref() else {
                        continue;
                    };
                    let Some(target_idx) = resolver.symbol(u, receiver) else {
                        continue;
                    };
                    let Some(tables) = repo_tables.get(&target_idx) else {
                        continue;
                    };
                    // Explicit methods on the mapper itself (with @Select or XML) are handled directly.
                    if units[target_idx]
                        .methods
                        .iter()
                        .any(|tm| tm.name == call.target)
                    {
                        continue;
                    }
                    let Some(op) = crud_operation(&call.target) else {
                        continue;
                    };
                    for table in tables {
                        caller_exits.push((i, m.key().to_owned(), op, table.clone()));
                    }
                }
            }
        }
    }
    for (repo_idx, tables) in repo_tables {
        let u = &mut units[repo_idx];
        for key in tables {
            if !u.tables.iter().any(|t| t.key == key) {
                u.tables.push(TableRef {
                    key,
                    via: "orm".into(),
                    belong: "primary".into(),
                });
            }
        }
    }
    for (caller_idx, method_key, op, table) in caller_exits {
        let u = &mut units[caller_idx];
        u.exit_points.push(crate::exits::point(
            ExitKind::Table,
            "crud",
            &method_key,
            op,
            Some(&table),
            0,
        ));
        if let Some(m) = u.methods.iter_mut().find(|m| m.key() == method_key) {
            if !m.tables.iter().any(|t| t.key == table) {
                m.tables.push(TableRef {
                    key: table.clone(),
                    via: "crud".into(),
                    belong: "primary".into(),
                });
            }
        }
        if !u.tables.iter().any(|t| t.key == table) {
            u.tables.push(TableRef {
                key: table,
                via: "crud".into(),
                belong: "primary".into(),
            });
        }
    }
}

fn bind_java_relations(units: &mut [CodeUnit]) {
    let resolver = crate::resolve::Resolver::new(units);
    let mut pairs = Vec::new();
    let mut foundation_calls = Vec::new();
    for (idx, u) in units.iter().enumerate() {
        if u.stack != "java" || u.signals.interface {
            continue;
        }
        for m in &u.methods {
            for call in &m.calls {
                let Some((j, None)) = resolver.call(idx, call) else {
                    continue;
                };
                if units[j].role.layer() == Some(Layer::Foundation) {
                    foundation_calls.push((idx, m.key().to_string(), units[j].id.clone()));
                }
            }
        }
        for parent in &u.signals.super_types {
            let Some(j) = resolver.java_type(u, parent) else {
                continue;
            };
            let contract = &units[j];
            if !contract.signals.interface || idx == j {
                continue;
            }
            let mut methods = std::collections::BTreeMap::new();
            for m in &u.methods {
                if m.visibility != "public" {
                    continue;
                }
                let mut candidates = contract.methods.iter().filter(|c| {
                    c.name == m.name
                        && c.params.len() == m.params.len()
                        && c.params.iter().zip(&m.params).all(|(a, b)| {
                            a.ty == b.ty
                                || (a.ty.rsplit('.').next() == b.ty.rsplit('.').next()
                                    && !(a.ty.contains('.') && b.ty.contains('.')))
                        })
                });
                if let Some(c) = candidates.next() {
                    if candidates.next().is_none() {
                        methods.insert(m.key().to_owned(), c.key().to_owned());
                    }
                }
            }
            pairs.push((
                idx,
                j,
                ServiceContract {
                    unit_id: contract.id.clone(),
                    methods,
                },
            ));
        }
    }
    for u in units.iter_mut() {
        u.signals.service_contracts.clear();
        u.signals.foundation_calls.clear();
    }
    for (idx, key, unit) in foundation_calls {
        let ids = units[idx].signals.foundation_calls.entry(key).or_default();
        if !ids.contains(&unit) {
            ids.push(unit);
        }
    }
    for (idx, _, binding) in pairs {
        units[idx].signals.service_contracts.push(binding);
    }
}

pub fn connect(result: &mut Analysis, overrides: &HashMap<String, Layer>, infer: bool) {
    if infer {
        bind_generic_crud(&mut result.units);
    }
    bind_java_relations(&mut result.units);
    let graph = graph(&result.units, &mut result.links, &mut result.method_edges);
    if infer {
        // Keep individual sites even when recursive or collapsed into one graph edge.
        let targets: Vec<Vec<_>> = result
            .units
            .iter()
            .map(|u| u.methods.iter().map(|m| name(u, m.key())).collect())
            .collect();
        for (i, u) in result.units.iter_mut().enumerate() {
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
                        call.reason = graph
                            .unresolved_reasons
                            .get(&key)
                            .map(|r| (*r).to_string());
                    }
                }
            };
            annotate(None, &mut u.signals.setup_calls);
            for (m, method) in u.methods.iter_mut().enumerate() {
                annotate(Some(m), &mut method.calls);
            }
        }
        graph.classify_functions(&mut result.units);
        frontend::classify(&graph, &mut result.units);
        for unit in &mut result.units {
            crate::exits::identify(unit);
        }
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
            let kind = match route.method.as_str() {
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
                    // A missing business role must not discard a concrete method call.
                    let through_code = !frontend
                        && end.1.is_some()
                        && matches!(units[j].role, Role::Unclassified | Role::Support);
                    let through_ui = frontend
                        && units[j].role == Role::Support
                        && units[j].signals.frontend.is_some();
                    if layer(end).is_none() && (through_ui || through_code) {
                        trace.edge(from, end);
                        if through_support.insert(end) {
                            if support_seen.insert(j) {
                                support_unit_ids.push(units[j].id.clone());
                            }
                            if let Some(edge) = method_edge(units, from, end) {
                                method_edges.push(edge);
                            }
                            if units[j].kind != "shared-ui" {
                                next.extend(graph.outgoing(units, end, frontend));
                            }
                        }
                        continue;
                    }
                    if j != k && !matches!(layer(end), Some(Layer::Function | Layer::Foundation)) {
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

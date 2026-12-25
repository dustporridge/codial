//! Extract decorator paths separately from declaration ownership and call binding.
use crate::analysis::syntax::{children, field, literal, nodes, text};
use crate::model::{CodeUnit, Link, Route, RouterMount};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;
fn keyword<'a>(call: Node<'_>, name: &str, src: &'a str) -> Option<&'a str> {
    let args = call.child_by_field_name("arguments")?;
    children(args)
        .into_iter()
        .find(|n| n.kind() == "keyword_argument" && field(*n, "name", src) == name)
        .map(|n| field(n, "value", src))
}

pub(crate) fn prefixes<'a>(
    root: Node<'_>,
    src: &'a str,
    u: &mut CodeUnit,
) -> HashMap<&'a str, String> {
    let mut result = HashMap::new();
    for n in nodes(root).filter(|n| n.kind() == "assignment") {
        let key = field(n, "left", src);
        let Some(rhs) = n.child_by_field_name("right") else {
            continue;
        };
        if rhs.kind() == "call"
            && field(rhs, "function", src).rsplit('.').next() == Some("APIRouter")
        {
            if let Some(prefix) = keyword(rhs, "prefix", src) {
                let value = prefix.strip_prefix('f').unwrap_or(prefix);
                let path = if value.starts_with(['\'', '"']) {
                    literal(value)
                } else {
                    "*"
                };
                result.insert(key, path.to_owned());
            }
        }
        // Only module constants or declared class fields can supply config defaults.
        let scope = n.parent().and_then(|p| p.parent());
        let config_scope = scope.is_some_and(|s| {
            s.kind() == "module" || s.parent().is_some_and(|p| p.kind() == "class_definition")
        });
        if config_scope
            && rhs.kind() == "string"
            && n.child_by_field_name("type").is_some()
            && !key.contains('.')
        {
            let path = literal(text(rhs, src));
            if path.starts_with('/') && !path.contains(['{', '?', '#']) {
                u.signals
                    .path_defaults
                    .insert(key.to_owned(), path.to_owned());
            }
        }
    }
    // Extract FastAPI `parent.include_router(child, prefix=...)` mounts
    for call in nodes(root).filter(|n| n.kind() == "call") {
        let func = field(call, "function", src);
        let Some((parent, "include_router")) = func.rsplit_once('.') else {
            continue;
        };
        let Some(args) = call.child_by_field_name("arguments") else {
            continue;
        };
        let child = keyword(call, "router", src).or_else(|| {
            children(args)
                .into_iter()
                .find(|n| !matches!(n.kind(), "keyword_argument" | "comment"))
                .map(|n| text(n, src))
        });
        let Some(child) = child.filter(|s| !s.is_empty()) else {
            continue;
        };
        let mount_prefix = keyword(call, "prefix", src)
            .map(|p| {
                let v = p.strip_prefix('f').unwrap_or(p);
                if v.starts_with(['\'', '"']) {
                    literal(v).to_owned()
                } else {
                    "*".to_owned()
                }
            })
            .unwrap_or_default();
        let parent_prefix = result.get(parent).map(String::as_str).unwrap_or("");
        let combined = join_prefix(parent_prefix, &mount_prefix);
        u.signals.router_mounts.push(RouterMount {
            parent: parent.to_owned(),
            child: child.to_owned(),
            prefix: combined,
        });
    }
    result
}

fn join_prefix(a: &str, b: &str) -> String {
    let a = a.trim_end_matches('/');
    let b = b.trim();
    if a.is_empty() {
        b.to_owned()
    } else if b.is_empty() {
        a.to_owned()
    } else if b.starts_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    }
}

fn resolve_py_module(from_file: &str, raw: &str) -> Option<String> {
    let module = from_file.strip_suffix(".py")?.replace('/', ".");
    let depth = raw.bytes().take_while(|c| *c == b'.').count();
    if depth == 0 {
        return Some(raw.to_owned());
    }
    let mut base = module.as_str();
    for _ in 0..depth {
        base = base.rsplit_once('.')?.0;
    }
    Some(
        format!("{base}.{}", &raw[depth..])
            .trim_end_matches('.')
            .to_owned(),
    )
}

fn resolve_child_unit(
    u: &CodeUnit,
    child: &str,
    by_module: &HashMap<String, usize>,
) -> Option<usize> {
    let (head, tail) = child.split_once('.').unwrap_or((child, ""));
    let imp = u.signals.imports.iter().find(|b| b.local == head)?;
    let mut base = resolve_py_module(&u.file, &imp.source)?;
    if imp.imported != "*" {
        // `from pkg.items import router` -> module is `pkg.items`
        // `from pkg import items` + `items.router` -> module is `pkg.items`
        let candidate_direct = base.clone();
        if tail.is_empty() {
            if let Some(&idx) = by_module
                .get(&candidate_direct)
                .or_else(|| by_module.get(&format!("src.{candidate_direct}")))
            {
                return Some(idx);
            }
        }
        base.push('.');
        base.push_str(&imp.imported);
    }
    by_module
        .get(&base)
        .or_else(|| by_module.get(&format!("src.{base}")))
        .copied()
}

/// Re-evaluate templates even on cache hits. Conflicting defaults never resolve.
pub(crate) fn resolve_routes(units: &mut [CodeUnit]) {
    let mut defaults = HashMap::<String, HashSet<String>>::new();
    let mut by_module = HashMap::<String, usize>::new();
    for (idx, u) in units.iter().enumerate() {
        for (key, val) in &u.signals.path_defaults {
            defaults.entry(key.clone()).or_default().insert(val.clone());
        }
        if u.stack == "python" && u.kind != "class" {
            if let Some(m) = u.file.strip_suffix(".py") {
                by_module.insert(m.replace('/', "."), idx);
            }
        }
    }
    // Collect mount edges (parent_unit_idx -> (child_unit_idx, prefix))
    let mut mount_edges: Vec<(usize, usize, String)> = Vec::new();
    for (idx, u) in units.iter().enumerate() {
        for mount in &u.signals.router_mounts {
            if let Some(child_idx) = resolve_child_unit(u, &mount.child, &by_module) {
                if child_idx != idx {
                    mount_edges.push((idx, child_idx, mount.prefix.clone()));
                }
            }
        }
    }
    // Propagate every mount in topological order. Cyclic mounts must not
    // manufacture longer URLs on each pass or depend on traversal order.
    let mut children = vec![Vec::new(); units.len()];
    let mut incoming = vec![0usize; units.len()];
    for (parent, child, prefix) in mount_edges {
        children[parent].push((child, prefix));
        incoming[child] += 1;
    }
    let mut prefixes = vec![std::collections::BTreeSet::new(); units.len()];
    let mut queue = std::collections::VecDeque::new();
    for (i, edges) in children.iter().enumerate() {
        if !edges.is_empty() && incoming[i] == 0 {
            prefixes[i].insert(String::new());
            queue.push_back(i);
        }
    }
    while let Some(parent) = queue.pop_front() {
        let roots = prefixes[parent].clone();
        for (child, path) in &children[parent] {
            for root in &roots {
                prefixes[*child].insert(join_prefix(root, path));
            }
            incoming[*child] -= 1;
            if incoming[*child] == 0 {
                queue.push_back(*child);
            }
        }
    }
    for (idx, u) in units.iter_mut().enumerate() {
        if u.signals.route_templates.is_empty() {
            continue;
        }
        u.routes.clone_from(&u.signals.route_templates);
        for route in &mut u.routes {
            if route.method == "SCRIPT" {
                continue;
            }
            if let Some((key, tail)) = route
                .path
                .strip_prefix('{')
                .and_then(|s| s.split_once('}'))
                .and_then(|(expr, tail)| expr.rsplit_once('.').map(|(_, key)| (key, tail)))
            {
                route.path = match defaults
                    .get(key)
                    .filter(|values| values.len() == 1)
                    .and_then(|v| v.iter().next())
                {
                    Some(base) => format!("{}{}", base.trim_end_matches('/'), tail),
                    None => format!("*{tail}"),
                };
            }
        }
        if !prefixes[idx].is_empty() {
            let templates = std::mem::take(&mut u.routes);
            u.routes
                .extend(templates.iter().filter(|r| r.method == "SCRIPT").cloned());
            for prefix in &prefixes[idx] {
                u.routes.extend(
                    templates
                        .iter()
                        .filter(|r| r.method != "SCRIPT")
                        .cloned()
                        .map(|mut r| {
                            r.path = join_prefix(prefix, &r.path);
                            r
                        }),
                );
            }
        }
    }
}

pub(crate) fn record(
    n: Node<'_>,
    name: &str,
    source: &str,
    u: &mut CodeUnit,
    prefixes: &HashMap<&str, String>,
) {
    if let Some(decorated) = n.parent().filter(|p| p.kind() == "decorated_definition") {
        for decorator in children(decorated)
            .into_iter()
            .filter(|d| d.kind() == "decorator")
        {
            let Some(call) = decorator.named_child(0) else {
                continue;
            };
            let verb = field(call, "function", source)
                .rsplit('.')
                .next()
                .unwrap_or("");
            if !matches!(verb, "get" | "post" | "put" | "delete" | "patch" | "route") {
                continue;
            }
            let Some(args) = call.child_by_field_name("arguments") else {
                continue;
            };
            let Some(path) = keyword(call, "path", source).or_else(|| {
                args.named_child(0)
                    .filter(|n| n.kind() == "string")
                    .map(|n| text(n, source))
            }) else {
                continue;
            };
            let receiver = field(call, "function", source)
                .rsplit_once('.')
                .map_or("", |(obj, _)| obj);
            let prefix = prefixes.get(receiver).map_or("", String::as_str);
            u.routes.push(Route {
                raw_path: None,
                path: format!("{}{}", prefix.trim_end_matches('/'), literal(path)),
                component: None,
                handler: name.into(),
                method: if verb == "route" {
                    "GET".into()
                } else {
                    verb.to_uppercase()
                },
            });
        }
    }
}

pub(crate) fn finalize(u: &mut CodeUnit, _prefixes: &HashMap<&str, String>) {
    if !u.routes.is_empty() {
        u.kind = "router".into();
        u.signals.route_templates.clone_from(&u.routes);
    }
}

pub(crate) mod dependency;
pub(crate) struct FastApi;
impl crate::analysis::core::traits::FrameworkAnalyzer for FastApi {
    fn id(&self) -> &'static str {
        "fastapi"
    }
    fn rules(&self) -> &'static [&'static dyn crate::analysis::classify::ClassifyRule] {
        rules::RULES
    }
    fn language(&self) -> &'static str {
        "python"
    }
    fn detect(&self, m: &crate::analysis::detect::Manifest) -> bool {
        m.has(&["fastapi", "@app.", "@router.", "@api.", "@bp."])
    }
    fn configure(&self, hooks: &mut dyn std::any::Any) {
        let h = hooks
            .downcast_mut::<crate::languages::python::Extensions>()
            .expect("python hooks");
        h.prefixes = prefixes;
        h.route = record;
        h.finalize = finalize;
        h.dependency = dependency::observe;
    }
    fn restore_links(&self, units: &[CodeUnit], links: &mut Vec<Link>) {
        if units.iter().any(|u| {
            u.signals
                .python
                .as_ref()
                .is_some_and(|p| p.bindings.iter().any(|b| b.kind == "depends"))
        }) {
            dependency::bind(
                units,
                &crate::analysis::resolve::Resolver::new(units),
                links,
            );
        }
    }
    fn prepare_project(&self, u: &mut [CodeUnit]) {
        resolve_routes(u)
    }
}

mod rules;

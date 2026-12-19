//! Extract decorator paths separately from declaration ownership and call binding.
use super::{children, field, literal, nodes, text, CodeUnit, Layer, Node, Role, Route};
use std::collections::{HashMap, HashSet};
fn keyword<'a>(call: Node<'_>, name: &str, src: &'a str) -> Option<&'a str> {
    let args = call.child_by_field_name("arguments")?;
    children(args)
        .into_iter()
        .find(|n| n.kind() == "keyword_argument" && field(*n, "name", src) == name)
        .map(|n| field(n, "value", src))
}

pub(super) fn prefixes<'a>(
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
    result
}

/// Re-evaluate templates even on cache hits. Conflicting defaults never resolve.
pub(crate) fn resolve_routes(units: &mut [CodeUnit]) {
    let mut defaults = HashMap::<String, HashSet<String>>::new();
    for u in units.iter() {
        for (key, val) in &u.signals.path_defaults {
            defaults.entry(key.clone()).or_default().insert(val.clone());
        }
    }
    for u in units
        .iter_mut()
        .filter(|u| !u.signals.route_templates.is_empty())
    {
        u.routes.clone_from(&u.signals.route_templates);
        for route in &mut u.routes {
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
    }
}

pub(super) fn record(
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

pub(super) fn finalize(u: &mut CodeUnit, prefixes: &HashMap<&str, String>) {
    if !u.routes.is_empty() {
        u.kind = "router".into();
        u.role = Role::Component {
            layer: Layer::Entry,
        };
        if !prefixes.is_empty() {
            u.signals.route_templates.clone_from(&u.routes);
        }
    }
}

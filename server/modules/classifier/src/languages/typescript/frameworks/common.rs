//! Router records shared by TS/JS hosts. Keep setup and template processing separate.
use super::{frontend, vue};
use crate::analysis::syntax::{children, field, file_symbol, literal, nodes, text};
use crate::languages::typescript::route_path;
use crate::model::*;
use tree_sitter::{Node, Parser};
fn nested_route(mut object: Node<'_>, source: &str) -> Option<String> {
    let mut path = route_path(object, source)?.to_string();
    while !path.starts_with('/') {
        let Some(pair) = object
            .parent()
            .filter(|n| n.kind() == "array")
            .and_then(|a| a.parent())
            .filter(|p| p.kind() == "pair" && literal(field(*p, "key", source)) == "children")
        else {
            break;
        };
        object = pair.parent()?;
        let base = route_path(object, source)?;
        path = if path.is_empty() {
            base.to_owned()
        } else {
            format!("{}/{}", base.trim_end_matches('/'), path)
        };
    }
    Some(path)
}

fn dynamic_route_path(object: Node<'_>, source: &str) -> Option<String> {
    if let Some(p) = nested_route(object, source) {
        return Some(p);
    }
    // Support React Router v6/v7 `path: paths.app.discussions.path` with `lazy: () => import(...)`.
    let has_lazy = children(object).into_iter().any(|p| {
        p.kind() == "pair" && literal(field(p, "key", source)) == "lazy"
    });
    if !has_lazy {
        return None;
    }
    let expr = children(object).into_iter().find_map(|p| {
        if p.kind() != "pair" || literal(field(p, "key", source)) != "path" {
            return None;
        }
        p.child_by_field_name("value").map(|v| text(v, source))
    })?;
    let segs: Vec<&str> = expr
        .split('.')
        .map(str::trim)
        .filter(|s| !s.is_empty() && !matches!(*s, "paths" | "routes" | "path"))
        .collect();
    if segs.is_empty() {
        return None;
    }
    Some(format!("/{}", segs.join("/")))
}

pub(crate) fn enrich(root: Node, source: &str, _: &str, u: &mut CodeUnit, _: &mut Parser) {
    let mut facts = u.signals.frontend.take().unwrap_or_default();
    facts.component = u.file.ends_with(".vue");
    for n in nodes(root).filter(|c| c.kind() == "object") {
        let Some(path) = dynamic_route_path(n, source) else {
            continue;
        };
        if u.stack == "vue" && vue::default_child(n, source) {
            continue;
        }
        // A record with children is a layout wrapper (Shell + <router-view>);
        // its children are the pages users actually navigate to.
        if has_children(n, source) {
            continue;
        }
        let extract_component = |value: Node<'_>| {
            if let Some(s) = nodes(value).find(|v| {
                v.kind() == "string"
                    && v.parent()
                        .and_then(|a| a.parent())
                        .is_some_and(|call| field(call, "function", source) == "import")
            }) {
                Some(literal(text(s, source)))
            } else {
                nodes(value)
                    .find(|v| v.kind() == "identifier")
                    .map(|v| text(v, source))
            }
        };
        let mut targets = Vec::new();
        for property in children(n).into_iter().filter(|p| p.kind() == "pair") {
            let Some(value) = property.child_by_field_name("value") else {
                continue;
            };
            match literal(field(property, "key", source)) {
                "component" | "Component" | "element" | "lazy" | "loadComponent" => {
                    if let Some(name) = extract_component(value) {
                        targets.push(name);
                    }
                }
                "components" if value.kind() == "object" => {
                    for view in children(value).into_iter().filter(|p| p.kind() == "pair") {
                        if let Some(view_val) = view.child_by_field_name("value") {
                            if let Some(name) = extract_component(view_val) {
                                targets.push(name);
                            }
                        }
                    }
                }
                _ => (),
            }
        }
        for name in targets {
            frontend_route(u, path.clone(), name);
        }
    }
    tanstack_file_routes(root, source, u);
    frontend::analyse(root, source, u, &mut facts);
    u.signals.frontend = Some(facts);
}

fn tanstack_file_routes(root: Node<'_>, source: &str, u: &mut CodeUnit) {
    let has_tanstack = u
        .signals
        .imports
        .iter()
        .any(|i| i.source.starts_with("@tanstack/react-router"));
    if !has_tanstack {
        return;
    }
    for call in nodes(root).filter(|n| n.kind() == "call_expression") {
        let Some(outer_fn) = call.child_by_field_name("function") else {
            continue;
        };
        if outer_fn.kind() != "call_expression" {
            continue;
        }
        let inner_callee = field(outer_fn, "function", source);
        if !matches!(inner_callee, "createFileRoute" | "createLazyFileRoute") {
            continue;
        }
        let raw_path = outer_fn
            .child_by_field_name("arguments")
            .and_then(|a| a.named_child(0))
            .filter(|v| v.kind() == "string")
            .map(|v| literal(text(v, source)))
            .unwrap_or("");
        if raw_path.is_empty() {
            continue;
        }
        let path = {
            let cleaned: Vec<&str> = raw_path
                .split('/')
                .filter(|s| !s.is_empty() && !s.starts_with('_'))
                .collect();
            if cleaned.is_empty() {
                "/".to_string()
            } else {
                format!("/{}", cleaned.join("/"))
            }
        };
        let Some(opts) = call
            .child_by_field_name("arguments")
            .and_then(|a| a.named_child(0))
            .filter(|v| v.kind() == "object")
        else {
            continue;
        };
        for prop in children(opts).into_iter().filter(|p| p.kind() == "pair") {
            if literal(field(prop, "key", source)) == "component" {
                if let Some(val) = prop.child_by_field_name("value") {
                    if let Some(name) = nodes(val)
                        .find(|v| v.kind() == "identifier")
                        .map(|v| text(v, source))
                    {
                        frontend_route(u, path.clone(), name);
                    }
                }
            }
        }
    }
}

pub(crate) fn frontend_route(u: &mut CodeUnit, path: String, name: &str) {
    let component = u
        .signals
        .imports
        .iter()
        .find(|i| i.local == name)
        .map(|i| i.source.as_str())
        .or_else(|| name.starts_with(['.', '@', '/']).then_some(name));
    let symbol = u
        .signals
        .imports
        .iter()
        .find(|b| b.local == name && b.imported != "default")
        .map(|b| b.imported.as_str())
        .unwrap_or_else(|| component.map(file_symbol).unwrap_or(name));
    if !u.methods.iter().any(|m| m.name == path) {
        // Route records are the router's endpoints, like a
        // controller's @GetMapping methods.
        u.methods.push(Method {
            origin: None,
            name: path.clone(),
            key: None,
            params: vec![],
            annotations: vec!["route".into()],
            calls: vec![],
            visibility: "public".into(),
            returns: Some(symbol.into()),
            helper: false,
            requests: vec![],
            tables: vec![],
            doc: None,
            span: None,
            size: None,
            throws: vec![],
            literals: vec![],
        });
    }
    u.routes.push(Route {
        raw_path: None,
        method: "GET".into(),
        path,
        handler: symbol.into(),
        component: component.map(str::to_owned),
    });
    u.referenced_symbols.push(symbol.into());
}

fn has_children(object: Node<'_>, source: &str) -> bool {
    children(object).into_iter().any(|p| {
        p.kind() == "pair"
            && literal(field(p, "key", source)) == "children"
            && p.child_by_field_name("value")
                .is_some_and(|v| children(v).iter().any(|c| c.kind() == "object"))
    })
}

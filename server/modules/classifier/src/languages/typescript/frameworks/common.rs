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

pub(crate) fn enrich(root: Node, source: &str, _: &str, u: &mut CodeUnit, _: &mut Parser) {
    let mut facts = u.signals.frontend.take().unwrap_or_default();
    facts.component = u.file.ends_with(".vue");
    for n in nodes(root).filter(|c| c.kind() == "object") {
        let Some(path) = nested_route(n, source) else {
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
                "component" | "Component" | "element" => {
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
    frontend::analyse(root, source, u, &mut facts);
    u.signals.frontend = Some(facts);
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

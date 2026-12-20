use super::{children, field, file_symbol, frontend, literal, method, nodes, text, vue};
use codial_domain::analysis::*;
use tree_sitter::Node;
pub(super) fn http_request(n: Node<'_>, callee: &str, source: &str) -> Option<HttpRequest> {
    let mut verb = match callee.split_once('.') {
        Some((_, action)) => action.to_uppercase(),
        None if matches!(callee, "fetch" | "axios" | "useFetch") => "GET".to_string(),
        _ => return None,
    };
    let mut path: Option<String> = None;
    let url = |value: Node<'_>| {
        let raw = literal(text(value, source));
        // `${PREFIX}/orders` with a file-level `const PREFIX = '/api'`.
        if let Some(rest) = raw.strip_prefix("${") {
            if let Some((name, tail)) = rest.split_once('}') {
                if let Some(prefix) = constant(n, name.trim(), source) {
                    return format!("{prefix}{tail}");
                }
            }
        }
        raw.to_string()
    };
    let extract_url = |node: Node<'_>| -> Option<String> {
        match node.kind() {
            "string" | "template_string" => Some(url(node)),
            "binary_expression" if text(node, source).contains('+') => {
                let mut parts = Vec::new();
                fn collect<'a>(n: Node<'a>, src: &'a str, out: &mut Vec<String>) {
                    if n.kind() == "binary_expression" {
                        if let Some(l) = n.child_by_field_name("left") {
                            collect(l, src, out);
                        }
                        if let Some(r) = n.child_by_field_name("right") {
                            collect(r, src, out);
                        }
                    } else if matches!(n.kind(), "string" | "template_string") {
                        out.push(literal(text(n, src)).to_owned());
                    } else if n.kind() == "identifier" {
                        if let Some(prefix) = constant(n, text(n, src), src) {
                            out.push(prefix.to_owned());
                        } else {
                            out.push("{param}".to_owned());
                        }
                    } else {
                        out.push("{param}".to_owned());
                    }
                }
                collect(node, source, &mut parts);
                let joined = parts.concat();
                (!joined.is_empty()).then_some(joined)
            }
            _ => None,
        }
    };
    let args = n.child_by_field_name("arguments")?;
    for arg in children(args) {
        match arg.kind() {
            "string" | "template_string" | "binary_expression" if path.is_none() => {
                path = extract_url(arg);
            }
            "object" => {
                for pair in children(arg).into_iter().filter(|p| p.kind() == "pair") {
                    let value = pair.child_by_field_name("value")?;
                    match literal(field(pair, "key", source)) {
                        "url" => {
                            if let Some(u) = extract_url(value) {
                                path = Some(u);
                            }
                        }
                        "method" if matches!(value.kind(), "string" | "template_string") => {
                            verb = literal(text(value, source)).to_uppercase();
                        }
                        _ => (),
                    }
                }
            }
            _ => (),
        }
    }
    let path = path?;
    if !(path.starts_with('/') || path.starts_with("https://") || path.starts_with("http://"))
        || !matches!(
            verb.as_str(),
            "GET" | "POST" | "DELETE" | "PATCH" | "PUT" | "HEAD" | "OPTIONS"
        )
    {
        return None;
    }
    Some(HttpRequest { method: verb, path })
}
/// A file-level string constant such as `const PREFIX = '/api'`.
pub(super) fn constant<'a>(n: Node<'_>, name: &str, source: &'a str) -> Option<&'a str> {
    let mut root = n;
    while let Some(p) = root.parent() {
        root = p;
    }
    children(root)
        .into_iter()
        .filter_map(|d| {
            if d.kind() == "export_statement" {
                d.child_by_field_name("declaration")
            } else {
                Some(d)
            }
        })
        .filter(|d| matches!(d.kind(), "lexical_declaration" | "variable_declaration"))
        .flat_map(children)
        .filter(|v| v.kind() == "variable_declarator" && field(*v, "name", source) == name)
        .find_map(|v| {
            v.child_by_field_name("value")
                .filter(|s| s.kind() == "string")
                .map(|s| literal(text(s, source)))
        })
}

/// `export * from './x'` and `export { a as b } from './x'`.
fn frontend_reexport(n: Node<'_>, source: &str, u: &mut CodeUnit) {
    let path = literal(field(n, "source", source));
    if path.is_empty() || !path.starts_with(['.', '@', '/', '~']) {
        return;
    }
    if text(n, source).trim_start().starts_with("export type ") {
        return;
    }
    let mut push = |local: &str, imported: &str| {
        u.signals.reexports.push(Import {
            source: path.into(),
            local: local.into(),
            imported: imported.into(),
        })
    };
    let specifiers: Vec<_> = nodes(n)
        .filter(|c| c.kind() == "export_specifier")
        .collect();
    if specifiers.is_empty()
        && text(n, source)
            .split_once("from")
            .is_some_and(|(head, _)| head.trim_end().ends_with('*'))
    {
        push("*", "*");
    }
    for s in specifiers {
        if text(s, source).starts_with("type ") {
            continue;
        }
        let name = field(s, "name", source);
        let alias = field(s, "alias", source);
        push(if alias.is_empty() { name } else { alias }, name);
    }
    u.referenced_symbols.push(file_symbol(path).into());
}

fn frontend_import(n: Node<'_>, source: &str, u: &mut CodeUnit) {
    let path = literal(field(n, "source", source));
    if path.is_empty() {
        return;
    }
    let mut add = |local: &str, imported: &str| {
        if !local.is_empty() {
            u.signals.imports.push(Import {
                source: path.into(),
                local: local.into(),
                imported: imported.into(),
            });
        }
    };
    for item in nodes(n) {
        match item.kind() {
            "import_specifier" => {
                let name = field(item, "name", source);
                let alias = field(item, "alias", source);
                add(if alias.is_empty() { name } else { alias }, name);
            }
            "namespace_import" => {
                if let Some(id) = item.named_child(0) {
                    add(text(id, source), "*")
                }
            }
            "identifier" if item.parent().is_some_and(|p| p.kind() == "import_clause") => {
                add(text(item, source), "default")
            }
            _ => (),
        }
    }
    if path.starts_with(['.', '@', '/', '~']) {
        u.referenced_symbols.push(file_symbol(path).into());
    }
}

pub(super) fn route_path<'a>(object: Node<'_>, source: &'a str) -> Option<&'a str> {
    children(object).into_iter().find_map(|p| {
        if p.kind() != "pair" || literal(field(p, "key", source)) != "path" {
            return None;
        }
        let v = p.child_by_field_name("value")?;
        (v.kind() == "string").then(|| literal(text(v, source)))
    })
}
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

pub(super) fn frontend(root: Node<'_>, source: &str, u: &mut CodeUnit) {
    let mut facts = FrontendFacts {
        component: u.file.ends_with(".vue"),
        unresolved: root.has_error(),
        ..Default::default()
    };
    for n in nodes(root) {
        match n.kind() {
            "import_statement" => frontend_import(n, source, u),
            "export_statement" if n.child_by_field_name("source").is_some() => {
                frontend_reexport(n, source, u)
            }
            "export_statement"
                if children(n).iter().any(|v| v.kind() == "identifier")
                    && text(n, source).trim_start().starts_with("export default ") =>
            {
                facts.default_export = n.named_child(0).map(|v| text(v, source).into());
            }
            "function_declaration"
            | "method_definition"
            | "arrow_function"
            | "function_expression" => {
                let name = if matches!(n.kind(), "arrow_function" | "function_expression") {
                    let Some(parent) = n.parent() else { continue };
                    match parent.kind() {
                        "variable_declarator" => field(parent, "name", source),
                        // `component: () => import(...)` inside a route record is
                        // a lazy loader, not behaviour of the router file.
                        "pair"
                            if parent
                                .parent()
                                .is_some_and(|o| route_path(o, source).is_some()) =>
                        {
                            continue
                        }
                        "pair" => field(parent, "key", source),
                        _ => continue,
                    }
                } else {
                    field(n, "name", source)
                };
                if n.parent().is_some_and(|p| {
                    p.kind() == "export_statement"
                        && text(p, source).trim_start().starts_with("export default ")
                }) && !name.is_empty()
                {
                    facts.default_export = Some(name.into());
                }
                if !name.is_empty() {
                    u.methods.push(method(n, name, source, &[]));
                }
            }
            _ => (),
        }
    }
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
    if u.stack == "react" {
        frontend::jsx_routes(root, source, u);
    }
    frontend::analyse(root, source, u, &mut facts);
    u.signals.frontend = Some(facts);
}

pub(super) fn frontend_route(u: &mut CodeUnit, path: String, name: &str) {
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
        method: "GET".into(),
        path,
        handler: symbol.into(),
        component: component.map(str::to_owned),
    });
    u.referenced_symbols.push(symbol.into());
}

pub(super) fn typescript_fields(root: Node<'_>, source: &str) -> Vec<Parameter> {
    let mut groups: Vec<(&str, Vec<(&str, &str)>)> = Vec::new();
    for n in nodes(root) {
        let (owner, body) = match n.kind() {
            "interface_declaration" => (field(n, "name", source), n.child_by_field_name("body")),
            "type_alias_declaration" => (
                field(n, "name", source),
                n.child_by_field_name("value")
                    .filter(|v| v.kind() == "object_type"),
            ),
            _ => continue,
        };
        let Some(body) = body else { continue };
        let props: Vec<_> = children(body)
            .into_iter()
            .filter(|p| p.kind() == "property_signature")
            .filter_map(|p| {
                let name = literal(field(p, "name", source));
                (!name.is_empty()).then(|| {
                    (
                        name,
                        field(p, "type", source).trim_start_matches(':').trim(),
                    )
                })
            })
            .collect();
        if !props.is_empty() {
            groups.push((owner, props));
        }
    }
    let qualify = groups.len() > 1;
    groups
        .into_iter()
        .flat_map(|(owner, props)| {
            props.into_iter().map(move |(name, ty)| Parameter {
                name: if qualify && !owner.is_empty() {
                    format!("{owner}.{name}")
                } else {
                    name.into()
                },
                ty: ty.into(),
            })
        })
        .collect()
}

fn has_children(object: Node<'_>, source: &str) -> bool {
    children(object).into_iter().any(|p| {
        p.kind() == "pair"
            && literal(field(p, "key", source)) == "children"
            && p.child_by_field_name("value")
                .is_some_and(|v| children(v).iter().any(|c| c.kind() == "object"))
    })
}

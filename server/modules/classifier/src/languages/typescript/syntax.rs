use crate::analysis::syntax::{children, field, file_symbol, literal, method, nodes, text};
use crate::model::*;

use tree_sitter::Node;
pub(crate) fn constant<'a>(n: Node<'_>, name: &str, source: &'a str) -> Option<&'a str> {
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
    if path.is_empty() || (!path.starts_with(['.', '@', '/', '~']) && !path.starts_with("src/")) {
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
    if path.starts_with(['.', '@', '/', '~']) || path.starts_with("src/") {
        u.referenced_symbols.push(file_symbol(path).into());
    }
}

pub(crate) fn route_path<'a>(object: Node<'_>, source: &'a str) -> Option<&'a str> {
    children(object).into_iter().find_map(|p| {
        if p.kind() != "pair" || literal(field(p, "key", source)) != "path" {
            return None;
        }
        let v = p.child_by_field_name("value")?;
        (v.kind() == "string").then(|| literal(text(v, source)))
    })
}
pub(crate) fn frontend(root: Node<'_>, source: &str, u: &mut CodeUnit) {
    let mut facts = FrontendFacts {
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
                        "public_field_definition" => literal(field(parent, "name", source)),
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
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for m in &u.methods {
        *counts.entry(m.name.clone()).or_insert(0) += 1;
    }
    if counts.values().any(|&c| c > 1) {
        let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for m in &mut u.methods {
            if counts.get(&m.name).copied().unwrap_or(0) > 1 {
                let idx = seen.entry(m.name.clone()).or_insert(0);
                *idx += 1;
                if *idx > 1 {
                    m.name = format!("{}~{}", m.name, *idx);
                }
            }
        }
    }
    u.signals.frontend = Some(facts);
}

pub(crate) fn typescript_fields(root: Node<'_>, source: &str) -> Vec<FieldFact> {
    type Property<'a> = (&'a str, &'a str, bool);
    let mut groups: Vec<(&str, Vec<Property<'_>>)> = Vec::new();
    for n in nodes(root) {
        let (owner, body) = match n.kind() {
            "interface_declaration" | "class_declaration" => {
                (field(n, "name", source), n.child_by_field_name("body"))
            }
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
            .filter(|p| {
                matches!(p.kind(), "property_signature" | "public_field_definition")
                    && !p.child_by_field_name("value").is_some_and(|v| {
                        matches!(v.kind(), "arrow_function" | "function_expression")
                    })
            })
            .filter_map(|p| {
                let name = literal(field(p, "name", source));
                let readonly = text(p, source).trim_start().starts_with("readonly ");
                (!name.is_empty()).then(|| {
                    (
                        name,
                        field(p, "type", source).trim_start_matches(':').trim(),
                        readonly,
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
            props
                .into_iter()
                .map(move |(name, ty, readonly)| FieldFact {
                    name: if qualify && !owner.is_empty() {
                        format!("{owner}.{name}")
                    } else {
                        name.into()
                    },
                    ty: ty.into(),
                    visibility: None,
                    modifiers: if readonly {
                        vec!["readonly".into()]
                    } else {
                        Vec::new()
                    },
                    attributes: Vec::new(),
                })
        })
        .collect()
}

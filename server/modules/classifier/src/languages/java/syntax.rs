pub(crate) enum JavaImpl {
    Single(usize),
    Ambiguous(Vec<usize>),
}

use crate::analysis::syntax::{annotations, children, field, method, nodes, parameters, text};
use crate::model::*;

use std::collections::HashMap;
use tree_sitter::Node;
fn declaration(root: Node<'_>, decl: Node<'_>, source: &str, u: &mut CodeUnit) {
    for ty in nodes(decl)
        .filter(|n| {
            std::iter::successors(n.parent(), |p| p.parent())
                .take_while(|p| *p != decl)
                .all(|p| !is_type(&p))
        })
        .filter(|c| matches!(c.kind(), "type_identifier" | "identifier"))
    {
        let name = text(ty, source);
        if name.starts_with(char::is_uppercase) {
            u.referenced_symbols.push(name.to_owned());
        }
    }
    u.symbol = field(decl, "name", source).to_owned();
    u.doc = crate::analysis::syntax::doc_first_sentence(decl, source);
    u.span = Some(LineSpan {
        start_line: decl.start_position().row + 1,
        end_line: decl.end_position().row + 1,
    });
    u.signals.interface = decl.kind() == "interface_declaration";
    if u.signals.interface {
        u.kind = "interface".into();
    }
    u.declaration_kind = match decl.kind() {
        "interface_declaration" => "interface",
        "enum_declaration" => "enum",
        "record_declaration" => "record",
        "annotation_type_declaration" => "annotation",
        _ => "class",
    }
    .into();
    let (decl_vis, mut decl_mods) = java_modifiers(decl, source);
    if let Some(vis) = decl_vis {
        decl_mods.insert(0, vis);
    }
    u.modifiers = decl_mods;
    for import in children(root)
        .into_iter()
        .filter(|c| c.kind() == "import_declaration")
    {
        let raw = text(import, source)
            .trim_start_matches("import")
            .trim_end_matches(';')
            .trim();
        if raw.starts_with("static ") {
            continue;
        }
        if let Some((_, local)) = raw.rsplit_once('.') {
            u.signals.imports.push(Import {
                source: raw.into(),
                local: local.into(),
                imported: local.into(),
            });
        }
    }
    let package = children(root)
        .into_iter()
        .find(|c| c.kind() == "package_declaration")
        .and_then(|n| n.named_child(0))
        .map(|v| text(v, source));
    u.fqn = package
        .map(|p| format!("{}.{}", p, u.symbol))
        .unwrap_or_else(|| u.symbol.clone());
    let annotations = annotations(decl, source);
    u.signals.annotations = annotations.iter().map(|(s, _)| s.to_string()).collect();
    u.attributes = crate::analysis::syntax::to_attribute_facts(&annotations);
    for child in children(decl) {
        if matches!(
            child.kind(),
            "superclass" | "super_interfaces" | "extends_interfaces"
        ) {
            for ty in nodes(child).filter(|n| {
                n.kind() == "type_identifier"
                    && !n.parent().is_some_and(|p| p.kind() == "type_arguments")
            }) {
                let super_name = text(ty, source);
                u.signals.super_types.push(super_name.into());
            }
        }
    }
    let Some(body) = decl.child_by_field_name("body") else {
        return;
    };
    if decl.kind() == "record_declaration" {
        u.fields = parameters(decl, source)
            .into_iter()
            .map(FieldFact::from)
            .collect();
    }
    for member in members(body)
        .into_iter()
        .filter(|c| c.kind() == "field_declaration")
    {
        let ty = field(member, "type", source);
        let (f_vis, f_mods) = java_modifiers(member, source);
        let f_anns = crate::analysis::syntax::to_attribute_facts(
            &crate::analysis::syntax::annotations(member, source),
        );
        for var in children(member)
            .into_iter()
            .filter(|c| c.kind() == "variable_declarator")
        {
            let fname = field(var, "name", source);
            u.fields.push(FieldFact {
                name: fname.into(),
                ty: ty.into(),
                visibility: f_vis.clone(),
                modifiers: f_mods.clone(),
                attributes: f_anns.clone(),
            });
        }
    }
    let methods: Vec<_> = members(body).into_iter().filter(|c| is_method(c)).collect();
    let mut counts = HashMap::new();
    for &member in &methods {
        *counts.entry(field(member, "name", source)).or_insert(0) += 1;
    }
    for member in methods {
        let name = field(member, "name", source);
        let mut parsed = method(member, name, source, &u.fields);
        parsed.origin = Some(MethodOrigin::Declared);
        parsed.visibility = java_modifiers(member, source).0.unwrap_or_else(|| {
            match decl.kind() {
                "interface_declaration" | "annotation_type_declaration" => "public",
                "enum_declaration" if member.kind() == "constructor_declaration" => "private",
                _ => "package",
            }
            .into()
        });
        if member.kind() == "compact_constructor_declaration" {
            parsed.params = parameters(decl, source);
        }
        if let Some(params) = member.child_by_field_name("parameters") {
            for (param, node) in parsed
                .params
                .iter_mut()
                .zip(children(params).into_iter().filter(|n| !n.is_extra()))
            {
                if node.kind() == "spread_parameter" {
                    if let Some(ty) = children(node)
                        .into_iter()
                        .find(|n| !matches!(n.kind(), "modifiers" | "variable_declarator"))
                    {
                        param.ty = format!("{}[]", text(ty, source));
                    }
                    if let Some(var) = children(node)
                        .into_iter()
                        .find(|n| n.kind() == "variable_declarator")
                    {
                        param.name = field(var, "name", source).into();
                    }
                }
            }
        }
        if counts[name] > 1 {
            let params = parsed
                .params
                .iter()
                .map(|p| p.ty.replace(' ', ""))
                .collect::<Vec<_>>();
            parsed.key = Some(format!("{name}({})", params.join(",")));
        }
        u.methods.push(parsed);
    }
}

fn is_type(n: &Node) -> bool {
    matches!(
        n.kind(),
        "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "annotation_type_declaration"
    )
}
pub(super) fn members(body: Node<'_>) -> Vec<Node<'_>> {
    children(body)
        .into_iter()
        .flat_map(|n| {
            if n.kind() == "enum_body_declarations" {
                children(n)
            } else {
                vec![n]
            }
        })
        .collect()
}
pub(super) fn is_method(c: &Node) -> bool {
    matches!(
        c.kind(),
        "method_declaration"
            | "constructor_declaration"
            | "compact_constructor_declaration"
            | "annotation_type_element_declaration"
    )
}
pub(crate) fn java(
    root: Node<'_>,
    source: &str,
    u: &mut CodeUnit,
    siblings: &mut Vec<CodeUnit>,
    enhance: impl Fn(Node, &str, &mut CodeUnit),
) {
    let mut types: Vec<_> = children(root)
        .into_iter()
        .filter(is_type)
        .map(|n| (n, None::<String>, None))
        .collect();
    if let Some(i) = types
        .iter()
        .position(|(n, _, _)| field(*n, "name", source) == u.symbol)
    {
        types.swap(0, i);
    }
    let mut i = 0;
    while i < types.len() {
        let (decl, owner, scope) = types[i].clone();
        i += 1;
        if field(decl, "name", source).is_empty() {
            continue;
        }
        let mut ty = u.clone();
        declaration(root, decl, source, &mut ty);
        if let Some(parent) = owner {
            ty.fqn = format!("{parent}.{}", ty.symbol);
            ty.signals.owner_fqn = Some(parent);
        }
        ty.signals.scope = scope.or_else(|| super::contracts::scope(&ty));
        super::resources::extract(&mut ty);
        enhance(decl, source, &mut ty);
        ty.signals.contract = ty.signals.interface
            && ty.kind == "interface"
            && ty.routes.is_empty()
            && ty.exit_points.is_empty()
            && !ty.methods.is_empty()
            && decl.child_by_field_name("body").is_some_and(|body| {
                members(body)
                    .iter()
                    .filter(|n| is_method(n))
                    .all(|n| n.child_by_field_name("body").is_none())
            });
        if let Some(body) = decl.child_by_field_name("body") {
            types.extend(
                members(body)
                    .into_iter()
                    .filter(is_type)
                    .map(|n| (n, Some(ty.fqn.clone()), ty.signals.scope)),
            );
        }
        siblings.push(ty);
    }
    if siblings.is_empty() {
        u.symbol.clear()
    } else {
        *u = siblings.remove(0);
    }
}

fn java_modifiers(n: Node<'_>, source: &str) -> (Option<String>, Vec<String>) {
    let mut visibility = None;
    let mut mods = Vec::new();
    let Some(m) = children(n).into_iter().find(|c| c.kind() == "modifiers") else {
        return (visibility, mods);
    };
    let mut cursor = m.walk();
    for child in m.children(&mut cursor) {
        if matches!(child.kind(), "marker_annotation" | "annotation") {
            continue;
        }
        let tok = text(child, source).trim();
        match tok {
            "public" | "private" | "protected" => visibility = Some(tok.to_owned()),
            "static" | "final" | "abstract" | "sealed" | "transient" | "volatile"
            | "synchronized" => {
                mods.push(tok.to_owned());
            }
            _ => {}
        }
    }
    (visibility, mods)
}

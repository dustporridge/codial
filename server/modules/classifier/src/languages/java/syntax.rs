pub(crate) enum JavaImpl {
    Single(usize),
    Ambiguous(Vec<usize>),
}

use crate::analysis::syntax::{annotations, children, field, method, nodes, parameters, text};
use crate::model::*;

use std::collections::HashMap;
use tree_sitter::Node;
fn declaration(root: Node<'_>, decl: Node<'_>, source: &str, u: &mut CodeUnit) {
    for ty in nodes(decl).filter(|c| matches!(c.kind(), "type_identifier" | "identifier")) {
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
    for member in children(body)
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
    let methods: Vec<_> = children(body)
        .into_iter()
        .filter(|c| matches!(c.kind(), "method_declaration" | "constructor_declaration"))
        .collect();
    let mut counts = HashMap::new();
    for &member in &methods {
        *counts.entry(field(member, "name", source)).or_insert(0) += 1;
    }
    for member in methods {
        let name = field(member, "name", source);
        let mut parsed = method(member, name, source, &u.fields);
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

pub(crate) fn java(
    root: Node<'_>,
    source: &str,
    u: &mut CodeUnit,
    siblings: &mut Vec<CodeUnit>,
    enhance: impl Fn(Node, &str, &mut CodeUnit),
) {
    let declarations: Vec<_> = children(root)
        .into_iter()
        .filter(|n| {
            matches!(
                n.kind(),
                "class_declaration"
                    | "interface_declaration"
                    | "record_declaration"
                    | "enum_declaration"
            )
        })
        .collect();
    let Some(&decl) = declarations
        .iter()
        .find(|c| field(**c, "name", source) == u.symbol)
        .or_else(|| declarations.first())
    else {
        return;
    };
    for &other in declarations.iter().filter(|&&n| n != decl) {
        let mut ty = u.clone();
        declaration(root, other, source, &mut ty);
        enhance(other, source, &mut ty);
        siblings.push(ty);
    }
    declaration(root, decl, source, u);
    enhance(decl, source, u);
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

use super::{children, field, literal, nodes, route_path};
use codial_domain::analysis::{Call, CodeUnit};
use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};
use tree_sitter::Node;

pub(super) fn default_child(object: Node<'_>, source: &str) -> bool {
    children(object).into_iter().any(|p| {
        if p.kind() != "pair" || literal(field(p, "key", source)) != "children" {
            return false;
        }
        p.child_by_field_name("value")
            .filter(|v| v.kind() == "array")
            .is_some_and(|a| {
                children(a)
                    .into_iter()
                    .any(|child| child.kind() == "object" && route_path(child, source) == Some(""))
            })
    })
}

pub(super) fn state_only(call: Node<'_>, source: &str) -> bool {
    let Some(args) = call.child_by_field_name("arguments") else {
        return false;
    };
    let Some(options) = children(args).into_iter().find(|v| v.kind() == "object") else {
        return false;
    };
    let keys: Vec<_> = children(options)
        .into_iter()
        .map(|p| literal(field(p, "key", source)))
        .collect();
    keys.contains(&"state") && !keys.contains(&"actions")
}

// Named functions are analysed separately. Anonymous lifecycle callbacks such
// as onMounted(() => load()) belong to setup.
fn in_method(mut node: Node<'_>) -> bool {
    while let Some(p) = node.parent() {
        if matches!(p.kind(), "function_declaration" | "method_definition")
            || (matches!(p.kind(), "arrow_function" | "function_expression")
                && p.parent()
                    .is_some_and(|outer| matches!(outer.kind(), "variable_declarator" | "pair")))
        {
            return true;
        }
        node = p;
    }
    false
}

pub(super) fn setup(root: Node<'_>, source: &str, unit: &mut CodeUnit) {
    // Track a local receiver created from a statically imported Pinia factory.
    for decl in nodes(root).filter(|n| n.kind() == "variable_declarator" && !in_method(*n)) {
        let Some(id) = decl
            .child_by_field_name("name")
            .filter(|v| v.kind() == "identifier")
        else {
            continue;
        };
        let Some(call) = decl
            .child_by_field_name("value")
            .filter(|v| v.kind() == "call_expression")
        else {
            continue;
        };
        let factory = field(call, "function", source);
        let Some(binding) = unit.signals.imports.iter().find(|b| {
            b.local == factory && (b.imported.starts_with("use") || b.local.starts_with("use"))
        }) else {
            continue;
        };
        unit.signals.imports.push(codial_domain::analysis::Import {
            source: binding.source.clone(),
            local: super::text(id, source).into(),
            imported: "*".into(),
        });
    }
    let mut calls = HashSet::new();
    for n in nodes(root).filter(|n| n.kind() == "call_expression" && !in_method(*n)) {
        let callee = field(n, "function", source);
        let (owner, target) = callee.rsplit_once('.').unwrap_or(("", callee));
        if !unit
            .signals
            .imports
            .iter()
            .any(|b| b.local == if owner.is_empty() { target } else { owner })
            || !calls.insert(callee)
        {
            continue;
        }
        unit.signals.setup_calls.push(Call {
            target: target.into(),
            owner: (!owner.is_empty()).then(|| owner.into()),
            local: owner.is_empty(),
            receiver: None,
            argument_types: vec![],
        });
    }
}

pub(super) fn template(source: &str, unit: &mut CodeUnit) {
    static OMIT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?is)<!--.*?-->|<script\b[^>]*>.*?</script\s*>|<style\b[^>]*>.*?</style\s*>")
            .unwrap()
    });
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<([a-zA-Z][\w-]*)\b").unwrap());
    let template = OMIT.replace_all(source, "");
    let tags: HashSet<_> = TAG
        .captures_iter(&template)
        .map(|c| c[1].replace('-', "").to_lowercase())
        .collect();
    for binding in &unit.signals.imports {
        if tags.contains(&binding.local.to_lowercase()) {
            unit.signals.rendered.push(binding.local.clone());
        }
    }
}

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
    let children = children(args);
    if let Some(options) = children.iter().copied().find(|v| v.kind() == "object") {
        let keys: Vec<_> = super::children(options)
            .into_iter()
            .map(|p| literal(field(p, "key", source)))
            .collect();
        return keys.contains(&"state") && !keys.contains(&"actions");
    }
    if let Some(setup_fn) = children
        .into_iter()
        .find(|v| matches!(v.kind(), "arrow_function" | "function_expression"))
    {
        if let Some(body) = setup_fn.child_by_field_name("body") {
            return !nodes(body).any(|n| {
                matches!(
                    n.kind(),
                    "function_declaration"
                        | "method_definition"
                        | "arrow_function"
                        | "function_expression"
                )
            });
        }
    }
    false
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
    // Track receivers (`const store = useStore()`) and destructured bindings
    // (`const { load: loadCatalog, getItem } = useCatalog()`) created from
    // statically imported Pinia / composable factories.
    for decl in nodes(root).filter(|n| n.kind() == "variable_declarator") {
        let Some(lhs) = decl.child_by_field_name("name") else {
            continue;
        };
        let Some(call) = decl
            .child_by_field_name("value")
            .filter(|v| v.kind() == "call_expression")
        else {
            continue;
        };
        let factory = field(call, "function", source);
        let Some(binding_source) = unit
            .signals
            .imports
            .iter()
            .find(|b| {
                b.local == factory && (b.imported.starts_with("use") || b.local.starts_with("use"))
            })
            .map(|b| b.source.clone())
        else {
            continue;
        };
        match lhs.kind() {
            "identifier" => {
                let local = super::text(lhs, source);
                if !local.is_empty() && !unit.signals.imports.iter().any(|b| b.local == local) {
                    unit.signals.imports.push(codial_domain::analysis::Import {
                        source: binding_source,
                        local: local.into(),
                        imported: "*".into(),
                    });
                }
            }
            "object_pattern" => {
                for prop in children(lhs) {
                    let (imported, local) = match prop.kind() {
                        "shorthand_property_identifier_pattern" => {
                            let s = super::text(prop, source);
                            (s, s)
                        }
                        "pair_pattern" => {
                            let key = literal(field(prop, "key", source));
                            let val = prop.child_by_field_name("value").map(|v| {
                                if v.kind() == "assignment_pattern" {
                                    field(v, "left", source)
                                } else {
                                    super::text(v, source)
                                }
                            });
                            (key, val.unwrap_or(""))
                        }
                        "object_assignment_pattern" => {
                            let s = field(prop, "left", source);
                            (s, s)
                        }
                        _ => continue,
                    };
                    if !imported.is_empty()
                        && !local.is_empty()
                        && !unit.methods.iter().any(|m| m.name == local)
                        && !unit.signals.imports.iter().any(|b| b.local == local)
                    {
                        unit.signals.imports.push(codial_domain::analysis::Import {
                            source: binding_source.clone(),
                            local: local.into(),
                            imported: imported.into(),
                        });
                    }
                }
            }
            _ => (),
        }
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

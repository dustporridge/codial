use super::frontend::record;
use crate::analysis::syntax::{children, field, literal, nodes};
use crate::languages::typescript::route_path;
use crate::model::{Call, CodeUnit};
use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};
use tree_sitter::Node;

pub(crate) fn default_child(object: Node<'_>, source: &str) -> bool {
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

pub(crate) fn state_only(call: Node<'_>, source: &str) -> bool {
    let Some(args) = call.child_by_field_name("arguments") else {
        return false;
    };
    let children = children(args);
    if let Some(options) = children.iter().copied().find(|v| v.kind() == "object") {
        let keys: Vec<_> = crate::analysis::syntax::children(options)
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

pub(crate) fn setup(root: Node<'_>, source: &str, unit: &mut CodeUnit) {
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
                b.local == factory
                    && (b.source.starts_with(['.', '@', '/', '~']) || b.source.starts_with("src/"))
            })
            .map(|b| b.source.clone())
        else {
            continue;
        };
        match lhs.kind() {
            "identifier" => {
                let local = crate::analysis::syntax::text(lhs, source);
                if !local.is_empty() && !unit.signals.imports.iter().any(|b| b.local == local) {
                    unit.signals.imports.push(crate::model::Import {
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
                            let s = crate::analysis::syntax::text(prop, source);
                            (s, s)
                        }
                        "pair_pattern" => {
                            let key = literal(field(prop, "key", source));
                            let val = prop.child_by_field_name("value").map(|v| {
                                if v.kind() == "assignment_pattern" {
                                    field(v, "left", source)
                                } else {
                                    crate::analysis::syntax::text(v, source)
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
                        unit.signals.imports.push(crate::model::Import {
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
            trigger: None,
            target: target.into(),
            owner: (!owner.is_empty()).then(|| owner.into()),
            local: owner.is_empty(),
            receiver: None,
            argument_types: vec![],
            resolution: None,
            resolved_method_id: None,
            candidates: Vec::new(),
            reason: None,
            line: Some(n.start_position().row + 1),
        });
    }
}

// Quoted attribute values may contain '>' (arrow functions and comparisons).
// Parse directive expressions with the same TS grammar as script setup.
pub(crate) fn template(
    source: &str,
    unit: &mut CodeUnit,
    parser: &mut tree_sitter::Parser,
    script: Node<'_>,
    script_source: &str,
) {
    static OMIT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?is)<!--.*?-->|<script\b[^>]*>.*?</script\s*>|<style\b[^>]*>.*?</style\s*>")
            .unwrap()
    });
    static TAG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"<([a-zA-Z][\w.-]*)\b((?:[^"'>]|"[^"]*"|'[^']*')*)>"#).unwrap()
    });
    static ATTR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?:^|\s)([^\s=/>]+)\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap()
    });
    let template = OMIT.replace_all(source, |m: &regex::Captures<'_>| {
        "\n".repeat(m[0].matches('\n').count())
    });
    let Some(facts) = unit.signals.frontend.as_mut() else {
        return;
    };
    let mut expressions = String::new();
    let mut events = std::collections::BTreeMap::new();
    let mut cursor = 0;
    for tag in TAG.captures_iter(&template) {
        let key = tag[1].replace('-', "").to_lowercase();
        facts.outlet |= key == "routerview";
        let local = unit
            .signals
            .imports
            .iter()
            .find(|i| i.local.to_lowercase() == key)
            .map(|i| i.local.as_str());
        if let Some(child) = local {
            record(&mut unit.signals.rendered, child);
        }
        for attr in ATTR.captures_iter(&tag[2]) {
            let name = &attr[1];
            let model = name.starts_with("v-model");
            let event = name.starts_with('@') || name.starts_with("v-on:");
            let bound = name.starts_with(':') || name.starts_with("v-bind");
            if !event && !bound && !model && !name.starts_with("v-") {
                continue;
            }
            if let Some(child) = local {
                if event || model {
                    record(&mut facts.event_children, child);
                }
                if bound || model {
                    record(&mut facts.bound_children, child);
                }
            }
            let expr = attr.get(2).or_else(|| attr.get(3)).unwrap().as_str().trim();
            if name == ":is" && key == "component" {
                if unit.signals.imports.iter().any(|i| i.local == expr) {
                    record(&mut unit.signals.rendered, expr);
                } else {
                    facts.unresolved = true;
                }
            }
            if expr.contains('(') || event {
                let value = attr.get(2).or_else(|| attr.get(3)).unwrap();
                let offset = tag.get(2).unwrap().start()
                    + value.start()
                    + (value.as_str().len() - value.as_str().trim_start().len());
                expressions.extend(template[cursor..offset].chars().filter(|c| *c == '\n'));
                cursor = offset + expr.len();
                if event {
                    events.insert(
                        expressions.len(),
                        (expressions.len() + expr.len(), name.to_owned()),
                    );
                }
                expressions.push_str(expr);
                if event
                    && expr.split('.').all(|s| {
                        !s.is_empty()
                            && s.chars()
                                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
                    })
                {
                    expressions.push_str("()");
                }
                expressions.push(';');
            }
        }
    }
    if expressions.is_empty() {
        return;
    }
    let Some(tree) = parser.parse(&expressions, None) else {
        return;
    };
    super::frontend::directive_effects(
        script,
        script_source,
        &unit.signals.imports,
        tree.root_node(),
        &expressions,
        facts,
    );
    for n in nodes(tree.root_node()).filter(|n| n.kind() == "call_expression") {
        let callee = field(n, "function", &expressions);
        let (obj, target) = callee.rsplit_once('.').unwrap_or(("", callee));
        let trigger = events
            .range(..=n.start_byte())
            .next_back()
            .filter(|(_, (end, _))| n.start_byte() < *end)
            .map(|(_, (_, name))| name.clone());
        let local_event =
            trigger.is_some() && obj.is_empty() && unit.methods.iter().any(|m| m.name == target);
        if !local_event
            && !unit
                .signals
                .imports
                .iter()
                .any(|i| i.local == if obj.is_empty() { target } else { obj })
        {
            continue;
        }
        if trigger.is_none()
            && unit
                .signals
                .setup_calls
                .iter()
                .any(|c| c.target == target && c.owner.as_deref().unwrap_or("") == obj)
        {
            continue;
        }
        unit.signals.setup_calls.push(Call {
            trigger,
            target: target.into(),
            owner: (!obj.is_empty()).then(|| obj.into()),
            local: obj.is_empty(),
            receiver: None,
            argument_types: vec![],
            resolution: None,
            resolved_method_id: None,
            candidates: Vec::new(),
            reason: None,
            line: Some(n.start_position().row + 1),
        });
    }
}

pub(crate) mod sfc;
pub(crate) struct Vue;
impl crate::analysis::core::traits::FrameworkAnalyzer for Vue {
    fn id(&self) -> &'static str {
        "vue"
    }
    fn language(&self) -> &'static str {
        "typescript"
    }
    fn detect(&self, m: &crate::analysis::detect::Manifest) -> bool {
        m.stacks.iter().any(|s| s == "vue") || m.has(&["\"vue\"", "'vue'", "vue-router", "pinia"])
    }
    fn template(&self) -> Option<&'static str> {
        Some("vue")
    }
    fn prepare(&self, file: &str, src: &str) -> Option<String> {
        file.ends_with(".vue").then(|| sfc::scripts(src))
    }
    fn enrich(
        &self,
        n: tree_sitter::Node,
        s: &str,
        raw: &str,
        u: &mut crate::model::CodeUnit,
        p: &mut tree_sitter::Parser,
    ) {
        if u.stack != "vue" {
            return;
        }
        setup(n, s, u);
        if u.file.ends_with(".vue") {
            template(raw, u, p, n, s)
        }
    }
}

use crate::analysis::syntax::{annotations, children, field, nodes, paths};
use crate::model::*;
use regex::Regex;
use std::{collections::HashMap, sync::LazyLock};
use tree_sitter::Node;
pub(crate) fn spring_routes(prefixes: &[&str], ann: &[(&str, &str)], handler: &str) -> Vec<Route> {
    static VERB: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"RequestMethod\.(GET|PUT|POST|DELETE|PATCH|OPTIONS|HEAD)\b").unwrap()
    });
    static EXCHANGE_VERB: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"\bmethod\s*=\s*"(GET|PUT|POST|DELETE|PATCH|OPTIONS|HEAD)""#).unwrap()
    });
    let mut result = Vec::new();
    for &(annotation, arguments) in ann {
        let verbs = match annotation {
            "RequestMapping" => {
                let mut verbs: Vec<_> = VERB
                    .captures_iter(arguments)
                    .map(|c| c[1].to_owned())
                    .collect();
                if verbs.is_empty() {
                    verbs.push("ANY".into());
                }
                verbs
            }
            "HttpExchange" => {
                let mut verbs: Vec<_> = EXCHANGE_VERB
                    .captures_iter(arguments)
                    .map(|c| c[1].to_owned())
                    .collect();
                if verbs.is_empty() {
                    verbs.push("ANY".into());
                }
                verbs
            }
            "GetMapping" | "PutMapping" | "DeleteMapping" | "PostMapping" | "PatchMapping" => {
                vec![annotation.trim_end_matches("Mapping").to_uppercase()]
            }
            "GetExchange" | "PutExchange" | "DeleteExchange" | "PostExchange" | "PatchExchange" => {
                vec![annotation.trim_end_matches("Exchange").to_uppercase()]
            }
            _ => continue,
        };
        for prefix in prefixes {
            for part in paths(arguments) {
                let path = format!(
                    "/{}",
                    [prefix.trim_matches('/'), part.trim_matches('/')]
                        .into_iter()
                        .filter(|p| !p.is_empty())
                        .collect::<Vec<_>>()
                        .join("/")
                );
                for method in &verbs {
                    result.push(Route {
                        raw_path: {
                            let raw = if part.is_empty() {
                                prefix.to_string()
                            } else if prefix.is_empty() {
                                part.to_string()
                            } else {
                                format!(
                                    "{}/{}",
                                    prefix.trim_end_matches('/'),
                                    part.trim_start_matches('/')
                                )
                            };
                            let raw = if raw.starts_with('/') {
                                raw
                            } else {
                                format!("/{raw}")
                            };
                            (raw != path).then_some(raw)
                        },
                        method: method.clone(),
                        path: path.clone(),
                        handler: handler.to_owned(),
                        component: None,
                    });
                }
            }
        }
    }
    result
}
pub(crate) fn annotation_string_arg(args: &str, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(pos) = args.find(key) {
            let rest = args[pos + key.len()..].trim_start();
            if let Some(after_eq) = rest.strip_prefix('=') {
                if let Some(val) = after_eq.split('"').nth(1).filter(|s| !s.is_empty()) {
                    return Some(val.to_string());
                }
            }
        }
    }
    if !args.contains('=') {
        if let Some(val) = args.split('"').nth(1).filter(|s| !s.is_empty()) {
            return Some(val.to_string());
        }
    }
    None
}

pub(crate) fn qualifier_from_annotations(anns: &[(&str, &str)]) -> Option<String> {
    for &(name, args) in anns {
        if name == "Qualifier" {
            if let Some(v) = annotation_string_arg(args, &["value"]) {
                return Some(v);
            }
        } else if name == "Resource" {
            if let Some(v) = annotation_string_arg(args, &["name"]) {
                return Some(v);
            }
        }
    }
    None
}

pub(crate) fn extract_constructor_qualifiers(
    ctor: Node<'_>,
    source: &str,
    fields: &[FieldFact],
    out: &mut std::collections::BTreeMap<String, String>,
) {
    let Some(params_node) = ctor.child_by_field_name("parameters") else {
        return;
    };
    let mut param_qualifiers = HashMap::new();
    for p in children(params_node)
        .into_iter()
        .filter(|c| c.kind() == "formal_parameter")
    {
        let anns = annotations(p, source);
        if let Some(q) = qualifier_from_annotations(&anns) {
            let pname = field(p, "name", source);
            if !pname.is_empty() {
                param_qualifiers.insert(pname.to_string(), q);
            }
        }
    }
    if param_qualifiers.is_empty() {
        return;
    }
    let field_names: std::collections::HashSet<&str> =
        fields.iter().map(|f| f.name.as_str()).collect();
    if let Some(body) = ctor.child_by_field_name("body") {
        for n in nodes(body).filter(|n| n.kind() == "assignment_expression") {
            let lhs = field(n, "left", source).trim();
            let rhs = field(n, "right", source).trim();
            if let Some(q) = param_qualifiers.get(rhs) {
                let target_field = lhs.strip_prefix("this.").unwrap_or(lhs);
                if field_names.contains(target_field) {
                    out.entry(target_field.to_string())
                        .or_insert_with(|| q.clone());
                }
            }
        }
    }
    for (pname, q) in param_qualifiers {
        if field_names.contains(pname.as_str()) {
            out.entry(pname).or_insert(q);
        }
    }
}

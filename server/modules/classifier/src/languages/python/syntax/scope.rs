//! Separate package exports from executable module bodies.
use super::*;

fn declaration(n: Node, src: &str, u: &CodeUnit) -> bool {
    match n.kind() {
        "decorated_definition" => definition(n).kind() == "class_definition",
        "comment"
        | "future_import_statement"
        | "import_statement"
        | "import_from_statement"
        | "class_definition" => true,
        "expression_statement" => n.named_child(0).is_some_and(|v| match v.kind() {
            "string" => !nodes(v).any(|x| x.kind() == "interpolation"),
            "assignment" => v.child_by_field_name("right").is_some_and(|rhs| {
                let key = field(v, "left", src);
                if key == "__all__" && matches!(rhs.kind(), "list" | "tuple") {
                    return children(rhs).iter().all(|item| {
                        matches!(item.kind(), "string" | "comment")
                            && !nodes(*item).any(|part| part.kind() == "interpolation")
                    });
                }
                if v.child_by_field_name("left")
                    .is_none_or(|lhs| lhs.kind() != "identifier")
                {
                    return false;
                }
                if matches!(rhs.kind(), "integer" | "float" | "true" | "false" | "none") {
                    return true;
                }
                if rhs.kind() == "string" {
                    return !nodes(rhs).any(|x| x.kind() == "interpolation");
                }
                if rhs.kind() == "call" {
                    let callee = field(rhs, "function", src);
                    return u.signals.imports.iter().any(|b| {
                        b.source == "logging"
                            && ((b.imported == "*" && callee == format!("{}.getLogger", b.local))
                                || (b.imported == "getLogger" && callee == b.local))
                    }) && rhs.child_by_field_name("arguments").is_some_and(|args| {
                        children(args).iter().all(|v| {
                            matches!(v.kind(), "identifier" | "string")
                                && !nodes(*v).any(|x| x.kind() == "interpolation")
                        })
                    });
                }
                false
            }),
            _ => false,
        }),
        _ => false,
    }
}

fn guard(n: Node, src: &str) -> bool {
    if n.kind() != "if_statement" {
        return false;
    }
    let Some(cond) = n.child_by_field_name("condition") else {
        return false;
    };
    if cond.kind() != "comparison_operator"
        || cond.child_count() != 3
        || cond.child(1).is_none_or(|op| op.kind() != "==")
    {
        return false;
    }
    let sides = children(cond);
    sides.len() == 2
        && sides
            .iter()
            .any(|v| v.kind() == "identifier" && text(*v, src) == "__name__")
        && sides
            .iter()
            .any(|v| v.kind() == "string" && literal(text(*v, src)) == "__main__")
}

pub(super) fn observe(root: Node, src: &str, u: &mut CodeUnit) {
    let namespace = !root.has_error() && children(root).into_iter().all(|n| declaration(n, src, u));
    let facts = u.signals.python.as_mut().unwrap();
    facts.namespace_only = namespace;
    if u.signals.scope == Some(SourceScope::Test) {
        return;
    }
    for n in children(root).into_iter().filter(|n| guard(*n, src)) {
        let Some(body) = n.child_by_field_name("consequence") else {
            continue;
        };
        let mut handlers = std::collections::BTreeSet::new();
        let mut executable = false;
        for stmt in children(body)
            .into_iter()
            .filter(|n| n.kind() == "expression_statement")
        {
            let Some(call) = stmt.named_child(0).filter(|v| v.kind() == "call") else {
                continue;
            };
            executable = true;
            let mut calls = vec![call];
            if let Some(args) = call.child_by_field_name("arguments") {
                calls.extend(children(args).into_iter().filter(|v| v.kind() == "call"));
            }
            for site in calls {
                let name = field(site, "function", src);
                if u.methods.iter().filter(|m| m.name == name).count() == 1 {
                    handlers.insert(name);
                }
            }
        }
        if !executable {
            continue;
        }
        facts.script_line = Some(n.start_position().row + 1);
        for handler in handlers {
            let route = Route {
                raw_path: None,
                method: "SCRIPT".into(),
                path: u.fqn.clone(),
                handler: handler.into(),
                component: None,
            };
            u.signals.route_templates.push(route.clone());
            u.routes.push(route);
        }
    }
}

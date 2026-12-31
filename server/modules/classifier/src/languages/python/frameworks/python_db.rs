//! Only collect syntax here. Do not assume a variable called redis or session has that type.
use crate::analysis::syntax::{children, field, nodes, text};
use crate::model::*;
use std::collections::HashMap;
use tree_sitter::Node;

fn imported(u: &CodeUnit, local: &str, library: &str, symbol: &str) -> bool {
    let mut matches = u.signals.imports.iter().filter(|i| i.local == local);
    matches
        .next()
        .is_some_and(|i| i.source.split('.').next() == Some(library) && i.imported == symbol)
        && matches.next().is_none()
}

fn unwrap_parens(mut n: Node) -> Node {
    while n.kind() == "parenthesized_expression" {
        let Some(expr) = children(n).into_iter().find(|c| c.kind() != "comment") else {
            break;
        };
        n = expr;
    }
    n
}

pub(crate) fn observe(n: Node, src: &str, u: &mut CodeUnit, m: &Method) {
    let Some(body) = n.child_by_field_name("body") else {
        return;
    };
    let mut statements = HashMap::new();
    let mut factories = HashMap::new();
    let mut blocked = std::collections::HashSet::new();
    for a in nodes(body).filter(|a| matches!(a.kind(), "assignment" | "augmented_assignment")) {
        let lhs = field(a, "left", src);
        if a.parent().and_then(|n| n.parent()) != Some(body) || factories.contains_key(lhs) {
            blocked.insert(lhs);
        }
        let Some(mut rhs) = a.child_by_field_name("right") else {
            continue;
        };
        rhs = unwrap_parens(rhs);
        if rhs.kind() == "await" {
            let Some(v) = rhs.named_child(0) else {
                continue;
            };
            rhs = v;
        }
        if rhs.kind() == "call" {
            statements.insert(lhs, (rhs, a.end_byte()));
            factories.insert(
                lhs,
                (
                    field(rhs, "function", src),
                    rhs.start_position().row + 1,
                    a.end_byte(),
                ),
            );
        } else {
            blocked.insert(lhs);
        }
    }
    let mut found = vec![];
    for call in nodes(body).filter(|n| n.kind() == "call") {
        let mut parent = call.parent();
        while let Some(p) = parent {
            if matches!(
                p.kind(),
                "function_definition" | "lambda" | "class_definition"
            ) {
                break;
            }
            parent = p.parent();
        }
        if parent != Some(n) {
            continue;
        }
        let Some((owner, op)) = field(call, "function", src).rsplit_once('.') else {
            continue;
        };
        if blocked.contains(owner) {
            continue;
        }
        let line = call.start_position().row + 1;
        if let Some(&(factory, factory_line, end)) = factories.get(owner) {
            if end < call.start_byte()
                && !m.params.iter().any(|p| p.name == factory)
                && !blocked.contains(factory)
                && !factories.contains_key(factory)
                && matches!(
                    op,
                    "get"
                        | "set"
                        | "delete"
                        | "hset"
                        | "hget"
                        | "hgetall"
                        | "expire"
                        | "exists"
                        | "setex"
                        | "incr"
                        | "publish"
                        | "lpush"
                        | "rpush"
                        | "zadd"
                        | "zrem"
                )
            {
                found.push(PythonResource {
                    method: m.key().into(),
                    line,
                    operation: op.to_ascii_uppercase(),
                    binding: factory.into(),
                    factory_line: Some(factory_line),
                });
            }
            continue;
        }
        if factories.contains_key(owner)
            || !matches!(
                op,
                "execute" | "exec" | "scalar" | "scalars" | "add" | "delete" | "commit" | "get" | "merge"
            )
            || !m.params.iter().any(|p| {
                p.name == owner
                    && ["Session", "AsyncSession"].iter().any(|ty| {
                        imported(u, &p.ty, "sqlalchemy", ty) || imported(u, &p.ty, "sqlmodel", ty)
                    })
            })
        {
            continue;
        }
        let before = found.len();
        if let Some(mut stmt) = call
            .child_by_field_name("arguments")
            .and_then(|a| a.named_child(0))
        {
            stmt = unwrap_parens(stmt);
            if stmt.kind() == "identifier" {
                let var = text(stmt, src);
                if let Some(&(value, end)) = statements.get(var) {
                    if !blocked.contains(var) && end <= call.start_byte() {
                        stmt = value;
                    }
                }
            }
            while stmt.kind() == "call" {
                let name = field(stmt, "function", src);
                if m.params.iter().any(|p| p.name == name)
                    || blocked.contains(name)
                    || factories.contains_key(name)
                {
                    break;
                }
                if let Some(op) = ["select", "delete", "update", "insert"].iter().find(|op| {
                    imported(u, name, "sqlalchemy", op) || imported(u, name, "sqlmodel", op)
                }) {
                    let mut bindings = std::collections::BTreeSet::new();
                    if let Some(args) = stmt.child_by_field_name("arguments") {
                        for arg in children(args) {
                            let model = match arg.kind() {
                                "identifier" => Some(arg),
                                "attribute" => arg
                                    .child_by_field_name("object")
                                    .filter(|v| v.kind() == "identifier"),
                                _ => None,
                            };
                            if let Some(v) = model {
                                let local = text(v, src);
                                if !m.params.iter().any(|p| p.name == local)
                                    && !blocked.contains(local)
                                    && !factories.contains_key(local)
                                {
                                    bindings.insert(local);
                                }
                            }
                        }
                    }
                    // The session executes a known SQL expression even when the table is dynamic.
                    if bindings.is_empty() {
                        bindings.insert("");
                    }
                    for model in bindings {
                        found.push(PythonResource {
                            method: m.key().into(),
                            line,
                            operation: op.to_ascii_uppercase(),
                            binding: model.into(),
                            factory_line: None,
                        });
                    }
                    break;
                }
                let Some(base) = stmt
                    .child_by_field_name("function")
                    .and_then(|v| v.child_by_field_name("object"))
                else {
                    break;
                };
                stmt = unwrap_parens(base);
            }
        }
        // Receiver type proves database access independently of query resolution.
        if found.len() == before {
            found.push(PythonResource {
                method: m.key().into(),
                line,
                operation: op.to_ascii_uppercase(),
                binding: String::new(),
                factory_line: None,
            });
        }
    }
    u.signals.python.as_mut().unwrap().resources.extend(found);
}

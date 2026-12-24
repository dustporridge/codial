//! Collect lexical producer/consumer pairs. Never cache cross-file types.
use super::*;

pub(crate) type BindingSource<'a, 'tree> = (&'a str, Node<'tree>, &'static str, usize, usize);
pub(crate) fn imported(u: &CodeUnit, name: &str, source: &str, symbol: &str) -> bool {
    let (head, tail) = name.split_once('.').unwrap_or((name, ""));
    let mut hits = u.signals.imports.iter().filter(|b| b.local == head);
    hits.next().is_some_and(|b| {
        b.source == source
            && ((tail.is_empty() && b.imported == symbol) || (tail == symbol && b.imported == "*"))
    }) && hits.next().is_none()
}
fn inside(n: Node, method: Node) -> bool {
    let mut parent = n.parent();
    while let Some(p) = parent {
        if p == method {
            return true;
        }
        if matches!(
            p.kind(),
            "lambda" | "function_definition" | "class_definition"
        ) {
            return false;
        }
        parent = p.parent();
    }
    false
}
pub(super) fn observe(ext: &Extensions, n: Node, src: &str, u: &mut CodeUnit, m: &mut Method) {
    let Some(body) = n.child_by_field_name("body") else {
        return;
    };
    let mut bindings = vec![];
    let mut decorators = vec![];
    let mut test = (ext.test_case)(u);
    if let Some(parent) = n.parent().filter(|p| p.kind() == "decorated_definition") {
        for d in children(parent)
            .into_iter()
            .filter(|d| d.kind() == "decorator")
        {
            let key = text(d, src)
                .trim_start_matches('@')
                .split('(')
                .next()
                .unwrap_or("");
            test |= (ext.marker)(u, key);
            for (module, symbol) in [
                ("contextlib", "asynccontextmanager"),
                ("contextlib", "contextmanager"),
                ("abc", "abstractmethod"),
                ext.fixture,
            ] {
                if imported(u, key, module, symbol) {
                    decorators.push(symbol);
                }
            }
        }
    }
    test |= decorators.contains(&"fixture");
    let mut yields = false;
    let mut writes = HashMap::new();
    let mut sources = vec![];
    for a in nodes(body).filter(|a| {
        matches!(
            a.kind(),
            "assignment"
                | "augmented_assignment"
                | "as_pattern"
                | "yield"
                | "call"
                | "for_statement"
                | "named_expression"
        ) && inside(*a, n)
    }) {
        match a.kind() {
            "yield" => yields = true,
            "call" => {
                let key = field(a, "function", src);
                test |= (ext.assertion)(u, key);
            }
            "as_pattern" if a.parent().is_some_and(|p| p.kind() == "with_item") => {
                let Some(with) = a.parent().and_then(|p| p.parent()).and_then(|p| p.parent())
                else {
                    continue;
                };
                let Some(block) = with.child_by_field_name("body") else {
                    continue;
                };
                let var = field(a, "alias", src);
                *writes.entry(var).or_insert(0) += 1;
                if let Some(call) = a.named_child(0).filter(|v| v.kind() == "call") {
                    let kind = if text(with, src).starts_with("async ") {
                        "async_with"
                    } else {
                        "with"
                    };
                    sources.push((
                        var,
                        call,
                        kind,
                        block.start_position().row + 1,
                        block.end_position().row + 1,
                    ));
                }
            }
            _ => {
                let var = field(
                    a,
                    if a.kind() == "named_expression" {
                        "name"
                    } else {
                        "left"
                    },
                    src,
                );
                *writes.entry(var).or_insert(0) += 1;
                if a.kind() != "assignment"
                    || a.parent().and_then(|p| p.parent()) != Some(body)
                    || a.child_by_field_name("type").is_some()
                {
                    continue;
                }
                let Some(mut rhs) = a.child_by_field_name("right") else {
                    continue;
                };
                let kind = if rhs.kind() == "await" {
                    let Some(call) = rhs.named_child(0) else {
                        continue;
                    };
                    rhs = call;
                    "await"
                } else {
                    "return"
                };
                if rhs.kind() == "call" {
                    sources.push((var, rhs, kind, a.end_position().row + 2, usize::MAX));
                }
            }
        }
    }
    let shadow = |key: &str| writes.contains_key(key) || m.params.iter().any(|p| p.name == key);
    (ext.connections)(src, u, m, &writes, &sources);
    for (var, call, kind, start, end) in sources {
        let key = field(call, "function", src);
        if writes.get(var) != Some(&1) || var.is_empty() || key.contains(['.', '(']) || shadow(key)
        {
            continue;
        }
        for (site, c) in m.calls.iter().enumerate() {
            if c.owner.as_deref() == Some(var) && c.line.is_some_and(|l| (start..=end).contains(&l))
            {
                bindings.push(PythonBinding {
                    method: m.name.clone(),
                    site: Some(site),
                    factory: key.into(),
                    kind: kind.into(),
                });
            }
        }
    }
    for c in &mut m.calls {
        if let Some(owner) = c.owner.as_deref() {
            if writes.get(owner).is_some_and(|n| *n > 1)
                || (writes.contains_key(owner) && c.receiver.is_none())
            {
                c.receiver = Some(String::new());
            }
        }
    }
    (ext.dependency)(n, src, u, m, &writes, &mut bindings);
    let facts = u.signals.python.as_mut().unwrap();
    facts.test_evidence |= test;
    let stmts: Vec<_> = children(body)
        .into_iter()
        .filter(|s| {
            s.kind() != "comment"
                && !(s.kind() == "expression_statement"
                    && s.named_child(0).is_some_and(|v| v.kind() == "string"))
        })
        .collect();
    if let [stmt] = stmts.as_slice() {
        if stmt.kind() == "return_statement"
            && stmt
                .named_child(0)
                .is_some_and(|v| v.kind() == "identifier")
        {
            facts.simple_accessors.push(m.name.clone());
        }
    }
    if decorators.contains(&"abstractmethod") {
        facts.abstract_methods.push(m.name.clone());
    }
    if text(n, src).starts_with("async ") {
        facts.asynchronous.push(m.name.clone());
    }
    if yields {
        facts.generators.push(m.name.clone());
    }
    m.annotations
        .extend(decorators.into_iter().map(String::from));
    facts.bindings.extend(bindings);
}

// Only one unconditional constructor write can supply sibling methods.
pub(super) fn fields(body: Node, src: &str, u: &mut CodeUnit) {
    let mut writes = HashMap::<_, Vec<_>>::new();
    for a in nodes(body).filter(|a| matches!(a.kind(), "assignment" | "augmented_assignment")) {
        if let Some(name) = field(a, "left", src).strip_prefix("self.") {
            writes.entry(name).or_default().push(a);
        }
    }
    for f in &mut u.fields {
        let Some(all) = writes.get(f.name.as_str()) else {
            continue;
        };
        let [a] = all.as_slice() else {
            f.ty.clear();
            continue;
        };
        let Some(init) = a
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .filter(|p| p.kind() == "function_definition" && field(*p, "name", src) == "__init__")
        else {
            continue;
        };
        if a.child_by_field_name("type").is_some() {
            continue;
        }
        let Some(rhs) = a
            .child_by_field_name("right")
            .filter(|r| r.kind() == "call")
        else {
            continue;
        };
        let factory = field(rhs, "function", src);
        if factory.contains(['.', '('])
            || crate::analysis::syntax::parameters(init, src)
                .iter()
                .any(|p| p.name == factory)
            || nodes(init).any(|p| p.kind() == "assignment" && field(p, "left", src) == factory)
        {
            continue;
        }
        let owner = format!("self.{}", f.name);
        for m in u.methods.iter().filter(|m| m.name != "__init__") {
            for (site, c) in m.calls.iter().enumerate() {
                if c.owner.as_deref() == Some(&owner) {
                    u.signals
                        .python
                        .as_mut()
                        .unwrap()
                        .bindings
                        .push(PythonBinding {
                            method: m.name.clone(),
                            site: Some(site),
                            factory: factory.into(),
                            kind: "return".into(),
                        });
                }
            }
        }
    }
}

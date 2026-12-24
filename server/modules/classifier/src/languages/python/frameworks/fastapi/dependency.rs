use crate::model::*;
use crate::{
    analysis::syntax::{children, field, text},
    languages::python::flow::imported,
};
use std::collections::HashMap;
use tree_sitter::Node;
pub(crate) fn observe(
    n: Node,
    src: &str,
    u: &CodeUnit,
    m: &Method,
    writes: &HashMap<&str, usize>,
    bindings: &mut Vec<PythonBinding>,
) {
    if let Some(params) = n.child_by_field_name("parameters") {
        for p in children(params) {
            let Some(call) = p
                .child_by_field_name("value")
                .filter(|v| v.kind() == "call")
            else {
                continue;
            };
            if !imported(u, field(call, "function", src), "fastapi", "Depends") {
                continue;
            }
            let Some(provider) = call
                .child_by_field_name("arguments")
                .and_then(|a| a.named_child(0))
                .filter(|v| v.kind() == "identifier")
            else {
                continue;
            };
            let key = text(provider, src);
            bindings.push(PythonBinding {
                method: m.name.clone(),
                site: None,
                factory: key.into(),
                kind: "depends".into(),
            });
            let var = field(p, "name", src);
            if !writes.contains_key(var) && field(p, "type", src).is_empty() {
                for (site, _) in m
                    .calls
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.owner.as_deref() == Some(var))
                {
                    bindings.push(PythonBinding {
                        method: m.name.clone(),
                        site: Some(site),
                        factory: key.into(),
                        kind: "depends".into(),
                    });
                }
            }
        }
    }
}
pub(crate) fn observe_providers(
    units: &[CodeUnit],
    providers: &std::collections::HashSet<(usize, usize)>,
    obs: &mut [crate::analysis::facts::Observations],
) {
    for (i, u) in units
        .iter()
        .enumerate()
        .filter(|(_, u)| u.stack == "python" && u.kind == "module" && !u.methods.is_empty())
    {
        if u.methods.iter().enumerate().all(|(k, m)| {
            providers.contains(&(i, k))
                && u.signals
                    .python
                    .as_ref()
                    .is_some_and(|f| f.simple_accessors.contains(&m.name))
                && m.calls.is_empty()
                && m.returns.is_some()
                && m.size.as_ref().is_some_and(|s| s.branches == 0)
        }) {
            obs[i].flags.push("provider");
        }
    }
}

/// Registration evidence is distinct from an actual method call.
pub(crate) fn bind(
    units: &[CodeUnit],
    resolver: &crate::analysis::resolve::Resolver<'_>,
    links: &mut Vec<Link>,
) -> std::collections::HashSet<(usize, usize)> {
    let mut providers = std::collections::HashSet::new();
    for (i, u) in units.iter().enumerate() {
        let Some(facts) = u.signals.python.as_ref() else {
            continue;
        };
        for b in facts
            .bindings
            .iter()
            .filter(|b| b.site.is_none() && b.kind == "depends")
        {
            if !route_bound(u, b) {
                continue;
            }
            if let Some((j, k)) = resolver.py_provider(i, b) {
                providers.insert((j, k));
                if i != j
                    && !links
                        .iter()
                        .any(|l| l.from == u.id && l.to == units[j].id && l.via == "dependency")
                {
                    links.push(Link {
                        from: u.id.clone(),
                        to: units[j].id.clone(),
                        kind: "code".into(),
                        via: "dependency".into(),
                        confidence: 1.0,
                    });
                }
            }
        }
    }
    providers
}
pub(crate) fn route_bound(u: &CodeUnit, b: &PythonBinding) -> bool {
    b.kind != "depends"
        || u.routes
            .iter()
            .any(|r| r.handler == b.method && r.method != "SCRIPT")
}

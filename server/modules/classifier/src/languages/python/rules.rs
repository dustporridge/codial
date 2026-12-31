use crate::analysis::classify::rule::*;
use crate::model::Role;
pub(super) static RULES: &[&dyn ClassifyRule] = &[
    &Rule(
        "python.classification.script_guard",
        Priority::Language,
        98,
        ENTRY,
        |c| {
            c.unit()
                .signals
                .python
                .as_ref()
                .is_some_and(|p| p.script_line.is_some())
        },
    ),
    &Rule(
        "python.classification.data_contract",
        Priority::Language,
        95,
        Role::Data,
        |c| {
            c.unit()
                .signals
                .python
                .as_ref()
                .is_some_and(|p| p.data_declaration)
        },
    ),
    &Rule(
        "python.classification.exception_hierarchy",
        Priority::Language,
        89,
        Role::Support,
        |c| c.has("exception"),
    ),
    &Rule(
        "python.classification.namespace_only",
        Priority::Language,
        88,
        Role::Support,
        |c| {
            c.unit()
                .signals
                .python
                .as_ref()
                .is_some_and(|p| p.namespace_only)
        },
    ),
    &Rule(
        "python.classification.registry_factory",
        Priority::Language,
        87,
        Role::Support,
        |c| {
            c.unit()
                .signals
                .python
                .as_ref()
                .is_some_and(|p| !p.registry_writes.is_empty())
        },
    ),
    &Rule(
        "python.classification.protocol",
        Priority::Language,
        86,
        Role::Support,
        |c| c.has("protocol"),
    ),
    &Rule(
        "python.classification.registered_behavior",
        Priority::Language,
        85,
        CORE,
        |c| c.has("registered"),
    ),
    &Rule(
        "python.classification.orchestration",
        Priority::Language,
        80,
        CORE,
        |c| c.facts.observations[c.index].method.is_some(),
    ),
    &Rule(
        "python.classification.resource_access",
        Priority::Language,
        70,
        EXIT,
        |c| !c.unit().exit_points.is_empty(),
    ),
    &Rule(
        "python.classification.redis_factory",
        Priority::Language,
        70,
        EXIT,
        |c| {
            let u = c.unit();
            u.methods.iter().any(|m| {
                crate::analysis::shared::redis::redis_factory(u, m, |unit, name| {
                    unit.signals.imports.iter().find(|b| b.local == name).map(|b| {
                        if b.imported == "*" {
                            b.source.clone()
                        } else {
                            format!("{}.{}", b.source, b.imported)
                        }
                    })
                })
            })
        },
    ),
    &Rule(
        "python.classification.context_manager",
        Priority::Language,
        60,
        Role::Support,
        |c| lifecycle_only(c.unit()),
    ),
];
use crate::model::CodeUnit;
use std::collections::HashSet;
// Python context manager protocol is structural. Do not demote classes
// that also expose a public API or have stronger resource evidence.
fn lifecycle_only(u: &CodeUnit) -> bool {
    u.kind == "class"
        && u.methods.iter().all(|m| m.name.starts_with('_'))
        && [("__enter__", "__exit__"), ("__aenter__", "__aexit__")]
            .iter()
            .any(|(enter, exit)| {
                u.methods.iter().any(|m| m.name == *enter)
                    && u.methods.iter().any(|m| m.name == *exit)
            })
}

pub(super) fn orchestration(c: &Context) -> Option<String> {
    let graph = c.facts.graph;
    let i = c.index;
    for (j, m) in c.unit().methods.iter().enumerate() {
        let outgoing = graph
            .edges
            .get(&(i, Some(j)))
            .into_iter()
            .flatten()
            .filter(|(k, n)| *k != i && n.is_some())
            .collect::<HashSet<_>>();
        if outgoing.len() >= 2 && m.size.as_ref().is_some_and(|s| s.branches > 0) {
            return Some(m.key().into());
        }
    }
    None
}

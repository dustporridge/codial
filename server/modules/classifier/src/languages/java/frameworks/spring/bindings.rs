//! Spring-specific inference and contract binding.
use crate::analysis::graph::Graph;
use crate::model::*;

impl Graph {
    // Require both resolved calls to meet at the very same method. An unrelated
    // DAO call in a sibling method is not evidence of orchestration.
    pub(crate) fn orchestration(
        &self,
        units: &[CodeUnit],
        obs: &mut [crate::analysis::facts::Observations],
    ) {
        let mut matches = Vec::new();
        for (i, controller) in units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.stack == "java" && !u.routes.is_empty())
        {
            for (m, handler) in controller.methods.iter().enumerate() {
                if !controller.routes.iter().any(|r| r.handler == handler.key()) {
                    continue;
                }
                for &(j, method) in self.edges.get(&(i, Some(m))).into_iter().flatten() {
                    let Some(n) = method else { continue };
                    let u = &units[j];
                    if u.signals.interface || !matches!(u.kind.as_str(), "support" | "service") {
                        continue;
                    }
                    if self.edges.get(&(j, Some(n))).is_some_and(|edges| {
                        edges.iter().any(|(k, _)| {
                            matches!(units[*k].kind.as_str(), "client" | "repository")
                        })
                    }) {
                        matches.push((j, n));
                    }
                }
            }
        }
        for (j, n) in matches {
            let u = &units[j];
            obs[j]
                .method
                .get_or_insert_with(|| u.methods[n].key().into());
        }
    }
}
pub(crate) fn bind_java_relations(units: &mut [CodeUnit]) {
    let resolver = crate::analysis::resolve::Resolver::new(units);
    let mut pairs = Vec::new();
    let mut foundation_calls = Vec::new();
    for (idx, u) in units.iter().enumerate() {
        if u.stack != "java" || u.signals.interface {
            continue;
        }
        for m in &u.methods {
            for call in &m.calls {
                let Some((j, None)) = resolver.call(idx, call) else {
                    continue;
                };
                if matches!(units[j].kind.as_str(), "client" | "repository") {
                    foundation_calls.push((idx, m.key().to_string(), units[j].id.clone()));
                }
            }
        }
        for parent in &u.signals.super_types {
            let Some(j) = resolver.java_type(u, parent) else {
                continue;
            };
            let contract = &units[j];
            if !contract.signals.interface || idx == j {
                continue;
            }
            let mut methods = std::collections::BTreeMap::new();
            for m in &u.methods {
                if m.visibility != "public" {
                    continue;
                }
                let mut candidates = contract.methods.iter().filter(|c| {
                    c.name == m.name
                        && c.params.len() == m.params.len()
                        && c.params.iter().zip(&m.params).all(|(a, b)| {
                            a.ty == b.ty
                                || (a.ty.rsplit('.').next() == b.ty.rsplit('.').next()
                                    && !(a.ty.contains('.') && b.ty.contains('.')))
                        })
                });
                if let Some(c) = candidates.next() {
                    if candidates.next().is_none() {
                        methods.insert(m.key().to_owned(), c.key().to_owned());
                    }
                }
            }
            pairs.push((
                idx,
                j,
                ServiceContract {
                    unit_id: contract.id.clone(),
                    methods,
                },
            ));
        }
    }
    for u in units.iter_mut() {
        u.signals.service_contracts.clear();
        u.signals.foundation_calls.clear();
    }
    for (idx, key, unit) in foundation_calls {
        let ids = units[idx].signals.foundation_calls.entry(key).or_default();
        if !ids.contains(&unit) {
            ids.push(unit);
        }
    }
    for (idx, _, binding) in pairs {
        units[idx].signals.service_contracts.push(binding);
    }
}

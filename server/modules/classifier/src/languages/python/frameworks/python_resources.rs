//! Resolve stored observations against current providers, never against previous projections.
use crate::model::*;
use std::collections::HashSet;
pub(crate) fn resolve(
    units: &[CodeUnit],
    resolver: &crate::analysis::resolve::Resolver<'_>,
    orm: &HashSet<usize>,
    lookup: impl Fn(&CodeUnit, &str) -> Option<usize>,
    qualified: fn(&CodeUnit, &str) -> Option<String>,
    binding_enabled: fn(&CodeUnit, &PythonBinding) -> bool,
) -> Vec<(usize, ExitPoint)> {
    let mut redis = HashSet::new();
    for u in units.iter().filter(|u| u.signals.python.is_some()) {
        for m in &u.methods {
            if crate::analysis::shared::redis::redis_factory(u, m, qualified) {
                redis.insert(format!("{}#{}", u.id, m.key()));
            }
        }
    }
    let mut exits = vec![];

    for (i, u) in units.iter().enumerate() {
        let Some(facts) = &u.signals.python else {
            continue;
        };
        for b in &facts.bindings {
            let Some(site) = b.site else { continue };
            if !binding_enabled(u, b) {
                continue;
            }
            let mut methods = u.methods.iter().filter(|m| m.name == b.method);
            let Some(call) = methods.next().and_then(|m| m.calls.get(site)) else {
                continue;
            };
            if methods.next().is_some()
                || !matches!(call.target.as_str(), "execute" | "scalars" | "scalar")
            {
                continue;
            }
            if matches!(
                resolver.py_product(i, b).as_deref(),
                Some(
                    "sqlalchemy.ext.asyncio.AsyncSession"
                        | "sqlalchemy.orm.Session"
                        | "sqlalchemy.ext.asyncio.session.AsyncSession"
                        | "sqlalchemy.orm.session.Session"
                )
            ) {
                exits.push((
                    i,
                    crate::analysis::exits::point(
                        ExitKind::Table,
                        "sqlalchemy",
                        &b.method,
                        &call.target.to_ascii_uppercase(),
                        None,
                        call.line.unwrap_or_default(),
                    ),
                ));
            }
        }
        for r in &facts.resources {
            let (kind, via, target) = if let Some(line) = r.factory_line {
                let mut methods = u.methods.iter().filter(|m| m.key() == r.method);
                let Some(m) = methods.next() else { continue };
                if methods.next().is_some() {
                    continue;
                }
                let mut calls = m
                    .calls
                    .iter()
                    .filter(|c| c.line == Some(line) && c.target == r.binding);
                let Some(id) = calls.next().and_then(|c| c.resolved_method_id.as_ref()) else {
                    continue;
                };
                if calls.next().is_some() || !redis.contains(id) {
                    continue;
                }
                (ExitKind::Cache, "redis", None)
            } else {
                let table = lookup(u, &r.binding)
                    .filter(|j| orm.contains(j))
                    .and_then(|j| units[j].signals.python.as_ref()?.table.as_deref());
                (ExitKind::Table, "sqlalchemy", table)
            };
            exits.push((
                i,
                crate::analysis::exits::point(kind, via, &r.method, &r.operation, target, r.line),
            ));
        }
    }

    exits
}
pub(crate) fn apply(units: &mut [CodeUnit], exits: Vec<(usize, ExitPoint)>) {
    for u in units.iter_mut().filter(|u| u.signals.python.is_some()) {
        u.exit_points
            .retain(|p| !matches!(p.via.as_str(), "redis" | "sqlalchemy"));
        u.tables.retain(|t| t.via != "sqlalchemy");
        for m in &mut u.methods {
            m.tables.retain(|t| t.via != "sqlalchemy");
        }
    }
    for (i, p) in exits {
        let u = &mut units[i];
        if let Some(table) = &p.target {
            let t = TableRef {
                key: table.clone(),
                via: "sqlalchemy".into(),
                belong: "primary".into(),
            };
            if !u.tables.contains(&t) {
                u.tables.push(t.clone());
            }
            if let Some(m) = u
                .methods
                .iter_mut()
                .find(|m| Some(m.key()) == p.method.as_deref())
            {
                if !m.tables.contains(&t) {
                    m.tables.push(t);
                }
            }
        }
        u.exit_points.push(p);
    }
}

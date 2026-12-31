//! SQLAlchemy engine and block-scoped connections.
use crate::model::*;
use crate::{
    analysis::syntax::field,
    languages::python::flow::{imported, BindingSource},
};
use std::collections::HashMap;
pub(crate) fn connections(
    src: &str,
    u: &mut CodeUnit,
    m: &Method,
    writes: &HashMap<&str, usize>,
    sources: &[BindingSource<'_, '_>],
) {
    let shadow = |key: &str| writes.contains_key(key) || m.params.iter().any(|p| p.name == key);
    // A connection alias can be reused in disjoint with blocks. Require a
    // unique engine constructor and reject any other write to the alias.
    for &(var, call, kind, start, end) in sources {
        let Some((engine, "connect" | "begin")) = field(call, "function", src).rsplit_once('.')
        else {
            continue;
        };
        let (lib, ctor) = match kind {
            "async_with" => ("sqlalchemy.ext.asyncio", "create_async_engine"),
            "with" => ("sqlalchemy", "create_engine"),
            _ => continue,
        };
        if writes.get(engine) != Some(&1)
            || m.params.iter().any(|p| p.name == var)
            || writes.get(var).copied()
                != Some(
                    sources
                        .iter()
                        .filter(|(v, _, k, _, _)| *v == var && matches!(*k, "with" | "async_with"))
                        .count(),
                )
        {
            continue;
        }
        let valid = sources.iter().any(|&(name, rhs, origin, after, _)| {
            let key = field(rhs, "function", src);
            name == engine
                && origin == "return"
                && after <= call.start_position().row + 1
                && !shadow(key.split('.').next().unwrap_or(""))
                && imported(u, key, lib, ctor)
        });
        if !valid {
            continue;
        }
        for c in &m.calls {
            let Some(line) = c.line else { continue };
            if !(start..=end).contains(&line)
                || c.owner.as_deref() != Some(var)
                || !matches!(c.target.as_str(), "execute" | "scalar" | "scalars")
            {
                continue;
            }
            if sources
                .iter()
                .filter(|(v, _, _, lo, hi)| *v == var && (*lo..=*hi).contains(&line))
                .count()
                != 1
            {
                continue;
            }
            u.signals
                .python
                .as_mut()
                .unwrap()
                .resources
                .push(PythonResource {
                    method: m.key().into(),
                    line,
                    operation: c.target.to_ascii_uppercase(),
                    binding: String::new(),
                    factory_line: None,
                });
        }
    }
}
pub(crate) struct SqlAlchemy;
impl crate::analysis::core::traits::FrameworkAnalyzer for SqlAlchemy {
    fn id(&self) -> &'static str {
        "sqlalchemy"
    }
    fn rules(&self) -> &'static [&'static dyn crate::analysis::classify::ClassifyRule] {
        rules::RULES
    }
    fn language(&self) -> &'static str {
        "python"
    }
    fn detect(&self, m: &crate::analysis::detect::Manifest) -> bool {
        m.has(&["sqlalchemy", "sqlmodel"])
    }
    fn configure(&self, hooks: &mut dyn std::any::Any) {
        let h = hooks
            .downcast_mut::<crate::languages::python::Extensions>()
            .expect("python hooks");
        h.connections = connections;
    }
}

mod rules;

//! Project-scoped framework bindings. Cached syntax is immutable input to this pass.

use crate::model::*;
use std::collections::{HashMap, HashSet, VecDeque};

fn qualified(u: &CodeUnit, key: &str) -> Option<String> {
    let mut hits = u.signals.imports.iter().filter(|b| b.local == key);
    let b = hits.next()?;
    if hits.next().is_some() {
        return None;
    }
    let depth = b.source.bytes().take_while(|c| *c == b'.').count();
    let mut module = u.file.strip_suffix(".py")?.replace('/', ".");
    for _ in 0..depth {
        module = module.rsplit_once('.')?.0.into();
    }
    let path = if depth == 0 {
        b.source.clone()
    } else {
        format!("{module}.{}", &b.source[depth..])
            .trim_end_matches('.')
            .to_owned()
    };
    Some(if b.imported == "*" {
        path
    } else {
        format!("{path}.{}", b.imported)
    })
}

pub(crate) fn bind(
    units: &mut [CodeUnit],
    links: &mut Vec<Link>,
    obs: &mut [crate::analysis::facts::Observations],
) {
    if !units.iter().any(|u| u.signals.python.is_some()) {
        return;
    }
    let mut classes = HashMap::new();
    for (i, u) in units
        .iter()
        .enumerate()
        .filter(|(_, u)| u.stack == "python" && u.kind == "class")
    {
        classes
            .entry(u.fqn.clone())
            .and_modify(|v| *v = None)
            .or_insert(Some(i));
    }
    let lookup = |u: &CodeUnit, key: &str| {
        let path = qualified(u, key).unwrap_or_else(|| {
            format!("{}.{key}", u.file.trim_end_matches(".py").replace('/', "."))
        });
        match (classes.get(&path), classes.get(&format!("src.{path}"))) {
            (Some(v), None) | (None, Some(v)) => *v,
            _ => None,
        }
    };
    let mut exceptions = HashSet::new();
    let mut settings = HashSet::new();
    let mut orm = HashSet::new();
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();

    for (i, u) in units
        .iter()
        .enumerate()
        .filter(|(_, u)| u.signals.python.is_some())
    {
        for base in &u.signals.super_types {
            match qualified(u, base).as_deref() {
                Some("sqlalchemy.orm.DeclarativeBase" | "sqlmodel.SQLModel") => {
                    orm.insert(i);
                }
                Some(
                    "pydantic_settings.BaseSettings"
                    | "pydantic.BaseSettings"
                    | "pydantic.BaseModel",
                ) => {
                    settings.insert(i);
                }
                None if matches!(
                    base.as_str(),
                    "Exception"
                        | "ValueError"
                        | "RuntimeError"
                        | "LookupError"
                        | "TypeError"
                        | "OSError"
                        | "KeyError"
                        | "BaseException"
                ) && lookup(u, base).is_none()
                    && !u.signals.imports.iter().any(|b| b.local == *base) =>
                {
                    exceptions.insert(i);
                }
                _ => {
                    if let Some(parent) = lookup(u, base) {
                        children.entry(parent).or_default().push(i);
                    }
                }
            }
        }
    }
    for family in [&mut orm, &mut exceptions, &mut settings] {
        crate::analysis::classify::common::descendants(family, &children);
    }
    // A registered subclass may supply parameters only. Resolve inherited
    // behavior through a unique parent, stopping on ambiguous multiple bases.
    let mut inherited = HashSet::new();
    let mut work = VecDeque::new();
    for (i, u) in units
        .iter()
        .enumerate()
        .filter(|(_, u)| u.signals.python.is_some())
    {
        if u.methods
            .iter()
            .any(|m| !m.name.starts_with("__") && !m.calls.is_empty())
        {
            work.push_back(i);
        }
    }
    while let Some(parent) = work.pop_front() {
        for &child in children.get(&parent).into_iter().flatten() {
            if units[child].methods.is_empty()
                && units[child].signals.super_types.len() == 1
                && inherited.insert(child)
            {
                work.push_back(child);
            }
        }
    }
    let resolver = crate::analysis::resolve::Resolver::new(units);
    let providers = super::fastapi::dependency::bind(units, &resolver, links);
    let exits = super::python_resources::resolve(
        units,
        &resolver,
        &orm,
        lookup,
        qualified,
        super::fastapi::dependency::route_bound,
    );
    super::python_resources::apply(units, exits);
    for (i, u) in units.iter_mut().enumerate() {
        if u.signals.python.is_none() {
            continue;
        }
        u.signals.function_method = None;
        if settings.contains(&i) {
            obs[i].flags.push("model_base")
        }
        if orm.contains(&i) {
            obs[i].flags.push("orm")
        }
        if exceptions.contains(&i) {
            obs[i].flags.push("exception")
        }
    }
    bind_registrations(units, links, &inherited, obs);
    super::fastapi::dependency::observe_providers(units, &providers, obs);
}
fn bind_registrations(
    units: &mut [CodeUnit],
    links: &mut Vec<Link>,
    inherited: &HashSet<usize>,
    obs: &mut [crate::analysis::facts::Observations],
) {
    let factories = factories(units);
    for (i, u) in units
        .iter_mut()
        .enumerate()
        .filter(|(_, u)| u.kind == "class" && u.signals.python.is_some())
    {
        let registrations = registration_links(u, &factories, links);
        if u.signals
            .super_types
            .iter()
            .any(|b| qualified(u, b).as_deref() == Some("typing.Protocol"))
        {
            obs[i].flags.push("protocol");
        }
        if !registrations.is_empty()
            && (inherited.contains(&i)
                || u.methods
                    .iter()
                    .any(|m| !m.name.starts_with("__") && !m.calls.is_empty()))
        {
            obs[i].flags.push("registered");
        }
        u.signals.python.as_mut().unwrap().registrations = registrations;
    }
}

type Factories = HashMap<String, (String, String)>;
fn factories(units: &[CodeUnit]) -> Factories {
    let mut factories = HashMap::new();
    for u in units.iter() {
        let Some(facts) = &u.signals.python else {
            continue;
        };
        for (method, registry) in &facts.registry_writes {
            if u.methods.iter().filter(|m| m.name == *method).count() != 1 {
                continue;
            }
            factories.insert(
                format!("{}.{method}", u.fqn),
                (u.id.clone(), format!("{}.{registry}", u.fqn)),
            );
        }
    }
    factories
}
fn registration_links(u: &CodeUnit, factories: &Factories, links: &mut Vec<Link>) -> Vec<String> {
    let mut registrations = vec![];
    for annotation in &u.signals.annotations {
        let Some((head, _)) = annotation.strip_prefix('@').and_then(|a| a.split_once('(')) else {
            continue;
        };
        let Some(path) = qualified(u, head) else {
            continue;
        };
        let (source, registry) = match (factories.get(&path), factories.get(&format!("src.{path}")))
        {
            (Some(f), None) | (None, Some(f)) => f,
            _ => continue,
        };
        if !registrations.contains(registry) {
            registrations.push(registry.clone());
            links.push(Link {
                from: u.id.clone(),
                to: source.clone(),
                kind: "code".into(),
                via: "registration".into(),
                confidence: 1.0,
            });
        }
    }
    registrations
}
pub(super) fn restore_links(units: &[CodeUnit], links: &mut Vec<Link>) {
    let registered = |u: &CodeUnit| {
        u.signals
            .python
            .as_ref()
            .is_some_and(|p| !p.registrations.is_empty())
    };
    if !units.iter().any(registered) {
        return;
    }
    let factories = factories(units);
    for u in units.iter().filter(|u| registered(u)) {
        registration_links(u, &factories, links);
    }
}

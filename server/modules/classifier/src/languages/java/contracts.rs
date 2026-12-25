//! Java declaration evidence. Never use the filename to infer scope or role.
use crate::{
    analysis::{facts::Observations, resolve::Resolver},
    model::*,
};
use std::collections::{HashMap, HashSet, VecDeque};

pub(super) fn known(imports: &[Import], ty: &str, fqn: &str) -> bool {
    let ty = ty.split('<').next().unwrap_or("").trim();
    let Some((pkg, simple)) = fqn.rsplit_once('.') else {
        return false;
    };
    if ty == fqn {
        return true;
    }
    if ty != simple {
        return false;
    }
    if let Some(explicit) = imports.iter().find(|i| i.local == simple) {
        return explicit.source == fqn;
    }
    imports
        .iter()
        .any(|i| i.source.strip_suffix(".*") == Some(pkg))
}

pub(super) fn scope(u: &CodeUnit) -> Option<SourceScope> {
    let has = |ann: &str| {
        u.signals
            .annotations
            .iter()
            .chain(u.methods.iter().flat_map(|m| &m.annotations))
            .any(|a| known(&u.signals.imports, a, ann))
    };
    if [
        "org.junit.Test",
        "org.junit.jupiter.api.Test",
        "org.junit.jupiter.params.ParameterizedTest",
        "org.junit.jupiter.api.TestFactory",
        "org.junit.jupiter.api.RepeatedTest",
        "org.testng.annotations.Test",
    ]
    .into_iter()
    .any(has)
    {
        Some(SourceScope::Test)
    } else if [
        "javax.annotation.Generated",
        "javax.annotation.processing.Generated",
        "jakarta.annotation.Generated",
        "lombok.Generated",
    ]
    .into_iter()
    .any(has)
    {
        Some(SourceScope::Generated)
    } else {
        None
    }
}

pub(super) fn bind(units: &mut [CodeUnit], obs: &mut [Observations]) {
    let resolver = Resolver::new(units);
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut queue = VecDeque::new();
    for (i, u) in units.iter().enumerate().filter(|(_, u)| u.stack == "java") {
        for base in &u.signals.super_types {
            if let Some(parent) = resolver.java_type(u, base) {
                children.entry(parent).or_default().push(i);
            } else if ["Exception", "RuntimeException", "Throwable", "Error"]
                .iter()
                .any(|name| {
                    base == &format!("java.lang.{name}")
                        || (base == name
                            && !u
                                .signals
                                .imports
                                .iter()
                                .any(|v| v.local == *name && !v.source.starts_with("java.lang.")))
                })
            {
                queue.push_back(i);
            }
        }
    }
    let mut seen = HashSet::new();
    while let Some(i) = queue.pop_front() {
        if seen.insert(i) {
            obs[i].flags.push("java.throwable");
            queue.extend(children.get(&i).into_iter().flatten().copied());
        }
    }
    drop(resolver);
    for i in 0..units.len() {
        let u = &units[i];
        if u.stack != "java" || !u.signals.interface {
            continue;
        }
        let mut ids = Vec::new();
        let mut seen = HashSet::new();
        queue.push_back(i);
        while let Some(k) = queue.pop_front() {
            if !seen.insert(k) {
                continue;
            }
            if !units[k].signals.interface && !units[k].modifiers.iter().any(|m| m == "abstract") {
                ids.push(units[k].id.clone());
            }
            queue.extend(children.get(&k).into_iter().flatten().copied());
        }
        units[i].signals.implementations = ids;
    }
}

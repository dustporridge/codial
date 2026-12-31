//! Per-project source lookup. An unresolved or ambiguous reference is not a call.
use crate::model::{Call, CodeUnit};
use std::collections::HashMap;

use crate::analysis::registry;

type Index<'a> = HashMap<(&'a str, &'a str), Vec<usize>>;

pub(crate) fn unique<T: Copy>(values: Option<&Vec<T>>) -> Option<T> {
    match values?.as_slice() {
        [one] => Some(*one),
        _ => None,
    }
}

pub enum CallResolution {
    Resolved {
        unit: usize,
        method: Option<usize>,
    },
    Candidate {
        declared_unit: Option<usize>,
        candidates: Vec<(usize, usize)>,
        reason: &'static str,
    },
    Unresolved {
        reason: &'static str,
    },
}

pub(crate) enum MethodMatch {
    Resolved(usize),
    Ambiguous(Vec<usize>),
    NotFound,
}

pub struct Resolver<'a> {
    pub(crate) units: &'a [CodeUnit],
    pub(crate) symbols: Index<'a>,
    pub(crate) qualified: Index<'a>,
    pub(crate) files: Index<'a>,
    pub(crate) functions: HashMap<(&'a str, &'a str), Vec<(usize, usize)>>,
    pub(crate) implementations: HashMap<usize, Vec<usize>>,
}

impl<'a> Resolver<'a> {
    pub fn new(units: &'a [CodeUnit]) -> Self {
        let mut index = Self {
            units,
            symbols: Index::new(),
            qualified: Index::new(),
            files: Index::new(),
            functions: HashMap::new(),
            implementations: HashMap::new(),
        };
        for (i, u) in units.iter().enumerate() {
            index
                .symbols
                .entry((&u.stack, &u.symbol))
                .or_default()
                .push(i);
            index
                .qualified
                .entry((&u.stack, &u.fqn))
                .or_default()
                .push(i);
            index.files.entry((&u.stack, &u.file)).or_default().push(i);
        }
        for (i, u) in units.iter().enumerate() {
            if let Some(driver) = registry::language(&u.stack) {
                driver.index(&mut index, i)
            }
        }
        index
    }

    pub fn method_call(&self, i: usize, method: &str, site: usize, call: &Call) -> CallResolution {
        self.dispatch(i, call, Some((method, site)))
    }
    pub fn symbol(&self, u: &CodeUnit, name: &str) -> Option<usize> {
        registry::language(&u.stack)?.symbol(self, u, name)
    }
    pub fn call_resolution(&self, i: usize, call: &Call) -> CallResolution {
        self.dispatch(i, call, None)
    }
    fn dispatch(&self, i: usize, call: &Call, site: Option<(&str, usize)>) -> CallResolution {
        let u = &self.units[i];
        let Some(driver) = registry::language(&u.stack) else {
            return CallResolution::Unresolved {
                reason: "unsupported_language",
            };
        };
        if driver.local_first() && call.local && u.methods.iter().any(|m| m.name == call.target) {
            return match method_detail(u, &call.target, call) {
                MethodMatch::Resolved(m) => CallResolution::Resolved {
                    unit: i,
                    method: Some(m),
                },
                MethodMatch::Ambiguous(ms) => CallResolution::Candidate {
                    declared_unit: Some(i),
                    candidates: ms.into_iter().map(|m| (i, m)).collect(),
                    reason: "ambiguous_overload",
                },
                MethodMatch::NotFound => CallResolution::Unresolved {
                    reason: "no_unique_static_target",
                },
            };
        }
        driver.resolve(self, i, call, site)
    }
    pub fn call(&self, i: usize, call: &Call) -> Option<(usize, Option<usize>)> {
        match self.call_resolution(i, call) {
            CallResolution::Resolved { unit, method } => Some((unit, method)),
            CallResolution::Candidate { .. } | CallResolution::Unresolved { .. } => None,
        }
    }
}

pub(crate) fn method(u: &CodeUnit, name: &str, call: &Call) -> Option<usize> {
    match method_detail(u, name, call) {
        MethodMatch::Resolved(i) => Some(i),
        MethodMatch::Ambiguous(_) | MethodMatch::NotFound => None,
    }
}

pub(crate) fn method_detail(u: &CodeUnit, name: &str, call: &Call) -> MethodMatch {
    let by_name: Vec<usize> = u
        .methods
        .iter()
        .enumerate()
        .filter(|(_, m)| m.name == name)
        .map(|(i, _)| i)
        .collect();
    if by_name.is_empty() {
        return MethodMatch::NotFound;
    }
    if by_name.len() == 1 {
        return MethodMatch::Resolved(by_name[0]);
    }
    match registry::language(&u.stack) {
        Some(d) => d.overload(u, call, by_name),
        None => MethodMatch::Ambiguous(by_name),
    }
}

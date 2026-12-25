use super::JavaImpl;
use crate::analysis::resolve::*;
use crate::model::{Call, CodeUnit};
impl Resolver<'_> {
    pub(in crate::languages::java) fn java_type(
        &self,
        u: &CodeUnit,
        symbol: &str,
    ) -> Option<usize> {
        let name = symbol.split('<').next()?.trim_end_matches("[]");
        let full = |fqn: &str| unique(self.qualified.get(&("java", fqn)));
        if name.contains('.') {
            return full(name);
        }
        let mut scope = Some(u.fqn.as_str());
        while let Some(owner) = scope {
            let key = format!("{owner}.{name}");
            if self.qualified.contains_key(&("java", key.as_str())) {
                return full(&key);
            }
            scope = if u.signals.owner_fqn.is_some() {
                owner
                    .rsplit_once('.')
                    .map(|(parent, _)| parent)
                    .filter(|p| self.qualified.contains_key(&("java", *p)))
            } else {
                None
            };
        }
        if let Some(import) = u.signals.imports.iter().find(|v| v.local == name) {
            return full(&import.source);
        }
        if let Some((pkg, _)) = u.fqn.rsplit_once('.') {
            let key = format!("{pkg}.{name}");
            if self.qualified.contains_key(&("java", key.as_str())) {
                return full(&key);
            }
        } else if let Some(found) = full(name) {
            return Some(found);
        }
        let mut hits = u.signals.imports.iter().filter_map(|i| {
            i.source
                .strip_suffix('*')
                .and_then(|prefix| full(&format!("{prefix}{name}")))
        });
        if let Some(first) = hits.next() {
            return hits.next().is_none().then_some(first);
        }
        unique(self.symbols.get(&("java", name)))
            .filter(|&i| self.units[i].signals.owner_fqn.is_none())
    }
}
use crate::model::Method;
pub(super) fn overload(u: &CodeUnit, call: &Call, by_name: Vec<usize>) -> MethodMatch {
    let same_arity: Vec<usize> = by_name
        .iter()
        .copied()
        .filter(|&i| u.methods[i].params.len() == call.argument_types.len())
        .collect();
    if same_arity.is_empty() {
        return MethodMatch::Ambiguous(by_name);
    }
    if same_arity.len() == 1 {
        return MethodMatch::Resolved(same_arity[0]);
    }
    let matches = |m: &Method| {
        m.params.iter().zip(&call.argument_types).all(|(p, arg)| {
            arg.is_empty()
                || p.ty == *arg
                || (p.ty.rsplit('.').next() == arg.rsplit('.').next()
                    && !(p.ty.contains('.') && arg.contains('.')))
        })
    };
    let exact: Vec<usize> = same_arity
        .iter()
        .copied()
        .filter(|&i| matches(&u.methods[i]))
        .collect();
    if exact.len() == 1 {
        MethodMatch::Resolved(exact[0])
    } else if !exact.is_empty() {
        MethodMatch::Ambiguous(exact)
    } else {
        MethodMatch::Ambiguous(same_arity)
    }
}
impl Resolver<'_> {
    pub(in crate::languages::java) fn receiver_call(
        &self,
        i: usize,
        call: &Call,
    ) -> CallResolution {
        let u = &self.units[i];
        let name = call.target.as_str();
        let Some(ty) = call.receiver.as_deref() else {
            return CallResolution::Unresolved {
                reason: "external_or_unknown_receiver",
            };
        };
        let Some(ty_idx) = self.java_type(u, ty) else {
            return CallResolution::Unresolved {
                reason: "external_or_unknown_receiver",
            };
        };
        let qualifier = call
            .owner
            .as_deref()
            .and_then(|owner| u.signals.field_qualifiers.get(owner))
            .map(String::as_str);
        match self.java_impl_with_qualifier(ty_idx, qualifier) {
            JavaImpl::Single(to) => {
                let target = &self.units[to];
                match method_detail(target, name, call) {
                    MethodMatch::Resolved(m) => CallResolution::Resolved {
                        unit: to,
                        method: Some(m),
                    },
                    MethodMatch::Ambiguous(ms) => CallResolution::Candidate {
                        declared_unit: Some(to),
                        candidates: ms.into_iter().map(|m| (to, m)).collect(),
                        reason: "ambiguous_overload",
                    },
                    MethodMatch::NotFound => CallResolution::Resolved {
                        unit: to,
                        method: None,
                    },
                }
            }
            JavaImpl::Ambiguous(impls) => {
                if impls.is_empty() {
                    return CallResolution::Unresolved {
                        reason: "unmatched_qualifier",
                    };
                }
                let mut cands = Vec::new();
                for imp in impls {
                    match method_detail(&self.units[imp], name, call) {
                        MethodMatch::Resolved(m) => cands.push((imp, m)),
                        MethodMatch::Ambiguous(ms) => {
                            cands.extend(ms.into_iter().map(|m| (imp, m)));
                        }
                        MethodMatch::NotFound => {}
                    }
                }
                if cands.is_empty() {
                    CallResolution::Unresolved {
                        reason: "multiple_implementations",
                    }
                } else {
                    CallResolution::Candidate {
                        declared_unit: Some(ty_idx),
                        candidates: cands,
                        reason: "multiple_implementations",
                    }
                }
            }
        }
    }
}

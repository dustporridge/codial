//! Select interface implementations using facts supplied by the family assembly.
use super::{JavaImpl, POLICY};
use crate::{analysis::resolve::Resolver, model::CodeUnit};
pub(super) struct ImplementationPolicy {
    pub matches: fn(&CodeUnit, &str) -> bool,
    pub preferred: fn(&CodeUnit) -> bool,
}
impl Resolver<'_> {
    pub(super) fn java_impl_with_qualifier(&self, ty: usize, qualifier: Option<&str>) -> JavaImpl {
        let Some(impls) = self.implementations.get(&ty) else {
            return JavaImpl::Single(ty);
        };
        if let Some(q) = qualifier {
            let matched: Vec<_> = impls
                .iter()
                .copied()
                .filter(|&i| (POLICY.matches)(&self.units[i], q))
                .collect();
            return match matched.as_slice() {
                [only] => JavaImpl::Single(*only),
                _ => JavaImpl::Ambiguous(matched),
            };
        }
        match impls.as_slice() {
            [] => JavaImpl::Single(ty),
            [one] => JavaImpl::Single(*one),
            many => {
                let primary: Vec<usize> = many
                    .iter()
                    .copied()
                    .filter(|&i| (POLICY.preferred)(&self.units[i]))
                    .collect();
                if primary.len() == 1 {
                    return JavaImpl::Single(primary[0]);
                }
                JavaImpl::Ambiguous(many.to_vec())
            }
        }
    }

    pub(super) fn java_impl(&self, ty: usize) -> Option<usize> {
        match self.java_impl_with_qualifier(ty, None) {
            JavaImpl::Single(i) if i != ty => Some(i),
            _ => None,
        }
    }
}

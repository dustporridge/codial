use crate::languages::java::JavaImpl;
use crate::resolve::*;
use codial_domain::analysis::CodeUnit;
fn decapitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
    }
}

fn bean_name_matches(u: &CodeUnit, qualifier: &str) -> bool {
    u.signals.bean_name.as_deref() == Some(qualifier)
        || u.symbol == qualifier
        || decapitalize(&u.symbol) == qualifier
}

impl Resolver<'_> {
    pub(crate) fn java_impl_with_qualifier(&self, ty: usize, qualifier: Option<&str>) -> JavaImpl {
        let Some(impls) = self.implementations.get(&ty) else {
            return JavaImpl::Single(ty);
        };
        if let Some(q) = qualifier {
            let matched: Vec<_> = impls
                .iter()
                .copied()
                .filter(|&i| bean_name_matches(&self.units[i], q))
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
                    .filter(|&i| {
                        self.units[i]
                            .signals
                            .annotations
                            .iter()
                            .any(|a| a == "Primary")
                    })
                    .collect();
                if primary.len() == 1 {
                    return JavaImpl::Single(primary[0]);
                }
                JavaImpl::Ambiguous(many.to_vec())
            }
        }
    }

    pub(crate) fn java_impl(&self, ty: usize) -> Option<usize> {
        match self.java_impl_with_qualifier(ty, None) {
            JavaImpl::Single(i) if i != ty => Some(i),
            _ => None,
        }
    }
}

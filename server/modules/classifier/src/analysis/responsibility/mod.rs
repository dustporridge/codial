//! Method-level responsibility is independent of the enclosing unit role.
use crate::model::CodeUnit;
pub(crate) fn helper(visibility: &str, calls: usize, branches: usize) -> bool {
    visibility != "public" && calls <= 1 && branches == 0
}
pub(crate) fn order(u: &mut CodeUnit) {
    u.methods.sort_by_key(|m| m.helper)
}

use crate::model::MethodRole;

/// Inputs are computed for one feature. Human and agent decisions stay in the application.
pub struct MethodContext {
    pub anchor: bool,
    pub other_anchor: bool,
    pub resource: bool,
    pub distinct_callees: usize,
    pub branches: u64,
    pub unresolved: bool,
    pub local_caller: bool,
    pub helper_candidate: bool,
}
impl MethodContext {
    pub fn classify(&self) -> (MethodRole, &'static str) {
        if self.anchor {
            (MethodRole::Core, "feature_anchor")
        } else if self.other_anchor {
            (MethodRole::Related, "other_feature_anchor")
        } else if self.resource {
            (MethodRole::Core, "resource_access")
        } else if self.distinct_callees >= 2 && self.branches > 0 {
            (MethodRole::Core, "orchestration")
        } else if self.unresolved {
            (MethodRole::Review, "uncertain_call")
        } else if self.helper_candidate
            && self.local_caller
            && self.branches == 0
            && self.distinct_callees <= 1
        {
            (MethodRole::Helper, "local_leaf_or_delegate")
        } else {
            (MethodRole::Review, "insufficient_evidence")
        }
    }
}
pub(crate) fn layer(
    unit: &CodeUnit,
    method: Option<usize>,
    overrides: &std::collections::HashMap<String, crate::model::Layer>,
) -> Option<crate::model::Layer> {
    if overrides.is_empty() {
        return unit.role.layer();
    }
    method
        .and_then(|m| {
            overrides
                .get(&format!("{}#{}", unit.id, unit.methods[m].key()))
                .copied()
        })
        .or_else(|| unit.role.layer())
}

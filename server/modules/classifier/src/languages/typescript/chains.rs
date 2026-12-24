use super::Driver;
use crate::{
    analysis::chains::{ChainPolicy, SupportTraversal, Targets},
    model::{CodeUnit, Role, Route},
};
use std::collections::HashSet;
impl ChainPolicy for Driver {
    fn whole_unit(&self) -> bool {
        true
    }
    fn handler(&self, u: &CodeUnit, route: &Route) -> Option<usize> {
        u.methods.iter().position(|m| m.name == route.path)
    }
    fn kind(&self) -> &'static str {
        "frontend-route"
    }
    fn label(&self, r: &Route) -> String {
        r.path.clone()
    }
    fn support(&self, u: &CodeUnit) -> SupportTraversal {
        if u.role != Role::Support || u.signals.frontend.is_none() {
            SupportTraversal::Ignore
        } else if u.kind == "shared-ui" {
            SupportTraversal::Leaf
        } else {
            SupportTraversal::Follow
        }
    }
    fn filter_targets(&self, u: &CodeUnit, units: &[CodeUnit], next: &mut Targets) {
        if crate::analysis::registry::template_host(&u.stack) {
            let actions: HashSet<_> = next
                .iter()
                .filter_map(|(_, (i, method))| {
                    (method.is_some() && units[*i].kind == "store").then_some(*i)
                })
                .collect();
            next.retain(|(_, (i, method))| method.is_some() || !actions.contains(i));
        }
    }
}

use super::rule::*;
use crate::model::Role;
use std::collections::{HashMap, HashSet, VecDeque};
pub(crate) static RULES: &[&dyn ClassifyRule] = &[
    &Rule(
        "common.fields_only",
        Priority::Common,
        20,
        Role::Data,
        |c| {
            !c.enhanced
                && !c.unit().fields.is_empty()
                && c.unit().methods.is_empty()
                && c.unit().signals.annotations.is_empty()
        },
    ),
    &Rule(
        "common.registered_entry",
        Priority::Common,
        90,
        ENTRY,
        |c| {
            !c.unit().routes.is_empty()
                && c.unit().routes.iter().any(|r| {
                    r.component.is_none()
                        && !matches!(r.method.as_str(), "SCRIPT" | "EVENT" | "STARTUP")
                })
        },
    ),
];
pub(crate) fn descendants(family: &mut HashSet<usize>, children: &HashMap<usize, Vec<usize>>) {
    let mut queue: VecDeque<_> = family.iter().copied().collect();
    while let Some(i) = queue.pop_front() {
        for &child in children.get(&i).into_iter().flatten() {
            if family.insert(child) {
                queue.push_back(child)
            }
        }
    }
}

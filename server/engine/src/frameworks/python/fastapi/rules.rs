use crate::classify::rule::*;
use codial_domain::analysis::Role;
pub(super) static RULES: &[&dyn ClassifyRule] = &[
    &Rule(
        "fastapi.classification.route",
        Priority::Framework,
        100,
        ENTRY,
        |c| c.unit().routes.iter().any(|r| r.method != "SCRIPT"),
    ),
    &Rule(
        "fastapi.classification.dependency_provider",
        Priority::Framework,
        30,
        Role::Support,
        |c| c.has("provider"),
    ),
];

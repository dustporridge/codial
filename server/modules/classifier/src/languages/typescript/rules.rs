use crate::analysis::classify::rule::*;
use crate::model::Role;
pub(super) static RULES: &[&dyn ClassifyRule] = &[
    &Rule(
        "typescript.contract",
        Priority::Language,
        70,
        Role::Data,
        |c| c.unit().kind == "dto" || (!c.enhanced && c.unit().declaration_kind == "interface"),
    ),
    &Rule(
        "typescript.utility",
        Priority::Language,
        15,
        Role::Support,
        |c| matches!(c.unit().kind.as_str(), "support" | "composable" | "barrel"),
    ),
];

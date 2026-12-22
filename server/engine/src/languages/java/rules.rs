use crate::classify::rule::*;
use codial_domain::analysis::Role;
pub(super) static RULES: &[&dyn ClassifyRule] = &[
    &Rule(
        "java.declaration.data",
        Priority::Language,
        70,
        Role::Data,
        |c| matches!(c.unit().declaration_kind.as_str(), "record" | "enum"),
    ),
    &Rule(
        "java.fields_only",
        Priority::Language,
        20,
        Role::Data,
        |c| {
            !c.unit().fields.is_empty()
                && c.unit().methods.is_empty()
                && c.unit().signals.annotations.is_empty()
        },
    ),
    &Rule(
        "java.exception",
        Priority::Language,
        60,
        Role::Support,
        |c| {
            c.unit().signals.super_types.iter().any(|s| {
                matches!(
                    s.as_str(),
                    "Exception" | "RuntimeException" | "Throwable" | "Error"
                )
            }) && !c.enhanced
        },
    ),
];

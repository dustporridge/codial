use crate::analysis::classify::rule::*;
use crate::model::Role;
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
        86,
        Role::Support,
        |c| c.has("java.throwable"),
    ),
    &Rule(
        "java.annotation",
        Priority::Language,
        85,
        Role::Support,
        |c| c.unit().declaration_kind == "annotation",
    ),
    &Rule("java.http.adapter", Priority::Language, 75, EXIT, |c| {
        c.unit()
            .exit_points
            .iter()
            .any(|p| p.via.starts_with("java.net."))
            && super::resources::adapter(c, crate::model::ExitKind::Http)
    }),
];

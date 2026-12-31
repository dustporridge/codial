use crate::analysis::classify::rule::*;
use crate::model::Role;
fn is_java_accessor(m: &crate::model::Method) -> bool {
    let accessor_name = m.name.starts_with("get")
        || m.name.starts_with("set")
        || m.name.starts_with("is")
        || matches!(m.name.as_str(), "equals" | "hashCode" | "toString");
    accessor_name
        && m.calls.is_empty()
        && m.size
            .as_ref()
            .is_none_or(|s| s.branches == 0 && s.lines <= 6)
}

fn is_java_data_annotation(ann: &str) -> bool {
    matches!(
        ann,
        "Data"
            | "Value"
            | "Getter"
            | "Setter"
            | "Builder"
            | "NoArgsConstructor"
            | "AllArgsConstructor"
            | "RequiredArgsConstructor"
            | "EqualsAndHashCode"
            | "ToString"
            | "JsonRootName"
            | "JsonIgnoreProperties"
            | "JsonInclude"
            | "JsonSerialize"
            | "JsonDeserialize"
            | "JsonNaming"
            | "JsonPropertyOrder"
            | "SuppressWarnings"
    )
}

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
                && c.unit()
                    .signals
                    .annotations
                    .iter()
                    .all(|a| is_java_data_annotation(a))
                && (c.unit().methods.is_empty()
                    || c.unit().methods.iter().all(is_java_accessor))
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

use crate::analysis::classify::rule::*;
use crate::model::Role;
pub(super) static RULES: &[&dyn ClassifyRule] = &[
    &Rule(
        "sqlalchemy.classification.mapped_table",
        Priority::Framework,
        93,
        Role::Data,
        |c| {
            c.has("orm")
                && (c
                    .unit()
                    .signals
                    .python
                    .as_ref()
                    .is_some_and(|p| p.table.is_some())
                    || !c.unit().fields.is_empty())
        },
    ),
    &Rule(
        "sqlalchemy.classification.declarative_base",
        Priority::Framework,
        92,
        Role::Support,
        |c| c.has("orm") && c.unit().methods.is_empty(),
    ),
];

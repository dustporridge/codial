use crate::analysis::classify::rule::*;

pub(super) static RULES: &[&dyn ClassifyRule] = &[&Rule(
    "mybatis.mapper",
    Priority::Framework,
    95,
    EXIT,
    |c| {
        c.unit().kind != "conversion-mapper"
            && c.unit().signals.interface
            && (!c.unit().tables.is_empty()
                || c.unit()
                    .signals
                    .super_types
                    .iter()
                    .any(|s| s == "BaseMapper"))
    },
)];

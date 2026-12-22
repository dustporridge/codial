use crate::classify::rule::*;
use codial_domain::analysis::Role;
pub(super) static RULES: &[&dyn ClassifyRule] = &[&Rule(
    "pydantic.classification.data_contract",
    Priority::Framework,
    94,
    Role::Data,
    |c| c.has("model_base"),
)];

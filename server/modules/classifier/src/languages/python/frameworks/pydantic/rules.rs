use crate::analysis::classify::rule::*;
use crate::model::Role;
pub(super) static RULES: &[&dyn ClassifyRule] = &[&Rule(
    "pydantic.classification.data_contract",
    Priority::Framework,
    94,
    Role::Data,
    |c| c.has("model_base"),
)];

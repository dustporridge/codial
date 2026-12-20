//! Framework-specific testing evidence, separate from language control flow.
use crate::languages::python::flow::imported;
use codial_domain::analysis::CodeUnit;
pub(crate) fn test_case(u: &CodeUnit) -> bool {
    u.signals
        .super_types
        .iter()
        .any(|s| imported(u, s, "unittest", "TestCase"))
}
pub(crate) fn marker(u: &CodeUnit, key: &str) -> bool {
    key.split_once(".mark.")
        .is_some_and(|(module, _)| imported(u, &format!("{module}.mark"), "pytest", "mark"))
}
pub(crate) fn assertion(u: &CodeUnit, key: &str) -> bool {
    ["raises", "warns", "fail"]
        .iter()
        .any(|s| imported(u, key, "pytest", s))
}

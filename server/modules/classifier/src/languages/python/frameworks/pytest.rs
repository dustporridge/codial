//! Framework-specific testing evidence, separate from language control flow.
use crate::languages::python::flow::imported;
use crate::model::CodeUnit;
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
pub(crate) struct Pytest;
impl crate::analysis::core::traits::FrameworkAnalyzer for Pytest {
    fn id(&self) -> &'static str {
        "pytest"
    }
    fn language(&self) -> &'static str {
        "python"
    }
    fn detect(&self, m: &crate::analysis::detect::Manifest) -> bool {
        m.has(&["pytest", "unittest"])
    }
    fn configure(&self, hooks: &mut dyn std::any::Any) {
        let h = hooks
            .downcast_mut::<crate::languages::python::Extensions>()
            .expect("python hooks");
        h.test_case = test_case;
        h.marker = marker;
        h.assertion = assertion;
        h.fixture = ("pytest", "fixture");
    }
}

pub(crate) struct Pydantic;
impl crate::analysis::core::traits::FrameworkAnalyzer for Pydantic {
    fn id(&self) -> &'static str {
        "pydantic"
    }
    fn rules(&self) -> &'static [&'static dyn crate::analysis::classify::ClassifyRule] {
        rules::RULES
    }
    fn language(&self) -> &'static str {
        "python"
    }
    fn detect(&self, m: &crate::analysis::detect::Manifest) -> bool {
        m.has(&["pydantic"])
    }
    fn configure(&self, hooks: &mut dyn std::any::Any) {
        let h = hooks
            .downcast_mut::<crate::languages::python::Extensions>()
            .expect("python hooks");
        h.model_base = |s| s == "BaseModel";
    }
}

mod rules;

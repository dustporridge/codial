mod bindings;
pub(crate) mod celery;
pub(crate) mod django;
pub(crate) mod fastapi;
pub(crate) mod flask;
pub(crate) mod pydantic;
pub(crate) mod pytest;
mod python_db;
mod python_resources;
pub(crate) mod sqlalchemy;
pub(crate) struct Resources;
impl crate::analysis::core::traits::FrameworkAnalyzer for Resources {
    fn id(&self) -> &'static str {
        "resources"
    }
    fn language(&self) -> &'static str {
        "python"
    }
    fn common(&self) -> bool {
        true
    }
    fn detect(&self, _: &crate::analysis::detect::Manifest) -> bool {
        false
    }
    fn configure(&self, hooks: &mut dyn std::any::Any) {
        let h = hooks
            .downcast_mut::<crate::languages::python::Extensions>()
            .expect("python hooks");
        h.resources = python_db::observe;
    }
    fn restore_links(&self, units: &[crate::model::CodeUnit], links: &mut Vec<crate::model::Link>) {
        bindings::restore_links(units, links)
    }
    fn derive(
        &self,
        _: &crate::analysis::graph::Graph,
        a: &mut crate::model::Analysis,
        obs: &mut [crate::analysis::facts::Observations],
    ) {
        bindings::bind(&mut a.units, &mut a.links, obs)
    }
}

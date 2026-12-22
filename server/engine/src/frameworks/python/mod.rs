mod bindings;
pub(crate) mod fastapi;
pub(crate) mod pydantic;
pub(crate) mod pytest;
mod python_db;
mod python_resources;
pub(crate) mod sqlalchemy;
pub(crate) struct Resources;
impl crate::core::traits::FrameworkPlugin for Resources {
    fn id(&self) -> &'static str {
        "resources"
    }
    fn language(&self) -> &'static str {
        "python"
    }
    fn common(&self) -> bool {
        true
    }
    fn detect(&self, _: &crate::detect::Manifest) -> bool {
        false
    }
    fn configure(&self, hooks: &mut dyn std::any::Any) {
        let h = hooks
            .downcast_mut::<crate::languages::python::Extensions>()
            .expect("python hooks");
        h.resources = python_db::observe;
    }
    fn restore_links(
        &self,
        units: &[codial_domain::analysis::CodeUnit],
        links: &mut Vec<codial_domain::analysis::Link>,
    ) {
        bindings::restore_links(units, links)
    }
    fn derive(
        &self,
        _: &crate::graph::Graph,
        a: &mut codial_domain::analysis::Analysis,
        obs: &mut [crate::facts::Observations],
    ) {
        bindings::bind(&mut a.units, &mut a.links, obs)
    }
}

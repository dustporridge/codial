pub(crate) mod angular;
mod bindings;
mod common;
mod frontend;
pub(super) mod node;
pub(crate) mod react;
pub(crate) mod svelte;
pub(crate) mod vite;
pub(crate) mod vue;
pub(crate) struct Web;
impl crate::analysis::core::traits::FrameworkAnalyzer for Web {
    fn id(&self) -> &'static str {
        "web"
    }
    fn rules(&self) -> &'static [&'static dyn crate::analysis::classify::ClassifyRule] {
        rules::RULES
    }
    fn language(&self) -> &'static str {
        "typescript"
    }
    fn common(&self) -> bool {
        true
    }
    fn detect(&self, _: &crate::analysis::detect::Manifest) -> bool {
        false
    }
    // Legacy UnitCache carries the last projection, unlike raw ProjectIndex.
    fn restore(&self, u: &mut crate::model::CodeUnit) {
        if u.kind == "store"
            && u.signals
                .classification
                .as_ref()
                .is_some_and(|trace| trace.matches.iter().any(|m| m.rule_id == "web.state"))
        {
            u.kind = "state-store".into();
        }
    }
    fn project(&self, u: &mut crate::model::CodeUnit, _: Option<&str>) {
        if u.kind == "state-store" {
            u.kind = "store".into()
        }
    }
    fn enrich(
        &self,
        n: tree_sitter::Node,
        s: &str,
        raw: &str,
        u: &mut crate::model::CodeUnit,
        p: &mut tree_sitter::Parser,
    ) {
        common::enrich(n, s, raw, u, p)
    }
    fn derive(
        &self,
        g: &crate::analysis::graph::Graph,
        a: &mut crate::model::Analysis,
        _: &mut [crate::analysis::facts::Observations],
    ) {
        bindings::classify(g, &mut a.units)
    }
}

mod rules;

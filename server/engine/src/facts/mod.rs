//! Ephemeral structural evidence is built before classification and never read from
//! projected roles. Borrow the existing domain objects rather than cloning the graph.
use crate::graph::Graph;
use codial_domain::analysis::CodeUnit;
#[derive(Default)]
pub(crate) struct Observations {
    pub flags: Vec<&'static str>,
    pub method: Option<String>,
}
pub(crate) struct FactSnapshot<'a> {
    pub units: &'a [CodeUnit],
    pub graph: &'a Graph,
    pub observations: &'a [Observations],
}

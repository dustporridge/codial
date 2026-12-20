//! Resolution, static classification and projection have separate entry points.
pub(crate) mod bindings;
pub(crate) mod cache;
use crate::graph::{self, Graph};
use codial_domain::analysis::{Analysis, Layer};
use std::collections::HashMap;
fn resolve(
    result: &mut Analysis,
    index: Option<&mut codial_domain::analysis::ProjectIndex>,
) -> Graph {
    for pass in crate::registry::passes(&result.units) {
        if let Some(bind) = pass.bind {
            bind(&mut result.units)
        }
    }
    graph::graph(
        &result.units,
        &mut result.links,
        &mut result.method_edges,
        index,
    )
}
pub(crate) fn analyze(
    result: &mut Analysis,
    index: Option<&mut codial_domain::analysis::ProjectIndex>,
) {
    let passes = crate::registry::passes(&result.units);
    for pass in &passes {
        if let Some(prepare) = pass.prepare {
            prepare(&mut result.units)
        }
    }
    let facts = resolve(result, index);
    graph::annotate_sites(&facts, &mut result.units);
    for pass in passes {
        (pass.infer)(&facts, result)
    }
    for u in &mut result.units {
        crate::exits::identify(u);
    }
    graph::chains::project_chains(result, &HashMap::new(), &facts);
}
/// Review overrides only reproject; do not rerun role inference.
pub(crate) fn project(result: &mut Analysis, overrides: &HashMap<String, Layer>) {
    let facts = resolve(result, None);
    graph::chains::project_chains(result, overrides, &facts);
}
pub(crate) mod signature;

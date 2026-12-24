//! Resolution, static classification and projection have separate entry points.
pub(crate) mod bindings;
pub(crate) mod cache;
mod parser;
pub mod scan;
use crate::analysis::graph::{self, Graph};
use crate::model::{Analysis, Layer};
use std::collections::HashMap;
fn resolve(
    result: &mut Analysis,
    index: Option<&mut crate::model::ProjectIndex>,
    frameworks: &crate::analysis::core::traits::ActiveFrameworks,
) -> Graph {
    for framework in frameworks {
        framework.bind_project(&mut result.units)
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
    index: Option<&mut crate::model::ProjectIndex>,
    frameworks: &crate::analysis::core::traits::ActiveFrameworks,
    profiles: &crate::model::ProfileSelection,
) {
    for framework in frameworks {
        framework.prepare_project(&mut result.units)
    }
    let facts = resolve(result, index, frameworks);
    graph::annotate_sites(&facts, &mut result.units);
    let mut observations = (0..result.units.len())
        .map(|_| crate::analysis::facts::Observations::default())
        .collect::<Vec<_>>();
    for framework in frameworks {
        framework.derive(&facts, result, &mut observations)
    }
    crate::analysis::classify::apply(result, &facts, frameworks, profiles, &mut observations);
    for u in &mut result.units {
        crate::analysis::exits::identify(u);
    }
    crate::analysis::chains::project_chains(result, &HashMap::new(), &facts);
}
/// Review overrides only reproject; do not rerun role inference.
pub(crate) fn project(result: &mut Analysis, overrides: &HashMap<String, Layer>) {
    let facts = graph::graph(
        &result.units,
        &mut result.links,
        &mut result.method_edges,
        None,
    );
    for framework in crate::analysis::registry::FRAMEWORKS.iter() {
        framework.restore_links(&result.units, &mut result.links);
    }
    crate::analysis::chains::project_chains(result, overrides, &facts);
}
pub(crate) mod signature;

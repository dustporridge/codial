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
        graph::BindingSource::Scan(index),
    )
}
pub(crate) fn analyze(
    result: &mut Analysis,
    index: Option<&mut crate::model::ProjectIndex>,
    frameworks: &crate::analysis::core::traits::ActiveFrameworks,
    profiles: &crate::model::ProfileSelection,
) {
    let clock = std::time::Instant::now();
    for framework in frameworks {
        framework.prepare_project(&mut result.units)
    }
    let facts = resolve(result, index, frameworks);
    graph::annotate_sites(&facts, &mut result.units);
    result.timings.binding_us = clock.elapsed().as_micros() as u64;
    let clock = std::time::Instant::now();
    let mut observations = (0..result.units.len())
        .map(|_| crate::analysis::facts::Observations::default())
        .collect::<Vec<_>>();
    for d in crate::analysis::registry::LANGUAGES.iter() {
        if result
            .units
            .iter()
            .any(|u| d.hosts().contains(&u.stack.as_str()))
        {
            d.bind_declarations(&mut result.units, &mut observations);
        }
    }
    for framework in frameworks {
        framework.derive(&facts, result, &mut observations)
    }
    crate::analysis::classify::apply(result, &facts, frameworks, profiles, &mut observations);
    for u in &mut result.units {
        crate::analysis::exits::identify(u);
    }
    result.timings.classification_us = clock.elapsed().as_micros() as u64;
    let clock = std::time::Instant::now();
    (result.entries, result.chains) =
        crate::analysis::chains::project_chains(&result.units, &HashMap::new(), &facts);
    result.timings.chains_us = clock.elapsed().as_micros() as u64;
}
/// Review overrides only reproject; do not rerun role inference.
pub(crate) fn project(result: &mut Analysis, overrides: &HashMap<String, Layer>) {
    let facts = graph::graph(
        &result.units,
        &mut result.links,
        &mut result.method_edges,
        graph::BindingSource::Snapshot,
    );
    for framework in crate::analysis::registry::FRAMEWORKS.iter().filter(|f| {
        result
            .units
            .iter()
            .any(|u| cache::activated(u, f.id(), f.language()))
    }) {
        framework.restore_links(&result.units, &mut result.links);
    }
    (result.entries, result.chains) =
        crate::analysis::chains::project_chains(&result.units, overrides, &facts);
}
pub(crate) mod signature;

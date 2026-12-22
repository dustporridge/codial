//! Resolution, static classification and projection have separate entry points.
pub(crate) mod bindings;
pub(crate) mod cache;
pub mod scan;
use crate::graph::{self, Graph};
use codial_domain::analysis::{Analysis, Layer};
use std::collections::HashMap;
fn resolve(
    result: &mut Analysis,
    index: Option<&mut codial_domain::analysis::ProjectIndex>,
    plugins: &crate::core::traits::Plugins,
) -> Graph {
    for plugin in plugins {
        plugin.bind_project(&mut result.units)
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
    plugins: &crate::core::traits::Plugins,
    profiles: &codial_domain::workspace::ProfileSelection,
) {
    for plugin in plugins {
        plugin.prepare_project(&mut result.units)
    }
    let facts = resolve(result, index, plugins);
    graph::annotate_sites(&facts, &mut result.units);
    let mut observations = (0..result.units.len())
        .map(|_| crate::facts::Observations::default())
        .collect::<Vec<_>>();
    for plugin in plugins {
        plugin.derive(&facts, result, &mut observations)
    }
    crate::classify::apply(result, &facts, plugins, profiles, &mut observations);
    for u in &mut result.units {
        crate::exits::identify(u);
    }
    graph::chains::project_chains(result, &HashMap::new(), &facts);
}
/// Review overrides only reproject; do not rerun role inference.
pub(crate) fn project(result: &mut Analysis, overrides: &HashMap<String, Layer>) {
    let facts = graph::graph(
        &result.units,
        &mut result.links,
        &mut result.method_edges,
        None,
    );
    for plugin in crate::registry::FRAMEWORKS {
        plugin.restore_links(&result.units, &mut result.links);
    }
    graph::chains::project_chains(result, overrides, &facts);
}
pub(crate) mod signature;

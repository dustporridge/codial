use crate::api::types::*;
use std::collections::{HashMap, HashSet};

// Some profiles only expose entry chains. Preserve their actual unit links and
// method identities instead of manufacturing Java-style invocation edges.
pub fn source_projection(facts: &FactsSnapshot, id: &str) -> Option<RelationView> {
    let module = facts.domains.domains.iter().find(|m| m.id == id)?;
    let refs: HashSet<_> = module.chain_ids.iter().map(|r| &r.chain_id).collect();
    let features: Vec<_> = facts
        .functional_chains
        .iter()
        .filter(|f| {
            f.project_id == module.project_id
                && (refs.contains(&f.id) || f.source_chain_ids.iter().any(|s| refs.contains(s)))
        })
        .collect();
    if !features.iter().any(|f| f.unit_ids.is_empty()) {
        return None;
    }
    let sources: HashMap<_, _> = facts.chains.iter().map(|c| (&c.id, &c.layers)).collect();
    let mut graph = RelationView::default();
    let mut included = HashSet::new();
    let mut methods = HashSet::new();
    for f in features {
        let mut focus = FeatureFocus::default();
        focus.nodes.insert(f.anchor_unit_id.clone());
        focus.nodes.extend(f.unit_ids.iter().cloned());
        for id in &f.source_chain_ids {
            let Some(layers) = sources.get(id) else {
                continue;
            };
            for layer in *layers {
                focus.nodes.insert(layer.unit_id.clone());
                if let Some(method) = &layer.method {
                    focus
                        .methods
                        .insert(format!("{}#{}", layer.unit_id, method.method_key()));
                }
            }
        }
        included.extend(focus.nodes.iter().cloned());
        methods.extend(focus.methods.iter().cloned());
        graph.feature_focus.insert(f.id.clone(), focus);
    }
    for unit in facts.units.iter().filter(|u| included.contains(&u.id)) {
        let siblings = unit
            .methods
            .iter()
            .map(|m| {
                let id = format!("{}#{}", unit.id, m.method_key());
                RelationMethod {
                    id: id.clone(),
                    unit_id: unit.id.clone(),
                    name: m.method_key().to_owned(),
                    helper: m.helper,
                    on_chain: methods.contains(&id),
                    ..Default::default()
                }
            })
            .collect();
        graph.nodes.push(RelationNode {
            id: unit.id.clone(),
            label: unit.display_name().to_owned(),
            unit_kind: Some(unit.kind.clone()),
            role: unit.role.clone(),
            siblings,
            ..Default::default()
        });
    }
    let mut seen = HashSet::new();
    for l in &facts.links {
        if included.contains(&l.from) && included.contains(&l.to) && seen.insert((&l.from, &l.to)) {
            graph.edges.push(RelationEdge {
                from: l.from.clone(),
                to: l.to.clone(),
                kind: l.kind.clone(),
                ..Default::default()
            });
            for focus in graph.feature_focus.values_mut() {
                if focus.nodes.contains(&l.from) && focus.nodes.contains(&l.to) {
                    focus.edges.push([l.from.clone(), l.to.clone()]);
                }
            }
        }
    }
    Some(graph)
}

#[test]
fn follows_source_chains_without_inventing_edges() {
    let facts:FactsSnapshot=serde_json::from_value(serde_json::json!({
        "units":[{"id":"page"},{"id":"service"},{"id":"other"}],
        "chains":[{"id":"route","layers":[{"unitId":"page"},{"unitId":"service","method":{"name":"list"}}]}],
        "functionalChains":[{"id":"feature","anchorUnitId":"page","sourceChainIds":["route"]}],
        "domains":{"domains":[{"id":"module","chainIds":[{"chainId":"feature"}]}]}
    })).unwrap();
    let graph = source_projection(&facts, "module").unwrap();
    assert_eq!(graph.nodes.len(), 2);
    assert!(graph.edges.is_empty());
    assert!(
        graph.feature_focus["feature"]
            .methods
            .contains("service#list")
    );
}

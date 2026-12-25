//! The sole writer of projected roles. All decisions see the same immutable input.
mod arbiter;
pub(crate) mod common;
pub(crate) mod rule;
use crate::model::*;
use crate::{
    analysis::core::traits::ActiveFrameworks,
    analysis::facts::{FactSnapshot, Observations},
    analysis::graph::Graph,
    analysis::registry,
};
pub(crate) use rule::ClassifyRule;
pub(crate) fn apply(
    a: &mut Analysis,
    g: &Graph,
    frameworks: &ActiveFrameworks,
    profiles: &ProfileSelection,
    observations: &mut [Observations],
) {
    for (index, u) in a.units.iter().enumerate() {
        if let Some(d) = registry::language(&u.stack) {
            let f = FactSnapshot {
                units: &a.units,
                graph: g,
                observations,
            };
            let method = d.observe(&rule::Context {
                facts: &f,
                index,
                enhanced: profiles.enhanced(&u.stack),
            });
            if method.is_some() {
                observations[index].method = method;
            }
        }
    }

    let facts = FactSnapshot {
        units: &a.units,
        graph: g,
        observations,
    };
    let decisions = facts
        .units
        .iter()
        .enumerate()
        .map(|(index, u)| {
            let enhanced = profiles.enhanced(&u.stack);
            let cx = rule::Context {
                facts: &facts,
                index,
                enhanced,
            };
            let baseline = registry::language(&u.stack)
                .into_iter()
                .flat_map(|d| d.baseline_rules().iter());
            let extra = frameworks
                .iter()
                .filter(|p| enhanced && p.language() == registry::family(&u.stack))
                .flat_map(|p| p.rules().iter());
            arbiter::decide(
                &cx,
                common::RULES.iter().chain(baseline).chain(extra).copied(),
            )
        })
        .collect::<Vec<_>>();
    for ((u, (role, trace)), obs) in a.units.iter_mut().zip(decisions).zip(observations) {
        u.role = role;
        let winner = trace
            .matches
            .iter()
            .find(|r| r.selected)
            .map(|r| r.rule_id.as_str());
        if let Some(d) = registry::language(&u.stack) {
            d.project(u, winner, obs);
        }
        if profiles.enhanced(&u.stack) {
            for p in frameworks {
                if p.language() == registry::family(&u.stack) {
                    p.project(u, winner);
                }
            }
        }

        u.signals.classification = Some(trace);
    }
}

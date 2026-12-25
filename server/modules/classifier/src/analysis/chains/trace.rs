use crate::model::CodeUnit;
use crate::{
    analysis::graph::{name, Edges, Graph, Position},
    model::TriggerPath,
};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Only traverse the branch actually selected for this entry. In particular,
/// two exports of a shared API module must not see one another's requests.
#[derive(Default)]
pub(super) struct Trace {
    reverse: Edges,
    reached: HashSet<Position>,
}

impl Trace {
    pub(super) fn visit(&mut self, position: Position) {
        self.reached.insert(position);
    }
    pub(super) fn edge(&mut self, from: Position, to: Position) {
        self.visit(to);
        self.reverse.entry(to).or_default().push(from);
    }
    // Only follow concrete method calls from the selected event. Rendered
    // components and other lifecycle registrations are separate triggers.
    pub(super) fn triggers(&self, units: &[CodeUnit], graph: &Graph) -> Vec<TriggerPath> {
        let mut paths = vec![];
        for &(i, method) in &self.reached {
            if method.is_some() {
                continue;
            }
            for (site, call) in units[i].signals.setup_calls.iter().enumerate() {
                let Some(trigger) = &call.trigger else {
                    continue;
                };
                let Some(&(j, m)) = graph.resolved_calls.get(&((i, None), site)) else {
                    continue;
                };
                let mut seen = HashSet::new();
                let mut exits = BTreeSet::new();
                let mut stack = vec![(j, m)];
                while let Some((k, n)) = stack.pop() {
                    let pos = (k, Some(n));
                    if !seen.insert(pos) {
                        continue;
                    }
                    let u = &units[k];
                    for p in &u.exit_points {
                        if p.method.as_deref() == Some(u.methods[n].key()) {
                            exits.insert(p.id.clone());
                        }
                    }
                    for (ordinal, c) in u.methods[n].calls.iter().enumerate() {
                        if c.trigger.is_some() {
                            continue;
                        }
                        if let Some(&(to, method)) = graph.resolved_calls.get(&(pos, ordinal)) {
                            stack.push((to, method));
                        }
                    }
                }
                paths.push(TriggerPath {
                    unit_id: units[i].id.clone(),
                    trigger: trigger.clone(),
                    line: call.line,
                    handler_id: name(&units[j], units[j].methods[m].key()),
                    exit_point_ids: exits.into_iter().collect(),
                });
            }
        }
        paths.sort_by(|a, b| {
            (&a.unit_id, a.line, &a.handler_id).cmp(&(&b.unit_id, b.line, &b.handler_id))
        });
        paths
    }

    pub(super) fn sources(&self, units: &[CodeUnit]) -> BTreeMap<String, Vec<String>> {
        let mut sources = BTreeMap::new();
        let reached: HashSet<_> = self.reached.iter().map(|p| p.0).collect();
        for i in reached {
            let unit = &units[i];
            for point in &unit.exit_points {
                let method = point
                    .method
                    .as_deref()
                    .and_then(|key| unit.methods.iter().position(|m| m.key() == key));
                let pos = (i, method);
                if crate::analysis::registry::language(&unit.stack)
                    .is_some_and(|d| d.strict_exit_scope())
                    && point.method.is_some()
                    && (method.is_none() || !self.reached.contains(&pos))
                {
                    continue;
                }
                if !self.reached.contains(&pos) && !self.reached.contains(&(i, None)) {
                    continue;
                }
                let mut methods = BTreeSet::new();
                let mut seen = HashSet::new();
                let mut stack = vec![pos];
                while let Some(p @ (j, m)) = stack.pop() {
                    if !seen.insert(p) {
                        continue;
                    }
                    if let Some(n) = m {
                        methods.insert(name(&units[j], units[j].methods[n].key()));
                        if self.reached.contains(&(j, None)) {
                            stack.push((j, None));
                        }
                    }
                    stack.extend(self.reverse.get(&p).into_iter().flatten().copied());
                }
                sources.insert(point.id.clone(), methods.into_iter().collect());
            }
        }
        sources
    }
}

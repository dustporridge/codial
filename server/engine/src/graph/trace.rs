use super::{name, Edges, Position};
use codial_domain::analysis::CodeUnit;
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
                if unit.stack == "java"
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

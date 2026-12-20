//! Cache only unique method targets. Never persist vector offsets or unresolved decisions.
//! Broad namespace changes invalidate the family. Java overloads additionally depend
//! on the set of declarations for the requested name, not on unrelated methods.
use crate::resolve::CallResolution;
use blake3::Hasher;
use codial_domain::analysis::{BindingIndex, Call, CodeUnit, ProjectIndex};
use std::collections::HashMap;

fn family(stack: &str) -> &str {
    match stack {
        "vue" | "react" => "web",
        s => s,
    }
}
pub(crate) struct Memo<'a> {
    units: &'a [CodeUnit],
    previous: BindingIndex,
    current: &'a mut ProjectIndex,
    symbols: HashMap<(&'a str, &'a str), Option<(usize, usize)>>,
    prefixes: Vec<String>,
    overloads: HashMap<&'a str, String>,
}
impl<'a> Memo<'a> {
    pub fn new(units: &'a [CodeUnit], current: &'a mut ProjectIndex) -> Self {
        let mut previous = std::mem::take(&mut current.bindings);
        let revision = format!("binding-2:{}", crate::scan::GRAPH_REVISION);
        if previous.revision != revision {
            previous.calls.clear()
        }
        current.bindings.revision = revision;
        let mut symbols = HashMap::new();
        let mut scopes: HashMap<&str, Hasher> = HashMap::new();
        let mut names: HashMap<&str, Hasher> = HashMap::new();
        for (i, u) in units.iter().enumerate() {
            let h = scopes.entry(family(&u.stack)).or_default();
            let s = &u.signals;
            let py = s
                .python
                .as_ref()
                .map(|p| (&p.abstract_methods, &p.generators, &p.asynchronous));
            let default_export = s
                .frontend
                .as_ref()
                .and_then(|f| f.default_export.as_deref());
            let header = (
                &u.stack,
                &u.id,
                &u.file,
                &u.symbol,
                &u.fqn,
                &s.imports,
                &s.reexports,
                &s.super_types,
                &s.annotations,
                s.interface,
                &s.bean_name,
                py,
                default_export,
            );
            h.update(&serde_json::to_vec(&header).expect("serializable symbol header"));
            for (j, m) in u.methods.iter().enumerate() {
                symbols
                    .entry((u.id.as_str(), m.key()))
                    .and_modify(|x| *x = None)
                    .or_insert(Some((i, j)));
                let sig = serde_json::to_vec(&(
                    &u.id,
                    &m.name,
                    m.key(),
                    &m.params,
                    &m.returns,
                    &m.annotations,
                ))
                .expect("serializable method");
                if u.stack == "java" {
                    names.entry(&m.name).or_default().update(&sig);
                } else {
                    h.update(&sig);
                }
            }
        }
        let finish = |map: HashMap<&'a str, Hasher>| {
            map.into_iter()
                .map(|(k, h)| (k, h.finalize()))
                .collect::<HashMap<_, _>>()
        };
        let namespaces = finish(scopes);
        let prefixes = units
            .iter()
            .map(|u| {
                let mut h = Hasher::new();
                h.update(namespaces[family(&u.stack)].as_bytes());
                h.update(u.source_hash.as_bytes());
                h.update(u.id.as_bytes());
                h.finalize().to_hex().to_string()
            })
            .collect();
        let overloads = finish(names)
            .into_iter()
            .map(|(k, v)| (k, v.to_hex().to_string()))
            .collect();
        Self {
            units,
            current,
            previous,
            symbols,
            prefixes,
            overloads,
        }
    }
    pub fn resolve(
        &mut self,
        i: usize,
        m: usize,
        site: usize,
        call: &Call,
        compute: impl FnOnce() -> CallResolution,
    ) -> CallResolution {
        // The file hash and profile fix the ordered local call sites. The symbol
        // environment covers every external declaration looked up by the resolver.
        let mut key = format!("{}:{m}:{site}", self.prefixes[i]);
        if self.units[i].stack == "java" {
            if let Some(names) = self.overloads.get(call.target.as_str()) {
                key.push(':');
                key.push_str(names);
            }
        }
        if let Some((uid, name)) = self.previous.calls.remove(&key) {
            if let Some(&Some((unit, method))) = self.symbols.get(&(uid.as_str(), name.as_str())) {
                self.current.bindings.calls.insert(key, (uid, name));
                self.current.hits += 1;
                return CallResolution::Resolved {
                    unit,
                    method: Some(method),
                };
            }
        }
        let result = compute();
        if let CallResolution::Resolved {
            unit,
            method: Some(target),
        } = result
        {
            let owner = &self.units[unit];
            self.current.bindings.calls.insert(
                key,
                (owner.id.clone(), owner.methods[target].key().to_owned()),
            );
        }
        result
    }
}

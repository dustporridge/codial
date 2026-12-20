use super::*;
impl Resolver<'_> {
    pub(crate) fn java_type(&self, u: &CodeUnit, symbol: &str) -> Option<usize> {
        let name = symbol.split('<').next()?.trim_end_matches("[]");
        let full = |fqn: &str| unique(self.qualified.get(&("java", fqn)));
        if name.contains('.') {
            return full(name);
        }
        if let Some(import) = u.signals.imports.iter().find(|v| v.local == name) {
            return full(&import.source);
        }
        if let Some((pkg, _)) = u.fqn.rsplit_once('.') {
            let key = format!("{pkg}.{name}");
            if self.qualified.contains_key(&("java", key.as_str())) {
                return full(&key);
            }
        } else if let Some(found) = full(name) {
            return Some(found);
        }
        let mut hits = u.signals.imports.iter().filter_map(|i| {
            i.source
                .strip_suffix('*')
                .and_then(|prefix| full(&format!("{prefix}{name}")))
        });
        if let Some(first) = hits.next() {
            return hits.next().is_none().then_some(first);
        }
        unique(self.symbols.get(&("java", name)))
    }
}

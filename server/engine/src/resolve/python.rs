//! Python bindings are scoped by module and receiver. Never search by method name alone.
use super::{method, unique, Call, Resolver};

impl Resolver<'_> {
    pub(super) fn python_call(&self, i: usize, call: &Call) -> Option<(usize, Option<usize>)> {
        let u = &self.units[i];
        let module = u.file.strip_suffix(".py")?.replace('/', ".");
        let find = |name: &str| {
            let exact = self.qualified.get(&("python", name));
            let under_src = format!("src.{name}");
            let alt = self.qualified.get(&("python", under_src.as_str()));
            if exact.is_some() && alt.is_some() {
                return None;
            }
            unique(exact.or(alt))
        };
        let source = |s: &str| -> Option<String> {
            let depth = s.bytes().take_while(|c| *c == b'.').count();
            if depth == 0 {
                return Some(s.into());
            }
            let mut base = module.as_str();
            for _ in 0..depth {
                base = base.rsplit_once('.')?.0;
            }
            Some(
                format!("{base}.{}", &s[depth..])
                    .trim_end_matches('.')
                    .into(),
            )
        };
        let import = |key: &str| {
            let mut matches = u.signals.imports.iter().filter(|b| b.local == key);
            let first = matches.next()?;
            matches.next().is_none().then_some(first)
        };
        let resolve_type = |key: &str| {
            let (key, child) = key.split_once('.').unwrap_or((key, ""));
            if let Some(b) = import(key) {
                let mut path = source(&b.source)?;
                if b.imported != "*" {
                    path.push('.');
                    path.push_str(&b.imported);
                }
                if !child.is_empty() {
                    path.push('.');
                    path.push_str(child);
                }
                find(&path)
            } else if child.is_empty() {
                find(&format!("{module}.{key}"))
            } else {
                None
            }
        };
        let mut target = call.target.as_str();
        let j = match call.owner.as_deref() {
            Some("self" | "cls") => i,
            Some(owner) => {
                if call.receiver.as_deref() == Some("") {
                    return None;
                }
                let key = if let Some(field) = owner.strip_prefix("self.") {
                    u.fields.iter().find(|f| f.name == field)?.ty.as_str()
                } else {
                    call.receiver
                        .as_deref()
                        .filter(|t| !t.is_empty())
                        .unwrap_or(owner)
                };
                resolve_type(key.trim_end_matches("()").trim_matches(['\'', '"']))?
            }
            None => {
                if let Some(class) = resolve_type(target) {
                    if self.units[class]
                        .methods
                        .iter()
                        .any(|m| m.name == "__init__")
                    {
                        target = "__init__";
                        class
                    } else {
                        return None;
                    }
                } else if let Some(b) = import(target) {
                    target = &b.imported;
                    find(&source(&b.source)?)?
                } else {
                    find(&module)?
                }
            }
        };
        if let Some(m) = method(&self.units[j], target, call) {
            return Some((j, Some(m)));
        }
        // Walk Python class inheritance chain for inherited methods (with cycle guard)
        let mut stack: Vec<usize> = vec![j];
        let mut seen = std::collections::HashSet::from([j]);
        while let Some(cur) = stack.pop() {
            let cur_unit = &self.units[cur];
            let cur_mod = cur_unit.file.strip_suffix(".py").unwrap_or("").replace('/', ".");
            for base_name in &cur_unit.signals.super_types {
                let resolved_base = {
                    let (head, tail) = base_name.split_once('.').unwrap_or((base_name, ""));
                    if let Some(b) = cur_unit.signals.imports.iter().find(|b| b.local == head) {
                        let depth = b.source.bytes().take_while(|c| *c == b'.').count();
                        let src_mod = if depth == 0 {
                            Some(b.source.clone())
                        } else {
                            let mut base_mod = cur_mod.as_str();
                            let mut ok = true;
                            for _ in 0..depth {
                                if let Some((parent, _)) = base_mod.rsplit_once('.') {
                                    base_mod = parent;
                                } else {
                                    ok = false;
                                    break;
                                }
                            }
                            ok.then(|| {
                                format!("{base_mod}.{}", &b.source[depth..])
                                    .trim_end_matches('.')
                                    .into()
                            })
                        };
                        src_mod.and_then(|mut path| {
                            if b.imported != "*" {
                                path.push('.');
                                path.push_str(&b.imported);
                            }
                            if !tail.is_empty() {
                                path.push('.');
                                path.push_str(tail);
                            }
                            find(&path)
                        })
                    } else if tail.is_empty() {
                        find(&format!("{cur_mod}.{head}"))
                    } else {
                        None
                    }
                };
                if let Some(base_idx) = resolved_base {
                    if seen.insert(base_idx) {
                        if let Some(m) = method(&self.units[base_idx], target, call) {
                            return Some((base_idx, Some(m)));
                        }
                        stack.push(base_idx);
                    }
                }
            }
        }
        None
    }
}

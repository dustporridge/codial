//! Per-project source lookup. An unresolved or ambiguous reference is not a call.
use codial_domain::analysis::{Call, CodeUnit, Method};
use std::collections::HashMap;

type Index<'a> = HashMap<(&'a str, &'a str), Vec<usize>>;

fn unique<T: Copy>(values: Option<&Vec<T>>) -> Option<T> {
    match values?.as_slice() {
        [one] => Some(*one),
        _ => None,
    }
}

pub struct Resolver<'a> {
    units: &'a [CodeUnit],
    symbols: Index<'a>,
    qualified: Index<'a>,
    files: Index<'a>,
    implementations: HashMap<usize, Vec<usize>>,
}

impl<'a> Resolver<'a> {
    pub fn new(units: &'a [CodeUnit]) -> Self {
        let mut index = Self {
            units,
            symbols: Index::new(),
            qualified: Index::new(),
            files: Index::new(),
            implementations: HashMap::new(),
        };
        for (i, u) in units.iter().enumerate() {
            index
                .symbols
                .entry((&u.stack, &u.symbol))
                .or_default()
                .push(i);
            if u.stack == "java" {
                index
                    .qualified
                    .entry((&u.stack, &u.fqn))
                    .or_default()
                    .push(i);
            } else if matches!(u.stack.as_str(), "vue" | "react") {
                index.files.entry((&u.stack, &u.file)).or_default().push(i);
            }
        }
        for (i, u) in units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.stack == "java" && !u.signals.interface)
        {
            for ty in &u.signals.super_types {
                if let Some(parent) = index.java_type(u, ty) {
                    if units[parent].signals.interface {
                        index.implementations.entry(parent).or_default().push(i);
                    }
                }
            }
        }
        index
    }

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

    fn java_impl(&self, ty: usize) -> Option<usize> {
        let impls = self.implementations.get(&ty)?;
        match impls.as_slice() {
            [one] => Some(*one),
            many => {
                let mut primary = many.iter().copied().filter(|&i| {
                    self.units[i]
                        .signals
                        .annotations
                        .iter()
                        .any(|a| a == "Primary")
                });
                let first = primary.next()?;
                primary.next().is_none().then_some(first)
            }
        }
    }

    pub fn symbol(&self, u: &CodeUnit, name: &str) -> Option<usize> {
        if u.stack != "java" {
            return unique(self.symbols.get(&(&u.stack, name)));
        }
        let ty = self.java_type(u, name)?;
        Some(self.java_impl(ty).unwrap_or(ty))
    }

    pub fn module(&self, u: &CodeUnit, source: &str) -> Option<usize> {
        let source = source.split(['?', '#']).next()?;
        if let Some(name) = source
            .strip_prefix("@/")
            .or_else(|| source.strip_prefix("~/"))
        {
            // `@/` points at the package's `src`. A monorepo keeps it below a
            // sub-directory (frontend/src), and a scan rooted at src has none.
            return alias_roots(&u.file)
                .into_iter()
                .find_map(|root| self.lookup(u, root, name));
        }
        let mut parts = Vec::new();
        let path = if let Some(name) = source.strip_prefix('/') {
            name
        } else if source.starts_with('.') {
            if let Some((dir, _)) = u.file.rsplit_once('/') {
                parts.extend(dir.split('/'))
            }
            source
        } else {
            return None;
        };
        for part in path.split('/') {
            match part {
                "" | "." => (),
                ".." => {
                    parts.pop()?;
                }
                _ => parts.push(part),
            }
        }
        self.find_file(u, &parts.join("/"))
    }

    fn lookup(&self, u: &CodeUnit, root: &str, name: &str) -> Option<usize> {
        let mut parts: Vec<&str> = root.split('/').filter(|p| !p.is_empty()).collect();
        for part in name.split('/') {
            match part {
                "" | "." => (),
                ".." => {
                    parts.pop()?;
                }
                _ => parts.push(part),
            }
        }
        self.find_file(u, &parts.join("/"))
    }

    fn find_file(&self, u: &CodeUnit, base: &str) -> Option<usize> {
        let find = |name: &str| unique(self.files.get(&(&u.stack, name)));
        if let Some(exact) = find(base) {
            return Some(exact);
        }
        for prefix in ["", "/index"] {
            let mut hits = ["ts", "js", "vue", "tsx", "jsx"]
                .iter()
                .filter_map(|ext| find(&format!("{base}{prefix}.{ext}")));
            if let Some(first) = hits.next() {
                return hits.next().is_none().then_some(first);
            }
        }
        None
    }

    /// Follow `export * from` / `export { x } from` barrels to the module that
    /// actually defines `name`. Only a unique definition counts.
    fn reexported(&self, start: usize, name: &str) -> Option<(usize, usize)> {
        let mut todo = vec![(start, name)];
        let mut seen = std::collections::HashSet::new();
        let mut found = None;
        while let Some((i, name)) = todo.pop() {
            if !seen.insert((i, name)) {
                continue;
            }
            let u = &self.units[i];
            for r in &u.signals.reexports {
                if r.local != "*" && r.local != name {
                    continue;
                }
                let Some(j) = self.module(u, &r.source) else {
                    continue;
                };
                let wanted = if r.local == "*" {
                    name
                } else {
                    r.imported.as_str()
                };
                let mut matches = self.units[j]
                    .methods
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| m.name == wanted);
                if let Some((m, _)) = matches.next() {
                    if matches.next().is_some() || found.is_some_and(|f| f != (j, m)) {
                        return None;
                    }
                    found = Some((j, m));
                } else {
                    todo.push((j, wanted));
                }
            }
        }
        found
    }

    pub fn component(&self, u: &CodeUnit, source: &str, export: &str) -> Option<usize> {
        let start = self.module(u, source)?;
        let mut todo = vec![(start, export)];
        let mut seen = std::collections::HashSet::new();
        let mut found = None;
        while let Some((i, name)) = todo.pop() {
            if !seen.insert((i, name)) {
                continue;
            }
            let target = &self.units[i];
            if target
                .signals
                .frontend
                .as_ref()
                .is_some_and(|f| f.component)
            {
                if found.is_some_and(|v| v != i) {
                    return None;
                }
                found = Some(i);
            } else {
                for r in &target.signals.reexports {
                    if r.local == name {
                        if let Some(j) = self.module(target, &r.source) {
                            todo.push((j, &r.imported));
                        }
                    }
                }
            }
        }
        found
    }

    pub fn page(&self, u: &CodeUnit, route: &codial_domain::analysis::Route) -> Option<usize> {
        let path = route.component.as_deref()?;
        self.component(u, path, &route.handler)
    }

    pub fn call(&self, i: usize, call: &Call) -> Option<(usize, Option<usize>)> {
        let u = &self.units[i];
        if call.local && u.methods.iter().any(|m| m.name == call.target) {
            return method(u, &call.target, call).map(|m| (i, Some(m)));
        }
        let mut name = call.target.as_str();
        let to = if u.stack == "java" {
            let ty = call.receiver.as_deref()?;
            self.symbol(u, ty)?
        } else if u.stack == "python" {
            // Python records imported symbols rather than JS import bindings.
            let mut candidates = u
                .referenced_symbols
                .iter()
                .filter_map(|symbol| self.symbol(u, symbol))
                .filter(|&j| j != i && self.units[j].methods.iter().any(|m| m.name == name));
            let first = candidates.next()?;
            if candidates.any(|j| j != first) {
                return None;
            }
            first
        } else {
            let import = u
                .signals
                .imports
                .iter()
                .find(|v| call.owner.as_deref().unwrap_or(&call.target) == v.local)?;
            if call.local && !matches!(import.imported.as_str(), "default" | "*") {
                name = &import.imported;
            }
            let module = self.module(u, &import.source)?;
            if call.local && import.imported == "default" {
                name = self.units[module]
                    .signals
                    .frontend
                    .as_ref()?
                    .default_export
                    .as_deref()?;
            }
            module
        };
        if u.stack != "java" && !self.units[to].methods.iter().any(|m| m.name == name) {
            return self.reexported(to, name).map(|(j, m)| (j, Some(m)));
        }
        let target = &self.units[to];
        match method(target, name, call) {
            Some(m) => Some((to, Some(m))),
            None if !target.methods.iter().any(|m| m.name == name) => Some((to, None)),
            None => None,
        }
    }
}

/// Candidate directories that `@/` may stand for, nearest first.
fn alias_roots(file: &str) -> Vec<&str> {
    let mut roots = Vec::new();
    let mut offset = 0;
    let mut last = None;
    for segment in file.split('/') {
        if segment == "src" {
            last = Some(offset + segment.len());
        }
        offset += segment.len() + 1;
    }
    if let Some(end) = last {
        roots.push(&file[..end]);
    }
    for fallback in ["src", ""] {
        if !roots.contains(&fallback) {
            roots.push(fallback);
        }
    }
    roots
}

fn method(u: &CodeUnit, name: &str, call: &Call) -> Option<usize> {
    let mut candidates = u.methods.iter().enumerate().filter(|(_, m)| m.name == name);
    let (first, _) = candidates.next()?;
    if candidates.next().is_none() {
        return Some(first);
    }
    if u.stack != "java" {
        return None;
    }
    let mut same_arity = u
        .methods
        .iter()
        .enumerate()
        .filter(|(_, m)| m.name == name && m.params.len() == call.argument_types.len());
    let (i, _) = same_arity.next()?;
    if same_arity.next().is_none() {
        return Some(i);
    }
    let matches = |m: &Method| {
        m.params.iter().zip(&call.argument_types).all(|(p, arg)| {
            arg.is_empty()
                || p.ty == *arg
                || (p.ty.rsplit('.').next() == arg.rsplit('.').next()
                    && !(p.ty.contains('.') && arg.contains('.')))
        })
    };
    let mut exact = u.methods.iter().enumerate().filter(|(_, m)| {
        m.name == name && m.params.len() == call.argument_types.len() && matches(m)
    });
    let (i, _) = exact.next()?;
    exact.next().is_none().then_some(i)
}

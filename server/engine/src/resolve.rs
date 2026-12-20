//! Per-project source lookup. An unresolved or ambiguous reference is not a call.
use codial_domain::analysis::{Call, CodeUnit, Method};
use std::collections::HashMap;

mod python;

type Index<'a> = HashMap<(&'a str, &'a str), Vec<usize>>;

fn unique<T: Copy>(values: Option<&Vec<T>>) -> Option<T> {
    match values?.as_slice() {
        [one] => Some(*one),
        _ => None,
    }
}

pub enum CallResolution {
    Resolved {
        unit: usize,
        method: Option<usize>,
    },
    Candidate {
        declared_unit: Option<usize>,
        candidates: Vec<(usize, usize)>,
        reason: &'static str,
    },
    Unresolved {
        reason: &'static str,
    },
}

enum JavaImpl {
    Single(usize),
    Ambiguous(Vec<usize>),
}

enum MethodMatch {
    Resolved(usize),
    Ambiguous(Vec<usize>),
    NotFound,
}

fn decapitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
    }
}

fn bean_name_matches(u: &CodeUnit, qualifier: &str) -> bool {
    u.signals.bean_name.as_deref() == Some(qualifier)
        || u.symbol == qualifier
        || decapitalize(&u.symbol) == qualifier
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
            if matches!(u.stack.as_str(), "java" | "python") {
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
        for (i, u) in units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.stack == "python")
        {
            for base in &u.signals.super_types {
                if let Some(parent) = index.py_type(i, base) {
                    index.implementations.entry(parent).or_default().push(i);
                }
            }
        }
        index
    }

    pub fn method_call(&self, i: usize, method: &str, site: usize, call: &Call) -> CallResolution {
        if self.units[i].stack == "python" {
            self.python_call(i, call, Some((method, site)))
        } else {
            self.call_resolution(i, call)
        }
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

    fn java_impl_with_qualifier(&self, ty: usize, qualifier: Option<&str>) -> JavaImpl {
        let Some(impls) = self.implementations.get(&ty) else {
            return JavaImpl::Single(ty);
        };
        if let Some(q) = qualifier {
            let matched: Vec<_> = impls
                .iter()
                .copied()
                .filter(|&i| bean_name_matches(&self.units[i], q))
                .collect();
            return match matched.as_slice() {
                [only] => JavaImpl::Single(*only),
                _ => JavaImpl::Ambiguous(matched),
            };
        }
        match impls.as_slice() {
            [] => JavaImpl::Single(ty),
            [one] => JavaImpl::Single(*one),
            many => {
                let primary: Vec<usize> = many
                    .iter()
                    .copied()
                    .filter(|&i| {
                        self.units[i]
                            .signals
                            .annotations
                            .iter()
                            .any(|a| a == "Primary")
                    })
                    .collect();
                if primary.len() == 1 {
                    return JavaImpl::Single(primary[0]);
                }
                JavaImpl::Ambiguous(many.to_vec())
            }
        }
    }

    fn java_impl(&self, ty: usize) -> Option<usize> {
        match self.java_impl_with_qualifier(ty, None) {
            JavaImpl::Single(i) if i != ty => Some(i),
            _ => None,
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
            // Explicit exports shadow star exports. A star never forwards default.
            let explicit = u.signals.reexports.iter().any(|r| r.local == name);
            for r in &u.signals.reexports {
                if r.local != name && (r.local != "*" || explicit || name == "default") {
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
                let wanted = if wanted == "default" {
                    self.units[j]
                        .signals
                        .frontend
                        .as_ref()
                        .and_then(|f| f.default_export.as_deref())
                        .unwrap_or(wanted)
                } else {
                    wanted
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

    pub fn call_resolution(&self, i: usize, call: &Call) -> CallResolution {
        let u = &self.units[i];
        if u.stack == "python" {
            return self.python_call(i, call, None);
        }
        if call.local && u.methods.iter().any(|m| m.name == call.target) {
            return match method_detail(u, &call.target, call) {
                MethodMatch::Resolved(m) => CallResolution::Resolved {
                    unit: i,
                    method: Some(m),
                },
                MethodMatch::Ambiguous(ms) => CallResolution::Candidate {
                    declared_unit: Some(i),
                    candidates: ms.into_iter().map(|m| (i, m)).collect(),
                    reason: "ambiguous_overload",
                },
                MethodMatch::NotFound => CallResolution::Unresolved {
                    reason: "no_unique_static_target",
                },
            };
        }
        let mut name = call.target.as_str();
        if u.stack == "java" {
            let Some(ty) = call.receiver.as_deref() else {
                return CallResolution::Unresolved {
                    reason: "external_or_unknown_receiver",
                };
            };
            let Some(ty_idx) = self.java_type(u, ty) else {
                return CallResolution::Unresolved {
                    reason: "external_or_unknown_receiver",
                };
            };
            let qualifier = call
                .owner
                .as_deref()
                .and_then(|owner| u.signals.field_qualifiers.get(owner))
                .map(String::as_str);
            return match self.java_impl_with_qualifier(ty_idx, qualifier) {
                JavaImpl::Single(to) => {
                    let target = &self.units[to];
                    match method_detail(target, name, call) {
                        MethodMatch::Resolved(m) => CallResolution::Resolved {
                            unit: to,
                            method: Some(m),
                        },
                        MethodMatch::Ambiguous(ms) => CallResolution::Candidate {
                            declared_unit: Some(to),
                            candidates: ms.into_iter().map(|m| (to, m)).collect(),
                            reason: "ambiguous_overload",
                        },
                        MethodMatch::NotFound => CallResolution::Resolved {
                            unit: to,
                            method: None,
                        },
                    }
                }
                JavaImpl::Ambiguous(impls) => {
                    if impls.is_empty() {
                        return CallResolution::Unresolved {
                            reason: "unmatched_qualifier",
                        };
                    }
                    let mut cands = Vec::new();
                    for imp in impls {
                        match method_detail(&self.units[imp], name, call) {
                            MethodMatch::Resolved(m) => cands.push((imp, m)),
                            MethodMatch::Ambiguous(ms) => {
                                cands.extend(ms.into_iter().map(|m| (imp, m)));
                            }
                            MethodMatch::NotFound => {}
                        }
                    }
                    if cands.is_empty() {
                        CallResolution::Unresolved {
                            reason: "multiple_implementations",
                        }
                    } else {
                        CallResolution::Candidate {
                            declared_unit: Some(ty_idx),
                            candidates: cands,
                            reason: "multiple_implementations",
                        }
                    }
                }
            };
        }

        let Some(import) = u
            .signals
            .imports
            .iter()
            .find(|v| call.owner.as_deref().unwrap_or(&call.target) == v.local)
        else {
            return CallResolution::Unresolved {
                reason: "no_unique_static_target",
            };
        };
        if call.local && !matches!(import.imported.as_str(), "default" | "*") {
            name = &import.imported;
        }
        let Some(to) = self.module(u, &import.source) else {
            return CallResolution::Unresolved {
                reason: "external_or_unknown_receiver",
            };
        };
        if call.local && import.imported == "default" {
            name = self.units[to]
                .signals
                .frontend
                .as_ref()
                .and_then(|f| f.default_export.as_deref())
                .unwrap_or("default");
        }
        if !self.units[to].methods.iter().any(|m| m.name == name) {
            return match self.reexported(to, name) {
                Some((j, m)) => CallResolution::Resolved {
                    unit: j,
                    method: Some(m),
                },
                None => CallResolution::Unresolved {
                    reason: "no_unique_static_target",
                },
            };
        }
        let target = &self.units[to];
        match method_detail(target, name, call) {
            MethodMatch::Resolved(m) => CallResolution::Resolved {
                unit: to,
                method: Some(m),
            },
            MethodMatch::Ambiguous(ms) => CallResolution::Candidate {
                declared_unit: Some(to),
                candidates: ms.into_iter().map(|m| (to, m)).collect(),
                reason: "ambiguous_overload",
            },
            MethodMatch::NotFound => CallResolution::Resolved {
                unit: to,
                method: None,
            },
        }
    }

    pub fn call(&self, i: usize, call: &Call) -> Option<(usize, Option<usize>)> {
        match self.call_resolution(i, call) {
            CallResolution::Resolved { unit, method } => Some((unit, method)),
            CallResolution::Candidate { .. } | CallResolution::Unresolved { .. } => None,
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

pub(crate) fn method(u: &CodeUnit, name: &str, call: &Call) -> Option<usize> {
    match method_detail(u, name, call) {
        MethodMatch::Resolved(i) => Some(i),
        MethodMatch::Ambiguous(_) | MethodMatch::NotFound => None,
    }
}

fn method_detail(u: &CodeUnit, name: &str, call: &Call) -> MethodMatch {
    let by_name: Vec<usize> = u
        .methods
        .iter()
        .enumerate()
        .filter(|(_, m)| m.name == name)
        .map(|(i, _)| i)
        .collect();
    if by_name.is_empty() {
        return MethodMatch::NotFound;
    }
    if by_name.len() == 1 {
        return MethodMatch::Resolved(by_name[0]);
    }
    if u.stack != "java" {
        return MethodMatch::Ambiguous(by_name);
    }
    let same_arity: Vec<usize> = by_name
        .iter()
        .copied()
        .filter(|&i| u.methods[i].params.len() == call.argument_types.len())
        .collect();
    if same_arity.is_empty() {
        return MethodMatch::Ambiguous(by_name);
    }
    if same_arity.len() == 1 {
        return MethodMatch::Resolved(same_arity[0]);
    }
    let matches = |m: &Method| {
        m.params.iter().zip(&call.argument_types).all(|(p, arg)| {
            arg.is_empty()
                || p.ty == *arg
                || (p.ty.rsplit('.').next() == arg.rsplit('.').next()
                    && !(p.ty.contains('.') && arg.contains('.')))
        })
    };
    let exact: Vec<usize> = same_arity
        .iter()
        .copied()
        .filter(|&i| matches(&u.methods[i]))
        .collect();
    if exact.len() == 1 {
        MethodMatch::Resolved(exact[0])
    } else if !exact.is_empty() {
        MethodMatch::Ambiguous(exact)
    } else {
        MethodMatch::Ambiguous(same_arity)
    }
}

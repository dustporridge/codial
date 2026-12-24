//! Python names resolve in the declaring module, including factory return annotations.
use crate::analysis::resolve::{unique, CallResolution, Resolver};
use crate::model::{Call, PythonBinding};
use std::collections::HashSet;

fn one<T>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.next().is_none().then_some(first)
}

impl Resolver<'_> {
    fn py_find(&self, path: &str) -> Option<usize> {
        let alt = format!("src.{path}");
        match (
            self.qualified.get(&("python", path)),
            self.qualified.get(&("python", &alt)),
        ) {
            (Some(v), None) | (None, Some(v)) => unique(Some(v)),
            _ => None,
        }
    }
    fn py_path(&self, i: usize, key: &str) -> Option<String> {
        let u = &self.units[i];
        let module = u.file.strip_suffix(".py")?.replace('/', ".");
        let (head, tail) = key.split_once('.').unwrap_or((key, ""));
        let mut hits = u.signals.imports.iter().filter(|b| b.local == head);
        let Some(b) = hits.next() else {
            return tail.is_empty().then(|| format!("{module}.{head}"));
        };
        if hits.next().is_some() {
            return None;
        }
        let depth = b.source.bytes().take_while(|c| *c == b'.').count();
        let mut path = if depth == 0 {
            b.source.clone()
        } else {
            let mut base = module.as_str();
            for _ in 0..depth {
                base = base.rsplit_once('.')?.0;
            }
            format!("{base}.{}", &b.source[depth..])
                .trim_end_matches('.')
                .to_owned()
        };
        for part in [b.imported.as_str(), tail]
            .into_iter()
            .filter(|v| !matches!(*v, "" | "*"))
        {
            path.push('.');
            path.push_str(part);
        }
        Some(path)
    }
    pub(in crate::languages::python) fn py_type(&self, i: usize, key: &str) -> Option<usize> {
        self.py_find(&self.py_path(i, key.trim_matches(['\'', '"']))?)
    }
    pub(in crate::languages::python) fn py_provider(
        &self,
        i: usize,
        b: &PythonBinding,
    ) -> Option<(usize, usize)> {
        let path = self.py_path(i, &b.factory)?;
        if self.py_find(&path).is_some() {
            return None;
        }
        let (module, name) = path.rsplit_once('.')?;
        let j = self.py_find(module)?;
        let m = one(self.units[j]
            .methods
            .iter()
            .enumerate()
            .filter(|(_, m)| m.name == name))?
        .0;
        Some((j, m))
    }
    pub(in crate::languages::python) fn py_product(
        &self,
        i: usize,
        b: &PythonBinding,
    ) -> Option<String> {
        let (j, k) = self.py_provider(i, b)?;
        let m = &self.units[j].methods[k];
        let facts = self.units[j].signals.python.as_ref()?;
        let asynchronous = facts.asynchronous.contains(&m.name);
        let generator = facts.generators.contains(&m.name);
        let mut ty = m.returns.as_deref()?.trim_matches(['\'', '"']);
        if generator {
            let deco = if asynchronous {
                "asynccontextmanager"
            } else {
                "contextmanager"
            };
            if b.kind == "depends" {
                if m.annotations.iter().any(|a| a == deco) {
                    return None;
                }
            } else if b.kind != if asynchronous { "async_with" } else { "with" }
                || !m.annotations.iter().any(|a| a == deco)
            {
                return None;
            }
            let (outer, inner) = ty.strip_suffix(']')?.split_once('[')?;
            let path = self.py_path(j, outer)?;
            let (lib, wrapper) = path.rsplit_once('.')?;
            if !matches!(lib, "typing" | "collections.abc")
                || !matches!(
                    (asynchronous, wrapper),
                    (true, "AsyncIterator" | "AsyncGenerator") | (false, "Iterator" | "Generator")
                )
            {
                return None;
            }
            ty = inner.split(',').next()?.trim();
        } else if b.kind != "depends" && b.kind != if asynchronous { "await" } else { "return" } {
            return None;
        }
        if ty.contains(['[', ']', '|', ',']) {
            return None;
        }
        self.py_path(j, ty.trim_matches(['\'', '"']))
    }
    fn py_method(&self, mut j: usize, target: &str) -> Option<(usize, usize)> {
        let mut seen = HashSet::new();
        while seen.insert(j) {
            let u = &self.units[j];
            let mut methods = u
                .methods
                .iter()
                .enumerate()
                .filter(|(_, m)| m.name == target);
            if let Some((m, _)) = methods.next() {
                return methods.next().is_none().then_some((j, m));
            }
            let [base] = u.signals.super_types.as_slice() else {
                return None;
            };
            j = self.py_type(j, base)?;
        }
        None
    }
    fn py_target(
        &self,
        i: usize,
        call: &Call,
        site: Option<(&str, usize)>,
    ) -> Option<(usize, usize)> {
        let u = &self.units[i];
        let target = call.target.as_str();
        if let Some((method, index)) = site {
            let mut bindings = u
                .signals
                .python
                .as_ref()?
                .bindings
                .iter()
                .filter(|b| b.method == method && b.site == Some(index));
            if let Some(b) = bindings.next() {
                if b.kind == "depends"
                    && !u
                        .routes
                        .iter()
                        .any(|r| r.handler == method && r.method != "SCRIPT")
                {
                    return None;
                }
                if bindings.next().is_some() {
                    return None;
                }
                if self.py_provider(i, b).is_some() {
                    return self.py_method(self.py_find(&self.py_product(i, b)?)?, target);
                }
            }
        }
        let j = match call.owner.as_deref() {
            Some("self" | "cls") => i,
            Some("super()") => {
                let [base] = u.signals.super_types.as_slice() else {
                    return None;
                };
                self.py_type(i, base)?
            }
            Some(owner) => {
                if call.receiver.as_deref() == Some("") {
                    return None;
                }
                let key = if let Some(field) = owner.strip_prefix("self.") {
                    one(u.fields.iter().filter(|f| f.name == field))?
                        .ty
                        .as_str()
                } else {
                    call.receiver.as_deref().unwrap_or(owner)
                };
                self.py_type(i, key.trim_end_matches("()"))?
            }
            None => {
                let path = self.py_path(i, target)?;
                if let Some(class) = self.py_find(&path) {
                    return self.py_method(class, "__init__");
                }
                let (module, name) = path.rsplit_once('.')?;
                return self.py_method(self.py_find(module)?, name);
            }
        };
        self.py_method(j, target)
    }
    pub(in crate::languages::python) fn python_call(
        &self,
        i: usize,
        call: &Call,
        site: Option<(&str, usize)>,
    ) -> CallResolution {
        let Some((unit, m)) = self.py_target(i, call, site) else {
            return CallResolution::Unresolved {
                reason: "no_unique_static_target",
            };
        };
        let contract = |j: usize, k: usize| {
            let u = &self.units[j];
            u.signals
                .python
                .as_ref()
                .is_some_and(|f| f.abstract_methods.contains(&u.methods[k].name))
                || u.signals.super_types.iter().any(|b| {
                    matches!(
                        self.py_path(j, b).as_deref(),
                        Some("typing.Protocol" | "typing_extensions.Protocol")
                    )
                })
        };
        if contract(unit, m) {
            let mut seen = HashSet::new();
            let mut todo = vec![unit];
            let mut candidates = vec![];
            while let Some(parent) = todo.pop() {
                if !seen.insert(parent) {
                    continue;
                }
                for &child in self.implementations.get(&parent).into_iter().flatten() {
                    todo.push(child);
                    if let Some((j, k)) = self.py_method(child, &call.target) {
                        if j == child && !contract(j, k) {
                            candidates.push((j, k));
                        }
                    }
                }
            }
            return CallResolution::Candidate {
                declared_unit: Some(unit),
                candidates,
                reason: "python_abstract_dispatch",
            };
        }
        CallResolution::Resolved {
            unit,
            method: Some(m),
        }
    }
}

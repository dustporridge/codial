use crate::analysis::resolve::*;
use crate::model::{Call, CodeUnit};
impl Resolver<'_> {
    pub(in crate::languages::typescript) fn module(
        &self,
        u: &CodeUnit,
        source: &str,
    ) -> Option<usize> {
        let source = source.split(['?', '#']).next()?;
        if let Some(name) = source.strip_prefix("$lib/") {
            let sub = format!("lib/{name}");
            return alias_roots(&u.file)
                .into_iter()
                .find_map(|root| self.lookup(u, root, &sub));
        }
        if let Some(name) = source
            .strip_prefix("@/")
            .or_else(|| source.strip_prefix("~/"))
            .or_else(|| source.strip_prefix("src/"))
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

    pub(in crate::languages::typescript) fn lookup(
        &self,
        u: &CodeUnit,
        root: &str,
        name: &str,
    ) -> Option<usize> {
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

    pub(in crate::languages::typescript) fn find_file(
        &self,
        u: &CodeUnit,
        base: &str,
    ) -> Option<usize> {
        let find = |name: &str| unique(self.files.get(&(&u.stack, name)));
        // Extensionless requests prefer the caller's host. Same-name Vue and JSX
        // pages must not turn into an ambiguous lookup just because both exist.
        if let Some(exact) = find(base) {
            return Some(exact);
        }
        for prefix in ["", "/index"] {
            let mut hits = [
                "ts", "js", "mts", "cts", "mjs", "cjs", "vue", "svelte", "tsx", "jsx",
            ]
            .iter()
            .filter_map(|ext| find(&format!("{base}{prefix}.{ext}")));
            if let Some(first) = hits.next() {
                return hits.next().is_none().then_some(first);
            }
        }
        for prefix in ["", "/index"] {
            let mut hits = [
                "", "ts", "js", "mts", "cts", "mjs", "cjs", "vue", "svelte", "tsx", "jsx",
            ]
            .iter()
            .flat_map(|ext| {
                let name = if ext.is_empty() {
                    base.to_owned()
                } else {
                    format!("{base}{prefix}.{ext}")
                };
                ["vue", "react", "svelte", "typescript"]
                    .into_iter()
                    .filter(move |h| *h != u.stack)
                    .flat_map(move |h| {
                        self.files
                            .get(&(h, name.as_str()))
                            .cloned()
                            .unwrap_or_default()
                    })
            });
            if let Some(first) = hits.next() {
                return hits.next().is_none().then_some(first);
            }
        }
        None
    }

    /// Follow `export * from` / `export { x } from` barrels to the module that
    /// actually defines `name`. Only a unique definition counts.
    pub(in crate::languages::typescript) fn reexported(
        &self,
        start: usize,
        name: &str,
    ) -> Option<(usize, usize)> {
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

    pub(in crate::languages::typescript) fn component(
        &self,
        u: &CodeUnit,
        source: &str,
        export: &str,
    ) -> Option<usize> {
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

    pub(in crate::languages::typescript) fn page(
        &self,
        u: &CodeUnit,
        route: &crate::model::Route,
    ) -> Option<usize> {
        let path = route.component.as_deref()?;
        self.component(u, path, &route.handler)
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

impl Resolver<'_> {
    pub(in crate::languages::typescript) fn module_call(
        &self,
        i: usize,
        call: &Call,
    ) -> CallResolution {
        let u = &self.units[i];
        let mut name = call.target.as_str();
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
}

use crate::model::{Call, CodeUnit};
use crate::{
    analysis::core::traits::{ActiveFrameworks, LanguageDriver},
    analysis::resolve::*,
};
use tree_sitter::{Language, Node};
pub(crate) struct Driver;
impl LanguageDriver for Driver {
    fn baseline_rules(&self) -> &'static [&'static dyn crate::analysis::classify::ClassifyRule] {
        super::rules::RULES
    }
    fn id(&self) -> &'static str {
        "typescript"
    }
    fn syntax_revision(&self) -> u16 {
        2
    }
    fn profile_key(&self, _stack: &str) -> Option<&'static str> {
        match _stack {
            "typescript" | "svelte" => Some("web"),
            "react" => Some("react-router"),
            "vue" => Some("vue3"),
            _ => None,
        }
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["typescript", "vue", "react", "svelte"]
    }
    fn manifest_names(&self) -> &'static [&'static str] {
        &["package.json"]
    }
    fn skip_file(&self, file: &str) -> bool {
        let base = file.rsplit('/').next().unwrap_or(file);
        file.ends_with(".d.ts")
            || file.ends_with(".min.js")
            || file.ends_with(".spec.ts")
            || file.ends_with(".test.ts")
            || file.ends_with(".spec.js")
            || file.ends_with(".test.js")
            || file.ends_with(".spec.tsx")
            || file.ends_with(".test.tsx")
            || file.ends_with(".mock.ts")
            || file.ends_with(".mock.js")
            || file.ends_with("-mock.ts")
            || file.ends_with("-mock.js")
            || file.ends_with(".stories.ts")
            || file.ends_with(".stories.tsx")
            || file.ends_with(".stories.js")
            || file.ends_with(".stories.jsx")
            || file.starts_with("e2e/")
            || file.contains("/e2e/")
            || file.starts_with("playwright/")
            || file.contains("/playwright/")
            || file.starts_with(".storybook/")
            || file.contains("/.storybook/")
            || file.starts_with("__mocks__/")
            || file.contains("/__mocks__/")
            || file.starts_with("tests/")
            || file.contains("/tests/")
            || file.contains("/__tests__/")
            || base == "mockServiceWorker.js"
            || base.starts_with("jest.config.")
            || base.starts_with("jest.preset.")
            || base.starts_with("vitest.config.")
            || base.starts_with("playwright.config.")
            || base.starts_with("eslint.config.")
            || base.starts_with(".eslintrc.")
            || base == "plopfile.cjs"
            || base == "plopfile.js"
    }
    fn excluded_dirs(&self) -> &'static [&'static str] {
        &["node_modules", ".next"]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["ts", "js", "mjs", "cjs", "mts", "cts", "vue", "svelte", "tsx", "jsx"]
    }
    fn stack(&self, ext: &str, known: &[String]) -> &'static str {
        match ext {
            "vue" => "vue",
            "svelte" => "svelte",
            "tsx" | "jsx" => "react",
            _ if known.iter().any(|s| s == "vue") => "vue",
            _ if known.iter().any(|s| s == "svelte") => "svelte",
            _ if known.iter().any(|s| s == "react") => "react",
            _ => "typescript",
        }
    }
    fn language(&self, ext: &str) -> &'static str {
        if matches!(ext, "js" | "jsx" | "mjs" | "cjs") {
            "javascript"
        } else {
            "typescript"
        }
    }
    fn web(&self) -> bool {
        true
    }
    fn relations(
        &self,
        r: &Resolver,
        i: usize,
        emit: &mut dyn FnMut(crate::analysis::graph::Relation),
    ) {
        super::relations::collect(r, i, emit);
    }
    fn imports(&self, r: &Resolver, i: usize, emit: &mut dyn FnMut(usize)) {
        let u = &r.units[i];
        for import in u.signals.imports.iter().chain(&u.signals.reexports) {
            if let Some(j) = r.module(u, &import.source) {
                emit(j)
            }
        }
    }
    fn chain_policy(
        &self,
        u: &CodeUnit,
        r: &crate::model::Route,
    ) -> &'static dyn crate::analysis::chains::ChainPolicy {
        // Backend routes select a single handler even in projects with a frontend.
        if r.component.is_none() && u.signals.annotations.iter().any(|a| a == "server-route") {
            return &crate::analysis::chains::Direct;
        }
        &Driver
    }
    fn link_calls(&self) -> bool {
        true
    }
    fn binding_header(&self, u: &CodeUnit, h: &mut blake3::Hasher) {
        h.update(
            &serde_json::to_vec(
                &(u.signals
                    .frontend
                    .as_ref()
                    .and_then(|f| f.default_export.as_deref())),
            )
            .expect("serializable binding header"),
        );
    }
    fn grammar(&self, ext: &str) -> (&'static str, Language) {
        if matches!(ext, "js" | "jsx" | "tsx") {
            ("tsx", tree_sitter_typescript::LANGUAGE_TSX.into())
        } else {
            ("ts", tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
        }
    }
    fn extract(
        &self,
        n: Node,
        s: &str,
        u: &mut CodeUnit,
        _: &mut Vec<CodeUnit>,
        frameworks: &ActiveFrameworks,
    ) {
        super::frontend(n, s, u);
        if frameworks.is_empty() {
            u.fields = super::typescript_fields(n, s);
            if !u.fields.is_empty() && u.methods.is_empty() {
                u.declaration_kind = "interface".into();
                u.kind = "dto".into()
            }
        }
    }
    fn resolve(
        &self,
        r: &Resolver,
        i: usize,
        c: &Call,
        _: Option<(&str, usize)>,
    ) -> CallResolution {
        r.module_call(i, c)
    }
    fn bind_declarations(
        &self,
        units: &mut [CodeUnit],
        _: &mut [crate::analysis::facts::Observations],
    ) {
        bind_openapi_routes(units);
    }
}

fn bind_openapi_routes(units: &mut [CodeUnit]) {
    let mut defs: std::collections::HashMap<(usize, String), (String, String)> =
        std::collections::HashMap::new();
    for (i, u) in units.iter().enumerate() {
        for ann in &u.signals.annotations {
            if let Some(rest) = ann.strip_prefix("openapi-route:") {
                let mut parts = rest.splitn(3, ':');
                if let (Some(name), Some(verb), Some(path)) =
                    (parts.next(), parts.next(), parts.next())
                {
                    defs.insert((i, name.to_owned()), (verb.to_owned(), path.to_owned()));
                }
            }
        }
    }
    if defs.is_empty() {
        return;
    }
    let mut updates: Vec<(usize, usize, String, String, String)> = Vec::new();
    for (i, u) in units.iter().enumerate() {
        for (ri, r) in u.routes.iter().enumerate() {
            let Some(raw_ref) = r.path.strip_prefix("/__openapi__/") else {
                continue;
            };
            let (owner, export_name) = raw_ref
                .rsplit_once('.')
                .map_or((None, raw_ref), |(o, e)| (Some(o), e));
            let local_key = owner.unwrap_or(export_name);
            let matched_imp = u.signals.imports.iter().find(|imp| imp.local == local_key);
            let resolved = matched_imp.and_then(|imp| {
                let target_name = if owner.is_some() {
                    export_name
                } else if imp.imported == "default" {
                    export_name
                } else {
                    imp.imported.as_str()
                };
                let stem = imp
                    .source
                    .rsplit('/')
                    .next()
                    .unwrap_or(&imp.source)
                    .trim_end_matches(".ts")
                    .trim_end_matches(".js");
                units.iter().enumerate().find_map(|(j, cand)| {
                    if j == i || cand.project_id != u.project_id {
                        return None;
                    }
                    let cand_stem = cand
                        .file
                        .rsplit('/')
                        .next()
                        .unwrap_or(&cand.file)
                        .rsplit_once('.')
                        .map(|v| v.0)
                        .unwrap_or(&cand.file);
                    if cand_stem == stem {
                        defs.get(&(j, target_name.to_owned())).cloned()
                    } else {
                        None
                    }
                })
            });
            let (new_verb, new_path) = resolved
                .unwrap_or_else(|| ("ANY".into(), format!("/{}", export_name.trim_start_matches('/'))));
            updates.push((i, ri, r.handler.clone(), new_verb, new_path));
        }
    }
    for (i, ri, old_handler, new_verb, new_path) in updates {
        let u = &mut units[i];
        let new_handler = if old_handler.starts_with("ANY /__openapi__/") {
            let next = format!("{new_verb} {new_path}");
            if let Some(m) = u.methods.iter_mut().find(|m| m.name == old_handler) {
                m.name = next.clone();
            }
            next
        } else {
            old_handler
        };
        if let Some(r) = u.routes.get_mut(ri) {
            r.method = new_verb;
            r.path = new_path;
            r.handler = new_handler;
        }
    }
}

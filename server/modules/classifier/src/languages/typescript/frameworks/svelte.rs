use crate::analysis::core::traits::FrameworkAnalyzer;
use crate::analysis::detect::Manifest;
use crate::model::{CodeUnit, Route};
use regex::Regex;
use std::sync::LazyLock;
use tree_sitter::{Node, Parser};

pub(crate) struct Svelte;

impl FrameworkAnalyzer for Svelte {
    fn id(&self) -> &'static str {
        "svelte"
    }
    fn language(&self) -> &'static str {
        "typescript"
    }
    fn template(&self) -> Option<&'static str> {
        Some("svelte")
    }
    fn detect(&self, m: &Manifest) -> bool {
        m.stacks.iter().any(|s| s == "svelte")
            || m.has(&["\"svelte\"", "'svelte'", "@sveltejs/kit"])
    }
    fn prepare(&self, file: &str, src: &str) -> Option<String> {
        file.ends_with(".svelte").then(|| super::vue::sfc::scripts(src))
    }
    fn enrich(&self, _: Node, _: &str, raw: &str, u: &mut CodeUnit, _: &mut Parser) {
        if u.file.ends_with(".svelte") {
            let f = u.signals.frontend.get_or_insert_with(Default::default);
            f.component = true;
            extract_svelte_template(raw, u);
            if u.kind == "support" || u.kind == "dto" {
                u.kind = "component".into();
            }
        }

        let base = u.file.rsplit('/').next().unwrap_or(&u.file);
        if base == "+layout.svelte" {
            let f = u.signals.frontend.get_or_insert_with(Default::default);
            f.component = true;
            f.outlet = true;
            return;
        }

        let Some(route_path) = sveltekit_route_path(&u.file) else {
            return;
        };

        if base == "+page.svelte" {
            let f = u.signals.frontend.get_or_insert_with(Default::default);
            f.component = true;
            if !u.signals.annotations.iter().any(|a| a == "file-route-page") {
                u.signals.annotations.push("file-route-page".into());
            }
            u.routes.push(Route {
                raw_path: None,
                method: "GET".into(),
                path: route_path,
                handler: u.symbol.clone(),
                component: None,
            });
        } else if matches!(
            base,
            "+page.server.ts"
                | "+page.server.js"
                | "+layout.server.ts"
                | "+layout.server.js"
                | "+server.ts"
                | "+server.js"
        ) {
            if !u.signals.annotations.iter().any(|a| a == "server-route") {
                u.signals.annotations.push("server-route".into());
            }
            u.routes.push(Route {
                raw_path: None,
                method: "GET".into(),
                path: route_path,
                handler: u.symbol.clone(),
                component: None,
            });
        }
    }
}

fn sveltekit_route_path(file: &str) -> Option<String> {
    let parts: Vec<&str> = file.split('/').collect();
    let idx = parts.iter().rposition(|p| *p == "routes")?;
    let segs: Vec<String> = parts[idx + 1..parts.len().saturating_sub(1)]
        .iter()
        .filter(|p| !p.starts_with('('))
        .map(|p| {
            if p.starts_with('[') && p.ends_with(']') {
                format!("{{{}}}", p.trim_matches(['[', ']']).trim_start_matches('.'))
            } else {
                (*p).to_string()
            }
        })
        .collect();
    Some(format!("/{}", segs.join("/")))
}

fn extract_svelte_template(raw: &str, u: &mut CodeUnit) {
    static OMIT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?is)<!--.*?-->|<script\b[^>]*>.*?</script\s*>|<style\b[^>]*>.*?</style\s*>")
            .unwrap()
    });
    static TAG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"<([A-Z][\w]*)\b").unwrap()
    });
    let tpl = OMIT.replace_all(raw, "");
    for cap in TAG.captures_iter(&tpl) {
        let name = &cap[1];
        if u.signals.imports.iter().any(|i| i.local == name)
            && !u.signals.rendered.iter().any(|r| r == name)
        {
            u.signals.rendered.push(name.to_owned());
        }
    }
}

//! Static catalog. TS/JS use the selected host, preserving mixed Vue/React projects.
use crate::{
    contracts::{Grammar, Profile},
    frameworks::vue,
    integrations::proxy,
    languages::{java, python, typescript},
};
use codial_domain::analysis::CodeUnit;
use tree_sitter::{Node, Parser};

fn java(root: Node, src: &str, u: &mut CodeUnit, siblings: &mut Vec<CodeUnit>) {
    java::java(
        root,
        src,
        u,
        siblings,
        crate::frameworks::spring::extract::enrich,
    )
}
fn python(root: Node, src: &str, u: &mut CodeUnit, siblings: &mut Vec<CodeUnit>) {
    use crate::integrations::python_tests;
    use crate::{
        frameworks::fastapi,
        integrations::{python_db, sqlalchemy},
    };
    const EXT: python::Extensions = python::Extensions {
        test_case: python_tests::test_case,
        marker: python_tests::marker,
        assertion: python_tests::assertion,
        fixture: ("pytest", "fixture"),
        prefixes: fastapi::prefixes,
        route: fastapi::record,
        finalize: fastapi::finalize,
        dependency: fastapi::dependency::observe,
        connections: sqlalchemy::connections,
        resources: python_db::observe,
    };
    python::python(&EXT, root, src, u, siblings)
}
fn web(root: Node, src: &str, u: &mut CodeUnit, _: &mut Vec<CodeUnit>) {
    typescript::frontend(root, src, u)
}
fn vite(root: Node, src: &str, _: &str, u: &mut CodeUnit, _: &mut Parser) {
    proxy::vite(root, src, u)
}
fn components(root: Node, src: &str, raw: &str, u: &mut CodeUnit, parser: &mut Parser) {
    vue::setup(root, src, u);
    if u.file.ends_with(".vue") {
        vue::template(raw, u, parser, root, src);
    }
}
pub(crate) static PROFILES: &[Profile] = &[
    Profile {
        stack: "java",
        prepare: None,
        extensions: &["java"],
        grammar: Grammar::Java,
        extract: java,
        enrich: &[],
        syntax_revision: 1,
        framework_revision: 1,
    },
    Profile {
        stack: "python",
        prepare: None,
        extensions: &["py"],
        grammar: Grammar::Python,
        extract: python,
        enrich: &[],
        syntax_revision: 1,
        framework_revision: 1,
    },
    Profile {
        stack: "vue",
        prepare: Some(|file, src| file.ends_with(".vue").then(|| vue::sfc::scripts(src))),
        extensions: &["vue"],
        grammar: Grammar::Typescript,
        extract: web,
        enrich: &[crate::frameworks::web::enrich, vite, components],
        syntax_revision: 1,
        framework_revision: 1,
    },
    Profile {
        stack: "react",
        prepare: None,
        extensions: &["tsx", "jsx"],
        grammar: Grammar::Tsx,
        extract: web,
        enrich: &[crate::frameworks::web::enrich, vite, components],
        syntax_revision: 1,
        framework_revision: 1,
    },
];
pub(crate) fn lookup(stack: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.stack == stack)
}
pub(crate) fn stack(ext: &str, react: bool) -> Option<&'static str> {
    if matches!(ext, "ts" | "js") {
        return Some(if react { "react" } else { "vue" });
    }
    PROFILES
        .iter()
        .find(|p| p.extensions.contains(&ext))
        .map(|p| p.stack)
}
pub fn supported(stack: &str) -> bool {
    lookup(stack).is_some()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extensions_are_unambiguous() {
        let mut seen = std::collections::HashSet::new();
        for p in PROFILES {
            for &ext in p.extensions {
                assert!(seen.insert(ext));
                assert_eq!(stack(ext, false), Some(p.stack));
            }
        }
        assert_eq!(stack("ts", true), Some("react"));
        assert_eq!(stack("ts", false), Some("vue"));
    }
}

use crate::{contracts::ProjectPass, graph};
static PASSES: &[ProjectPass] = &[
    ProjectPass {
        stacks: &["python"],
        prepare: Some(crate::frameworks::fastapi::resolve_routes),
        bind: None,
        infer: |g, a| graph::python::classify(g, &mut a.units, &mut a.links),
    },
    ProjectPass {
        stacks: &["java"],
        prepare: Some(graph::spring::bind_generic_crud),
        bind: Some(graph::spring::bind_java_relations),
        infer: |g, a| g.classify_functions(&mut a.units),
    },
    ProjectPass {
        stacks: &["vue", "react"],
        prepare: None,
        bind: None,
        infer: |g, a| graph::frontend::classify(g, &mut a.units),
    },
];
pub(crate) fn passes(units: &[CodeUnit]) -> Vec<&'static ProjectPass> {
    PASSES
        .iter()
        .filter(|p| units.iter().any(|u| p.stacks.contains(&u.stack.as_str())))
        .collect()
}

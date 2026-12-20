//! Built-in parsers and enrichers; no dynamic loading or process dependency.
use codial_domain::analysis::CodeUnit;
use tree_sitter::{Node, Parser};
pub(crate) type Extractor = fn(Node<'_>, &str, &mut CodeUnit, &mut Vec<CodeUnit>);
pub(crate) type Enricher = fn(Node<'_>, &str, &str, &mut CodeUnit, &mut Parser);
pub(crate) struct Profile {
    pub stack: &'static str,
    pub extensions: &'static [&'static str],
    pub grammar: Grammar,
    pub prepare: Option<fn(&str, &str) -> Option<String>>,
    pub extract: Extractor,
    pub enrich: &'static [Enricher],
    pub syntax_revision: u16,
    pub framework_revision: u16,
}
#[derive(Clone, Copy)]
pub(crate) enum Grammar {
    Java,
    Python,
    Typescript,
    Tsx,
}

/// Stages are ordered; review projection bypasses all inference callbacks.
pub(crate) struct ProjectPass {
    pub stacks: &'static [&'static str],
    pub prepare: Option<fn(&mut [CodeUnit])>,
    pub bind: Option<fn(&mut [CodeUnit])>,
    pub infer: fn(&crate::graph::Graph, &mut codial_domain::analysis::Analysis),
}

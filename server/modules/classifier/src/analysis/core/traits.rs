//! Static extension boundary. All hooks run in-process; only registered languages own grammars.
use crate::model::{Analysis, Call, CodeUnit};
use crate::{
    analysis::classify::ClassifyRule,
    analysis::core::detect::Manifest,
    analysis::graph::Graph,
    analysis::resolve::{unique, CallResolution, MethodMatch, Resolver},
};
use std::{any::Any, path::Path};
use tree_sitter::{Language, Node, Parser};
pub(crate) type ActiveFrameworks = Vec<&'static dyn FrameworkAnalyzer>;
pub(crate) trait LanguageDriver: Sync {
    fn id(&self) -> &'static str;
    fn emits_unit(&self, _unit: &CodeUnit) -> bool {
        true
    }
    fn bind_declarations(
        &self,
        _units: &mut [CodeUnit],
        _obs: &mut [crate::analysis::facts::Observations],
    ) {
    }
    fn skip_file(&self, _file: &str) -> bool {
        false
    }
    fn excluded_dirs(&self) -> &'static [&'static str] {
        &[]
    }
    /// Bump when symbol binding changes without altering extracted declarations.
    fn binding_revision(&self) -> u16 {
        1
    }
    fn extensions(&self) -> &'static [&'static str];
    fn profile_key(&self, _stack: &str) -> Option<&'static str> {
        None
    }
    fn hosts(&self) -> &'static [&'static str];
    fn stack(&self, _ext: &str, _known: &[String]) -> &'static str {
        self.id()
    }
    fn language(&self, _ext: &str) -> &'static str {
        self.id()
    }
    fn module_name(&self, stem: &str) -> String {
        stem.into()
    }
    fn declaration(&self) -> &'static str {
        "class"
    }
    fn grammar(&self, ext: &str) -> (&'static str, Language);
    fn binding_header(&self, _u: &CodeUnit, _hash: &mut blake3::Hasher) {}
    fn relations(
        &self,
        r: &Resolver,
        i: usize,
        emit: &mut dyn FnMut(crate::analysis::graph::Relation),
    ) {
        let u = &r.units[i];
        for sym in &u.referenced_symbols {
            if let Some(j) = r.symbol(u, sym) {
                emit(crate::analysis::graph::Relation::Symbol(j));
            }
        }
    }
    fn imports(&self, _r: &Resolver, _i: usize, _emit: &mut dyn FnMut(usize)) {}
    fn chain_policy(
        &self,
        _unit: &CodeUnit,
        _route: &crate::model::Route,
    ) -> &'static dyn crate::analysis::chains::ChainPolicy {
        &crate::analysis::chains::Direct
    }
    fn link_calls(&self) -> bool {
        false
    }
    fn manifest_hint(&self, _line: &str) -> bool {
        false
    }
    fn manifest_names(&self) -> &'static [&'static str] {
        &[]
    }
    fn syntax_revision(&self) -> u16 {
        1
    }
    fn web(&self) -> bool {
        false
    }
    fn strict_exit_scope(&self) -> bool {
        false
    }
    fn overloaded(&self) -> bool {
        false
    }
    fn extract(
        &self,
        root: Node,
        src: &str,
        u: &mut CodeUnit,
        others: &mut Vec<CodeUnit>,
        frameworks: &ActiveFrameworks,
    );
    fn index(&self, _r: &mut Resolver, _i: usize) {}
    fn symbol(&self, r: &Resolver, u: &CodeUnit, name: &str) -> Option<usize> {
        unique(r.symbols.get(&(&u.stack, name)))
    }
    fn contract(&self, _r: &Resolver, _u: &CodeUnit, _name: &str) -> Option<usize> {
        None
    }
    fn local_first(&self) -> bool {
        true
    }
    fn resolve(
        &self,
        r: &Resolver,
        i: usize,
        call: &Call,
        site: Option<(&str, usize)>,
    ) -> CallResolution;
    fn overload(&self, _u: &CodeUnit, _c: &Call, ms: Vec<usize>) -> MethodMatch {
        MethodMatch::Ambiguous(ms)
    }
    fn reset_projection(&self, _u: &mut CodeUnit) {}
    fn observe(&self, _c: &crate::analysis::classify::rule::Context) -> Option<String> {
        None
    }
    fn project(
        &self,
        _u: &mut CodeUnit,
        _winner: Option<&str>,
        _obs: &crate::analysis::facts::Observations,
    ) {
    }
    fn baseline_rules(&self) -> &'static [&'static dyn ClassifyRule] {
        &[]
    }
}
pub(crate) trait ProjectInputs {
    fn observe(&mut self, root: &Path, path: &Path) -> anyhow::Result<()>;
    fn bind(self: Box<Self>, units: &mut [CodeUnit]);
}
/// File hooks run before caching. restore/prepare_project/bind_project operate on
/// fresh working copies before graph resolution. derive observes that graph and
/// supplies classification evidence. Review may restore links only for frameworks
/// present in this snapshot, never rerun extraction or role inference.
pub(crate) trait FrameworkAnalyzer: Sync {
    fn id(&self) -> &'static str;
    fn language(&self) -> &'static str;
    fn revision(&self) -> u16 {
        1
    }
    fn signature_inputs(&self, _unit: &CodeUnit, _digest: &mut blake3::Hasher) {}
    /// Metadata-only match used by the file watcher before reading project inputs.
    fn watches(&self, _root: &Path, _path: &Path) -> bool {
        false
    }
    fn detect_file(&self, _path: &Path) -> bool {
        false
    }
    fn common(&self) -> bool {
        false
    }
    fn detect(&self, m: &Manifest) -> bool;
    fn template(&self) -> Option<&'static str> {
        None
    }
    fn prepare(&self, _file: &str, _src: &str) -> Option<String> {
        None
    }
    fn inputs(&self) -> Option<Box<dyn ProjectInputs>> {
        None
    }
    fn configure(&self, _hooks: &mut dyn Any) {}
    fn declaration(&self, _n: Node, _src: &str, _u: &mut CodeUnit) {}
    fn enrich(&self, _n: Node, _src: &str, _raw: &str, _u: &mut CodeUnit, _parser: &mut Parser) {}
    fn restore(&self, _u: &mut CodeUnit) {}
    fn project(&self, _u: &mut CodeUnit, _winner: Option<&str>) {}
    fn prepare_project(&self, _units: &mut [CodeUnit]) {}
    fn restore_links(&self, _units: &[CodeUnit], _links: &mut Vec<crate::model::Link>) {}
    fn bind_project(&self, _units: &mut [CodeUnit]) {}
    fn derive(
        &self,
        _graph: &Graph,
        _a: &mut Analysis,
        _obs: &mut [crate::analysis::facts::Observations],
    ) {
    }
    fn rules(&self) -> &'static [&'static dyn ClassifyRule] {
        &[]
    }
}

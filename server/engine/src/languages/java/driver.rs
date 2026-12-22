use crate::{
    core::traits::{LanguageDriver, Plugins},
    resolve::*,
};
use codial_domain::analysis::{Call, CodeUnit};
use tree_sitter::{Language, Node};
pub(crate) struct Driver;
impl LanguageDriver for Driver {
    fn baseline_rules(&self) -> &'static [&'static dyn crate::classify::ClassifyRule] {
        super::rules::RULES
    }
    fn id(&self) -> &'static str {
        "java"
    }
    fn manifest_names(&self) -> &'static [&'static str] {
        &["pom.xml", "build.gradle", "build.gradle.kts"]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["java"]
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["java"]
    }
    fn grammar(&self, _: &str) -> (&'static str, Language) {
        ("java", tree_sitter_java::LANGUAGE.into())
    }
    fn strict_exit_scope(&self) -> bool {
        true
    }
    fn overloaded(&self) -> bool {
        true
    }
    fn extract(
        &self,
        n: Node,
        s: &str,
        u: &mut CodeUnit,
        others: &mut Vec<CodeUnit>,
        plugins: &Plugins,
    ) {
        super::java(n, s, u, others, |decl, src, unit| {
            for p in plugins {
                p.declaration(decl, src, unit)
            }
        })
    }
    fn index(&self, r: &mut Resolver, i: usize) {
        let u = &r.units[i];
        if u.signals.interface {
            return;
        }
        for ty in &u.signals.super_types {
            if let Some(parent) = r.java_type(u, ty) {
                if r.units[parent].signals.interface {
                    r.implementations.entry(parent).or_default().push(i);
                }
            }
        }
    }
    fn symbol(&self, r: &Resolver, u: &CodeUnit, name: &str) -> Option<usize> {
        let ty = r.java_type(u, name)?;
        Some(r.java_impl(ty).unwrap_or(ty))
    }
    fn contract(&self, r: &Resolver, u: &CodeUnit, name: &str) -> Option<usize> {
        r.java_type(u, name)
    }
    fn resolve(
        &self,
        r: &Resolver,
        i: usize,
        c: &Call,
        _: Option<(&str, usize)>,
    ) -> CallResolution {
        r.receiver_call(i, c)
    }
    fn overload(&self, u: &CodeUnit, c: &Call, ms: Vec<usize>) -> MethodMatch {
        super::resolution::overload(u, c, ms)
    }
    fn project(&self, u: &mut CodeUnit, _winner: Option<&str>, obs: &crate::facts::Observations) {
        u.signals.function_method = obs.method.clone();
    }
    fn reset_projection(&self, u: &mut CodeUnit) {
        u.id = format!("{}:java:{}", u.project_id.0, u.fqn);
        u.signals.function_method = None;
    }
}

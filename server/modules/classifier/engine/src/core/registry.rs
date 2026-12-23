//! Single composition root. Registration order is deterministic, never a voting tiebreaker.
use super::traits::*;
use crate::{
    frameworks::{java, python, web},
    languages as lang,
};
pub(crate) static LANGUAGES: &[&dyn LanguageDriver] = &[
    &lang::java::Driver,
    &lang::python::Driver,
    &lang::typescript::Driver,
];
pub(crate) static FRAMEWORKS: &[&dyn FrameworkPlugin] = &[
    &java::mybatis::MyBatis,
    &java::spring::Spring,
    &python::fastapi::FastApi,
    &python::sqlalchemy::SqlAlchemy,
    &python::pydantic::Pydantic,
    &python::pytest::Pytest,
    &python::Resources,
    &web::Web,
    &web::react::React,
    &web::vite::Vite,
    &web::vue::Vue,
];
pub(crate) fn language(stack: &str) -> Option<&'static dyn LanguageDriver> {
    LANGUAGES
        .iter()
        .copied()
        .find(|d| d.hosts().contains(&stack))
}
pub(crate) fn by_ext(ext: &str) -> Option<&'static dyn LanguageDriver> {
    LANGUAGES
        .iter()
        .copied()
        .find(|d| d.extensions().contains(&ext))
}
pub fn supports_plugin(id: &str) -> bool {
    FRAMEWORKS.iter().any(|p| p.id() == id && !p.common())
}
pub fn supported(stack: &str) -> bool {
    language(stack).is_some()
}
pub fn family(stack: &str) -> &str {
    language(stack).map_or(stack, |d| d.id())
}
pub fn is_web(stack: &str) -> bool {
    language(stack).is_some_and(|d| d.web())
}
pub(crate) fn template_host(stack: &str) -> bool {
    FRAMEWORKS.iter().any(|p| p.template() == Some(stack))
}
pub(crate) fn overloaded(stack: &str) -> bool {
    language(stack).is_some_and(|d| d.overloaded())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unique_registration() {
        let mut exts = std::collections::HashSet::new();
        let mut ids = std::collections::HashSet::new();
        let mut rule_ids = std::collections::HashSet::new();
        for rule in crate::classify::common::RULES {
            assert!(rule_ids.insert(rule.id()));
        }
        for d in LANGUAGES {
            for rule in d.baseline_rules() {
                assert!(rule_ids.insert(rule.id()), "duplicate rule {}", rule.id());
            }
            assert!(ids.insert(d.id()));
            for e in d.extensions() {
                assert!(exts.insert(e));
            }
        }
        for p in FRAMEWORKS {
            assert!(ids.insert(p.id()));
            for rule in p.rules() {
                assert!(rule_ids.insert(rule.id()), "duplicate rule {}", rule.id());
            }
            assert!(language(p.language()).is_some());
        }
    }
}

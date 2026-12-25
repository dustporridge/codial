//! Single composition root. Registration order is deterministic, never a voting tiebreaker.
use super::traits::*;
use crate::languages::BUILTINS;
use std::sync::LazyLock;

pub(crate) static LANGUAGES: LazyLock<Vec<&dyn LanguageDriver>> =
    LazyLock::new(|| BUILTINS.iter().map(|family| family.driver).collect());
pub(crate) static FRAMEWORKS: LazyLock<ActiveFrameworks> = LazyLock::new(|| {
    BUILTINS
        .iter()
        .flat_map(|family| family.frameworks.iter().copied())
        .collect()
});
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
pub fn supports_framework(id: &str) -> bool {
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
pub(crate) fn watches(root: &std::path::Path, path: &std::path::Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if let Some(driver) = path.extension().and_then(|s| s.to_str()).and_then(by_ext) {
        return !driver.skip_file(name);
    }
    LANGUAGES.iter().any(|d| d.manifest_names().contains(&name))
        || FRAMEWORKS.iter().any(|f| f.watches(root, path))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unique_registration() {
        let mut hosts = std::collections::HashSet::new();
        for family in BUILTINS {
            for host in family.driver.hosts() {
                assert!(hosts.insert(host), "duplicate stack {host}");
            }
            for analyzer in family.frameworks {
                assert_eq!(
                    family.driver.id(),
                    analyzer.language(),
                    "misplaced framework {}",
                    analyzer.id()
                );
            }
        }
        let mut exts = std::collections::HashSet::new();
        let mut ids = std::collections::HashSet::new();
        let mut rule_ids = std::collections::HashSet::new();
        for rule in crate::analysis::classify::common::RULES {
            assert!(rule_ids.insert(rule.id()));
        }
        for d in LANGUAGES.iter() {
            for rule in d.baseline_rules() {
                assert!(rule_ids.insert(rule.id()), "duplicate rule {}", rule.id());
            }
            assert!(ids.insert(d.id()));
            for e in d.extensions() {
                assert!(exts.insert(e));
            }
        }
        for p in FRAMEWORKS.iter() {
            assert!(ids.insert(p.id()));
            for rule in p.rules() {
                assert!(rule_ids.insert(rule.id()), "duplicate rule {}", rule.id());
            }
            assert!(language(p.language()).is_some());
        }
    }
}

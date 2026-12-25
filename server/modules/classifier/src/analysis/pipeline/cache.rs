//! Syntax and activated framework revisions are independent of classification.
use crate::{analysis::core::traits::ActiveFrameworks, analysis::registry};
pub const PARSER_VERSION: &str = "v23";
pub(super) fn prefix(stack: &str, enhanced: bool, active: &ActiveFrameworks) -> String {
    let syntax = registry::language(stack).map_or(0, |d| d.syntax_revision());
    let mut frameworks = active
        .iter()
        .map(|p| format!("{}@{}", p.id(), p.revision()))
        .collect::<Vec<_>>();
    frameworks.sort_unstable();
    format!(
        "{PARSER_VERSION}:{enhanced}:{syntax}:{}:",
        frameworks.join(",")
    )
}
pub(super) fn source_key(prefix: &str, src: &str) -> String {
    format!("{prefix}{}", blake3::hash(src.as_bytes()).to_hex())
}
#[cfg(test)]
fn key(stack: &str, enhanced: bool, active: &ActiveFrameworks, src: &str) -> String {
    source_key(&prefix(stack, enhanced, active), src)
}
/// Read the recorded activation set, never enable extra plugins during review.
pub(super) fn activated(unit: &crate::model::CodeUnit, id: &str, language: &str) -> bool {
    registry::family(&unit.stack) == language
        && unit.source_hash.split(':').nth(3).is_some_and(|ids| {
            ids.split(',')
                .any(|tag| tag.split_once('@').is_some_and(|(name, _)| name == id))
        })
}

pub fn current(stack: &str, hash: &str) -> bool {
    let mut parts = hash.split(':');
    if parts.next() != Some(PARSER_VERSION) {
        return false;
    }
    let Some(mode) = parts.next().and_then(|s| s.parse::<bool>().ok()) else {
        return false;
    };
    let Some(language) = registry::language(stack) else {
        return false;
    };
    if parts.next() != Some(language.syntax_revision().to_string().as_str()) {
        return false;
    }
    let Some(ids) = parts.next() else {
        return false;
    };
    let active = registry::FRAMEWORKS
        .iter()
        .copied()
        .filter(|p| {
            mode && p.language() == language.id()
                && ids
                    .split(',')
                    .any(|v| v.split_once('@').is_some_and(|(id, _)| id == p.id()))
        })
        .collect();
    hash.strip_prefix(&prefix(stack, mode, &active))
        .is_some_and(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revisions_are_scoped_and_order_is_irrelevant() {
        let mut set: ActiveFrameworks = registry::FRAMEWORKS
            .iter()
            .copied()
            .filter(|p| p.language() == "python")
            .collect();
        let hash = key("python", true, &set, "src");
        set.reverse();
        assert_eq!(hash, key("python", true, &set, "src"));
        assert!(current("python", &hash));
        assert!(!current("java", &hash));
        assert!(!current("python", &hash.replacen('@', "@999", 1)));
        assert!(!current("python", &hash.replacen("true", "false", 1)));
        assert!(!current("python", &hash[..hash.len() - 1]));
        assert!(current("python", &key("python", false, &vec![], "src")));
    }
}

//! File syntax and extraction revisions are independent of graph-only changes.
use crate::registry;
pub const PARSER_VERSION: &str = "v22";
fn prefix(stack: &str, enhanced: bool) -> String {
    let Some(p) = registry::lookup(stack) else {
        return format!("{PARSER_VERSION}:{enhanced}:");
    };
    revision_prefix(enhanced, p.syntax_revision, p.framework_revision)
}
fn revision_prefix(enhanced: bool, syntax: u16, framework: u16) -> String {
    let framework = if enhanced { framework } else { 1 };
    // Preserve prior fingerprints until this stack actually changes.
    if syntax == 1 && framework == 1 {
        return format!("{PARSER_VERSION}:{enhanced}:");
    }
    format!("{PARSER_VERSION}:{enhanced}:r{syntax}.{framework}:")
}
pub(crate) fn key(stack: &str, enhanced: bool, src: &str) -> String {
    format!(
        "{}{}",
        prefix(stack, enhanced),
        blake3::hash(src.as_bytes()).to_hex()
    )
}
pub fn current(stack: &str, hash: &str) -> bool {
    let Some((schema, rest)) = hash.split_once(':') else {
        return false;
    };
    if schema != PARSER_VERSION {
        return false;
    }
    let enhanced = rest.starts_with("true:");
    let Some(suffix) = hash.strip_prefix(&prefix(stack, enhanced)) else {
        return false;
    };
    !suffix.contains(':')
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_revisions() {
        assert_eq!(revision_prefix(false, 1, 2), revision_prefix(false, 1, 1));
        assert_ne!(revision_prefix(true, 1, 2), revision_prefix(true, 1, 1));
        assert_ne!(revision_prefix(false, 2, 1), revision_prefix(false, 1, 1));
        assert!(current("python", &key("python", true, "pass")));
        assert!(!current("python", "v21:true:r1.2:old"));
    }
}

pub(crate) struct React;
impl crate::core::traits::FrameworkPlugin for React {
    fn id(&self) -> &'static str {
        "react"
    }
    fn language(&self) -> &'static str {
        "typescript"
    }
    fn detect(&self, m: &crate::detect::Manifest) -> bool {
        m.stacks.iter().any(|s| s == "react") || m.has(&["\"react\"", "'react'", "react-router"])
    }
    fn enrich(
        &self,
        n: tree_sitter::Node,
        s: &str,
        _: &str,
        u: &mut codial_domain::analysis::CodeUnit,
        _: &mut tree_sitter::Parser,
    ) {
        if u.stack == "react" {
            super::frontend::jsx_routes(n, s, u)
        }
    }
}

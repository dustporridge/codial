//! Local proxy evidence only. Never execute project configuration or read process secrets.
use crate::analysis::syntax::{children, field, literal, nodes, text};
use crate::model::CodeUnit;
use tree_sitter::Node;

fn prop<'a>(obj: Node<'a>, key: &str, src: &str) -> Option<Node<'a>> {
    children(obj)
        .into_iter()
        .find(|n| n.kind() == "pair" && literal(field(*n, "key", src)) == key)?
        .child_by_field_name("value")
}

fn loopback(value: Node<'_>, src: &str) -> Option<u16> {
    let target = if value.kind() == "binary_expression"
        && matches!(field(value, "operator", src), "||" | "??")
    {
        value.child_by_field_name("right")?
    } else {
        value
    };
    if target.kind() != "string" {
        return None;
    }
    let endpoint = literal(text(target, src))
        .strip_prefix("http://")?
        .trim_end_matches('/');
    let (host, port) = endpoint.rsplit_once(':')?;
    if !matches!(host, "localhost" | "127.0.0.1" | "[::1]") {
        return None;
    }
    port.parse().ok().filter(|&p| p != 0)
}

pub(crate) fn vite(root: Node<'_>, src: &str, u: &mut CodeUnit) {
    if !u
        .file
        .rsplit('/')
        .next()
        .is_some_and(|f| f.starts_with("vite.config."))
    {
        return;
    }
    for obj in nodes(root).filter(|n| n.kind() == "object") {
        let Some(proxy) = prop(obj, "server", src).and_then(|s| prop(s, "proxy", src)) else {
            continue;
        };
        for pair in children(proxy).into_iter().filter(|n| n.kind() == "pair") {
            let key = literal(field(pair, "key", src));
            let Some(opts) = pair.child_by_field_name("value") else {
                continue;
            };
            if !key.starts_with('/')
                || children(opts).iter().any(|n| {
                    matches!(
                        literal(field(*n, "key", src)),
                        "rewrite" | "configure" | "router"
                    ) || n.kind() == "spread_element"
                })
            {
                continue;
            }
            if let Some(port) = loopback(prop(opts, "target", src).unwrap_or(opts), src) {
                u.signals.proxy_ports.insert(key.into(), port);
            }
        }
    }
}

pub(crate) struct Vite;
impl crate::analysis::core::traits::FrameworkAnalyzer for Vite {
    fn id(&self) -> &'static str {
        "vite"
    }
    fn language(&self) -> &'static str {
        "typescript"
    }
    fn detect_file(&self, path: &std::path::Path) -> bool {
        path.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("vite.config."))
    }
    fn detect(&self, m: &crate::analysis::detect::Manifest) -> bool {
        m.has(&["vite"])
    }
    fn enrich(
        &self,
        n: tree_sitter::Node,
        s: &str,
        _: &str,
        u: &mut crate::model::CodeUnit,
        _: &mut tree_sitter::Parser,
    ) {
        vite(n, s, u)
    }
}

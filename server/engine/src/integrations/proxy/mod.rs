//! Local proxy evidence only. Never execute project configuration or read process secrets.
use crate::syntax::{children, field, literal, nodes, text};
use codial_domain::analysis::CodeUnit;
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

/// Recognize only the root server.port scalar and its literal environment fallback.
pub(crate) fn spring_port(src: &str) -> Option<u16> {
    let mut server = false;
    let mut depth = None;
    let mut port = None;
    for line in src.lines() {
        let line = line.split('#').next()?.trim_end();
        if line.is_empty() {
            continue;
        }
        if line == "---" {
            return None;
        }
        if !line.starts_with(' ') {
            server = line == "server:";
            depth = None;
        }
        let indent = line.len() - line.trim_start().len();
        let value = if server && indent > 0 && *depth.get_or_insert(indent) == indent {
            line.trim_start().strip_prefix("port:")
        } else {
            line.strip_prefix("server.port=")
                .or_else(|| line.strip_prefix("server.port:"))
        };
        if let Some(value) = value {
            if port.is_some() {
                return None;
            }
            let value = value.trim().trim_matches(['\'', '"']);
            let number =
                if let Some(expr) = value.strip_prefix("${").and_then(|v| v.strip_suffix('}')) {
                    expr.split_once(':')?.1
                } else {
                    value
                };
            port = Some(number.parse::<u16>().ok()?);
        }
    }
    port.filter(|&p| p != 0)
}

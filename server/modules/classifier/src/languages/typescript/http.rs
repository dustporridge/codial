use crate::analysis::syntax::{children, field, literal, text};
use crate::languages::typescript::constant;
use crate::model::HttpRequest;
use tree_sitter::Node;
pub(crate) fn http_request(n: Node<'_>, callee: &str, source: &str) -> Option<HttpRequest> {
    let mut verb = match callee.split_once('.') {
        Some((_, action)) => action.to_uppercase(),
        None if matches!(callee, "fetch" | "axios" | "useFetch") => "GET".to_string(),
        _ => return None,
    };
    let mut path: Option<String> = None;
    let mut from_obj_url = false;
    let url = |value: Node<'_>| {
        let raw = literal(text(value, source));
        // `${PREFIX}/orders` with a file-level `const PREFIX = '/api'`.
        if let Some(rest) = raw.strip_prefix("${") {
            if let Some((name, tail)) = rest.split_once('}') {
                if let Some(prefix) = constant(n, name.trim(), source) {
                    return format!("{prefix}{tail}");
                }
            }
        }
        raw.to_string()
    };
    let extract_url = |node: Node<'_>| -> Option<String> {
        match node.kind() {
            "string" | "template_string" => Some(url(node)),
            "binary_expression" if text(node, source).contains('+') => {
                let mut parts = Vec::new();
                fn collect<'a>(n: Node<'a>, src: &'a str, out: &mut Vec<String>) {
                    if n.kind() == "binary_expression" {
                        if let Some(l) = n.child_by_field_name("left") {
                            collect(l, src, out);
                        }
                        if let Some(r) = n.child_by_field_name("right") {
                            collect(r, src, out);
                        }
                    } else if matches!(n.kind(), "string" | "template_string") {
                        out.push(literal(text(n, src)).to_owned());
                    } else if n.kind() == "identifier" {
                        if let Some(prefix) = constant(n, text(n, src), src) {
                            out.push(prefix.to_owned());
                        } else {
                            out.push("{param}".to_owned());
                        }
                    } else {
                        out.push("{param}".to_owned());
                    }
                }
                collect(node, source, &mut parts);
                let joined = parts.concat();
                (!joined.is_empty()).then_some(joined)
            }
            _ => None,
        }
    };
    let args = n.child_by_field_name("arguments")?;
    for arg in children(args) {
        match arg.kind() {
            "string" | "template_string" | "binary_expression" if path.is_none() => {
                path = extract_url(arg);
            }
            "object" => {
                for pair in children(arg).into_iter().filter(|p| p.kind() == "pair") {
                    let value = pair.child_by_field_name("value")?;
                    match literal(field(pair, "key", source)) {
                        "url" => {
                            if let Some(u) = extract_url(value) {
                                path = Some(u);
                                from_obj_url = true;
                            }
                        }
                        "method" if matches!(value.kind(), "string" | "template_string") => {
                            verb = literal(text(value, source)).to_uppercase();
                        }
                        _ => (),
                    }
                }
            }
            _ => (),
        }
    }
    let mut path = path?;
    if from_obj_url
        && !path.is_empty()
        && !path.starts_with('/')
        && !path.starts_with("https://")
        && !path.starts_with("http://")
        && !path.chars().any(char::is_whitespace)
    {
        path = format!("/{path}");
    }
    if !(path.starts_with('/') || path.starts_with("https://") || path.starts_with("http://"))
        || !matches!(
            verb.as_str(),
            "GET" | "POST" | "DELETE" | "PATCH" | "PUT" | "HEAD" | "OPTIONS"
        )
    {
        return None;
    }
    Some(HttpRequest { method: verb, path })
}

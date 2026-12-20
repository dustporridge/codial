//! Recognize a returned decorator which stores an instance of its class parameter.
//! This proves a registration pattern only, never a runtime dispatch.
use super::*;
pub(super) fn factory<'a>(outer: Node, src: &'a str) -> Option<&'a str> {
    let body = outer.child_by_field_name("body")?;
    let last = children(body)
        .into_iter()
        .rev()
        .find(|n| n.kind() != "comment")?;
    if last.kind() != "return_statement" {
        return None;
    }
    let returned = text(last.named_child(0)?, src);
    let inner = children(body)
        .into_iter()
        .find(|n| n.kind() == "function_definition" && field(*n, "name", src) == returned)?;
    let param = inner.child_by_field_name("parameters")?.named_child(0)?;
    if param.kind() != "identifier" {
        return None;
    }
    let mut instances = std::collections::HashSet::new();
    let mut locals = std::collections::HashSet::new();
    for a in assignments(inner.child_by_field_name("body")?) {
        let lhs = a.child_by_field_name("left")?;
        let rhs = a.child_by_field_name("right")?;
        if lhs.kind() == "identifier" {
            let key = text(lhs, src);
            locals.insert(key);
            instances.remove(key);
            if rhs.kind() == "call" && field(rhs, "function", src) == text(param, src) {
                instances.insert(key);
            }
        } else if lhs.kind() == "subscript" && instances.contains(text(rhs, src)) {
            let registry = lhs.child_by_field_name("value")?;
            if registry.kind() == "identifier" && !locals.contains(text(registry, src)) {
                return Some(text(registry, src));
            }
        }
    }
    None
}

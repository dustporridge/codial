//! Standard-library I/O. A typed send is evidence even when the URL is dynamic.
use super::contracts::known;
use crate::{
    analysis::{classify::rule::Context, exits::point},
    model::*,
};
use std::collections::HashSet;

pub(super) fn extract(u: &mut CodeUnit) {
    for m in &u.methods {
        let mut opened = HashSet::new();
        for call in &m.calls {
            let Some(receiver) = call.receiver.as_deref() else {
                continue;
            };
            let is = |ty| known(&u.signals.imports, receiver, ty);
            let via = match call.target.as_str() {
                "send" | "sendAsync" if is("java.net.http.HttpClient") => {
                    "java.net.http.HttpClient"
                }
                "connect" | "getResponseCode" | "getInputStream" | "getErrorStream"
                | "getOutputStream"
                    if (is("java.net.HttpURLConnection")
                        || is("javax.net.ssl.HttpsURLConnection"))
                        && opened.insert(&call.owner) =>
                {
                    "java.net.HttpURLConnection"
                }
                _ => continue,
            };
            u.exit_points.push(point(
                ExitKind::Http,
                via,
                m.key(),
                "ANY",
                None,
                call.line.unwrap_or_default(),
            ));
        }
    }
}

/// All public operations must reach this resource via confirmed local calls.
/// A single mixed business method or an injection alone is insufficient.
pub(super) fn adapter(c: &Context, kind: ExitKind) -> bool {
    let u = c.unit();
    if !u.routes.is_empty()
        || u.signals.scope.is_some()
        || u.exit_points.is_empty()
        || u.exit_points.iter().any(|p| p.kind != kind)
    {
        return false;
    }
    let direct: HashSet<_> = u
        .exit_points
        .iter()
        .filter_map(|p| p.method.as_deref())
        .collect();
    let mut public = 0;
    for (m, method) in u.methods.iter().enumerate() {
        if method.visibility != "public" || method.name == u.symbol {
            continue;
        }
        public += 1;
        let mut stack = vec![m];
        let mut seen = HashSet::new();
        let mut reached = false;
        while let Some(i) = stack.pop() {
            if !seen.insert(i) {
                continue;
            }
            if direct.contains(u.methods[i].key()) {
                reached = true;
                break;
            }
            for &(target, member) in c
                .facts
                .graph
                .edges
                .get(&(c.index, Some(i)))
                .into_iter()
                .flatten()
            {
                if target == c.index {
                    stack.extend(member);
                }
            }
        }
        if !reached {
            return false;
        }
    }
    public > 0
}

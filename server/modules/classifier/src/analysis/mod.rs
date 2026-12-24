//! Static analysis, independent of workspace persistence and business planning.
pub(crate) mod chains;
pub(crate) mod classify;
pub(crate) mod core;
pub(crate) mod facts;
pub(crate) mod graph;
mod pipeline;
pub mod responsibility;
pub(crate) mod shared;
pub use core::{detect, registry};
pub(crate) use graph::resolve;
pub use pipeline::scan;
pub(crate) use shared::{exits, sql, syntax};

/// Compare only literal URL segments. Route variables can have different names.
pub fn http_key(method: &str, path: &str) -> String {
    let path = path.split(['?', '#']).next().unwrap_or("");
    let parts = path
        .split('/')
        .filter(|v| !v.is_empty())
        .map(|part| {
            if part.starts_with(':') || part.starts_with('{') || part.starts_with("${") {
                "{}"
            } else {
                part
            }
        })
        .collect::<Vec<_>>();
    format!("{} /{}", method.to_uppercase(), parts.join("/"))
}

mod classify;
mod core;
mod facts;
mod frameworks;
mod graph;
mod languages;
pub mod model;
mod pipeline;
pub mod responsibility;
mod shared;
pub use crate::core::{detect, registry};
use graph::{exits, resolve};
pub use pipeline::scan;
use shared::{sql, syntax};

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

mod contracts;
mod exits;
mod frameworks;
mod graph;
mod integrations;
mod languages;
mod pipeline;
pub mod registry;
mod resolve;
pub mod scan;
use integrations::sql;
mod syntax;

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

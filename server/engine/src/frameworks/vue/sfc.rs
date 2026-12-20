use regex::Regex;
use std::sync::LazyLock;
pub(crate) fn scripts(src: &str) -> String {
    static SCRIPTS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?is)<!--.*?-->|<script\b[^>]*>(.*?)</script\s*>").unwrap());
    // Keep SFC source rows aligned with the original file.
    let mut body = String::new();
    let mut cursor = 0;
    for c in SCRIPTS.captures_iter(src) {
        let Some(m) = c.get(1) else { continue };
        body.extend(src[cursor..m.start()].chars().filter(|ch| *ch == '\n'));
        body.push_str(m.as_str());
        body.push(';');
        cursor = m.end();
    }
    body
}

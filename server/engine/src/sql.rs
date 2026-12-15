use codial_domain::analysis::TableRef;
use regex::Regex;
use std::sync::LazyLock;

pub fn references(input: &str, via: &str) -> Vec<TableRef> {
    static TABLE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)\b(?:from|join|update|insert\s+into|delete\s+from)\s+["`\[]?([\w.]+)"#)
            .unwrap()
    });
    static COMMENTS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->|/\*.*?\*/|--[^\n]*").unwrap());
    let sql = COMMENTS.replace_all(input, " ");
    let mut result = Vec::new();
    for hit in TABLE.captures_iter(&sql) {
        let key = hit[1].rsplit('.').next().unwrap_or_default();
        if key.is_empty()
            || matches!(
                key.to_lowercase().as_str(),
                "id" | "set" | "select" | "where"
            )
        {
            continue;
        }
        let row = TableRef {
            key: key.to_string(),
            via: via.into(),
            belong: "primary".into(),
        };
        if !result.contains(&row) {
            result.push(row);
        }
    }
    result
}

pub fn mapper(source: &str) -> Option<(String, Vec<TableRef>)> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?is)<mapper\b[^>]*?\bnamespace\s*=\s*["']([\w.$]+)["']"#).unwrap()
    });
    let namespace = NAME.captures(source)?[1].to_string();
    Some((namespace, references(source, "mybatis")))
}

use crate::model::{ExitKind, ExitPoint, TableRef};
use regex::Regex;
use std::sync::LazyLock;

pub fn table_exits(input: &str, via: &str, method: &str, line: usize) -> Vec<ExitPoint> {
    static TABLE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)\b(from|join|update|insert\s+into|delete\s+from)\s+["`\[]?([\w.]+)"#)
            .unwrap()
    });
    static COMMENTS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->|/\*.*?\*/|--[^\n]*").unwrap());
    let sql = COMMENTS.replace_all(input, " ");
    let mut result = Vec::new();
    for hit in TABLE.captures_iter(&sql) {
        let key = hit[2].rsplit('.').next().unwrap_or_default();
        if key.is_empty()
            || matches!(
                key.to_lowercase().as_str(),
                "id" | "set" | "select" | "where"
            )
        {
            continue;
        }
        let verb = hit[1]
            .split_whitespace()
            .next()
            .unwrap()
            .to_ascii_uppercase();
        let operation = if matches!(verb.as_str(), "FROM" | "JOIN") {
            "SELECT"
        } else {
            &verb
        };
        result.push(crate::analysis::exits::point(
            ExitKind::Table,
            via,
            method,
            operation,
            Some(&hit[2]),
            line,
        ));
    }
    result
}

pub fn references(input: &str, via: &str) -> Vec<TableRef> {
    let mut result = Vec::new();
    for p in table_exits(input, via, "", 0) {
        let Some(target) = p.target else { continue };
        let key = target.rsplit('.').next().unwrap_or_default();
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

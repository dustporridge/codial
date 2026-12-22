use codial_domain::analysis::{ExitKind, ExitPoint, TableRef};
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
        result.push(crate::exits::point(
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

pub struct Statement {
    pub method: String,
    pub tables: Vec<TableRef>,
    pub exits: Vec<ExitPoint>,
}

pub fn mapper(source: &str) -> Option<(String, Vec<Statement>)> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?is)<mapper\b[^>]*?\bnamespace\s*=\s*["']([\w.$]+)["']"#).unwrap()
    });
    static COMMENTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").unwrap());
    static TAGS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r#"(?is)<(select|update|insert|delete|sql)\b[^>]*?\bid\s*=\s*["']([\w.$]+)["'][^>]*>(.*?)</(?:select|update|insert|delete|sql)\s*>"#
    ).unwrap()
    });
    static INCLUDE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?is)<include\b[^>]*?\brefid\s*=\s*["']([\w.$]+)["'][^>]*>"#).unwrap()
    });
    if !source.contains("<mapper") {
        return None;
    }
    let xml = COMMENTS.replace_all(source, |c: &regex::Captures<'_>| {
        "\n".repeat(c[0].matches('\n').count())
    });
    let namespace = NAME.captures(&xml)?[1].to_string();
    let mut fragments = std::collections::HashMap::new();
    let mut queries = Vec::new();
    let mut cursor = 0;
    let mut line = 1;
    for tag in TAGS.captures_iter(&xml) {
        let offset = tag.get(0)?.start();
        line += xml[cursor..offset].matches('\n').count();
        cursor = offset;
        let id = tag.get(2)?.as_str();
        let body = tag.get(3)?.as_str();
        if tag[1].eq_ignore_ascii_case("sql") {
            fragments.insert(id, body);
        } else {
            queries.push((id, body, line));
        }
    }
    let namespace_prefix = format!("{namespace}.");
    let statements = queries
        .into_iter()
        .map(|(id, sql, line)| {
            let expanded = INCLUDE.replace_all(sql, |c: &regex::Captures<'_>| {
                let id = c[1].strip_prefix(&namespace_prefix).unwrap_or(&c[1]);
                fragments.get(id).copied().unwrap_or(" ")
            });
            Statement {
                method: id.into(),
                tables: references(&expanded, "mybatis"),
                exits: table_exits(&expanded, "mybatis", id, line),
            }
        })
        .collect();
    Some((namespace, statements))
}

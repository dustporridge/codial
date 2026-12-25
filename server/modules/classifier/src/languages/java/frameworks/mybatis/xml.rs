use crate::{
    analysis::sql::{references, table_exits},
    model::{ExitPoint, TableRef},
};
use regex::Regex;
use std::sync::LazyLock;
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

use anyhow::{Context, Result};
use codial_domain::analysis::*;
use regex::Regex;
use std::{collections::HashMap, sync::LazyLock};
use tree_sitter::{Node, Parser};
mod frontend;
mod java;
mod python;
mod spring;
mod typescript;
mod vue;

use typescript::{frontend_route, http_request, route_path, typescript_fields};

fn children(node: Node<'_>) -> Vec<Node<'_>> {
    node.named_children(&mut node.walk()).collect()
}
fn nodes(root: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    let mut todo = vec![root];
    std::iter::from_fn(move || {
        let n = todo.pop()?;
        todo.extend(children(n).into_iter().rev());
        Some(n)
    })
}
fn text<'a>(n: Node<'_>, source: &'a str) -> &'a str {
    &source[n.byte_range()]
}
fn field<'a>(n: Node<'_>, key: &str, source: &'a str) -> &'a str {
    n.child_by_field_name(key)
        .map(|v| text(v, source))
        .unwrap_or_default()
}
fn annotations<'a>(n: Node<'_>, source: &'a str) -> Vec<(&'a str, &'a str)> {
    children(n)
        .into_iter()
        .filter(|c| c.kind() == "modifiers")
        .flat_map(children)
        .filter(|a| matches!(a.kind(), "marker_annotation" | "annotation"))
        .map(|a| {
            (
                field(a, "name", source).rsplit('.').next().unwrap_or(""),
                field(a, "arguments", source),
            )
        })
        .collect()
}
fn paths(input: &str) -> Vec<&str> {
    static STRING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""([^"]*)""#).unwrap());
    static PATH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"\b(?:path|value|url)\s*=\s*(\{(?:[^"}]|"[^"]*")*\}|"[^"]*")"#).unwrap()
    });
    let arg = PATH
        .captures(input)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())
        .unwrap_or_else(|| {
            if input
                .trim_start_matches('(')
                .trim_start()
                .starts_with(['"', '{'])
            {
                input
            } else {
                ""
            }
        });
    let mut result: Vec<_> = STRING
        .captures_iter(arg)
        .filter_map(|c| c.get(1).map(|s| s.as_str()))
        .collect();
    if result.is_empty() {
        result.push("");
    }
    result
}
fn parameters(n: Node<'_>, source: &str) -> Vec<Parameter> {
    let Some(group) = n
        .child_by_field_name("parameters")
        .or_else(|| n.child_by_field_name("parameter"))
    else {
        return Vec::new();
    };
    let entries = if group.kind() == "identifier" {
        vec![group]
    } else {
        children(group)
    };
    entries
        .into_iter()
        .filter(|c| c.kind() != "comment")
        .filter_map(|p| {
            let name = if p.kind() == "identifier" {
                text(p, source)
            } else {
                ["name", "pattern", "left"]
                    .into_iter()
                    .map(|k| field(p, k, source))
                    .find(|s| !s.is_empty())
                    .or_else(|| p.named_child(0).map(|v| text(v, source)))?
            };
            if name == "self" || name == "cls" {
                return None;
            }
            Some(Parameter {
                name: name.into(),
                ty: field(p, "type", source)
                    .trim_start_matches(':')
                    .trim()
                    .into(),
            })
        })
        .collect()
}
fn argument_type(arg: Node<'_>, source: &str, types: &HashMap<&str, &str>) -> String {
    let raw = text(arg, source);
    match arg.kind() {
        "identifier" => types.get(raw).copied().unwrap_or(""),
        "field_access" if field(arg, "object", source) == "this" => types
            .get(field(arg, "field", source))
            .copied()
            .unwrap_or(""),
        "object_creation_expression" | "cast_expression" => field(arg, "type", source),
        "string_literal" => "String",
        "character_literal" => "char",
        "true" | "false" => "boolean",
        "decimal_integer_literal"
        | "hex_integer_literal"
        | "octal_integer_literal"
        | "binary_integer_literal" => {
            if raw.ends_with(['L', 'l']) {
                "long"
            } else {
                "int"
            }
        }
        "decimal_floating_point_literal" | "hex_floating_point_literal" => {
            if raw.ends_with(['F', 'f']) {
                "float"
            } else {
                "double"
            }
        }
        _ => "",
    }
    .into()
}
fn method(n: Node<'_>, name: &str, source: &str, fields: &[Parameter]) -> Method {
    let params = parameters(n, source);
    let modifiers = children(n)
        .into_iter()
        .find(|m| m.kind() == "modifiers")
        .map(|v| text(v, source))
        .unwrap_or("");
    let visibility =
        if modifiers.split_whitespace().any(|s| s == "private") || name.starts_with('_') {
            "private"
        } else if modifiers.split_whitespace().any(|s| s == "protected") {
            "protected"
        } else {
            "public"
        };
    let mut types: HashMap<_, _> = fields
        .iter()
        .chain(&params)
        .map(|p| (p.name.as_str(), p.ty.as_str()))
        .collect();
    let mut calls = Vec::new();
    let requests = Vec::new();
    if let Some(body) = n.child_by_field_name("body") {
        for child in nodes(body) {
            let (owner, target) = match child.kind() {
                "local_variable_declaration" => {
                    for var in children(child)
                        .into_iter()
                        .filter(|c| c.kind() == "variable_declarator")
                    {
                        types.insert(field(var, "name", source), field(child, "type", source));
                    }
                    continue;
                }
                "method_invocation" => {
                    (field(child, "object", source), field(child, "name", source))
                }
                "call_expression" | "call" => {
                    let called = field(child, "function", source);
                    if child.kind() == "call_expression" && frontend::nested_method(child, n) {
                        continue;
                    }
                    called.rsplit_once('.').unwrap_or(("", called))
                }
                _ => continue,
            };
            if target.is_empty() || target.len() > 128 || target.contains([' ', '(', '\n']) {
                continue;
            }
            let local = matches!(owner, "" | "this" | "self");
            let key = owner.rsplit('.').next().unwrap_or("");
            let receiver = types
                .get(key)
                .copied()
                .or_else(|| key.starts_with(char::is_uppercase).then_some(key));
            calls.push(Call {
                target: target.into(),
                local,
                owner: (!local).then(|| key.into()),
                receiver: receiver.map(str::to_owned),
                argument_types: if child.kind() == "method_invocation" {
                    child
                        .child_by_field_name("arguments")
                        .into_iter()
                        .flat_map(children)
                        .filter(|arg| !arg.is_extra())
                        .map(|arg| argument_type(arg, source, &types))
                        .collect()
                } else {
                    vec![]
                },
            });
        }
    }
    let returns = field(n, "type", source);
    Method {
        key: None,
        requests,
        tables: vec![],
        name: name.into(),
        params,
        calls,
        helper: visibility != "public",
        visibility: visibility.into(),
        returns: (!returns.is_empty()).then(|| returns.into()),
        annotations: annotations(n, source)
            .into_iter()
            .map(|(s, _)| s.into())
            .collect(),
    }
}
fn literal(s: &str) -> &str {
    s.trim_matches(['\'', '"', '`'])
}
fn file_symbol(path: &str) -> &str {
    let s = path.rsplit('/').next().unwrap_or(path);
    s.rsplit_once('.').map_or(s, |(name, _)| name)
}
#[derive(Default)]
pub struct Parsers {
    java: Parser,
    ts: Parser,
    tsx: Parser,
    python: Parser,
}
impl Parsers {
    pub fn new() -> Result<Self> {
        let mut parsers = Self::default();
        parsers
            .java
            .set_language(&tree_sitter_java::LANGUAGE.into())?;
        parsers
            .ts
            .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())?;
        parsers
            .tsx
            .set_language(&tree_sitter_typescript::LANGUAGE_TSX.into())?;
        parsers
            .python
            .set_language(&tree_sitter_python::LANGUAGE.into())?;
        Ok(parsers)
    }
    pub fn parse(&mut self, src: &str, unit: &mut CodeUnit) -> Result<()> {
        static SCRIPTS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?is)<script\b[^>]*>(.*?)</script\s*>").unwrap());
        let scripts;
        let source = if unit.file.ends_with(".vue") {
            // Keep SFC source rows aligned with the original file.
            let mut body = String::new();
            let mut cursor = 0;
            for c in SCRIPTS.captures_iter(src) {
                let m = c.get(1).unwrap();
                body.extend(src[cursor..m.start()].chars().filter(|ch| *ch == '\n'));
                body.push_str(m.as_str());
                body.push(';');
                cursor = m.end();
            }
            scripts = body;
            &scripts
        } else {
            src
        };
        let parser = match unit.stack.as_str() {
            "java" => &mut self.java,
            "python" => &mut self.python,
            "react" => &mut self.tsx,
            _ => &mut self.ts,
        };
        let tree = parser.parse(source, None).context("语法树解析中止")?;
        let root = tree.root_node();
        match unit.stack.as_str() {
            "java" => {
                java::java(root, source, unit);
                for ty in
                    nodes(root).filter(|c| matches!(c.kind(), "type_identifier" | "identifier"))
                {
                    let name = text(ty, source);
                    if name.starts_with(char::is_uppercase) {
                        unit.referenced_symbols.push(name.to_owned());
                    }
                }
            }
            "python" => python::python(root, source, unit),
            _ => {
                typescript::frontend(root, source, unit);
                vue::setup(root, source, unit);
                if unit.file.ends_with(".vue") {
                    vue::template(src, unit, &mut self.ts, root, source);
                }
            }
        }
        unit.referenced_symbols.sort();
        unit.referenced_symbols.dedup();
        unit.methods.sort_by_key(|m| m.helper);
        Ok(())
    }
}

use anyhow::{Context, Result};
use codial_domain::analysis::*;
use regex::Regex;
use std::{collections::HashMap, sync::LazyLock};
use tree_sitter::{Node, Parser};
pub(crate) mod frontend;
pub(crate) use crate::frameworks::{spring, vue};
use crate::integrations::proxy;
pub(crate) use crate::languages::typescript;
pub(crate) use proxy::spring_port;

pub(crate) use crate::frameworks::web::frontend_route;
pub(crate) use crate::integrations::http::http_request;
pub(crate) use typescript::{route_path, typescript_fields};

pub(crate) fn children(node: Node<'_>) -> Vec<Node<'_>> {
    node.named_children(&mut node.walk()).collect()
}
pub(crate) fn nodes(root: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    let mut todo = vec![root];
    std::iter::from_fn(move || {
        let n = todo.pop()?;
        todo.extend(children(n).into_iter().rev());
        Some(n)
    })
}
pub(crate) fn text<'a>(n: Node<'_>, source: &'a str) -> &'a str {
    &source[n.byte_range()]
}
pub(crate) fn field<'a>(n: Node<'_>, key: &str, source: &'a str) -> &'a str {
    n.child_by_field_name(key)
        .map(|v| text(v, source))
        .unwrap_or_default()
}
pub(crate) fn annotations<'a>(n: Node<'_>, source: &'a str) -> Vec<(&'a str, &'a str)> {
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
pub(crate) fn paths(input: &str) -> Vec<&str> {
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
pub(crate) fn parameters(n: Node<'_>, source: &str) -> Vec<Parameter> {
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
pub(crate) fn argument_type(arg: Node<'_>, source: &str, types: &HashMap<&str, &str>) -> String {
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
pub(super) fn doc_first_sentence(n: Node<'_>, source: &str) -> Option<String> {
    let mut raw = None;
    let mut prev = n.prev_sibling();
    while let Some(sib) = prev {
        if matches!(sib.kind(), "block_comment" | "line_comment" | "comment") {
            raw = Some(text(sib, source));
            break;
        }
        if !sib.is_extra() {
            break;
        }
        prev = sib.prev_sibling();
    }
    if raw.is_none() {
        // Python docstring as first statement in body
        if let Some(body) = n.child_by_field_name("body") {
            if let Some(first) = body.named_child(0) {
                if first.kind() == "expression_statement" {
                    if let Some(s) = first.named_child(0).filter(|c| c.kind() == "string") {
                        raw = Some(text(s, source));
                    }
                }
            }
        }
    }
    let cleaned = raw?
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches("/**")
                .trim_start_matches("/*")
                .trim_end_matches("*/")
                .trim_start_matches('*')
                .trim_start_matches("//")
                .trim_start_matches('#')
                .trim_matches('"')
                .trim_matches('\'')
                .trim()
        })
        .find(|l| !l.is_empty() && !l.starts_with('@') && !l.starts_with("http"))?;
    let sentence = cleaned.split(['。', '\n']).next().unwrap_or(cleaned).trim();
    if sentence.is_empty() {
        return None;
    }
    let truncated: String = sentence.chars().take(120).collect();
    Some(truncated)
}

pub(crate) fn is_business_literal(s: &str) -> bool {
    let len = s.chars().count();
    if !(4..=80).contains(&len) {
        return false;
    }
    let lower = s.to_lowercase();
    if [
        "password", "secret", "token", "apikey", "api_key", "bearer ", "select ", "insert ",
        "update ", "delete ", "http://", "https://",
    ]
    .iter()
    .any(|bad| lower.contains(bad))
    {
        return false;
    }
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) || s.contains(' ')
}

pub(crate) fn extract_method_meta(
    n: Node<'_>,
    source: &str,
) -> (LineSpan, MethodSize, Vec<String>, Vec<String>) {
    let start_line = n.start_position().row + 1;
    let end_line = n.end_position().row + 1;
    let span = LineSpan {
        start_line,
        end_line,
    };
    let lines = end_line.saturating_sub(start_line) + 1;
    let mut branches = 0usize;
    let mut throws = Vec::new();
    let mut literals = Vec::new();

    for c in children(n) {
        if c.kind() == "throws" {
            for ty in nodes(c).filter(|x| x.kind() == "type_identifier") {
                let name = text(ty, source).to_owned();
                if !name.is_empty() && !throws.contains(&name) && throws.len() < 5 {
                    throws.push(name);
                }
            }
        }
    }

    if let Some(body) = n.child_by_field_name("body") {
        for child in nodes(body) {
            match child.kind() {
                "if_statement"
                | "switch_expression"
                | "switch_statement"
                | "for_statement"
                | "enhanced_for_statement"
                | "while_statement"
                | "catch_clause"
                | "ternary_expression"
                | "conditional_expression"
                | "match_statement" => branches += 1,
                "throw_statement" | "raise_statement" => {
                    for x in nodes(child) {
                        if x.kind() == "object_creation_expression" {
                            let ty = field(x, "type", source);
                            if !ty.is_empty() && !throws.iter().any(|t| t == ty) && throws.len() < 5
                            {
                                throws.push(ty.to_owned());
                            }
                        } else if matches!(x.kind(), "string_literal" | "string") {
                            let val = literal(text(x, source)).trim();
                            if is_business_literal(val)
                                && !literals.iter().any(|l| l == val)
                                && literals.len() < 5
                            {
                                literals.push(val.to_owned());
                            }
                        }
                    }
                }
                "string_literal" | "string" if literals.len() < 5 => {
                    let val = literal(text(child, source)).trim();
                    if is_business_literal(val) && !literals.iter().any(|l| l == val) {
                        literals.push(val.to_owned());
                    }
                }
                _ => {}
            }
        }
    }

    (span, MethodSize { lines, branches }, throws, literals)
}

pub(crate) fn to_attribute_facts(anns: &[(&str, &str)]) -> Vec<AttributeFact> {
    anns.iter()
        .filter(|(name, _)| !name.is_empty())
        .map(|(name, raw_args)| {
            let trimmed = raw_args
                .trim()
                .trim_start_matches('(')
                .trim_end_matches(')')
                .trim();
            let args = if trimmed.is_empty() {
                Vec::new()
            } else {
                trimmed
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .take(4)
                    .map(str::to_owned)
                    .collect()
            };
            AttributeFact {
                name: (*name).to_owned(),
                args,
            }
        })
        .collect()
}

pub(crate) fn java_modifiers(n: Node<'_>, source: &str) -> (Option<String>, Vec<String>) {
    let mut visibility = None;
    let mut mods = Vec::new();
    let Some(m) = children(n).into_iter().find(|c| c.kind() == "modifiers") else {
        return (visibility, mods);
    };
    let mut cursor = m.walk();
    for child in m.children(&mut cursor) {
        if matches!(child.kind(), "marker_annotation" | "annotation") {
            continue;
        }
        let tok = text(child, source).trim();
        match tok {
            "public" | "private" | "protected" => visibility = Some(tok.to_owned()),
            "static" | "final" | "abstract" | "sealed" | "transient" | "volatile" | "synchronized" => {
                mods.push(tok.to_owned());
            }
            _ => {}
        }
    }
    (visibility, mods)
}

pub(crate) fn method(n: Node<'_>, name: &str, source: &str, fields: &[FieldFact]) -> Method {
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
        .map(|f| (f.name.as_str(), f.ty.as_str()))
        .chain(params.iter().map(|p| (p.name.as_str(), p.ty.as_str())))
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
                    if child.kind() == "call" {
                        let mut ancestor = child.parent();
                        while let Some(a) = ancestor {
                            if matches!(
                                a.kind(),
                                "function_definition" | "class_definition" | "lambda"
                            ) {
                                break;
                            }
                            ancestor = a.parent();
                        }
                        if ancestor != Some(n) {
                            continue;
                        }
                    }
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
            let local = if child.kind() == "call" {
                owner.is_empty()
            } else {
                matches!(owner, "" | "this" | "self")
            };
            let key = owner.rsplit('.').next().unwrap_or("");
            let receiver = types
                .get(key)
                .copied()
                .or_else(|| key.starts_with(char::is_uppercase).then_some(key));
            let mut trigger = None;
            if child.kind() == "method_invocation" {
                let mut parent = child.parent();
                while let Some(p) = parent {
                    if p == body {
                        break;
                    }
                    if p.kind() == "lambda_expression" {
                        trigger = Some("lambda".into());
                        break;
                    }
                    parent = p.parent();
                }
            }
            calls.push(Call {
                trigger,
                target: target.into(),
                local,
                owner: (!local).then(|| {
                    if child.kind() == "call" {
                        owner.into()
                    } else {
                        key.into()
                    }
                }),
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
                resolution: None,
                resolved_method_id: None,
                candidates: Vec::new(),
                reason: None,
                line: Some(child.start_position().row + 1),
            });
        }
    }
    let returns = field(
        n,
        if n.kind() == "function_definition" {
            "return_type"
        } else {
            "type"
        },
        source,
    );
    let doc = doc_first_sentence(n, source);
    let (span, size, throws, literals) = extract_method_meta(n, source);
    Method {
        key: None,
        requests,
        tables: vec![],
        name: name.into(),
        params,
        // Legacy unit preview hint only. A feature has its own responsibilities.
        helper: visibility != "public" && calls.len() <= 1 && size.branches == 0,
        calls,
        visibility: visibility.into(),
        returns: (!returns.is_empty()).then(|| returns.into()),
        annotations: annotations(n, source)
            .into_iter()
            .map(|(s, _)| s.into())
            .collect(),
        doc,
        span: Some(span),
        size: Some(size),
        throws,
        literals,
    }
}
pub(crate) fn literal(s: &str) -> &str {
    s.trim_matches(['\'', '"', '`'])
}
pub(crate) fn file_symbol(path: &str) -> &str {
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
    pub fn parse(
        &mut self,
        src: &str,
        unit: &mut CodeUnit,
        siblings: &mut Vec<CodeUnit>,
    ) -> Result<Option<String>> {
        use crate::contracts::Grammar;
        let profile = crate::registry::lookup(&unit.stack).context("未注册的分析技术栈")?;
        let transformed = profile.prepare.and_then(|f| f(&unit.file, src));
        let source = transformed.as_deref().unwrap_or(src);
        let parser = match profile.grammar {
            Grammar::Java => &mut self.java,
            Grammar::Python => &mut self.python,
            Grammar::Tsx => &mut self.tsx,
            Grammar::Typescript => &mut self.ts,
        };
        let tree = parser.parse(source, None).context("语法树解析中止")?;
        let root = tree.root_node();
        let syntax_warning = root.has_error().then(|| {
            let issue = nodes(root)
                .find(|n| n.is_error() || n.is_missing())
                .unwrap_or(root);
            let line = issue.start_position().row + 1;
            format!("第 {line} 行语法树包含解析错误，部分声明可能不完整")
        });
        unit.span = Some(LineSpan {
            start_line: root.start_position().row + 1,
            end_line: root.end_position().row + 1,
        });
        (profile.extract)(root, source, unit, siblings);
        for enhance in profile.enrich {
            enhance(root, source, src, unit, &mut self.ts);
        }
        for unit in siblings.iter_mut().chain(std::iter::once(unit)) {
            unit.referenced_symbols.sort();
            unit.referenced_symbols.dedup();
            unit.methods.sort_by_key(|m| m.helper);
        }
        Ok(syntax_warning)
    }
}

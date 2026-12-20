use crate::exits::point;
use crate::syntax::{children, field, literal, nodes, text};
use codial_domain::analysis::*;
use regex::Regex;
use std::sync::LazyLock;
use tree_sitter::Node;

pub(crate) fn service(args: &str) -> (Option<String>, Option<String>) {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?:^\(\s*|\b(?:name|value)\s*=\s*)"([^"]+)""#).unwrap());
    static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\burl\s*=\s*"([^"]+)""#).unwrap());
    let url = URL.captures(args).map(|c| c[1].to_string());
    let name = NAME.captures(args).map(|c| c[1].to_string());
    (name.or_else(|| url.clone()), url)
}

pub(crate) fn other_triggers(ann: &[(&str, &str)], handler: &str, owner: &str) -> Vec<Route> {
    static DEST: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"\b(?:topics|queues|destination)\s*=\s*"([^"]+)""#).unwrap());
    ann.iter()
        .filter_map(|&(tag, args)| {
            let kind = match tag {
                "Scheduled" => "SCHEDULE",
                "KafkaListener" | "RabbitListener" | "JmsListener" => "MESSAGE",
                _ => return None,
            };
            let path = DEST
                .captures(args)
                .map(|c| c[1].to_string())
                .unwrap_or_else(|| format!("{owner}#{handler}"));
            Some(Route {
                path,
                method: kind.into(),
                handler: handler.into(),
                component: None,
            })
        })
        .collect()
}

fn root_receiver<'a>(mut node: Node<'a>, src: &'a str) -> &'a str {
    while let Some(obj) = node.child_by_field_name("object") {
        if obj.kind() == "method_invocation" {
            node = obj;
        } else {
            let raw = text(obj, src);
            return raw.strip_prefix("this.").unwrap_or(raw);
        }
    }
    ""
}

fn first_string_arg<'a>(n: Node<'a>, src: &'a str) -> Option<&'a str> {
    n.child_by_field_name("arguments")
        .and_then(|a| children(a).first().copied())
        .filter(|a| a.kind() == "string_literal")
        .map(|a| literal(text(a, src)))
}

fn webclient_verb<'a>(n: Node<'a>, src: &'a str) -> Option<&'static str> {
    let mut cur = n.child_by_field_name("object")?;
    while cur.kind() == "method_invocation" {
        match field(cur, "name", src) {
            "get" => return Some("GET"),
            "post" => return Some("POST"),
            "put" => return Some("PUT"),
            "delete" => return Some("DELETE"),
            "patch" => return Some("PATCH"),
            "head" => return Some("HEAD"),
            "options" => return Some("OPTIONS"),
            _ => cur = cur.child_by_field_name("object")?,
        }
    }
    None
}

/// Only calls on a typed receiver qualify. Merely injecting a client is not an exit.
pub(crate) fn calls(
    member: Node<'_>,
    src: &str,
    fields: &[FieldFact],
    method: &mut Method,
    points: &mut Vec<ExitPoint>,
) {
    for n in nodes(member).filter(|n| n.kind() == "method_invocation") {
        let receiver = root_receiver(n, src);
        let Some(ty_raw) = method
            .params
            .iter()
            .find(|p| p.name == receiver)
            .map(|p| p.ty.as_str())
            .or_else(|| {
                fields
                    .iter()
                    .find(|f| f.name == receiver)
                    .map(|f| f.ty.as_str())
            })
        else {
            continue;
        };
        let ty = ty_raw
            .split('<')
            .next()
            .unwrap_or("")
            .rsplit('.')
            .next()
            .unwrap_or("");
        let action = field(n, "name", src);
        if matches!(ty, "WebClient") && action == "uri" {
            if let Some(op) = webclient_verb(n, src) {
                let target = first_string_arg(n, src);
                points.push(point(
                    ExitKind::Http,
                    ty,
                    method.key(),
                    op,
                    target,
                    n.start_position().row + 1,
                ));
                if let Some(path) = target {
                    method.requests.push(HttpRequest {
                        method: op.into(),
                        path: path.into(),
                    });
                }
            }
            continue;
        }
        let (kind, op) = match (ty, action) {
            ("RestTemplate" | "RestOperations", "getForObject" | "getForEntity") => {
                (ExitKind::Http, "GET")
            }
            (
                "RestTemplate" | "RestOperations",
                "postForObject" | "postForEntity" | "postForLocation",
            ) => (ExitKind::Http, "POST"),
            ("RestTemplate" | "RestOperations", "put") => (ExitKind::Http, "PUT"),
            ("RestTemplate" | "RestOperations", "delete") => (ExitKind::Http, "DELETE"),
            ("RestTemplate" | "RestOperations", "patchForObject") => (ExitKind::Http, "PATCH"),
            ("KafkaTemplate", "send")
            | ("RabbitTemplate" | "AmqpTemplate" | "JmsTemplate", "convertAndSend" | "send") => {
                (ExitKind::Message, "PUBLISH")
            }
            (
                "RedisTemplate"
                | "StringRedisTemplate"
                | "ReactiveRedisTemplate"
                | "ValueOperations"
                | "HashOperations"
                | "ListOperations"
                | "SetOperations"
                | "ZSetOperations",
                "get" | "multiGet" | "hasKey" | "members" | "range" | "entries" | "size" | "score",
            ) => (ExitKind::Cache, "READ"),
            (
                "RedisTemplate"
                | "StringRedisTemplate"
                | "ReactiveRedisTemplate"
                | "ValueOperations"
                | "HashOperations"
                | "ListOperations"
                | "SetOperations"
                | "ZSetOperations",
                "set" | "setIfAbsent" | "setIfPresent" | "put" | "putAll" | "add" | "leftPush"
                | "rightPush" | "delete" | "remove" | "expire" | "increment" | "decrement",
            ) => (ExitKind::Cache, "WRITE"),
            _ => continue,
        };
        let target = first_string_arg(n, src);
        points.push(point(
            kind,
            ty,
            method.key(),
            op,
            target,
            n.start_position().row + 1,
        ));
        if let (ExitKind::Http, Some(path)) = (kind, target) {
            method.requests.push(HttpRequest {
                method: op.into(),
                path: path.into(),
            });
        }
    }
}

pub(crate) mod annotations;

pub(crate) mod extract;

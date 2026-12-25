pub(in crate::languages::java) mod beans;
pub(crate) mod bindings;
use crate::analysis::exits::point;
use crate::analysis::syntax::{children, field, literal, nodes, text};
use crate::model::*;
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
                raw_path: None,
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
    imports: &[Import],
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
        if matches!(
            ty,
            "RedisTemplate"
                | "StringRedisTemplate"
                | "ReactiveRedisTemplate"
                | "ValueOperations"
                | "HashOperations"
                | "ListOperations"
                | "SetOperations"
                | "ZSetOperations"
        ) && (imports.iter().any(|i| {
            i.local == ty && !i.source.starts_with("org.springframework.data.redis.core.")
        }) || (ty_raw.contains('.')
            && ty_raw.split('<').next().is_some_and(|name| {
                name.contains('.') && !name.starts_with("org.springframework.data.redis.core.")
            })))
        {
            continue;
        }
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
            ("StringRedisTemplate" | "RedisTemplate", "execute") => (ExitKind::Cache, "EXECUTE"),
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
pub(crate) struct Spring;
impl crate::analysis::core::traits::FrameworkAnalyzer for Spring {
    fn id(&self) -> &'static str {
        "spring"
    }
    fn rules(&self) -> &'static [&'static dyn crate::analysis::classify::ClassifyRule] {
        rules::RULES
    }
    fn language(&self) -> &'static str {
        "java"
    }
    fn detect(&self, m: &crate::analysis::detect::Manifest) -> bool {
        m.has(&[
            "springframework",
            "spring-boot",
            "@RestController",
            "@Controller",
            "@Service",
            "@Repository",
            "@Component",
            "@FeignClient",
            "@GetMapping",
            "@RequestMapping",
            "@HttpExchange",
            "@PostMapping",
            "@Configuration",
            "@SpringBootApplication",
            "@Autowired",
            "@Bean",
            "@Scheduled",
            "@KafkaListener",
            "@RabbitListener",
            "@JmsListener",
            "@Mapper",
            "@TableName",
            "@Entity",
            "@Data",
            "@Value",
            "@Aspect",
        ])
    }
    fn watches(&self, root: &Path, path: &Path) -> bool {
        project_input(root, path)
    }
    fn inputs(&self) -> Option<Box<dyn ProjectInputs>> {
        Some(Box::<Ports>::default())
    }
    fn restore(&self, u: &mut CodeUnit) {
        if u.kind == "support"
            && u.signals.classification.as_ref().is_some_and(|t| {
                t.matches
                    .iter()
                    .any(|m| m.rule_id == "spring.infrastructure")
            })
        {
            u.kind = "conversion-mapper".into()
        }
        if u.kind == "orchestration" {
            u.kind = "support".into();
        }
    }
    fn project(&self, u: &mut CodeUnit, winner: Option<&str>) {
        if u.kind == "conversion-mapper" {
            u.kind = "support".into()
        }
        if u.kind == "support" && u.role == crate::model::Role::Data {
            u.kind = "dto".into()
        }
        if winner == Some("spring.classification.orchestration") && u.kind == "support" {
            u.kind = "orchestration".into()
        }
    }
    fn declaration(&self, n: Node, s: &str, u: &mut CodeUnit) {
        extract::enrich(n, s, u);
        triggers::register(n, s, u);
    }
    fn derive(
        &self,
        g: &crate::analysis::graph::Graph,
        a: &mut Analysis,
        obs: &mut [crate::analysis::facts::Observations],
    ) {
        g.orchestration(&a.units, obs)
    }
    fn bind_project(&self, u: &mut [CodeUnit]) {
        bindings::bind_java_relations(u)
    }
}
use crate::analysis::core::traits::ProjectInputs;
use std::{fs, path::Path};
mod port;
#[derive(Default)]
struct Ports(std::collections::HashSet<u16>);
impl ProjectInputs for Ports {
    fn observe(&mut self, root: &Path, path: &Path) -> anyhow::Result<()> {
        if project_input(root, path) {
            if let Some(port) = fs::read_to_string(path)
                .ok()
                .and_then(|src| port::spring_port(&src))
            {
                self.0.insert(port);
            }
        }
        Ok(())
    }
    fn bind(self: Box<Self>, units: &mut [CodeUnit]) {
        let ports = self.0;
        for u in units.iter_mut().filter(|u| u.stack == "java") {
            u.signals.server_port = if ports.len() == 1
                && u.signals
                    .annotations
                    .iter()
                    .any(|a| a == "SpringBootApplication")
            {
                ports.iter().next().copied()
            } else {
                None
            };
        }
    }
}

mod rules;
mod triggers;

fn project_input(root: &Path, path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|f| f.to_str()),
        Some("application.yml" | "application.yaml" | "application.properties")
    ) && path
        .parent()
        .is_some_and(|p| p == root || p.ends_with("src/main/resources"))
}

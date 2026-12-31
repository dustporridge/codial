//! Server registrations are scoped to static declarations and literal paths.
use crate::{
    analysis::{
        core::traits::FrameworkAnalyzer, detect::Manifest, exits, shared::backend::*, syntax::*,
    },
    model::{CodeUnit, ExitKind},
};
use std::collections::HashSet;
use tree_sitter::{Node, Parser};

pub(crate) struct NodeApi(pub &'static str);
impl FrameworkAnalyzer for NodeApi {
    fn id(&self) -> &'static str {
        self.0
    }
    fn language(&self) -> &'static str {
        "typescript"
    }
    fn detect(&self, m: &Manifest) -> bool {
        match self.0 {
            "next" => m.has(&["\"next\"", "next/server", "next/router"]),
            "nestjs" => m.has(&["@nestjs/"]),
            "express" => m.has(&["'express'", "\"express\""]),
            "fastify" => m.has(&["'fastify'", "\"fastify\""]),
            "prisma" => m.has(&["@prisma/client", "PrismaClient"]),
            "drizzle" => m.has(&["drizzle-orm"]),
            "typeorm" => m.has(&["typeorm", "@nestjs/typeorm"]),
            _ => false,
        }
    }
    fn detect_file(&self, path: &std::path::Path) -> bool {
        self.0 == "next"
            && matches!(
                path.file_name().and_then(|p| p.to_str()),
                Some("next.config.js" | "next.config.mjs" | "next.config.ts")
            )
    }
    fn enrich(&self, root: Node, s: &str, _: &str, u: &mut CodeUnit, _: &mut Parser) {
        if u.file.ends_with(".vue") {
            return;
        }
        let before = u.routes.len();
        match self.0 {
            "next" => next(root, s, u),
            "nestjs" => nest(root, s, u),
            "express" | "fastify" => router(root, s, u, self.0),
            "prisma" | "drizzle" => database(root, s, u, self.0),
            "typeorm" => typeorm(root, s, u),
            _ => {}
        }
        if u.routes.len() > before && !u.signals.annotations.iter().any(|a| a == "server-route") {
            u.signals.annotations.push("server-route".into());
        }
        if u.kind == "composable"
            && u.signals.annotations.iter().any(|a| {
                matches!(
                    a.as_str(),
                    "server-route"
                        | "Controller"
                        | "Injectable"
                        | "NestModule"
                        | "nest-infra"
                        | "typeorm-entity"
                )
            })
        {
            u.kind = "support".into();
        }
    }
}

fn next(root: Node, s: &str, u: &mut CodeUnit) {
    let stem = u.file.rsplit_once('.').map(|v| v.0).unwrap_or("");
    let parts: Vec<_> = stem.split('/').collect();
    let Some(i) = parts.iter().rposition(|p| matches!(*p, "app" | "pages")) else {
        return;
    };
    let pages = parts[i] == "pages";
    if pages && parts.get(i + 1) != Some(&"api") || !pages && parts.last() != Some(&"route") {
        return;
    }
    let end = parts.len() - usize::from(!pages || parts.last() == Some(&"index"));
    let path = format!(
        "/{}",
        parts[i + 1..end]
            .iter()
            .filter(|p| !p.starts_with('(') && !p.starts_with('@'))
            .map(|p| {
                if p.starts_with('[') {
                    format!("{{{}}}", p.trim_matches(['[', ']']).trim_start_matches('.'))
                } else {
                    p.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("/")
    );
    for export in children(root)
        .into_iter()
        .filter(|n| n.kind() == "export_statement")
    {
        if pages && !text(export, s).starts_with("export default") {
            continue;
        }
        for n in children(export) {
            let decl = if n.kind() == "lexical_declaration" {
                n.named_child(0).unwrap_or(n)
            } else {
                n
            };
            let name = field(decl, "name", s);
            if !pages && !http(name) {
                continue;
            }
            if !matches!(
                decl.kind(),
                "function_declaration"
                    | "variable_declarator"
                    | "function_expression"
                    | "arrow_function"
            ) {
                continue;
            }
            let key = if name.is_empty() { "default" } else { name };
            if !u.methods.iter().any(|m| m.name == key) {
                if !matches!(decl.kind(), "function_expression" | "arrow_function") {
                    continue;
                }
                u.methods.push(method(decl, key, s, &[]));
            }
            route(u, if pages { "ALL" } else { key }, &path, key);
        }
    }
}

fn decorator(n: Node, s: &str) -> Option<(String, String)> {
    let call = n.named_child(0)?;
    let name = field(call, "function", s);
    let params = args(call);
    let path = match params.first() {
        Some(v) => string(*v, s)?,
        None => String::new(),
    };
    Some((name.to_owned(), path))
}
fn nest(root: Node, s: &str, u: &mut CodeUnit) {
    for class in nodes(root).filter(|n| n.kind() == "class_declaration") {
        let mut base = None;
        let parent = class.parent().filter(|p| p.kind() == "export_statement");
        for d in children(class)
            .into_iter()
            .chain(parent.into_iter().flat_map(children))
            .filter(|n| n.kind() == "decorator")
        {
            if let Some((kind, path)) = decorator(d, s) {
                if kind == "Controller" {
                    base = Some(path);
                }
                if matches!(kind.as_str(), "Injectable" | "Controller") {
                    u.signals.annotations.push(kind);
                } else if kind == "Module" {
                    u.signals.annotations.push("NestModule".into());
                }
            } else if let Some(call) = d.named_child(0) {
                if field(call, "function", s) == "Module" {
                    u.signals.annotations.push("NestModule".into());
                }
            }
        }
        for heritage in children(class)
            .into_iter()
            .filter(|n| n.kind() == "class_heritage")
        {
            let htxt = text(heritage, s);
            if [
                "NestMiddleware",
                "PipeTransform",
                "CanActivate",
                "NestInterceptor",
                "ExceptionFilter",
            ]
            .iter()
            .any(|iface| htxt.contains(iface))
                && !u.signals.annotations.iter().any(|a| a == "nest-infra")
            {
                u.signals.annotations.push("nest-infra".into());
            }
        }
        let Some(base) = base else { continue };
        let mut routes = Vec::new();
        for child in class
            .child_by_field_name("body")
            .into_iter()
            .flat_map(children)
        {
            if child.kind() == "decorator" {
                routes.extend(decorator(child, s));
                continue;
            }
            if child.kind() == "method_definition" {
                for (verb, path) in routes.drain(..).chain(
                    children(child)
                        .into_iter()
                        .filter(|n| n.kind() == "decorator")
                        .filter_map(|d| decorator(d, s)),
                ) {
                    let verb = verb.to_uppercase();
                    if http(&verb) {
                        let path = format!(
                            "/{}",
                            [base.trim_matches('/'), path.trim_matches('/')]
                                .into_iter()
                                .filter(|p| !p.is_empty())
                                .collect::<Vec<_>>()
                                .join("/")
                        );
                        route(u, &verb, &path, field(child, "name", s));
                    }
                }
            } else if !child.is_extra() {
                routes.clear()
            }
        }
    }
    // Constructor-injected services are module imports, not local this.* calls.
    for param in nodes(root).filter(|n| {
        n.kind() == "required_parameter"
            && text(*n, s)
                .split_whitespace()
                .any(|v| matches!(v, "private" | "public" | "readonly" | "protected"))
    }) {
        let name = field(param, "pattern", s);
        let ty = field(param, "type", s).trim_start_matches(':').trim();
        if !name.is_empty() && u.signals.imports.iter().any(|i| i.local == ty) {
            for call in u
                .methods
                .iter_mut()
                .flat_map(|m| &mut m.calls)
                .filter(|c| c.owner.as_deref() == Some(name))
            {
                call.owner = Some(ty.into());
            }
        }
    }
}

fn router(root: Node, s: &str, u: &mut CodeUnit, framework: &str) {
    let mut factories = HashSet::new();
    for i in u.signals.imports.iter().filter(|i| i.source == framework) {
        factories.insert(i.local.clone());
    }
    let mut routers = HashSet::new();
    for n in nodes(root).filter(|n| n.kind() == "variable_declarator") {
        let name = field(n, "name", s);
        let Some(value) = n.child_by_field_name("value") else {
            continue;
        };
        let init = text(value, s);
        let required = init.starts_with(&format!("require('{framework}')"))
            || init.starts_with(&format!("require(\"{framework}\")"));
        if required && field(value, "function", s) == "require" {
            factories.insert(name.into());
            continue;
        }
        let f = field(value, "function", s);
        if required || factories.contains(f.trim_end_matches(".Router")) {
            routers.insert(name.to_string());
        }
    }
    for n in nodes(root).filter(|n| n.kind() == "call_expression") {
        let Some((owner, op)) = field(n, "function", s).rsplit_once('.') else {
            continue;
        };
        if !routers.contains(owner) {
            continue;
        }
        let a = args(n);
        let (verb, path, callback) = if op == "route" && framework == "fastify" {
            let Some(obj) = a.first() else { continue };
            let prop = |key: &str| {
                children(*obj)
                    .into_iter()
                    .find(|p| literal(field(*p, "key", s)) == key)
                    .and_then(|p| p.child_by_field_name("value"))
            };
            (
                prop("method")
                    .and_then(|v| string(v, s))
                    .unwrap_or_default()
                    .to_uppercase(),
                prop("url").and_then(|v| string(v, s)),
                prop("handler"),
            )
        } else {
            (
                op.to_uppercase(),
                a.first().and_then(|v| string(*v, s)),
                a.last().copied(),
            )
        };
        let (Some(path), Some(callback)) = (path, callback) else {
            continue;
        };
        if !http(&verb) {
            continue;
        }
        let handler = match callback.kind() {
            "identifier" | "member_expression" => {
                let raw = text(callback, s);
                let (owner, target) = raw
                    .rsplit_once('.')
                    .map_or((None, raw), |(o, t)| (Some(o), t));
                // Preserve an imported callback as a real call edge. Resolve it via the
                // same module and re-export lookup as an explicit invocation.
                if u.signals
                    .imports
                    .iter()
                    .any(|i| i.local == owner.unwrap_or(target))
                {
                    let name = format!("{verb} {path}");
                    let mut wrapper = method(callback, &name, s, &[]);
                    wrapper.origin = Some(crate::model::MethodOrigin::FrameworkGenerated);
                    wrapper.calls.push(crate::model::Call {
                        target: target.into(),
                        owner: owner.map(str::to_owned),
                        local: owner.is_none(),
                        trigger: Some("handler".into()),
                        receiver: None,
                        argument_types: vec![],
                        resolution: None,
                        resolved_method_id: None,
                        candidates: vec![],
                        reason: None,
                        line: Some(callback.start_position().row + 1),
                    });
                    u.methods.push(wrapper);
                    name
                } else {
                    raw.into()
                }
            }
            "arrow_function" | "function_expression" => {
                let name = format!("{verb} {path}");
                u.methods.push(method(callback, &name, s, &[]));
                name
            }
            _ => continue,
        };
        route(u, &verb, &path, &handler);
    }
}

fn database(root: Node, s: &str, u: &mut CodeUnit, via: &str) {
    for n in nodes(root).filter(|n| n.kind() == "call_expression") {
        let f = field(n, "function", s);
        let Some((receiver, op)) = f.rsplit_once('.') else {
            continue;
        };
        let target = if via == "prisma" {
            if !matches!(
                op,
                "findUnique"
                    | "findFirst"
                    | "findMany"
                    | "findUniqueOrThrow"
                    | "findFirstOrThrow"
                    | "create"
                    | "createMany"
                    | "update"
                    | "updateMany"
                    | "delete"
                    | "deleteMany"
                    | "upsert"
                    | "aggregate"
                    | "count"
                    | "groupBy"
            ) {
                continue;
            }
            let Some((client, model)) = receiver.rsplit_once('.') else {
                continue;
            };
            if client.rsplit('.').next() != Some("prisma") {
                continue;
            }
            model
        } else {
            if !matches!(
                op,
                "from" | "insert" | "update" | "delete" | "innerJoin" | "leftJoin"
            ) || !matches!(receiver.split('.').next(), Some("db" | "database"))
            {
                continue;
            }
            let Some(table) = args(n)
                .first()
                .copied()
                .filter(|v| matches!(v.kind(), "identifier" | "member_expression"))
            else {
                continue;
            };
            text(table, s)
        };
        let line = n.start_position().row + 1;
        let mut owner = n.parent();
        let mut key = String::new();
        while let Some(p) = owner {
            if matches!(
                p.kind(),
                "arrow_function"
                    | "function_expression"
                    | "function_declaration"
                    | "method_definition"
            ) {
                if let Some(parent) = p.parent() {
                    let name = match parent.kind() {
                        "variable_declarator" => field(parent, "name", s),
                        "pair" => field(parent, "key", s),
                        _ => field(p, "name", s),
                    };
                    if !name.is_empty() && u.methods.iter().any(|m| m.key() == name) {
                        key = name.into();
                        break;
                    }
                    if parent.kind() == "arguments" {
                        if let Some(call) = parent.parent() {
                            let verb = field(call, "function", s)
                                .rsplit('.')
                                .next()
                                .unwrap_or("")
                                .to_uppercase();
                            if let Some(path) = args(call).first().and_then(|arg| string(*arg, s)) {
                                let id = format!("{verb} {path}");
                                if u.methods.iter().any(|m| m.key() == id) {
                                    key = id;
                                    break;
                                }
                            }
                        }
                    }
                }
                if let Some(m) = u.methods.iter().find(|m| {
                    m.span.as_ref().is_some_and(|span| {
                        span.start_line == p.start_position().row + 1
                            && span.end_line == p.end_position().row + 1
                    }) && (field(p, "name", s).is_empty() || m.name == field(p, "name", s))
                }) {
                    key = m.key().to_string();
                    break;
                }
            }
            owner = p.parent();
        }
        table(
            u,
            exits::point(ExitKind::Table, via, &key, op, Some(target), line),
        );
    }
}

fn enclosing_method(n: Node, s: &str, u: &CodeUnit) -> String {
    let mut owner = n.parent();
    while let Some(p) = owner {
        if matches!(
            p.kind(),
            "arrow_function"
                | "function_expression"
                | "function_declaration"
                | "method_definition"
        ) {
            if let Some(parent) = p.parent() {
                let name = match parent.kind() {
                    "variable_declarator" => field(parent, "name", s),
                    "pair" => field(parent, "key", s),
                    _ => field(p, "name", s),
                };
                if !name.is_empty() && u.methods.iter().any(|m| m.key() == name) {
                    return name.into();
                }
            }
            if let Some(m) = u.methods.iter().find(|m| {
                m.span.as_ref().is_some_and(|span| {
                    span.start_line == p.start_position().row + 1
                        && span.end_line == p.end_position().row + 1
                }) && (field(p, "name", s).is_empty() || m.name == field(p, "name", s))
            }) {
                return m.key().to_string();
            }
        }
        owner = p.parent();
    }
    String::new()
}

fn typeorm(root: Node, s: &str, u: &mut CodeUnit) {
    for class in nodes(root).filter(|n| n.kind() == "class_declaration") {
        let parent = class.parent().filter(|p| p.kind() == "export_statement");
        for d in children(class)
            .into_iter()
            .chain(parent.into_iter().flat_map(children))
            .filter(|n| n.kind() == "decorator")
        {
            if let Some(call) = d.named_child(0) {
                if field(call, "function", s) == "Entity"
                    && !u.signals.annotations.iter().any(|a| a == "typeorm-entity")
                {
                    u.signals.annotations.push("typeorm-entity".into());
                }
            }
        }
    }
    let mut repos: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for param in nodes(root).filter(|n| n.kind() == "required_parameter") {
        let name = field(param, "pattern", s);
        if name.is_empty() {
            continue;
        }
        let ty = field(param, "type", s);
        if let Some(rest) = ty.split("Repository<").nth(1) {
            if let Some(entity) = rest.split('>').next().map(str::trim) {
                if !entity.is_empty() {
                    repos.insert(name.to_owned(), entity.to_owned());
                }
            }
        }
        for d in children(param).into_iter().filter(|n| n.kind() == "decorator") {
            if let Some(call) = d.named_child(0) {
                if field(call, "function", s) == "InjectRepository" {
                    if let Some(arg) = args(call).first() {
                        let entity = text(*arg, s).trim();
                        if !entity.is_empty() {
                            repos.insert(name.to_owned(), entity.to_owned());
                        }
                    }
                }
            }
        }
    }
    for n in nodes(root).filter(|n| n.kind() == "call_expression") {
        let f = field(n, "function", s);
        let line = n.start_position().row + 1;
        if f == "getRepository" || f.ends_with(".getRepository") {
            if let Some(arg) = args(n)
                .first()
                .copied()
                .filter(|v| matches!(v.kind(), "identifier" | "member_expression"))
            {
                let entity = text(arg, s);
                let key = enclosing_method(n, s, u);
                table(
                    u,
                    exits::point(
                        ExitKind::Table,
                        "typeorm",
                        &key,
                        "getRepository",
                        Some(entity),
                        line,
                    ),
                );
            }
            continue;
        }
        let Some((receiver, op)) = f.rsplit_once('.') else {
            continue;
        };
        if !matches!(
            op,
            "find"
                | "findOne"
                | "findBy"
                | "findOneBy"
                | "findAndCount"
                | "save"
                | "insert"
                | "update"
                | "delete"
                | "remove"
                | "count"
                | "createQueryBuilder"
        ) {
            continue;
        }
        let repo_name = receiver
            .strip_prefix("this.")
            .unwrap_or(receiver)
            .rsplit('.')
            .next()
            .unwrap_or(receiver);
        if let Some(entity) = repos.get(repo_name) {
            let key = enclosing_method(n, s, u);
            table(
                u,
                exits::point(ExitKind::Table, "typeorm", &key, op, Some(entity), line),
            );
        }
    }
}

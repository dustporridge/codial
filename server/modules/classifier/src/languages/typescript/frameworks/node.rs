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
            "hono" => m.has(&["\"hono\"", "'hono'", "hono/", "@hono/zod-openapi"]),
            "koa" => m.has(&["\"koa\"", "'koa'", "@koa/router", "koa-router"]),
            "trpc" => m.has(&["@trpc/server"]),
            "electron" => m.has(&["\"electron\"", "'electron'"]),
            "react-native" => m.has(&["\"react-native\"", "'react-native'", "@react-navigation/"]),
            "prisma" => m.has(&["@prisma/client", "PrismaClient"]),
            "drizzle" => m.has(&["drizzle-orm"]),
            "typeorm" => m.has(&["typeorm", "@nestjs/typeorm"]),
            "knex" => m.has(&["\"knex\"", "'knex'"]),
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
            "hono" => hono(root, s, u),
            "koa" => koa(root, s, u),
            "trpc" => trpc(root, s, u),
            "electron" => electron(root, s, u),
            "react-native" => react_native(root, s, u),
            "prisma" | "drizzle" => database(root, s, u, self.0),
            "typeorm" => typeorm(root, s, u),
            "knex" => knex(root, s, u),
            _ => {}
        }
        if u.routes.len() > before
            && !u
                .signals
                .annotations
                .iter()
                .any(|a| a == "server-route" || a == "file-route-page")
        {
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
                        | "electron-preload"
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
    let last = parts.last().copied().unwrap_or("");
    let is_api_route = (pages && parts.get(i + 1) == Some(&"api")) || (!pages && last == "route");
    let is_app_layout = !pages && last == "layout";
    let is_app_page = !pages && last == "page";
    let is_pages_page = pages
        && parts.get(i + 1) != Some(&"api")
        && !last.starts_with('_');

    if is_app_layout {
        let f = u.signals.frontend.get_or_insert_with(Default::default);
        f.component = true;
        f.outlet = true;
        if u.kind == "support" || u.kind == "component" {
            u.kind = "layout".into();
        }
        return;
    }

    if is_app_page || is_pages_page {
        let end = parts.len() - usize::from(is_app_page || last == "index");
        let segs: Vec<String> = parts[i + 1..end]
            .iter()
            .filter(|p| !p.starts_with('(') && !p.starts_with('@'))
            .map(|p| {
                if p.starts_with('[') {
                    format!("{{{}}}", p.trim_matches(['[', ']']).trim_start_matches('.'))
                } else {
                    (*p).to_string()
                }
            })
            .collect();
        let path = format!("/{}", segs.join("/"));
        let f = u.signals.frontend.get_or_insert_with(Default::default);
        f.component = true;
        if !u.signals.annotations.iter().any(|a| a == "file-route-page") {
            u.signals.annotations.push("file-route-page".into());
        }
        u.routes.push(crate::model::Route {
            raw_path: None,
            method: "GET".into(),
            path,
            handler: u.symbol.clone(),
            component: None,
        });
        return;
    }

    if !is_api_route {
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
        Some(v) if v.kind() == "object" => children(*v)
            .into_iter()
            .find(|p| p.kind() == "pair" && literal(field(*p, "key", s)) == "path")
            .and_then(|p| p.child_by_field_name("value"))
            .and_then(|val| {
                string(val, s).or_else(|| {
                    (val.kind() == "array")
                        .then(|| children(val).into_iter().find_map(|e| string(e, s)))
                        .flatten()
                })
            })
            .unwrap_or_default(),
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

fn extract_route_path_expr(v: Node, s: &str) -> Option<String> {
    if let Some(lit) = string(v, s) {
        return Some(lit);
    }
    if v.kind() == "binary_expression" {
        let mut last_str = None;
        for c in nodes(v) {
            if let Some(lit) = string(c, s) {
                last_str = Some(lit);
            }
        }
        return last_str.map(|p| {
            if p.starts_with('/') {
                p
            } else {
                format!("/{p}")
            }
        });
    }
    None
}

fn router(root: Node, s: &str, u: &mut CodeUnit, framework: &str) {
    let mut factories = HashSet::new();
    for i in u.signals.imports.iter().filter(|i| i.source == framework) {
        factories.insert(i.local.clone());
    }
    let mut routers = HashSet::new();
    if framework == "fastify" {
        // Fastify plugins receive the server/fastify instance as the first parameter.
        for fn_node in nodes(root).filter(|n| {
            matches!(
                n.kind(),
                "function_declaration" | "function_expression" | "arrow_function"
            )
        }) {
            if let Some(params) = fn_node.child_by_field_name("parameters") {
                if let Some(first) = params.named_child(0) {
                    let pname = text(first, s)
                        .split(':')
                        .next()
                        .unwrap_or("")
                        .trim();
                    if matches!(pname, "fastify" | "server" | "app" | "instance") {
                        routers.insert(pname.to_owned());
                    }
                }
            }
        }
    }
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
                prop("url")
                    .or_else(|| prop("path"))
                    .and_then(|v| extract_route_path_expr(v, s)),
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

fn attach_ts_route_handler(u: &mut CodeUnit, verb: &str, path: &str, callback: Node, s: &str) {
    let handler = match callback.kind() {
        "identifier" | "member_expression" => {
            let raw = text(callback, s);
            let (owner, target) = raw
                .rsplit_once('.')
                .map_or((None, raw), |(o, t)| (Some(o), t));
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
        _ => return,
    };
    route(u, verb, path, &handler);
}

fn extract_create_route(call: Node, s: &str) -> Option<(String, String)> {
    let fname = field(call, "function", s);
    if fname != "createRoute" && !fname.ends_with(".createRoute") {
        return None;
    }
    let obj = args(call).into_iter().next()?;
    if obj.kind() != "object" {
        return None;
    }
    let prop = |key: &str| {
        children(obj)
            .into_iter()
            .find(|p| p.kind() == "pair" && literal(field(*p, "key", s)) == key)
            .and_then(|p| p.child_by_field_name("value"))
            .and_then(|v| string(v, s))
    };
    let path = prop("path")?;
    let verb = prop("method").unwrap_or_else(|| "ANY".into()).to_uppercase();
    Some((verb, path))
}

fn hono(root: Node, s: &str, u: &mut CodeUnit) {
    let has_hono = u.signals.imports.iter().any(|i| {
        i.source == "hono"
            || i.source.starts_with("hono/")
            || i.source == "@hono/zod-openapi"
    });
    let mut route_defs = std::collections::HashMap::<String, (String, String)>::new();
    for n in nodes(root).filter(|n| n.kind() == "variable_declarator") {
        let name = field(n, "name", s);
        let Some(value) = n.child_by_field_name("value") else {
            continue;
        };
        if value.kind() == "call_expression" {
            if let Some((verb, path)) = extract_create_route(value, s) {
                let ann = format!("openapi-route:{name}:{verb}:{path}");
                if !u.signals.annotations.iter().any(|a| a == &ann) {
                    u.signals.annotations.push(ann);
                }
                route_defs.insert(name.to_owned(), (verb, path));
            }
        }
    }
    let has_openapi_call = nodes(root).any(|n| {
        n.kind() == "call_expression" && field(n, "function", s).ends_with(".openapi")
    });
    if !has_hono && !has_openapi_call {
        return;
    }
    let mut apps = std::collections::HashMap::<String, String>::new();
    for n in nodes(root).filter(|n| n.kind() == "variable_declarator") {
        let name = field(n, "name", s);
        let Some(value) = n.child_by_field_name("value") else {
            continue;
        };
        let raw = text(value, s);
        if raw.contains("new Hono")
            || raw.contains("new OpenAPIHono")
            || raw.contains("createRouter(")
            || raw.contains(".basePath(")
        {
            let mut prefix = String::new();
            for c in nodes(value).filter(|v| v.kind() == "call_expression") {
                if field(c, "function", s).ends_with(".basePath") {
                    if let Some(p) = args(c).first().and_then(|v| string(*v, s)) {
                        prefix = p;
                    }
                }
            }
            apps.insert(name.to_owned(), prefix);
        }
    }
    for n in nodes(root).filter(|n| n.kind() == "call_expression") {
        let Some((owner, op)) = field(n, "function", s).rsplit_once('.') else {
            continue;
        };
        let a = args(n);
        if op == "openapi" && a.len() >= 2 {
            let route_arg = a[0];
            let cb = a[1];
            let (verb, sub) = if route_arg.kind() == "call_expression" {
                match extract_create_route(route_arg, s) {
                    Some(v) => v,
                    None => continue,
                }
            } else {
                let rtxt = text(route_arg, s).trim();
                if let Some((v, p)) = route_defs.get(rtxt) {
                    (v.clone(), p.clone())
                } else if !rtxt.is_empty() {
                    ("ANY".into(), format!("/__openapi__/{rtxt}"))
                } else {
                    continue;
                }
            };
            let root_owner = owner.split(['.', '(']).next().unwrap_or(owner);
            let base = apps.get(root_owner).map(String::as_str).unwrap_or("");
            let path = if base.is_empty() || sub.starts_with("/__openapi__/") {
                sub
            } else {
                format!("{}{}", base.trim_end_matches('/'), sub)
            };
            attach_ts_route_handler(u, &verb, &path, cb, s);
            continue;
        }
        let root_owner = owner.split(['.', '(']).next().unwrap_or(owner);
        let Some(base) = apps.get(root_owner) else {
            continue;
        };
        let verb = op.to_uppercase();
        if !http(&verb) && verb != "ALL" {
            continue;
        }
        let (Some(sub), Some(cb)) = (a.first().and_then(|v| string(*v, s)), a.last().copied())
        else {
            continue;
        };
        let path = if base.is_empty() {
            sub
        } else {
            format!("{}{}", base.trim_end_matches('/'), sub)
        };
        attach_ts_route_handler(u, &verb, &path, cb, s);
    }
}

fn koa(root: Node, s: &str, u: &mut CodeUnit) {
    let router_ctors: HashSet<String> = u
        .signals
        .imports
        .iter()
        .filter(|i| matches!(i.source.as_str(), "@koa/router" | "koa-router"))
        .map(|i| i.local.clone())
        .collect();
    if router_ctors.is_empty() {
        return;
    }
    let mut routers = std::collections::HashMap::<String, String>::new();
    for n in nodes(root).filter(|n| n.kind() == "variable_declarator") {
        let name = field(n, "name", s);
        let Some(value) = n.child_by_field_name("value") else {
            continue;
        };
        if value.kind() == "new_expression" {
            let ctor = field(value, "constructor", s);
            if router_ctors.contains(ctor) {
                let mut prefix = String::new();
                if let Some(opt) = args(value).first() {
                    for p in children(*opt).into_iter().filter(|p| p.kind() == "pair") {
                        if literal(field(p, "key", s)) == "prefix" {
                            if let Some(v) = p.child_by_field_name("value").and_then(|v| string(v, s))
                            {
                                prefix = v;
                            }
                        }
                    }
                }
                routers.insert(name.to_owned(), prefix);
            }
        }
    }
    for n in nodes(root).filter(|n| n.kind() == "call_expression") {
        let Some((owner, op)) = field(n, "function", s).rsplit_once('.') else {
            continue;
        };
        if op == "prefix" {
            if let (Some(slot), Some(p)) = (
                routers.get_mut(owner),
                args(n).first().and_then(|v| string(*v, s)),
            ) {
                *slot = p;
            }
            continue;
        }
        let Some(base) = routers.get(owner).cloned() else {
            continue;
        };
        let verb = op.to_uppercase();
        if !http(&verb) && verb != "ALL" {
            continue;
        }
        let a = args(n);
        let (Some(sub), Some(cb)) = (a.first().and_then(|v| string(*v, s)), a.last().copied())
        else {
            continue;
        };
        let path = if base.is_empty() {
            sub
        } else {
            format!("{}{}", base.trim_end_matches('/'), sub)
        };
        attach_ts_route_handler(u, &verb, &path, cb, s);
    }
}

fn trpc(root: Node, s: &str, u: &mut CodeUnit) {
    let has_trpc = u
        .signals
        .imports
        .iter()
        .any(|i| i.source.contains("@trpc/server") || i.imported.contains("Router") || i.imported.contains("Procedure"));
    if !has_trpc {
        return;
    }
    for n in nodes(root).filter(|n| n.kind() == "call_expression") {
        let f = field(n, "function", s);
        let func_name = f.rsplit('.').next().unwrap_or(f);
        if !matches!(func_name, "router" | "createTRPCRouter" | "mergeRouters") {
            continue;
        }
        let Some(obj) = args(n).first().copied().filter(|v| v.kind() == "object") else {
            continue;
        };
        for pair in children(obj).into_iter().filter(|p| p.kind() == "pair") {
            let proc_name = literal(field(pair, "key", s));
            let Some(val) = pair.child_by_field_name("value") else {
                continue;
            };
            let raw = text(val, s);
            let verb = if raw.contains(".mutation(") {
                "POST"
            } else if raw.contains(".query(") {
                "GET"
            } else if raw.contains(".subscription(") {
                "SUB"
            } else {
                continue;
            };
            let path = format!("/trpc/{proc_name}");
            let cb = nodes(val)
                .filter(|c| c.kind() == "call_expression")
                .find(|c| {
                    let cf = field(*c, "function", s);
                    cf.ends_with(".query") || cf.ends_with(".mutation") || cf.ends_with(".subscription")
                })
                .and_then(|c| args(c).first().copied());
            if let Some(cb) = cb {
                attach_ts_route_handler(u, verb, &path, cb, s);
            } else {
                route(u, verb, &path, proc_name);
            }
        }
    }
}

fn knex(root: Node, s: &str, u: &mut CodeUnit) {
    let mut knex_vars: HashSet<String> = HashSet::new();
    for i in u.signals.imports.iter().filter(|i| i.source == "knex" || i.source.ends_with("/knex")) {
        knex_vars.insert(i.local.clone());
    }
    for n in nodes(root).filter(|n| n.kind() == "variable_declarator") {
        let name = field(n, "name", s);
        if let Some(val) = n.child_by_field_name("value") {
            let raw = text(val, s);
            if raw.contains("knex") || raw.contains("Knex") {
                knex_vars.insert(name.to_owned());
            }
        }
    }
    // Also recognize function parameter `knex` / `db`
    for n in nodes(root).filter(|n| matches!(n.kind(), "function_declaration" | "function_expression" | "arrow_function")) {
        if let Some(params) = n.child_by_field_name("parameters") {
            for p in children(params) {
                let pname = text(p, s).split(':').next().unwrap_or("").trim();
                if matches!(pname, "knex" | "db") {
                    knex_vars.insert(pname.to_owned());
                }
            }
        }
    }
    if knex_vars.is_empty() && !s.contains("knex(") && !s.contains(".knex(") {
        return;
    }
    for n in nodes(root).filter(|n| n.kind() == "call_expression") {
        let f = field(n, "function", s);
        let tail = f.rsplit('.').next().unwrap_or(f);
        if tail == "knex" || knex_vars.contains(tail) {
            if let Some(tbl) = args(n).first().and_then(|v| string(*v, s)) {
                if !tbl.is_empty() && !tbl.contains(' ') {
                    let key = enclosing_method(n, s, u);
                    table(
                        u,
                        exits::point(
                            ExitKind::Table,
                            "knex",
                            &key,
                            "QUERY",
                            Some(&tbl),
                            n.start_position().row + 1,
                        ),
                    );
                }
            }
        }
    }
}

fn electron(root: Node, s: &str, u: &mut CodeUnit) {
    let has_electron = u
        .signals
        .imports
        .iter()
        .any(|i| i.source == "electron")
        || s.contains("require('electron')")
        || s.contains("require(\"electron\")");
    if !has_electron && !s.contains("ipcMain") && !s.contains("ipcRenderer") && !s.contains("contextBridge") {
        return;
    }
    let mut has_browser_window = false;
    for n in nodes(root).filter(|n| n.kind() == "call_expression") {
        let f = field(n, "function", s);
        let Some((owner, op)) = f.rsplit_once('.') else {
            continue;
        };
        let a = args(n);
        if owner == "ipcMain" && matches!(op, "handle" | "handleOnce" | "on" | "once") {
            if let (Some(channel), Some(cb)) = (
                a.first().and_then(|v| string(*v, s)),
                a.get(1).copied(),
            ) {
                let path = format!("/ipc/{}", channel.trim_start_matches('/'));
                attach_ts_route_handler(u, "IPC", &path, cb, s);
            }
        } else if owner == "app" && (op == "whenReady" || (op == "on" && a.first().and_then(|v| string(*v, s)).as_deref() == Some("ready"))) {
            has_browser_window = true;
        } else if owner == "ipcRenderer" && matches!(op, "invoke" | "send" | "sendSync") {
            if u.kind == "support" || u.kind.is_empty() {
                u.kind = "api".into();
            }
        } else if owner == "contextBridge" && op == "exposeInMainWorld" {
            if !u.signals.annotations.iter().any(|a| a == "electron-preload") {
                u.signals.annotations.push("electron-preload".into());
            }
        }
    }
    if has_browser_window && u.routes.is_empty() {
        let handler = u.methods.first().map(|m| m.name.clone()).unwrap_or_else(|| "main".into());
        route(u, "STARTUP", "/electron/main", &handler);
    }
}

fn react_native(root: Node, s: &str, u: &mut CodeUnit) {
    for n in nodes(root).filter(|n| {
        matches!(n.kind(), "jsx_opening_element" | "jsx_self_closing_element")
            && field(*n, "name", s).ends_with(".Screen")
    }) {
        let (mut name_val, mut comp_val) = (None, None);
        for prop in children(n)
            .into_iter()
            .filter(|p| p.kind() == "jsx_attribute")
        {
            let (Some(key), Some(val)) = (prop.named_child(0), prop.named_child(1)) else {
                continue;
            };
            match text(key, s) {
                "name" if val.kind() == "string" => name_val = Some(literal(text(val, s))),
                "component" => {
                    comp_val = nodes(val)
                        .find(|v| v.kind() == "identifier")
                        .map(|v| text(v, s));
                }
                _ => {}
            }
        }
        if let Some(screen) = name_val {
            let path = format!("/{}", screen.trim_start_matches('/'));
            u.routes.push(crate::model::Route {
                raw_path: None,
                path,
                component: comp_val.map(str::to_owned),
                handler: comp_val.unwrap_or(screen).to_owned(),
                method: "SCREEN".into(),
            });
            u.kind = "router".into();
        }
    }
    for n in nodes(root).filter(|n| n.kind() == "call_expression") {
        let f = field(n, "function", s);
        let tail = f.rsplit('.').next().unwrap_or(f);
        if matches!(
            tail,
            "createNativeStackNavigator"
                | "createStackNavigator"
                | "createBottomTabNavigator"
                | "createDrawerNavigator"
                | "createMaterialTopTabNavigator"
        ) {
            if let Some(cfg) = args(n).first().copied().filter(|v| v.kind() == "object") {
                if let Some(screens_obj) = children(cfg)
                    .into_iter()
                    .filter(|p| p.kind() == "pair")
                    .find(|p| literal(field(*p, "key", s)) == "screens")
                    .and_then(|p| p.child_by_field_name("value"))
                    .filter(|v| v.kind() == "object")
                {
                    for pair in children(screens_obj).into_iter().filter(|p| p.kind() == "pair") {
                        let screen_name = literal(field(pair, "key", s));
                        let Some(val) = pair.child_by_field_name("value") else {
                            continue;
                        };
                        let comp = if val.kind() == "identifier" {
                            Some(text(val, s).to_owned())
                        } else {
                            nodes(val)
                                .filter(|p| p.kind() == "pair" && literal(field(*p, "key", s)) == "screen")
                                .find_map(|p| {
                                    p.child_by_field_name("value")
                                        .filter(|v| v.kind() == "identifier")
                                        .map(|v| text(v, s).to_owned())
                                })
                        };
                        if !screen_name.is_empty() {
                            let path = format!("/{}", screen_name.trim_start_matches('/'));
                            u.routes.push(crate::model::Route {
                                raw_path: None,
                                path,
                                component: comp.clone(),
                                handler: comp.unwrap_or_else(|| screen_name.to_owned()),
                                method: "SCREEN".into(),
                            });
                            u.kind = "router".into();
                        }
                    }
                }
            }
        } else if tail == "createStaticNavigation" && u.kind != "router" {
            u.kind = "router".into();
        } else if f == "AppRegistry.registerComponent" {
            u.kind = "bootstrap".into();
        } else if f.starts_with("AsyncStorage.") {
            if u.kind == "support" || u.kind.is_empty() {
                u.kind = "storage".into();
            }
        }
    }
}

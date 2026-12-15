use anyhow::{Context, Result};
use codial_domain::analysis::*;
use regex::Regex;
use std::{collections::HashMap, sync::LazyLock};
use tree_sitter::{Node, Parser};
mod vue;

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
        Regex::new(r#"\b(?:path|value)\s*=\s*(\{(?:[^"}]|"[^"]*")*\}|"[^"]*")"#).unwrap()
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
fn spring_routes(prefixes: &[&str], ann: &[(&str, &str)], handler: &str) -> Vec<Route> {
    static VERB: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"RequestMethod\.(GET|PUT|POST|DELETE|PATCH|OPTIONS|HEAD)\b").unwrap()
    });
    let mut result = Vec::new();
    for &(annotation, arguments) in ann {
        let verbs = match annotation {
            "RequestMapping" => {
                let mut verbs: Vec<_> = VERB
                    .captures_iter(arguments)
                    .map(|c| c[1].to_owned())
                    .collect();
                if verbs.is_empty() {
                    verbs.push("GET".into());
                }
                verbs
            }
            "GetMapping" | "PutMapping" | "DeleteMapping" | "PostMapping" | "PatchMapping" => {
                vec![annotation.trim_end_matches("Mapping").to_uppercase()]
            }
            _ => continue,
        };
        for prefix in prefixes {
            for part in paths(arguments) {
                let path = format!(
                    "/{}",
                    [prefix.trim_matches('/'), part.trim_matches('/')]
                        .into_iter()
                        .filter(|p| !p.is_empty())
                        .collect::<Vec<_>>()
                        .join("/")
                );
                for method in &verbs {
                    result.push(Route {
                        method: method.clone(),
                        path: path.clone(),
                        handler: handler.to_owned(),
                        component: None,
                    });
                }
            }
        }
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
    let mut requests = Vec::new();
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
                    if child.kind() == "call_expression" {
                        if let Some(request) = http_request(child, called, source) {
                            if !requests.contains(&request) {
                                requests.push(request);
                            }
                        }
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
fn java(root: Node<'_>, source: &str, u: &mut CodeUnit) {
    let declarations: Vec<_> = children(root)
        .into_iter()
        .filter(|n| {
            matches!(
                n.kind(),
                "class_declaration"
                    | "interface_declaration"
                    | "record_declaration"
                    | "enum_declaration"
            )
        })
        .collect();
    let Some(&decl) = declarations
        .iter()
        .find(|c| field(**c, "name", source) == u.symbol)
        .or_else(|| declarations.first())
    else {
        return;
    };
    u.symbol = field(decl, "name", source).to_owned();
    u.signals.interface = decl.kind() == "interface_declaration";
    for import in children(root)
        .into_iter()
        .filter(|c| c.kind() == "import_declaration")
    {
        let raw = text(import, source)
            .trim_start_matches("import")
            .trim_end_matches(';')
            .trim();
        if raw.starts_with("static ") {
            continue;
        }
        if let Some((_, local)) = raw.rsplit_once('.') {
            u.signals.imports.push(Import {
                source: raw.into(),
                local: local.into(),
                imported: local.into(),
            });
        }
    }
    let package = children(root)
        .into_iter()
        .find(|c| c.kind() == "package_declaration")
        .and_then(|n| n.named_child(0))
        .map(|v| text(v, source));
    u.fqn = package
        .map(|p| format!("{}.{}", p, u.symbol))
        .unwrap_or_else(|| u.symbol.clone());
    let annotations = annotations(decl, source);
    u.signals.annotations = annotations.iter().map(|(s, _)| s.to_string()).collect();
    for &(name, args) in &annotations {
        if matches!(name, "TableName" | "Table" | "Document") {
            if let Some(key) = args.split('"').nth(1).filter(|s| !s.is_empty()) {
                u.tables.push(TableRef {
                    key: key.into(),
                    via: "orm".into(),
                    belong: "primary".into(),
                });
            }
        }
    }
    let feign = annotations.iter().find(|(s, _)| *s == "FeignClient");
    static FEIGN_PATH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"\bpath\s*=\s*"([^"]*)""#).unwrap());
    let base = annotations
        .iter()
        .find(|(s, _)| *s == "RequestMapping")
        .map(|(_, args)| paths(args))
        .or_else(|| {
            feign.and_then(|(_, args)| FEIGN_PATH.captures(args)?.get(1).map(|v| vec![v.as_str()]))
        })
        .unwrap_or_else(|| vec![""]);
    for child in children(decl) {
        if matches!(
            child.kind(),
            "superclass" | "super_interfaces" | "extends_interfaces"
        ) {
            for ty in nodes(child).filter(|n| {
                n.kind() == "type_identifier"
                    && !n.parent().is_some_and(|p| p.kind() == "type_arguments")
            }) {
                u.signals.super_types.push(text(ty, source).into());
            }
        }
    }
    let Some(body) = decl.child_by_field_name("body") else {
        return;
    };
    if decl.kind() == "record_declaration" {
        u.fields = parameters(decl, source);
    }
    for member in children(body)
        .into_iter()
        .filter(|c| c.kind() == "field_declaration")
    {
        let ty = field(member, "type", source);
        for var in children(member)
            .into_iter()
            .filter(|c| c.kind() == "variable_declarator")
        {
            u.fields.push(Parameter {
                name: field(var, "name", source).into(),
                ty: ty.into(),
            });
        }
    }
    let methods: Vec<_> = children(body)
        .into_iter()
        .filter(|c| c.kind() == "method_declaration")
        .collect();
    let mut counts = HashMap::new();
    for &member in &methods {
        *counts.entry(field(member, "name", source)).or_insert(0) += 1;
    }
    for member in methods {
        let name = field(member, "name", source);
        let mut parsed = method(member, name, source, &u.fields);
        if counts[name] > 1 {
            let params = parsed
                .params
                .iter()
                .map(|p| p.ty.replace(' ', ""))
                .collect::<Vec<_>>();
            parsed.key = Some(format!("{name}({})", params.join(",")));
        }
        let ann = super::syntax::annotations(member, source);
        for &(tag, args) in &ann {
            if matches!(tag, "Select" | "Insert" | "Update" | "Delete") {
                parsed.tables.extend(crate::sql::references(args, "sql"));
            }
        }
        u.tables.extend(parsed.tables.iter().cloned());
        let routes = spring_routes(&base, &ann, parsed.key());
        if feign.is_some() {
            parsed
                .requests
                .extend(routes.into_iter().map(|r| HttpRequest {
                    method: r.method,
                    path: r.path,
                }));
            u.requests.extend(parsed.requests.iter().cloned());
        } else {
            u.routes.extend(routes);
        }
        u.methods.push(parsed);
    }
    let has = |names: &[&str]| annotations.iter().any(|(name, _)| names.contains(name));
    let inherits = |names: &[&str]| {
        u.signals
            .super_types
            .iter()
            .any(|s| names.contains(&s.as_str()))
    };
    let component = |layer| Role::Component { layer };
    let conversion_mapper = has(&["Mapper"])
        && (u
            .signals
            .imports
            .iter()
            .any(|i| i.source == "org.mapstruct.Mapper")
            || children(decl)
                .into_iter()
                .filter(|m| m.kind() == "modifiers")
                .flat_map(children)
                .any(|a| field(a, "name", source) == "org.mapstruct.Mapper"));
    let (kind, role) = if conversion_mapper {
        ("support", Role::Support)
    } else if feign.is_some() {
        ("client", component(Layer::Foundation))
    } else if has(&["Controller", "RestController"]) || !u.routes.is_empty() {
        ("controller", component(Layer::Entry))
    } else if has(&["Repository", "Mapper"])
        || !u.tables.is_empty() && u.signals.interface
        || inherits(&[
            "BaseMapper",
            "JpaRepository",
            "CrudRepository",
            "PagingAndSortingRepository",
            "MongoRepository",
        ])
    {
        ("repository", component(Layer::Foundation))
    } else if has(&["Service"]) || inherits(&["ServiceImpl", "IService"]) {
        ("service", component(Layer::Function))
    } else if has(&["Entity", "TableName", "Document", "Embeddable"]) {
        ("po", Role::Data)
    } else if has(&[
        "Configuration",
        "SpringBootApplication",
        "ConfigurationProperties",
        "ControllerAdvice",
        "RestControllerAdvice",
    ]) {
        ("config", Role::Support)
    } else if u.symbol.ends_with("Service") || u.symbol.ends_with("ServiceImpl") {
        ("service", component(Layer::Function))
    } else if u.symbol.ends_with("Mapper")
        || u.symbol.ends_with("Repository")
        || u.symbol.ends_with("Repo")
    {
        ("repository", component(Layer::Foundation))
    } else if let Some(kind) = ["request", "response", "dto", "vo", "po", "bo"]
        .into_iter()
        .find(|k| u.symbol.to_lowercase().ends_with(k))
    {
        (kind, Role::Data)
    } else if matches!(decl.kind(), "record_declaration" | "enum_declaration")
        || has(&["Data", "Value"])
    {
        ("dto", Role::Data)
    } else if decl.kind() == "interface_declaration" {
        ("interface", Role::Unclassified)
    } else if ["Utils", "Util", "Helper", "Converter"]
        .iter()
        .any(|s| u.symbol.ends_with(s))
    {
        ("support", Role::Support)
    } else {
        ("support", Role::Unclassified)
    };
    u.kind = kind.into();
    u.role = role;
}

fn literal(s: &str) -> &str {
    s.trim_matches(['\'', '"', '`'])
}
fn file_symbol(path: &str) -> &str {
    let s = path.rsplit('/').next().unwrap_or(path);
    s.rsplit_once('.').map_or(s, |(name, _)| name)
}
fn http_request(n: Node<'_>, callee: &str, source: &str) -> Option<HttpRequest> {
    let mut verb = match callee.split_once('.') {
        Some(("axios" | "http" | "request" | "api" | "client" | "service" | "instance", action)) => {
            action.to_uppercase()
        }
        None if matches!(callee, "fetch" | "axios" | "request" | "useFetch") => "GET".to_string(),
        _ => return None,
    };
    let mut path: Option<String> = None;
    let url = |value: Node<'_>| {
        let raw = literal(text(value, source));
        // `${PREFIX}/orders` with a file-level `const PREFIX = '/api'`.
        if let Some(rest) = raw.strip_prefix("${") {
            if let Some((name, tail)) = rest.split_once('}') {
                if let Some(prefix) = constant(n, name.trim(), source) {
                    return format!("{prefix}{tail}");
                }
            }
        }
        raw.to_string()
    };
    let args = n.child_by_field_name("arguments")?;
    for arg in children(args) {
        match arg.kind() {
            "string" | "template_string" if path.is_none() => path = Some(url(arg)),
            "object" => {
                for pair in children(arg).into_iter().filter(|p| p.kind() == "pair") {
                    let value = pair.child_by_field_name("value")?;
                    if !matches!(value.kind(), "string" | "template_string") {
                        continue;
                    }
                    match literal(field(pair, "key", source)) {
                        "url" => path = Some(url(value)),
                        "method" => verb = literal(text(value, source)).to_uppercase(),
                        _ => (),
                    }
                }
            }
            _ => (),
        }
    }
    let path = path?;
    if !path.starts_with('/')
        || !matches!(
            verb.as_str(),
            "GET" | "POST" | "DELETE" | "PATCH" | "PUT" | "HEAD" | "OPTIONS"
        )
    {
        return None;
    }
    Some(HttpRequest { method: verb, path })
}
/// A file-level string constant such as `const PREFIX = '/api'`.
fn constant<'a>(n: Node<'_>, name: &str, source: &'a str) -> Option<&'a str> {
    let mut root = n;
    while let Some(p) = root.parent() {
        root = p;
    }
    children(root)
        .into_iter()
        .filter_map(|d| {
            if d.kind() == "export_statement" {
                d.child_by_field_name("declaration")
            } else {
                Some(d)
            }
        })
        .filter(|d| matches!(d.kind(), "lexical_declaration" | "variable_declaration"))
        .flat_map(children)
        .filter(|v| v.kind() == "variable_declarator" && field(*v, "name", source) == name)
        .find_map(|v| {
            v.child_by_field_name("value")
                .filter(|s| s.kind() == "string")
                .map(|s| literal(text(s, source)))
        })
}

/// `export * from './x'` and `export { a as b } from './x'`.
fn frontend_reexport(n: Node<'_>, source: &str, u: &mut CodeUnit) {
    let path = literal(field(n, "source", source));
    if path.is_empty() || !path.starts_with(['.', '@', '/', '~']) {
        return;
    }
    let mut push = |local: &str, imported: &str| {
        u.signals.reexports.push(Import {
            source: path.into(),
            local: local.into(),
            imported: imported.into(),
        })
    };
    let specifiers: Vec<_> = nodes(n).filter(|c| c.kind() == "export_specifier").collect();
    if specifiers.is_empty() {
        push("*", "*");
    }
    for s in specifiers {
        let name = field(s, "name", source);
        let alias = field(s, "alias", source);
        push(if alias.is_empty() { name } else { alias }, name);
    }
    u.referenced_symbols.push(file_symbol(path).into());
}

fn frontend_import(n: Node<'_>, source: &str, u: &mut CodeUnit) {
    let path = literal(field(n, "source", source));
    if !path.starts_with(['.', '@', '/', '~']) {
        return;
    }
    let mut add = |local: &str, imported: &str| {
        if !local.is_empty() {
            u.signals.imports.push(Import {
                source: path.into(),
                local: local.into(),
                imported: imported.into(),
            });
        }
    };
    for item in nodes(n) {
        match item.kind() {
            "import_specifier" => {
                let name = field(item, "name", source);
                let alias = field(item, "alias", source);
                add(if alias.is_empty() { name } else { alias }, name);
            }
            "namespace_import" => {
                if let Some(id) = item.named_child(0) {
                    add(text(id, source), "*")
                }
            }
            "identifier" if item.parent().is_some_and(|p| p.kind() == "import_clause") => {
                add(text(item, source), "default")
            }
            _ => (),
        }
    }
    u.referenced_symbols.push(file_symbol(path).into());
}

fn route_path<'a>(object: Node<'_>, source: &'a str) -> Option<&'a str> {
    children(object).into_iter().find_map(|p| {
        if p.kind() != "pair" || literal(field(p, "key", source)) != "path" {
            return None;
        }
        let v = p.child_by_field_name("value")?;
        (v.kind() == "string").then(|| literal(text(v, source)))
    })
}
fn nested_route(mut object: Node<'_>, source: &str) -> Option<String> {
    let mut path = route_path(object, source)?.to_string();
    while !path.starts_with('/') {
        let Some(pair) = object
            .parent()
            .filter(|n| n.kind() == "array")
            .and_then(|a| a.parent())
            .filter(|p| p.kind() == "pair" && literal(field(*p, "key", source)) == "children")
        else {
            break;
        };
        object = pair.parent()?;
        let base = route_path(object, source)?;
        path = if path.is_empty() {
            base.to_owned()
        } else {
            format!("{}/{}", base.trim_end_matches('/'), path)
        };
    }
    Some(path)
}

fn frontend(root: Node<'_>, source: &str, u: &mut CodeUnit) {
    let mut is_router = false;
    let mut store = false;
    let mut pure_state = false;
    let mut app = false;
    let mut mounted = false;
    let mut request = false;
    let mut guard = false;
    let mut http_client = false;
    for n in nodes(root) {
        match n.kind() {
            "import_statement" => frontend_import(n, source, u),
            "export_statement" if n.child_by_field_name("source").is_some() => {
                frontend_reexport(n, source, u)
            }
            "call_expression" => {
                let callee = field(n, "function", source);
                app |= matches!(callee, "createApp" | "createSSRApp");
                mounted |= callee.ends_with(".mount");
                pure_state |= callee == "defineStore" && vue::state_only(n, source);
                is_router |= matches!(
                    callee,
                    "createRouter" | "createBrowserRouter" | "createHashRouter"
                );
                guard |= [".beforeEach", ".beforeResolve", ".afterEach"]
                    .iter()
                    .any(|hook| callee.ends_with(hook));
                http_client |= matches!(callee, "axios.create" | "ofetch.create" | "ky.create");
                store |= matches!(callee, "defineStore" | "configureStore" | "createSlice");
                if let Some(http) = http_request(n, callee, source) {
                    request = true;
                    if !u.requests.contains(&http) {
                        u.requests.push(http);
                    }
                }
                request |= matches!(callee, "fetch" | "axios" | "request" | "useFetch")
                    || callee.starts_with("axios.");
            }
            "function_declaration"
            | "method_definition"
            | "arrow_function"
            | "function_expression" => {
                let name = if matches!(n.kind(), "arrow_function" | "function_expression") {
                    let Some(parent) = n.parent() else { continue };
                    match parent.kind() {
                        "variable_declarator" => field(parent, "name", source),
                        // `component: () => import(...)` inside a route record is
                        // a lazy loader, not behaviour of the router file.
                        "pair"
                            if parent
                                .parent()
                                .is_some_and(|o| route_path(o, source).is_some()) =>
                        {
                            continue
                        }
                        "pair" => field(parent, "key", source),
                        _ => continue,
                    }
                } else {
                    field(n, "name", source)
                };
                if !name.is_empty() {
                    u.methods.push(method(n, name, source, &[]));
                }
            }
            _ => (),
        }
    }
    for n in nodes(root).filter(|c| c.kind() == "object") {
        let Some(path) = nested_route(n, source) else {
            continue;
        };
        if u.stack == "vue" && vue::default_child(n, source) {
            continue;
        }
        // A record with children is a layout wrapper (Shell + <router-view>);
        // its children are the pages users actually navigate to.
        if has_children(n, source) {
            continue;
        }
        let mut target = None;
        for property in children(n).into_iter().filter(|p| p.kind() == "pair") {
            let Some(value) = property.child_by_field_name("value") else {
                continue;
            };
            match literal(field(property, "key", source)) {
                "component" | "Component" | "element" => {
                    target = if let Some(s) = nodes(value).find(|v| {
                        v.kind() == "string"
                            && v.parent()
                                .and_then(|a| a.parent())
                                .is_some_and(|call| field(call, "function", source) == "import")
                    }) {
                        Some(literal(text(s, source)))
                    } else {
                        nodes(value)
                            .find(|v| v.kind() == "identifier")
                            .map(|v| text(v, source))
                    };
                }
                _ => (),
            }
        }
        if let Some(name) = target {
            let component = u
                .signals
                .imports
                .iter()
                .find(|i| i.local == name)
                .map(|i| i.source.as_str())
                .or_else(|| name.starts_with(['.', '@', '/']).then_some(name));
            let symbol = component.map(file_symbol).unwrap_or(name);
            if !u.methods.iter().any(|m| m.name == path) {
                // Route records are the router's endpoints, like a
                // controller's @GetMapping methods.
                u.methods.push(Method {
                    name: path.clone(),
                    key: None,
                    params: vec![],
                    annotations: vec!["route".into()],
                    calls: vec![],
                    visibility: "public".into(),
                    returns: Some(symbol.into()),
                    helper: false,
                    requests: vec![],
                    tables: vec![],
                });
            }
            u.routes.push(Route {
                method: "GET".into(),
                path,
                handler: symbol.into(),
                component: component.map(str::to_owned),
            });
            u.referenced_symbols.push(symbol.into());
        }
    }
    if !u.file.ends_with(".vue") && !u.file.ends_with("sx") {
        u.fields = typescript_fields(root, source);
    }
    let (kind, role) = frontend_role(
        u,
        FrontendSignals {
            router: is_router,
            bootstrap: app && mounted,
            guard,
            store,
            pure_state,
            request: request || http_client,
        },
    );
    u.kind = kind.into();
    u.role = role;
}

struct FrontendSignals {
    router: bool,
    bootstrap: bool,
    guard: bool,
    store: bool,
    pure_state: bool,
    request: bool,
}

const API_DIRS: &[&str] = &["api", "apis", "endpoints", "requests", "services", "http"];
const API_NAMES: &[&str] = &["api", "apis", "request", "requests", "http", "endpoints", "service", "services"];
const DATA_DIRS: &[&str] = &["types", "typings", "models", "interfaces", "schemas", "dto", "entities"];
const DATA_NAMES: &[&str] = &[
    "types", "type", "typings", "models", "model", "interfaces", "schema", "schemas", "dto", "entity",
    "entities",
];
const SUPPORT_DIRS: &[&str] = &[
    "utils", "util", "helpers", "constants", "config", "configs", "lib", "directives", "plugins",
    "mock", "mocks", "i18n", "locales", "enums", "styles",
];
const SUPPORT_NAMES: &[&str] = &[
    "utils", "util", "helpers", "helper", "constants", "constant", "const", "config", "mock", "mocks",
    "enums", "enum", "format", "formatter", "formatters", "meta", "menu", "menus", "theme", "directive",
    "directives", "plugin", "plugins", "env", "settings", "cron",
];

/// Front-end layers mirror the back end:
/// entry = router / bootstrap / navigation guard, function = routed pages,
/// stores and business composables, foundation = HTTP api modules,
/// data = types and state-only stores, support = UI components, layouts,
/// UI composables and utilities.
fn frontend_role(u: &CodeUnit, s: FrontendSignals) -> (&'static str, Role) {
    let component = |layer| Role::Component { layer };
    let parts: Vec<String> = u.file.split('/').map(str::to_lowercase).collect();
    let dirs = &parts[..parts.len().saturating_sub(1)];
    let in_dir = |names: &[&str]| dirs.iter().any(|d| names.contains(&d.as_str()));
    // `user.types.ts`, `collect-log-meta.ts`, `chart_theme.ts` all end in a role word.
    let stem = file_symbol(&u.file).to_lowercase();
    let named = |names: &[&str]| {
        names.iter().any(|n| {
            stem == *n
                || [".", "-", "_"]
                    .iter()
                    .any(|sep| stem.ends_with(&format!("{sep}{n}")))
        })
    };
    let sfc = u.file.ends_with(".vue") || u.file.ends_with("sx");
    if s.router || !u.routes.is_empty() {
        ("router", component(Layer::Entry))
    } else if s.bootstrap {
        ("bootstrap", component(Layer::Entry))
    } else if s.guard {
        ("guard", component(Layer::Entry))
    } else if sfc && (in_dir(&["layouts", "layout"]) || stem == "app") {
        ("layout", Role::Support)
    } else if sfc
        && !in_dir(&["components", "widgets"])
        && in_dir(&["views", "pages", "screens"])
    {
        ("view", component(Layer::Function))
    } else if s.pure_state && !s.request {
        ("store", Role::Data)
    } else if s.store {
        ("store", component(Layer::Function))
    } else if sfc {
        ("component", Role::Support)
    } else if s.request {
        ("api", component(Layer::Foundation))
    } else if named(DATA_NAMES) {
        ("dto", Role::Data)
    } else if in_dir(API_DIRS) {
        ("api", component(Layer::Foundation))
    } else if u.symbol.starts_with("use") {
        ("composable", Role::Support)
    } else if in_dir(DATA_DIRS) {
        ("dto", Role::Data)
    } else if named(API_NAMES) {
        ("api", component(Layer::Foundation))
    } else if in_dir(SUPPORT_DIRS) || named(SUPPORT_NAMES) {
        ("support", Role::Support)
    } else if u.methods.is_empty() && !u.signals.reexports.is_empty() {
        ("barrel", Role::Support)
    } else {
        ("support", Role::Unclassified)
    }
}

fn typescript_fields(root: Node<'_>, source: &str) -> Vec<Parameter> {
    let mut groups: Vec<(&str, Vec<(&str, &str)>)> = Vec::new();
    for n in nodes(root) {
        let (owner, body) = match n.kind() {
            "interface_declaration" => (field(n, "name", source), n.child_by_field_name("body")),
            "type_alias_declaration" => (
                field(n, "name", source),
                n.child_by_field_name("value")
                    .filter(|v| v.kind() == "object_type"),
            ),
            _ => continue,
        };
        let Some(body) = body else { continue };
        let props: Vec<_> = children(body)
            .into_iter()
            .filter(|p| p.kind() == "property_signature")
            .filter_map(|p| {
                let name = literal(field(p, "name", source));
                (!name.is_empty()).then(|| {
                    (
                        name,
                        field(p, "type", source).trim_start_matches(':').trim(),
                    )
                })
            })
            .collect();
        if !props.is_empty() {
            groups.push((owner, props));
        }
    }
    let qualify = groups.len() > 1;
    groups
        .into_iter()
        .flat_map(|(owner, props)| {
            props.into_iter().map(move |(name, ty)| Parameter {
                name: if qualify && !owner.is_empty() {
                    format!("{owner}.{name}")
                } else {
                    name.into()
                },
                ty: ty.into(),
            })
        })
        .collect()
}

fn has_children(object: Node<'_>, source: &str) -> bool {
    children(object).into_iter().any(|p| {
        p.kind() == "pair"
            && literal(field(p, "key", source)) == "children"
            && p.child_by_field_name("value")
                .is_some_and(|v| children(v).iter().any(|c| c.kind() == "object"))
    })
}
fn python(root: Node<'_>, source: &str, u: &mut CodeUnit) {
    for n in nodes(root) {
        match n.kind() {
            "function_definition" => {
                let name = field(n, "name", source);
                u.methods.push(method(n, name, source, &[]));
                if let Some(decorated) = n.parent().filter(|p| p.kind() == "decorated_definition") {
                    for decorator in children(decorated)
                        .into_iter()
                        .filter(|d| d.kind() == "decorator")
                    {
                        let Some(call) = decorator.named_child(0) else {
                            continue;
                        };
                        let verb = field(call, "function", source)
                            .rsplit('.')
                            .next()
                            .unwrap_or("");
                        if !matches!(verb, "get" | "post" | "put" | "delete" | "patch" | "route") {
                            continue;
                        }
                        let Some(s) = nodes(call).find(|c| c.kind() == "string") else {
                            continue;
                        };
                        u.routes.push(Route {
                            path: literal(text(s, source)).into(),
                            component: None,
                            handler: name.into(),
                            method: if verb == "route" {
                                "GET".into()
                            } else {
                                verb.to_uppercase()
                            },
                        });
                    }
                }
            }
            "import_from_statement" | "import_statement" => {
                for item in nodes(n).filter(|c| c.kind() == "identifier") {
                    u.referenced_symbols.push(text(item, source).into());
                }
            }
            _ => (),
        }
    }
    let (kind, role) = if !u.routes.is_empty() {
        (
            "router",
            Role::Component {
                layer: Layer::Entry,
            },
        )
    } else if u.file.contains("service") {
        (
            "service",
            Role::Component {
                layer: Layer::Function,
            },
        )
    } else if u.file.contains("repo") || u.file.contains("dao") {
        (
            "repository",
            Role::Component {
                layer: Layer::Foundation,
            },
        )
    } else if u.file.contains("schema") || u.file.contains("model") {
        ("dto", Role::Data)
    } else {
        ("support", Role::Unclassified)
    };
    u.kind = kind.into();
    u.role = role;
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
            scripts = SCRIPTS
                .captures_iter(src)
                .map(|c| c[1].to_owned())
                .collect::<Vec<_>>()
                .join("\n");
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
                java(root, source, unit);
                for ty in
                    nodes(root).filter(|c| matches!(c.kind(), "type_identifier" | "identifier"))
                {
                    let name = text(ty, source);
                    if name.starts_with(char::is_uppercase) {
                        unit.referenced_symbols.push(name.to_owned());
                    }
                }
            }
            "python" => python(root, source, unit),
            _ => {
                frontend(root, source, unit);
                if unit.stack == "vue" && !unit.signals.imports.is_empty() {
                    vue::setup(root, source, unit);
                    if unit.file.ends_with(".vue") {
                        vue::template(src, unit);
                    }
                }
            }
        }
        unit.referenced_symbols.sort();
        unit.referenced_symbols.dedup();
        unit.methods.sort_by_key(|m| m.helper);
        Ok(())
    }
}

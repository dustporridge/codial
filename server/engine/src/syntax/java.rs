use super::{annotations, children, field, method, nodes, parameters, paths, spring, text};
use codial_domain::analysis::*;
use regex::Regex;
use std::{collections::HashMap, sync::LazyLock};
use tree_sitter::Node;
fn spring_routes(prefixes: &[&str], ann: &[(&str, &str)], handler: &str) -> Vec<Route> {
    static VERB: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"RequestMethod\.(GET|PUT|POST|DELETE|PATCH|OPTIONS|HEAD)\b").unwrap()
    });
    static EXCHANGE_VERB: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"\bmethod\s*=\s*"(GET|PUT|POST|DELETE|PATCH|OPTIONS|HEAD)""#).unwrap()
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
                    verbs.push("ANY".into());
                }
                verbs
            }
            "HttpExchange" => {
                let mut verbs: Vec<_> = EXCHANGE_VERB
                    .captures_iter(arguments)
                    .map(|c| c[1].to_owned())
                    .collect();
                if verbs.is_empty() {
                    verbs.push("ANY".into());
                }
                verbs
            }
            "GetMapping" | "PutMapping" | "DeleteMapping" | "PostMapping" | "PatchMapping" => {
                vec![annotation.trim_end_matches("Mapping").to_uppercase()]
            }
            "GetExchange" | "PutExchange" | "DeleteExchange" | "PostExchange" | "PatchExchange" => {
                vec![annotation.trim_end_matches("Exchange").to_uppercase()]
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
pub(super) fn java(root: Node<'_>, source: &str, u: &mut CodeUnit, siblings: &mut Vec<CodeUnit>) {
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
    for &other in declarations.iter().filter(|&&n| n != decl) {
        let mut ty = u.clone();
        declaration(root, other, source, &mut ty);
        siblings.push(ty);
    }
    declaration(root, decl, source, u);
}

fn annotation_string_arg(args: &str, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(pos) = args.find(key) {
            let rest = args[pos + key.len()..].trim_start();
            if let Some(after_eq) = rest.strip_prefix('=') {
                if let Some(val) = after_eq.split('"').nth(1).filter(|s| !s.is_empty()) {
                    return Some(val.to_string());
                }
            }
        }
    }
    if !args.contains('=') {
        if let Some(val) = args.split('"').nth(1).filter(|s| !s.is_empty()) {
            return Some(val.to_string());
        }
    }
    None
}

fn qualifier_from_annotations(anns: &[(&str, &str)]) -> Option<String> {
    for &(name, args) in anns {
        if name == "Qualifier" {
            if let Some(v) = annotation_string_arg(args, &["value"]) {
                return Some(v);
            }
        } else if name == "Resource" {
            if let Some(v) = annotation_string_arg(args, &["name"]) {
                return Some(v);
            }
        }
    }
    None
}

fn extract_constructor_qualifiers(
    ctor: Node<'_>,
    source: &str,
    fields: &[Parameter],
    out: &mut std::collections::BTreeMap<String, String>,
) {
    let Some(params_node) = ctor.child_by_field_name("parameters") else {
        return;
    };
    let mut param_qualifiers = HashMap::new();
    for p in children(params_node)
        .into_iter()
        .filter(|c| c.kind() == "formal_parameter")
    {
        let anns = annotations(p, source);
        if let Some(q) = qualifier_from_annotations(&anns) {
            let pname = field(p, "name", source);
            if !pname.is_empty() {
                param_qualifiers.insert(pname.to_string(), q);
            }
        }
    }
    if param_qualifiers.is_empty() {
        return;
    }
    let field_names: std::collections::HashSet<&str> =
        fields.iter().map(|f| f.name.as_str()).collect();
    if let Some(body) = ctor.child_by_field_name("body") {
        for n in nodes(body).filter(|n| n.kind() == "assignment_expression") {
            let lhs = field(n, "left", source).trim();
            let rhs = field(n, "right", source).trim();
            if let Some(q) = param_qualifiers.get(rhs) {
                let target_field = lhs.strip_prefix("this.").unwrap_or(lhs);
                if field_names.contains(target_field) {
                    out.entry(target_field.to_string())
                        .or_insert_with(|| q.clone());
                }
            }
        }
    }
    for (pname, q) in param_qualifiers {
        if field_names.contains(pname.as_str()) {
            out.entry(pname).or_insert(q);
        }
    }
}

fn declaration(root: Node<'_>, decl: Node<'_>, source: &str, u: &mut CodeUnit) {
    for ty in nodes(decl).filter(|c| matches!(c.kind(), "type_identifier" | "identifier")) {
        let name = text(ty, source);
        if name.starts_with(char::is_uppercase) {
            u.referenced_symbols.push(name.to_owned());
        }
    }
    u.symbol = field(decl, "name", source).to_owned();
    u.doc = super::doc_first_sentence(decl, source);
    u.span = Some(LineSpan {
        start_line: decl.start_position().row + 1,
        end_line: decl.end_position().row + 1,
    });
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
        if matches!(
            name,
            "Service" | "Component" | "Repository" | "Controller" | "RestController" | "Qualifier"
        ) && u.signals.bean_name.is_none()
        {
            if let Some(bean) = annotation_string_arg(args, &["value", "name"]) {
                u.signals.bean_name = Some(bean);
            }
        }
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
    let http_exchange_class = annotations.iter().find(|(s, _)| *s == "HttpExchange");
    static FEIGN_PATH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"\bpath\s*=\s*"([^"]*)""#).unwrap());
    let base = annotations
        .iter()
        .find(|(s, _)| matches!(*s, "RequestMapping" | "HttpExchange"))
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
                let super_name = text(ty, source);
                u.signals.super_types.push(super_name.into());
                if matches!(
                    super_name,
                    "BaseMapper"
                        | "JpaRepository"
                        | "CrudRepository"
                        | "PagingAndSortingRepository"
                        | "MongoRepository"
                        | "IService"
                        | "ServiceImpl"
                ) {
                    if let Some(generic) = ty.parent().filter(|p| p.kind() == "generic_type") {
                        if let Some(args) = children(generic)
                            .into_iter()
                            .find(|c| c.kind() == "type_arguments")
                        {
                            // For ServiceImpl<Mapper, Entity>, entity is the 2nd type argument.
                            let arg_index = usize::from(super_name == "ServiceImpl");
                            let type_args: Vec<_> = children(args)
                                .into_iter()
                                .filter(|c| c.kind() == "type_identifier")
                                .collect();
                            if let Some(entity_node) = type_args.get(arg_index) {
                                let entity = text(*entity_node, source);
                                if !entity.is_empty()
                                    && !u.signals.entity_types.iter().any(|e| e == entity)
                                {
                                    u.signals.entity_types.push(entity.into());
                                }
                            }
                        }
                    }
                }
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
        let field_anns = super::annotations(member, source);
        let qualifier = qualifier_from_annotations(&field_anns);
        for var in children(member)
            .into_iter()
            .filter(|c| c.kind() == "variable_declarator")
        {
            let fname = field(var, "name", source);
            if let Some(q) = &qualifier {
                u.signals.field_qualifiers.insert(fname.into(), q.clone());
            }
            u.fields.push(Parameter {
                name: fname.into(),
                ty: ty.into(),
            });
        }
    }
    let methods: Vec<_> = children(body)
        .into_iter()
        .filter(|c| matches!(c.kind(), "method_declaration" | "constructor_declaration"))
        .collect();
    for &member in &methods {
        if member.kind() == "constructor_declaration" {
            extract_constructor_qualifiers(
                member,
                source,
                &u.fields,
                &mut u.signals.field_qualifiers,
            );
        }
    }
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
        let ann = super::annotations(member, source);
        for &(tag, args) in &ann {
            if matches!(tag, "Select" | "Insert" | "Update" | "Delete") {
                parsed.tables.extend(crate::sql::references(args, "sql"));
                u.exit_points.extend(crate::sql::table_exits(
                    args,
                    "sql",
                    parsed.key(),
                    member.start_position().row + 1,
                ));
            }
        }
        u.tables.extend(parsed.tables.iter().cloned());
        let is_exchange_method = ann.iter().any(|(tag, _)| {
            matches!(
                *tag,
                "HttpExchange"
                    | "GetExchange"
                    | "PostExchange"
                    | "PutExchange"
                    | "DeleteExchange"
                    | "PatchExchange"
            )
        });
        let routes = spring_routes(&base, &ann, parsed.key());
        if let Some((_, args)) = feign {
            for route in routes {
                let mut p = crate::exits::point(
                    ExitKind::Http,
                    "feign",
                    parsed.key(),
                    &route.method,
                    Some(&route.path),
                    member.start_position().row + 1,
                );
                (p.service, p.service_url) = spring::service(args);
                u.exit_points.push(p);
                parsed.requests.push(HttpRequest {
                    method: route.method,
                    path: route.path,
                });
            }
        } else if http_exchange_class.is_some() || is_exchange_method {
            for route in routes {
                let p = crate::exits::point(
                    ExitKind::Http,
                    "http-exchange",
                    parsed.key(),
                    &route.method,
                    Some(&route.path),
                    member.start_position().row + 1,
                );
                u.exit_points.push(p);
                parsed.requests.push(HttpRequest {
                    method: route.method,
                    path: route.path,
                });
            }
        } else {
            u.routes.extend(routes);
            u.routes
                .extend(spring::other_triggers(&ann, parsed.key(), &u.fqn));
            spring::calls(member, source, &u.fields, &mut parsed, &mut u.exit_points);
        }
        u.requests.extend(parsed.requests.iter().cloned());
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
    let has_http_exchange =
        http_exchange_class.is_some() || u.exit_points.iter().any(|p| p.via == "http-exchange");
    let (kind, role) = if conversion_mapper {
        ("support", Role::Support)
    } else if feign.is_some() || has_http_exchange {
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
    } else if has(&["Aspect", "MappedTypes", "MappedJdbcTypes"])
        || inherits(&[
            "HandlerInterceptor",
            "OncePerRequestFilter",
            "BaseTypeHandler",
            "WebMvcConfigurer",
        ])
    {
        ("infrastructure", Role::Support)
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
    } else if matches!(decl.kind(), "record_declaration" | "enum_declaration")
        || has(&["Data", "Value"])
    {
        ("dto", Role::Data)
    } else if decl.kind() == "interface_declaration" {
        ("interface", Role::Unclassified)
    } else {
        ("support", Role::Unclassified)
    };
    u.kind = kind.into();
    u.role = role;
}

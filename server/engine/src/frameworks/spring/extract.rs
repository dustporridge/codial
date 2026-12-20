use crate::frameworks::spring::annotations::{
    annotation_string_arg, extract_constructor_qualifiers, qualifier_from_annotations,
    spring_routes,
};
use crate::syntax::{annotations, children, field, nodes, paths, spring, text};
use codial_domain::analysis::*;
use regex::Regex;
use std::sync::LazyLock;
use tree_sitter::Node;

pub(crate) fn enrich(decl: Node, source: &str, u: &mut CodeUnit) {
    let annotations = annotations(decl, source);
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

    for member in children(body)
        .into_iter()
        .filter(|c| c.kind() == "field_declaration")
    {
        let field_anns = crate::syntax::annotations(member, source);
        let qualifier = qualifier_from_annotations(&field_anns);
        for var in children(member)
            .into_iter()
            .filter(|c| c.kind() == "variable_declarator")
        {
            let fname = field(var, "name", source);
            if let Some(q) = &qualifier {
                u.signals.field_qualifiers.insert(fname.into(), q.clone());
            }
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

    for (member, parsed) in methods.into_iter().zip(&mut u.methods) {
        let ann = crate::syntax::annotations(member, source);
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
            spring::calls(member, source, &u.fields, parsed, &mut u.exit_points);
        }
        u.requests.extend(parsed.requests.iter().cloned());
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

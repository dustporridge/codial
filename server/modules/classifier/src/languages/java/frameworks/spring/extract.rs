use crate::analysis::syntax::{annotations, children, field, paths};
use crate::languages::java::frameworks::spring;
use crate::languages::java::frameworks::spring::annotations::{
    annotation_string_arg, extract_constructor_qualifiers, qualifier_from_annotations,
    spring_routes,
};
use crate::model::*;
use regex::Regex;
use std::sync::LazyLock;
use tree_sitter::Node;

pub(crate) fn enrich(decl: Node, source: &str, u: &mut CodeUnit) {
    let mut annotations = annotations(decl, source);
    annotations.retain(|(name, _)| annotation_source_imports(&u.signals.imports, name));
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
        if matches!(name, "Table" | "Document") {
            super::super::table(args, u);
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
    let spring_data_repo_import = u.signals.imports.iter().any(|i| {
        i.source == "org.springframework.data.repository.Repository"
            || i.source == "org.springframework.data.repository.*"
    });
    super::super::entity_arguments(
        decl,
        source,
        u,
        if spring_data_repo_import {
            &[
                "JpaRepository",
                "CrudRepository",
                "PagingAndSortingRepository",
                "MongoRepository",
                "Repository",
            ]
        } else {
            &[
                "JpaRepository",
                "CrudRepository",
                "PagingAndSortingRepository",
                "MongoRepository",
            ]
        },
    );
    let Some(body) = decl.child_by_field_name("body") else {
        return;
    };

    for member in children(body)
        .into_iter()
        .filter(|c| c.kind() == "field_declaration")
    {
        let field_anns = crate::analysis::syntax::annotations(member, source);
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
    let methods: Vec<_> = crate::languages::java::syntax::members(body)
        .into_iter()
        .filter(crate::languages::java::syntax::is_method)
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
        let mut ann = crate::analysis::syntax::annotations(member, source);
        ann.retain(|(name, _)| annotation_source_imports(&u.signals.imports, name));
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
                let mut p = crate::analysis::exits::point(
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
                let p = crate::analysis::exits::point(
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
            spring::calls(
                member,
                source,
                &u.fields,
                &u.signals.imports,
                parsed,
                &mut u.exit_points,
            );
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
    let kind = if conversion_mapper {
        "conversion-mapper"
    } else if feign.is_some() || has_http_exchange {
        "client"
    } else if has(&["Controller", "RestController"]) || !u.routes.is_empty() {
        "controller"
    } else if has(&["Repository", "Mapper"])
        || !u.tables.is_empty() && u.signals.interface
        || inherits(&[
            "BaseMapper",
            "JpaRepository",
            "CrudRepository",
            "PagingAndSortingRepository",
            "MongoRepository",
        ])
        || (spring_data_repo_import && inherits(&["Repository"]))
    {
        "repository"
    } else if has(&["Aspect", "MappedTypes", "MappedJdbcTypes"])
        || inherits(&[
            "HandlerInterceptor",
            "OncePerRequestFilter",
            "BaseTypeHandler",
            "WebMvcConfigurer",
        ])
    {
        "infrastructure"
    } else if has(&["Service"]) || inherits(&["ServiceImpl", "IService"]) {
        "service"
    } else if has(&["Entity", "TableName", "Document", "Embeddable", "MappedSuperclass"]) {
        "po"
    } else if has(&[
        "Configuration",
        "SpringBootApplication",
        "ConfigurationProperties",
        "ControllerAdvice",
        "RestControllerAdvice",
    ]) {
        "config"
    } else if matches!(decl.kind(), "record_declaration" | "enum_declaration")
        || has(&["Data", "Value"])
    {
        "dto"
    } else if decl.kind() == "interface_declaration" {
        "interface"
    } else {
        "support"
    };
    u.kind = kind.into();
}

/// Reject an explicit foreign import. Unqualified snippets still participate in
/// project-level framework detection, including wildcard imports.
pub(super) fn annotation_source_imports(imports: &[Import], name: &str) -> bool {
    let Some(i) = imports.iter().find(|i| i.local == name) else {
        return true;
    };
    match name {
        "Controller"
        | "RestController"
        | "Service"
        | "Repository"
        | "Component"
        | "Configuration"
        | "SpringBootApplication"
        | "ControllerAdvice"
        | "RestControllerAdvice"
        | "ConfigurationProperties"
        | "Scheduled"
        | "KafkaListener"
        | "RabbitListener"
        | "JmsListener"
        | "FeignClient"
        | "HttpExchange"
        | "RequestMapping"
        | "GetMapping"
        | "PostMapping"
        | "PutMapping"
        | "PatchMapping"
        | "DeleteMapping" => i.source.starts_with("org.springframework."),
        "Data" | "Value" => i.source.starts_with("lombok."),
        _ => true,
    }
}

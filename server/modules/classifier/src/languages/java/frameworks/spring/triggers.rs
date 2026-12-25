//! Additional framework callbacks are independent of the bean's main role.
use crate::{
    analysis::syntax::{children, field, nodes, text},
    languages::java::{
        contracts::known,
        syntax::{is_method, members},
    },
    model::*,
};
use tree_sitter::Node;

pub(super) fn register(decl: Node, src: &str, u: &mut CodeUnit) {
    let Some(body) = decl.child_by_field_name("body") else {
        return;
    };
    let imports = &u.signals.imports;
    let implements = |base| {
        u.signals
            .super_types
            .iter()
            .any(|t| known(imports, t, base))
    };
    let bean = u.signals.annotations.iter().any(|a| {
        super::extract::annotation_source_imports(imports, a)
            && matches!(
                a.as_str(),
                "Component"
                    | "Service"
                    | "Configuration"
                    | "SpringBootApplication"
                    | "Repository"
                    | "Controller"
                    | "RestController"
            )
    });
    let mut extra = Vec::new();
    let mut add = |kind: &str, handler: &str| {
        let path = format!("{}#{handler}", u.fqn);
        if !extra
            .iter()
            .chain(u.routes.iter())
            .any(|r: &Route| r.method == kind && r.handler == handler)
        {
            extra.push(Route {
                method: kind.into(),
                path,
                handler: handler.into(),
                component: None,
                raw_path: None,
            });
        }
    };
    for (node, m) in members(body).into_iter().filter(is_method).zip(&u.methods) {
        let public = m.visibility == "public";
        let parameter = node
            .child_by_field_name("parameters")
            .and_then(|n| n.named_child(0));
        let strings = parameter.is_some_and(|p| {
            let ty = field(p, "type", src).replace(' ', "");
            matches!(ty.as_str(), "String[]" | "java.lang.String[]")
                || (p.kind() == "spread_parameter"
                    && children(p)
                        .iter()
                        .any(|t| matches!(text(*t, src), "String" | "java.lang.String")))
        });
        if public
            && strings
            && m.params.len() == 1
            && m.name == "main"
            && m.returns.as_deref() == Some("void")
            && children(node).iter().any(|n| {
                n.kind() == "modifiers" && text(*n, src).split_whitespace().any(|w| w == "static")
            })
            && nodes(node).any(|n| {
                n.kind() == "method_invocation"
                    && field(n, "name", src) == "run"
                    && known(
                        imports,
                        field(n, "object", src),
                        "org.springframework.boot.SpringApplication",
                    )
            })
        {
            add("STARTUP", m.key());
        }
        if bean
            && public
            && m.name == "run"
            && m.params.len() == 1
            && m.returns.as_deref() == Some("void")
            && ((strings && implements("org.springframework.boot.CommandLineRunner"))
                || (implements("org.springframework.boot.ApplicationRunner")
                    && known(
                        imports,
                        &m.params[0].ty,
                        "org.springframework.boot.ApplicationArguments",
                    )))
        {
            add("STARTUP", m.key());
        }
        if bean
            && ((public
                && m.params.len() == 1
                && m.name == "onApplicationEvent"
                && implements("org.springframework.context.ApplicationListener"))
                || m.annotations.iter().any(|a| {
                    known(
                        imports,
                        a,
                        "org.springframework.context.event.EventListener",
                    )
                }))
        {
            add("EVENT", m.key());
        }
        for n in nodes(node).filter(|n| {
            n.kind() == "method_invocation"
                && matches!(
                    field(*n, "name", src),
                    "schedule" | "scheduleAtFixedRate" | "scheduleWithFixedDelay"
                )
        }) {
            let object = field(n, "object", src);
            let receiver = object.strip_prefix("this.").unwrap_or(object);
            let ty = m
                .params
                .iter()
                .filter(|_| !object.starts_with("this."))
                .find(|p| p.name == receiver)
                .map(|p| p.ty.as_str())
                .or_else(|| {
                    u.fields
                        .iter()
                        .find(|f| f.name == receiver)
                        .map(|f| f.ty.as_str())
                });
            if !ty.is_some_and(|t| {
                [
                    "java.util.concurrent.ScheduledExecutorService",
                    "java.util.concurrent.ScheduledThreadPoolExecutor",
                    "org.springframework.scheduling.TaskScheduler",
                ]
                .iter()
                .any(|f| known(imports, t, f))
            }) {
                continue;
            }
            let Some(arg) = n
                .child_by_field_name("arguments")
                .and_then(|a| a.named_child(0))
            else {
                continue;
            };
            let name = match arg.kind() {
                "lambda_expression" => {
                    let Some(call) = arg.child_by_field_name("body") else {
                        continue;
                    };
                    if call.kind() != "method_invocation"
                        || !matches!(field(call, "object", src), "" | "this")
                    {
                        continue;
                    }
                    field(call, "name", src)
                }
                "method_reference" => text(arg, src).strip_prefix("this::").unwrap_or(""),
                _ => continue,
            };
            let mut targets = u.methods.iter().filter(|t| t.name == name);
            if let (Some(target), None) = (targets.next(), targets.next()) {
                add("SCHEDULE", target.key());
            }
        }
    }
    u.routes.extend(extra);
}

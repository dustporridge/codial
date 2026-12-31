use crate::analysis::{
    classify::rule::*,
    core::traits::FrameworkAnalyzer,
    detect::Manifest,
    exits,
    shared::backend::table,
    syntax::{children, field, literal, nodes, text},
};
use crate::model::{CodeUnit, ExitKind, Role, Route};
use std::collections::HashMap;
use tree_sitter::{Node, Parser};

static RULES: &[&dyn ClassifyRule] = &[
    &Rule("django.route", Priority::Framework, 100, ENTRY, |c| {
        c.unit().routes.iter().any(|r| r.method != "SCRIPT")
            || c.unit()
                .signals
                .annotations
                .iter()
                .any(|a| a == "django-view")
    }),
    &Rule("django.orm", Priority::Framework, 96, EXIT, |c| {
        c.unit().tables.iter().any(|t| t.via == "django-orm")
    }),
    &Rule("django.model", Priority::Framework, 94, Role::Data, |c| {
        c.unit()
            .signals
            .annotations
            .iter()
            .any(|a| matches!(a.as_str(), "django-model" | "drf-serializer"))
    }),
    &Rule("django.infra", Priority::Framework, 91, Role::Support, |c| {
        c.unit()
            .signals
            .annotations
            .iter()
            .any(|a| a == "django-infra")
    }),
];

pub(crate) struct Django;

impl FrameworkAnalyzer for Django {
    fn id(&self) -> &'static str {
        "django"
    }
    fn language(&self) -> &'static str {
        "python"
    }
    fn rules(&self) -> &'static [&'static dyn ClassifyRule] {
        RULES
    }
    fn detect(&self, m: &Manifest) -> bool {
        m.has(&["django", "djangorestframework", "rest_framework"])
    }
    fn enrich(&self, root: Node, s: &str, _: &str, u: &mut CodeUnit, _: &mut Parser) {
        // 1. Function-based DRF `@api_view(["GET", "POST"])`
        for dec_def in nodes(root).filter(|n| n.kind() == "decorated_definition") {
            let Some(def) = dec_def.child_by_field_name("definition") else {
                continue;
            };
            if def.kind() != "function_definition" {
                continue;
            }
            let fn_name = field(def, "name", s);
            if fn_name.is_empty() {
                continue;
            }
            for dec in children(dec_def)
                .into_iter()
                .filter(|d| d.kind() == "decorator")
            {
                let raw = text(dec, s);
                if raw.contains("api_view") {
                    let verbs = extract_http_methods(dec, s);
                    for verb in verbs {
                        push_route_unique(u, &verb, &format!("/{fn_name}"), fn_name);
                    }
                }
            }
        }
        // 2. `urlpatterns = [ path("...", view), re_path("...", view), url("...", view) ]`
        //    and DRF `router.register("prefix", ViewSet)`
        for call in nodes(root).filter(|n| n.kind() == "call") {
            let f = field(call, "function", s);
            let op = f.rsplit('.').next().unwrap_or(f);
            let Some(args_node) = call.child_by_field_name("arguments") else {
                continue;
            };
            let positional: Vec<Node> = children(args_node)
                .into_iter()
                .filter(|c| !matches!(c.kind(), "keyword_argument" | "comment"))
                .collect();
            if matches!(op, "path" | "re_path" | "url") && positional.len() >= 2 {
                if positional[0].kind() == "string" {
                    let raw_path = text(positional[0], s);
                    let view_expr = text(positional[1], s).trim();
                    let path = clean_django_path(raw_path);
                    if view_expr.starts_with("include(") {
                        if let Some(inc_str) =
                            nodes(positional[1]).find(|v| v.kind() == "string")
                        {
                            let target_mod = literal(
                                text(inc_str, s)
                                    .trim_start_matches(['r', 'R', 'u', 'U', 'b', 'B', 'f', 'F']),
                            );
                            if !target_mod.is_empty() && !path.is_empty() && path != "/" {
                                u.signals.router_mounts.push(crate::model::RouterMount {
                                    parent: "urlpatterns".into(),
                                    child: target_mod.to_owned(),
                                    prefix: path,
                                });
                            }
                        }
                        continue;
                    }
                    let handler = view_expr
                        .strip_suffix(".as_view()")
                        .unwrap_or(view_expr)
                        .split('(')
                        .next()
                        .unwrap_or(view_expr)
                        .trim();
                    if !handler.is_empty() {
                        u.signals.route_templates.push(Route {
                            raw_path: Some(raw_path.to_owned()),
                            path,
                            component: None,
                            handler: handler.to_owned(),
                            method: "ALL".into(),
                        });
                    }
                }
            } else if op == "register" && positional.len() >= 2 && positional[0].kind() == "string" {
                let prefix = text(positional[0], s);
                let viewset = text(positional[1], s).trim();
                let path = clean_django_path(prefix);
                if !viewset.is_empty() {
                    u.signals.route_templates.push(Route {
                        raw_path: Some("drf-router".into()),
                        path,
                        component: None,
                        handler: viewset.to_owned(),
                        method: "ALL".into(),
                    });
                }
            }
        }
        // 3. Module-level `Model.objects.<op>(...)` ORM exits
        extract_django_orm_calls(root, s, u, "");
    }

    fn prepare_project(&self, units: &mut [CodeUnit]) {
        // 1. Collect `include('some.app.urls')` mounts and prepend prefixes to included url modules
        let mut inc_mounts: Vec<(String, String)> = Vec::new();
        for u in units.iter().filter(|u| u.stack == "python") {
            for m in &u.signals.router_mounts {
                if m.parent == "urlpatterns" && !m.prefix.is_empty() {
                    inc_mounts.push((m.child.clone(), m.prefix.clone()));
                }
            }
        }
        // Collect route_templates mapped to target handler names (view classes or functions)
        let mut target_paths: HashMap<String, Vec<String>> = HashMap::new();
        for u in units.iter().filter(|u| u.stack == "python") {
            let mod_prefix = inc_mounts
                .iter()
                .find(|(child, _)| u.fqn == *child || u.fqn.ends_with(&format!(".{child}")))
                .map(|(_, p)| p.as_str())
                .unwrap_or("");
            for rt in &u.signals.route_templates {
                let short = rt.handler.rsplit('.').next().unwrap_or(&rt.handler);
                let full_path = if mod_prefix.is_empty() {
                    rt.path.clone()
                } else {
                    format!(
                        "{}/{}",
                        mod_prefix.trim_end_matches('/'),
                        rt.path.trim_start_matches('/')
                    )
                };
                target_paths
                    .entry(short.to_owned())
                    .or_default()
                    .push(full_path);
            }
        }

        for u in units.iter_mut().filter(|u| u.stack == "python") {
            // Classify Django scaffolding / infrastructure modules & classes
            let base_file = u.file.rsplit('/').next().unwrap_or(&u.file);
            let is_scaffold_file = u.declaration_kind == "module"
                && u.routes.is_empty()
                && matches!(
                    base_file,
                    "manage.py"
                        | "settings.py"
                        | "wsgi.py"
                        | "asgi.py"
                        | "apps.py"
                        | "admin.py"
                        | "urls.py"
                        | "renderers.py"
                        | "backends.py"
                        | "exceptions.py"
                );
            let is_infra_class = u.signals.super_types.iter().any(|b| {
                let short = b.rsplit('.').next().unwrap_or(b);
                matches!(
                    short,
                    "AppConfig"
                        | "BaseCommand"
                        | "BasePermission"
                        | "BaseAuthentication"
                        | "JSONRenderer"
                        | "BaseRenderer"
                        | "ModelAdmin"
                        | "BaseUserManager"
                        | "Manager"
                )
            });
            if (is_scaffold_file || is_infra_class)
                && !u.signals.annotations.iter().any(|a| a == "django-infra")
            {
                u.signals.annotations.push("django-infra".into());
            }
            // Classify Django models and DRF serializers
            let is_model = u.signals.super_types.iter().any(|b| {
                let short = b.rsplit('.').next().unwrap_or(b);
                matches!(
                    short,
                    "Model" | "AbstractBaseUser" | "AbstractUser" | "TimestampedModel"
                ) || b.ends_with("models.Model")
            });
            if is_model && !u.signals.annotations.iter().any(|a| a == "django-model") {
                u.signals.annotations.push("django-model".into());
            }

            let is_serializer = u.signals.super_types.iter().any(|b| {
                let short = b.rsplit('.').next().unwrap_or(b);
                short.ends_with("Serializer")
            });
            if is_serializer && !u.signals.annotations.iter().any(|a| a == "drf-serializer") {
                u.signals.annotations.push("drf-serializer".into());
            }

            // Classify Django / DRF class-based views
            let is_view = u.signals.super_types.iter().any(|b| {
                let short = b.rsplit('.').next().unwrap_or(b);
                short.ends_with("APIView")
                    || short.ends_with("ViewSet")
                    || matches!(
                        short,
                        "View"
                            | "TemplateView"
                            | "ListView"
                            | "DetailView"
                            | "CreateView"
                            | "UpdateView"
                            | "DeleteView"
                            | "FormView"
                    )
            });
            if is_view {
                if !u.signals.annotations.iter().any(|a| a == "django-view") {
                    u.signals.annotations.push("django-view".into());
                }
                let base_paths = target_paths
                    .get(&u.symbol)
                    .cloned()
                    .unwrap_or_else(|| vec![format!("/{}", u.symbol.to_ascii_lowercase())]);
                let method_names: Vec<String> = u.methods.iter().map(|m| m.name.clone()).collect();
                for mname in method_names {
                    let verb = match mname.as_str() {
                        "get" | "list" | "retrieve" => "GET",
                        "post" | "create" => "POST",
                        "put" | "update" => "PUT",
                        "patch" | "partial_update" => "PATCH",
                        "delete" | "destroy" => "DELETE",
                        _ => continue,
                    };
                    for bp in &base_paths {
                        push_route_unique(u, verb, bp, &mname);
                    }
                }
            }

            // Bind urlpattern function targets
            if u.declaration_kind == "module" {
                let method_names: Vec<String> = u.methods.iter().map(|m| m.name.clone()).collect();
                for mname in method_names {
                    if let Some(paths) = target_paths.get(&mname) {
                        for p in paths {
                            push_route_unique(u, "ALL", p, &mname);
                        }
                    }
                }
            }

            // Extract Django ORM exits from class method calls (`Model.objects.<op>`)
            if u.declaration_kind == "class" {
                let mut orm_exits = Vec::new();
                for m in &u.methods {
                    for c in &m.calls {
                        if let Some(owner) = c.owner.as_deref() {
                            if let Some(model) = owner.strip_suffix(".objects") {
                                if is_django_orm_op(&c.target) {
                                    let target = model.rsplit('.').next().unwrap_or(model);
                                    orm_exits.push(exits::point(
                                        ExitKind::Table,
                                        "django-orm",
                                        &m.name,
                                        &c.target.to_ascii_uppercase(),
                                        Some(target),
                                        c.line.unwrap_or(0),
                                    ));
                                }
                            }
                        }
                    }
                }
                for p in orm_exits {
                    table(u, p);
                }
            }
        }
    }
}

fn is_django_orm_op(op: &str) -> bool {
    matches!(
        op,
        "all"
            | "filter"
            | "exclude"
            | "get"
            | "first"
            | "last"
            | "create"
            | "update"
            | "delete"
            | "get_or_create"
            | "update_or_create"
            | "bulk_create"
            | "bulk_update"
            | "count"
            | "exists"
            | "values"
            | "values_list"
            | "select_related"
            | "prefetch_related"
            | "annotate"
            | "aggregate"
            | "raw"
    )
}

fn extract_django_orm_calls(root: Node, s: &str, u: &mut CodeUnit, default_method: &str) {
    for call in nodes(root).filter(|n| n.kind() == "call") {
        let f = field(call, "function", s);
        let Some((owner, op)) = f.rsplit_once('.') else {
            continue;
        };
        if !is_django_orm_op(op) {
            continue;
        }
        let Some(model) = owner.strip_suffix(".objects") else {
            continue;
        };
        // Skip calls inside class_definition (handled on class unit in prepare_project)
        let mut inside_class = false;
        let mut enclosing_fn = default_method;
        let mut p = call.parent();
        while let Some(parent) = p {
            if parent.kind() == "class_definition" {
                inside_class = true;
                break;
            }
            if parent.kind() == "function_definition" && enclosing_fn.is_empty() {
                enclosing_fn = field(parent, "name", s);
            }
            p = parent.parent();
        }
        if inside_class {
            continue;
        }
        let target = model.rsplit('.').next().unwrap_or(model);
        let line = call.start_position().row + 1;
        table(
            u,
            exits::point(
                ExitKind::Table,
                "django-orm",
                enclosing_fn,
                &op.to_ascii_uppercase(),
                Some(target),
                line,
            ),
        );
    }
}

fn extract_http_methods(dec: Node, s: &str) -> Vec<String> {
    let mut verbs = Vec::new();
    for n in nodes(dec).filter(|n| n.kind() == "string") {
        let v = literal(text(n, s)).to_uppercase();
        if matches!(
            v.as_str(),
            "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
        ) {
            verbs.push(v);
        }
    }
    if verbs.is_empty() {
        verbs.push("GET".into());
    }
    verbs
}

fn clean_django_path(raw: &str) -> String {
    let unprefixed = raw.trim_start_matches(['r', 'R', 'u', 'U', 'b', 'B', 'f', 'F']);
    let inner = literal(unprefixed);
    let trimmed = inner
        .trim_start_matches('^')
        .trim_end_matches('$')
        .trim_start_matches('/');
    format!("/{trimmed}")
}

fn push_route_unique(u: &mut CodeUnit, method: &str, path: &str, handler: &str) {
    if !u
        .routes
        .iter()
        .any(|r| r.method == method && r.path == path && r.handler == handler)
    {
        u.routes.push(Route {
            raw_path: None,
            path: path.to_owned(),
            component: None,
            handler: handler.to_owned(),
            method: method.to_owned(),
        });
    }
}

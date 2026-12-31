use crate::{
    analysis::{
        core::traits::FrameworkAnalyzer, detect::Manifest, exits, shared::backend::*, syntax::*,
    },
    model::*,
};
use tree_sitter::Node;

pub(super) struct Library(pub &'static str);

impl FrameworkAnalyzer for Library {
    fn id(&self) -> &'static str {
        self.0
    }
    fn language(&self) -> &'static str {
        "php"
    }
    fn detect(&self, m: &Manifest) -> bool {
        match self.0 {
            "laravel" => m.has(&["laravel/framework", "Illuminate\\", "Route::"]),
            "symfony" => m.has(&["symfony/", "Symfony\\", "Doctrine\\ORM"]),
            _ => false,
        }
    }
    fn declaration(&self, n: Node, s: &str, u: &mut CodeUnit) {
        match self.0 {
            "laravel" => laravel(n, s, u),
            "symfony" => symfony(n, s, u),
            _ => {}
        }
    }
}

fn first_php_string(n: Node, s: &str) -> Option<String> {
    nodes(n)
        .find(|v| matches!(v.kind(), "string" | "encapsed_string"))
        .map(|v| literal(text(v, s)).to_owned())
}

fn laravel(n: Node, s: &str, u: &mut CodeUnit) {
    // 1. Route files (`Route::get('/articles', [ArticleController::class, 'index'])` or `'ArticleController@index'`)
    if n.kind() == "program" {
        for call in nodes(n).filter(|c| c.kind() == "scoped_call_expression") {
            let scope = call
                .child_by_field_name("scope")
                .map(|o| text(o, s).trim())
                .unwrap_or("");
            if scope != "Route" && !scope.ends_with("\\Route") {
                continue;
            }
            let op = field(call, "name", s);
            let verb = op.to_uppercase();
            if !http(&verb) && verb != "ANY" {
                continue;
            }
            let Some(args_node) = call.child_by_field_name("arguments") else {
                continue;
            };
            let arg_list: Vec<Node> = children(args_node)
                .into_iter()
                .filter(|c| c.kind() == "argument")
                .collect();
            if arg_list.len() < 2 {
                continue;
            }
            let Some(raw_path) = first_php_string(arg_list[0], s) else {
                continue;
            };
            let path = format!("/{}", raw_path.trim_start_matches('/'));
            let target_raw = text(arg_list[1], s).trim();
            let handler = if let Some((ctrl, action)) = target_raw
                .trim_matches(['\'', '"'])
                .split_once('@')
            {
                format!("{ctrl}.{action}")
            } else if target_raw.contains("::class") {
                let ctrl = target_raw
                    .split("::class")
                    .next()
                    .unwrap_or("")
                    .trim_start_matches('[')
                    .trim()
                    .rsplit('\\')
                    .next()
                    .unwrap_or("");
                let action = first_php_string(arg_list[1], s).unwrap_or_else(|| "invoke".into());
                format!("{ctrl}.{action}")
            } else {
                let key = format!("{verb} {path}");
                if !u.methods.iter().any(|m| m.name == key) {
                    u.methods.push(Method {
                        origin: Some(MethodOrigin::FrameworkGenerated),
                        name: key.clone(),
                        key: None,
                        params: vec![],
                        annotations: vec![],
                        calls: vec![],
                        visibility: "public".into(),
                        returns: None,
                        helper: false,
                        requests: vec![],
                        tables: vec![],
                        doc: None,
                        span: Some(LineSpan {
                            start_line: call.start_position().row + 1,
                            end_line: call.end_position().row + 1,
                        }),
                        size: None,
                        throws: vec![],
                        literals: vec![],
                    });
                }
                route(u, &verb, &path, &key);
                continue;
            };
            register(u, &verb, &path, &handler);
        }
        return;
    }

    // 2. Eloquent models and DB/Eloquent query exits on classes
    if n.kind() != "class_declaration" {
        return;
    }
    let is_model = u.signals.super_types.iter().any(|t| {
        let short = t.rsplit('\\').next().unwrap_or(t);
        matches!(short, "Model" | "Authenticatable" | "Pivot")
    });
    if is_model && !u.signals.annotations.iter().any(|a| a == "eloquent-model") {
        u.signals.annotations.push("eloquent-model".into());
    }
    if let Some(body) = n.child_by_field_name("body") {
        for member in children(body)
            .into_iter()
            .filter(|c| c.kind() == "method_declaration")
        {
            let mname = field(member, "name", s);
            for call in nodes(member).filter(|c| c.kind() == "scoped_call_expression") {
                let scope = call
                    .child_by_field_name("scope")
                    .map(|o| text(o, s).trim())
                    .unwrap_or("");
                let op = field(call, "name", s);
                let line = call.start_position().row + 1;
                if (scope == "DB" || scope.ends_with("\\DB")) && op == "table" {
                    if let Some(tbl) = first_php_string(call, s) {
                        table(
                            u,
                            exits::point(
                                ExitKind::Table,
                                "laravel-db",
                                mname,
                                "TABLE",
                                Some(&tbl),
                                line,
                            ),
                        );
                    }
                } else if matches!(
                    op,
                    "where"
                        | "find"
                        | "findOrFail"
                        | "first"
                        | "firstOrFail"
                        | "create"
                        | "all"
                        | "query"
                        | "updateOrCreate"
                        | "firstOrCreate"
                        | "destroy"
                ) && scope
                    .rsplit('\\')
                    .next()
                    .is_some_and(|t| t.starts_with(char::is_uppercase) && t != "Route" && t != "DB")
                {
                    let model = scope.rsplit('\\').next().unwrap_or(scope);
                    table(
                        u,
                        exits::point(
                            ExitKind::Table,
                            "eloquent",
                            mname,
                            &op.to_ascii_uppercase(),
                            Some(model),
                            line,
                        ),
                    );
                }
            }
        }
    }
}

fn symfony(n: Node, s: &str, u: &mut CodeUnit) {
    if n.kind() != "class_declaration" {
        return;
    }
    if u.signals
        .annotations
        .iter()
        .any(|a| a == "Entity")
        && !u.signals.annotations.iter().any(|a| a == "doctrine-entity")
    {
        u.signals.annotations.push("doctrine-entity".into());
    }
    let mut base = String::new();
    for attr in children(n)
        .into_iter()
        .filter(|c| c.kind() == "attribute_list")
        .flat_map(|al| nodes(al).filter(|c| c.kind() == "attribute"))
    {
        let raw = text(attr, s);
        if raw.contains("Route(") {
            if let Some(p) = first_php_string(attr, s) {
                base = p;
            }
        }
    }
    if let Some(body) = n.child_by_field_name("body") {
        for member in children(body)
            .into_iter()
            .filter(|c| c.kind() == "method_declaration")
        {
            let mname = field(member, "name", s);
            for attr in children(member)
                .into_iter()
                .filter(|c| c.kind() == "attribute_list")
                .flat_map(|al| nodes(al).filter(|c| c.kind() == "attribute"))
            {
                let raw = text(attr, s);
                if raw.contains("Route(") {
                    if let Some(sub) = first_php_string(attr, s) {
                        let full = format!(
                            "/{}",
                            [base.trim_matches('/'), sub.trim_matches('/')]
                                .into_iter()
                                .filter(|p| !p.is_empty())
                                .collect::<Vec<_>>()
                                .join("/")
                        );
                        let mut verbs = Vec::new();
                        for v in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
                            if raw.contains(&format!("'{v}'")) || raw.contains(&format!("\"{v}\"")) {
                                verbs.push(v);
                            }
                        }
                        if verbs.is_empty() {
                            verbs.push("ANY");
                        }
                        for v in verbs {
                            route(u, v, &full, mname);
                        }
                    }
                }
            }
        }
    }
}

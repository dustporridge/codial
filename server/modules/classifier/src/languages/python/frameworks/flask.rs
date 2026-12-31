use crate::analysis::{
    classify::rule::*,
    core::traits::FrameworkAnalyzer,
    detect::Manifest,
    syntax::{children, field, literal, nodes, text},
};
use crate::model::{CodeUnit, Route, RouterMount};
use std::collections::HashMap;
use tree_sitter::{Node, Parser};

static RULES: &[&dyn ClassifyRule] = &[&Rule(
    "flask.route",
    Priority::Framework,
    100,
    ENTRY,
    |c| c.unit().routes.iter().any(|r| r.method != "SCRIPT"),
)];

pub(crate) struct Flask;

impl FrameworkAnalyzer for Flask {
    fn id(&self) -> &'static str {
        "flask"
    }
    fn language(&self) -> &'static str {
        "python"
    }
    fn rules(&self) -> &'static [&'static dyn ClassifyRule] {
        RULES
    }
    fn detect(&self, m: &Manifest) -> bool {
        m.has(&["flask", "Flask", "Blueprint"])
    }
    fn enrich(&self, root: Node, s: &str, _: &str, u: &mut CodeUnit, _: &mut Parser) {
        let mut bp_prefixes = HashMap::<String, String>::new();
        for n in nodes(root).filter(|n| n.kind() == "assignment") {
            let lhs = field(n, "left", s);
            let Some(rhs) = n.child_by_field_name("right") else {
                continue;
            };
            if rhs.kind() == "call"
                && field(rhs, "function", s).rsplit('.').next() == Some("Blueprint")
            {
                let prefix = keyword(rhs, "url_prefix", s)
                    .filter(|v| v.starts_with(['\'', '"']))
                    .map(literal)
                    .unwrap_or("");
                bp_prefixes.insert(lhs.to_owned(), prefix.to_owned());
            }
        }
        // Track `app.register_blueprint(bp, url_prefix="/api")`
        for call in nodes(root).filter(|n| n.kind() == "call") {
            let f = field(call, "function", s);
            let Some((parent, "register_blueprint")) = f.rsplit_once('.') else {
                continue;
            };
            let Some(args_node) = call.child_by_field_name("arguments") else {
                continue;
            };
            let Some(child) = children(args_node)
                .into_iter()
                .find(|c| !matches!(c.kind(), "keyword_argument" | "comment"))
                .map(|c| text(c, s))
            else {
                continue;
            };
            let prefix = keyword(call, "url_prefix", s)
                .filter(|v| v.starts_with(['\'', '"']))
                .map(literal)
                .unwrap_or("");
            if !prefix.is_empty() {
                u.signals.router_mounts.push(RouterMount {
                    parent: parent.to_owned(),
                    child: child.to_owned(),
                    prefix: prefix.to_owned(),
                });
            }
        }
        // Extract `@app.route("/path", methods=["GET", "POST"])` and `@bp.get/post/...`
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
                let Some(call) = dec.named_child(0) else {
                    continue;
                };
                if call.kind() != "call" {
                    continue;
                }
                let f = field(call, "function", s);
                let Some((receiver, op)) = f.rsplit_once('.') else {
                    continue;
                };
                if !matches!(op, "route" | "get" | "post" | "put" | "patch" | "delete") {
                    continue;
                }
                let Some(args_node) = call.child_by_field_name("arguments") else {
                    continue;
                };
                let Some(raw_path) = keyword(call, "rule", s)
                    .or_else(|| {
                        args_node
                            .named_child(0)
                            .filter(|n| n.kind() == "string")
                            .map(|n| text(n, s))
                    })
                else {
                    continue;
                };
                let prefix = bp_prefixes.get(receiver).map(String::as_str).unwrap_or("");
                let full_path = join_flask_path(prefix, literal(raw_path));
                let verbs = if op == "route" {
                    extract_methods_kw(call, s)
                } else {
                    vec![op.to_uppercase()]
                };
                for verb in verbs {
                    if !u
                        .routes
                        .iter()
                        .any(|r| r.method == verb && r.path == full_path && r.handler == fn_name)
                    {
                        let r = Route {
                            raw_path: Some(receiver.to_owned()),
                            path: full_path.clone(),
                            component: None,
                            handler: fn_name.to_owned(),
                            method: verb,
                        };
                        u.routes.push(r.clone());
                        u.signals.route_templates.push(r);
                    }
                }
            }
        }
        if !u.routes.is_empty() {
            u.kind = "router".into();
        }
    }

    fn prepare_project(&self, units: &mut [CodeUnit]) {
        // Apply `register_blueprint(bp, url_prefix=...)` prefixes to matching blueprint units
        let mut bp_mounts = Vec::<(String, String)>::new();
        for u in units.iter().filter(|u| u.stack == "python") {
            for m in &u.signals.router_mounts {
                if !m.prefix.is_empty() {
                    let target = m.child.rsplit('.').next().unwrap_or(&m.child);
                    bp_mounts.push((target.to_owned(), m.prefix.clone()));
                }
            }
        }
        if bp_mounts.is_empty() {
            return;
        }
        for u in units.iter_mut().filter(|u| u.stack == "python") {
            for r in &mut u.routes {
                if let Some(receiver) = r.raw_path.as_deref() {
                    if let Some((_, prefix)) = bp_mounts.iter().find(|(bp, _)| bp == receiver) {
                        if !r.path.starts_with(prefix) {
                            r.path = join_flask_path(prefix, &r.path);
                        }
                    }
                }
            }
        }
    }
}

fn keyword<'a>(call: Node<'_>, name: &str, src: &'a str) -> Option<&'a str> {
    let args = call.child_by_field_name("arguments")?;
    children(args)
        .into_iter()
        .find(|n| n.kind() == "keyword_argument" && field(*n, "name", src) == name)
        .map(|n| field(n, "value", src))
}

fn extract_methods_kw(call: Node, s: &str) -> Vec<String> {
    let Some(args) = call.child_by_field_name("arguments") else {
        return vec!["GET".into()];
    };
    let Some(kw) = children(args)
        .into_iter()
        .find(|n| n.kind() == "keyword_argument" && field(*n, "name", s) == "methods")
    else {
        return vec!["GET".into()];
    };
    let mut verbs = Vec::new();
    for str_node in nodes(kw).filter(|n| n.kind() == "string") {
        let v = literal(text(str_node, s)).to_uppercase();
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

fn join_flask_path(prefix: &str, path: &str) -> String {
    let p = prefix.trim_end_matches('/');
    if p.is_empty() {
        path.to_owned()
    } else if path.starts_with('/') {
        format!("{p}{path}")
    } else {
        format!("{p}/{path}")
    }
}

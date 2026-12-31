use crate::analysis::core::traits::FrameworkAnalyzer;
use crate::analysis::detect::Manifest;
use crate::analysis::exits;
use crate::analysis::syntax::{children, field, literal, nodes, text};
use crate::model::{CodeUnit, ExitKind};
use tree_sitter::{Node, Parser};

pub(crate) struct Angular;

impl FrameworkAnalyzer for Angular {
    fn id(&self) -> &'static str {
        "angular"
    }
    fn language(&self) -> &'static str {
        "typescript"
    }
    fn detect(&self, m: &Manifest) -> bool {
        m.has(&["@angular/core", "@angular/router"])
    }
    fn enrich(&self, root: Node, s: &str, _: &str, u: &mut CodeUnit, _: &mut Parser) {
        let mut is_component = false;
        let mut is_injectable = false;
        let mut is_infra = false;
        let mut outlet = false;
        let mut rendered = Vec::new();

        for dec in nodes(root).filter(|n| n.kind() == "decorator") {
            let raw = text(dec, s);
            let name = raw
                .trim_start_matches('@')
                .split(['(', '<', ' ', '\n', '\r'])
                .next()
                .unwrap_or("");
            match name {
                "Component" => {
                    is_component = true;
                    if raw.contains("router-outlet") || raw.contains("RouterOutlet") {
                        outlet = true;
                    }
                    // Extract standalone `imports: [ChildComponent, ...]` as rendered children.
                    for pair in nodes(dec).filter(|n| n.kind() == "pair") {
                        if literal(field(pair, "key", s)) != "imports" {
                            continue;
                        }
                        if let Some(arr) = pair
                            .child_by_field_name("value")
                            .filter(|v| v.kind() == "array")
                        {
                            for item in children(arr) {
                                let sym = text(item, s).trim();
                                if sym == "RouterOutlet" {
                                    outlet = true;
                                }
                                if u.signals.imports.iter().any(|i| i.local == sym)
                                    && !rendered.iter().any(|r| r == sym)
                                {
                                    rendered.push(sym.to_owned());
                                }
                            }
                        }
                    }
                }
                "Injectable" => is_injectable = true,
                "Directive" | "Pipe" | "NgModule" => is_infra = true,
                _ => {}
            }
        }

        if is_component {
            let f = u.signals.frontend.get_or_insert_with(Default::default);
            f.component = true;
            f.outlet |= outlet;
            for r in rendered {
                if !u.signals.rendered.iter().any(|x| x == &r) {
                    u.signals.rendered.push(r);
                }
            }
            u.fields.clear();
            u.declaration_kind = "component".into();
            if matches!(u.kind.as_str(), "dto" | "support" | "composable") {
                u.kind = "component".into();
            }
        } else if is_injectable {
            let uses_http_client = u
                .signals
                .imports
                .iter()
                .any(|i| i.source == "@angular/common/http" && i.imported == "HttpClient");
            if uses_http_client {
                let mut found_http = false;
                for call in nodes(root).filter(|n| n.kind() == "call_expression") {
                    let callee = field(call, "function", s);
                    let Some((obj, method)) = callee.rsplit_once('.') else {
                        continue;
                    };
                    if !matches!(
                        method,
                        "get" | "post" | "put" | "patch" | "delete" | "head" | "options" | "request"
                    ) {
                        continue;
                    }
                    let obj_lower = obj.to_ascii_lowercase();
                    if !obj_lower.contains("http") {
                        continue;
                    }
                    found_http = true;
                    let target = call
                        .child_by_field_name("arguments")
                        .and_then(|a| a.named_child(0))
                        .map(|v| literal(text(v, s)));
                    u.exit_points.push(exits::point(
                        ExitKind::Http,
                        "HttpClient",
                        "",
                        &method.to_uppercase(),
                        target.filter(|t| !t.is_empty()),
                        call.start_position().row + 1,
                    ));
                }
                if found_http {
                    u.kind = "api".into();
                    return;
                }
            }
            if u.kind != "storage" && u.kind != "api" {
                if !u.signals.annotations.iter().any(|a| a == "Injectable") {
                    u.signals.annotations.push("Injectable".into());
                }
            }
        } else if is_infra {
            u.fields.clear();
            u.declaration_kind = "module".into();
            u.kind = "support".into();
        }
    }
}

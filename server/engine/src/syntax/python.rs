use super::{children, field, literal, method, nodes, text};
use codial_domain::analysis::*;
use tree_sitter::Node;
pub(super) fn python(root: Node<'_>, source: &str, u: &mut CodeUnit) {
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

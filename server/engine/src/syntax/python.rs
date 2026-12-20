use super::{children, field, literal, method, nodes, text};
use codial_domain::analysis::*;
use std::collections::HashMap;
use tree_sitter::Node;

mod flow;
mod registry;
mod resources;
mod routes;
mod scope;
pub(crate) use routes::resolve_routes;

fn definition(node: Node<'_>) -> Node<'_> {
    node.child_by_field_name("definition").unwrap_or(node)
}

fn imports(root: Node<'_>, src: &str) -> Vec<Import> {
    let mut result = vec![];
    for n in children(root)
        .into_iter()
        .filter(|n| matches!(n.kind(), "import_from_statement" | "import_statement"))
    {
        let module = field(n, "module_name", src);
        let mut cursor = n.walk();
        for item in n.children_by_field_name("name", &mut cursor) {
            let (name, alias) = if item.kind() == "aliased_import" {
                (field(item, "name", src), field(item, "alias", src))
            } else {
                (text(item, src), text(item, src))
            };
            let (source, imported) = if module.is_empty() {
                (name, "*")
            } else {
                (module, name)
            };
            result.push(Import {
                source: source.into(),
                local: alias.into(),
                imported: imported.into(),
            });
        }
    }
    result
}

fn assignments(body: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    children(body)
        .into_iter()
        .filter(|n| n.kind() == "expression_statement")
        .filter_map(|n| n.named_child(0))
        .filter(|n| n.kind() == "assignment")
}

fn assigned_type<'a>(a: Node<'_>, src: &'a str, params: &'a [Parameter]) -> Option<&'a str> {
    let ty = field(a, "type", src);
    if !ty.is_empty() {
        return Some(ty.trim_matches(['\'', '"']));
    }
    let rhs = a.child_by_field_name("right")?;
    match rhs.kind() {
        "call" => Some(field(rhs, "function", src)),
        "identifier" => params
            .iter()
            .find(|p| p.name == text(rhs, src) && !p.ty.is_empty())
            .map(|p| p.ty.as_str()),
        _ => None,
    }
}

fn class(decl: Node<'_>, src: &str, unit: &mut CodeUnit) {
    unit.symbol = field(decl, "name", src).into();
    unit.fqn = format!("{}.{}", unit.fqn, unit.symbol);
    unit.id = format!("{}:python:{}", unit.project_id.0, unit.fqn);
    unit.span = Some(LineSpan {
        start_line: decl.start_position().row + 1,
        end_line: decl.end_position().row + 1,
    });
    unit.kind = "class".into();
    if let Some(bases) = decl.child_by_field_name("superclasses") {
        unit.signals.super_types = children(bases)
            .into_iter()
            .map(|n| text(n, src).to_owned())
            .collect();
    }
    if let Some(parent) = decl.parent().filter(|p| p.kind() == "decorated_definition") {
        unit.signals.annotations = children(parent)
            .into_iter()
            .filter(|n| n.kind() == "decorator")
            .map(|n| text(n, src).to_owned())
            .collect();
    }
    let Some(body) = decl.child_by_field_name("body") else {
        return;
    };
    for a in assignments(body) {
        let name = field(a, "left", src);
        if name == "__tablename__" {
            if let Some(rhs) = a
                .child_by_field_name("right")
                .filter(|v| v.kind() == "string")
            {
                unit.signals.python.as_mut().unwrap().table = Some(literal(text(rhs, src)).into());
            }
        }
        if !name.contains('.') {
            unit.fields.push(Parameter {
                name: name.into(),
                ty: field(a, "type", src).into(),
            });
        }
    }
    for init in children(body)
        .into_iter()
        .map(definition)
        .filter(|n| n.kind() == "function_definition" && field(*n, "name", src) == "__init__")
    {
        let params = super::parameters(init, src);
        for a in init
            .child_by_field_name("body")
            .into_iter()
            .flat_map(assignments)
        {
            if let Some(name) = field(a, "left", src).strip_prefix("self.") {
                let ty = assigned_type(a, src, &params).unwrap_or_default();
                if !name.contains('.') && !unit.fields.iter().any(|f| f.name == name) {
                    unit.fields.push(Parameter {
                        name: name.into(),
                        ty: ty.into(),
                    });
                }
            }
        }
    }
    if unit
        .signals
        .super_types
        .iter()
        .any(|base| matches!(base.rsplit('.').next(), Some("BaseModel" | "TypedDict")))
        || unit.signals.annotations.iter().any(|a| {
            matches!(
                a.split('(').next(),
                Some("@dataclass" | "@dataclasses.dataclass")
            )
        })
    {
        unit.role = Role::Data;
    }
}

fn functions(body: Node<'_>, source: &str, u: &mut CodeUnit, prefixes: &HashMap<&str, String>) {
    for n in children(body)
        .into_iter()
        .map(definition)
        .filter(|n| n.kind() == "function_definition")
    {
        let name = field(n, "name", source);
        let mut m = method(n, name, source, &u.fields);
        // Python methods do not share their enclosing class namespace with bare calls.
        let mut receivers = HashMap::new();
        for a in n
            .child_by_field_name("body")
            .into_iter()
            .flat_map(assignments)
        {
            let ty = assigned_type(a, source, &m.params).unwrap_or_default();
            receivers
                .entry(field(a, "left", source))
                .and_modify(|previous| {
                    if *previous != ty {
                        *previous = ""
                    }
                })
                .or_insert(ty);
        }
        for call in &mut m.calls {
            if let Some(owner) = call.owner.as_deref() {
                // Do not apply an instance field's type to a bare local of the same name.
                call.receiver = receivers
                    .get(owner)
                    .copied()
                    .or_else(|| {
                        m.params
                            .iter()
                            .find(|p| p.name == owner)
                            .map(|p| p.ty.as_str())
                    })
                    .map(str::to_owned);
            }
        }
        if u.kind == "module" {
            if let Some(registry) = registry::factory(n, source) {
                u.signals
                    .python
                    .as_mut()
                    .unwrap()
                    .registry_writes
                    .insert(name.into(), registry.into());
            }
        }
        flow::observe(n, source, u, &mut m);
        resources::observe(n, source, u, &m);
        u.methods.push(m);
        routes::record(n, name, source, u, prefixes);
    }
    routes::finalize(u, prefixes);
}

pub(super) fn python(root: Node<'_>, source: &str, u: &mut CodeUnit, siblings: &mut Vec<CodeUnit>) {
    u.signals.imports = imports(root, source);
    u.kind = "module".into();
    u.signals.python = Some(PythonFacts::default());
    for decl in children(root)
        .into_iter()
        .map(definition)
        .filter(|n| n.kind() == "class_definition")
    {
        let mut ty = u.clone();
        class(decl, source, &mut ty);
        if let Some(body) = decl.child_by_field_name("body") {
            functions(body, source, &mut ty, &HashMap::new());
            flow::fields(body, source, &mut ty);
        }
        ty.signals.python.as_mut().unwrap().data_declaration = ty.role == Role::Data;
        siblings.push(ty);
    }
    let prefixes = routes::prefixes(root, source, u);
    functions(root, source, u, &prefixes);
    scope::observe(root, source, u);
}

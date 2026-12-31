use crate::analysis::syntax::{children, field, literal, method, nodes, text};
use crate::model::*;

use std::collections::HashMap;
use tree_sitter::Node;

pub(crate) mod flow;
mod registry;

mod scope;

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

fn class(ext: &Extensions, decl: Node<'_>, src: &str, unit: &mut CodeUnit) {
    unit.symbol = field(decl, "name", src).into();
    unit.fqn = format!("{}.{}", unit.fqn, unit.symbol);
    unit.id = format!("{}:python:{}", unit.project_id.0, unit.fqn);
    unit.span = Some(LineSpan {
        start_line: decl.start_position().row + 1,
        end_line: decl.end_position().row + 1,
    });
    unit.declaration_kind = "class".into();
    unit.kind = "class".into();
    if let Some(bases) = decl.child_by_field_name("superclasses") {
        unit.signals.super_types = children(bases)
            .into_iter()
            .map(|n| text(n, src).to_owned())
            .collect();
    }
    if let Some(parent) = decl.parent().filter(|p| p.kind() == "decorated_definition") {
        let decs: Vec<String> = children(parent)
            .into_iter()
            .filter(|n| n.kind() == "decorator")
            .map(|n| text(n, src).to_owned())
            .collect();
        unit.attributes = decs
            .iter()
            .map(|raw| {
                let s = raw.trim().trim_start_matches('@');
                match s.split_once('(') {
                    Some((name, rest)) => {
                        let args = rest
                            .trim_end_matches(')')
                            .split(',')
                            .map(str::trim)
                            .filter(|a| !a.is_empty())
                            .take(4)
                            .map(str::to_owned)
                            .collect();
                        AttributeFact {
                            name: name.trim().to_owned(),
                            args,
                        }
                    }
                    None => AttributeFact {
                        name: s.to_owned(),
                        args: Vec::new(),
                    },
                }
            })
            .collect();
        unit.signals.annotations = decs;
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
            let mut attrs = Vec::new();
            if let Some(rhs) = a
                .child_by_field_name("right")
                .filter(|v| v.kind() == "call")
            {
                let func = field(rhs, "function", src);
                let short = func.rsplit('.').next().unwrap_or(func);
                if matches!(short, "Column" | "mapped_column" | "Field" | "relationship") {
                    attrs.push(AttributeFact {
                        name: short.to_owned(),
                        args: Vec::new(),
                    });
                }
            }
            unit.fields.push(FieldFact {
                name: name.into(),
                ty: field(a, "type", src).into(),
                visibility: Some(if name.starts_with('_') {
                    "private".into()
                } else {
                    "public".into()
                }),
                modifiers: Vec::new(),
                attributes: attrs,
            });
        }
    }
    for init in children(body)
        .into_iter()
        .map(definition)
        .filter(|n| n.kind() == "function_definition" && field(*n, "name", src) == "__init__")
    {
        let params = crate::analysis::syntax::parameters(init, src);
        for a in init
            .child_by_field_name("body")
            .into_iter()
            .flat_map(assignments)
        {
            if let Some(name) = field(a, "left", src).strip_prefix("self.") {
                let ty = assigned_type(a, src, &params).unwrap_or_default();
                if !name.contains('.') && !unit.fields.iter().any(|f| f.name == name) {
                    unit.fields.push(FieldFact {
                        name: name.into(),
                        ty: ty.into(),
                        visibility: Some(if name.starts_with('_') {
                            "private".into()
                        } else {
                            "public".into()
                        }),
                        modifiers: Vec::new(),
                        attributes: Vec::new(),
                    });
                }
            }
        }
    }
    if unit.signals.super_types.iter().any(|base| {
        base.rsplit('.')
            .next()
            .is_some_and(|s| s == "TypedDict" || (ext.model_base)(s))
    }) || unit.signals.annotations.iter().any(|a| {
        matches!(
            a.split('(').next(),
            Some("@dataclass" | "@dataclasses.dataclass")
        )
    }) {
        unit.signals.python.as_mut().unwrap().data_declaration = true;
    }
}

type DependencyObserver =
    fn(Node, &str, &CodeUnit, &Method, &HashMap<&str, usize>, &mut Vec<PythonBinding>);
type ConnectionObserver =
    fn(&str, &mut CodeUnit, &Method, &HashMap<&str, usize>, &[flow::BindingSource<'_, '_>]);

/// Extension points share a single lexical walk and receive only file-local state.
pub(crate) struct Extensions {
    pub model_base: fn(&str) -> bool,
    pub test_case: fn(&CodeUnit) -> bool,
    pub marker: fn(&CodeUnit, &str) -> bool,
    pub assertion: fn(&CodeUnit, &str) -> bool,
    pub fixture: (&'static str, &'static str),
    pub prefixes: for<'a> fn(Node, &'a str, &mut CodeUnit) -> HashMap<&'a str, String>,
    pub route: fn(Node, &str, &str, &mut CodeUnit, &HashMap<&str, String>),
    pub finalize: fn(&mut CodeUnit, &HashMap<&str, String>),
    pub dependency: DependencyObserver,
    pub connections: ConnectionObserver,
    pub resources: fn(Node, &str, &mut CodeUnit, &Method),
}

fn functions(
    ext: &Extensions,
    body: Node<'_>,
    source: &str,
    u: &mut CodeUnit,
    prefixes: &HashMap<&str, String>,
) {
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
        flow::observe(ext, n, source, u, &mut m);
        (ext.resources)(n, source, u, &m);
        u.methods.push(m);
        (ext.route)(n, name, source, u, prefixes);
    }
    (ext.finalize)(u, prefixes);
}

fn is_test_file(file: &str) -> bool {
    let norm = file.replace('\\', "/");
    let parts: Vec<&str> = norm.split('/').collect();
    if parts.iter().take(parts.len().saturating_sub(1)).any(|&d| d == "tests" || d == "test") {
        return true;
    }
    let name = parts.last().copied().unwrap_or("");
    name.starts_with("test_") || name.ends_with("_test.py") || name == "conftest.py"
}

pub(crate) fn python(
    ext: &Extensions,
    root: Node<'_>,
    source: &str,
    u: &mut CodeUnit,
    siblings: &mut Vec<CodeUnit>,
) {
    u.signals.imports = imports(root, source);
    u.kind = "module".into();
    if is_test_file(&u.file) {
        u.signals.scope = Some(SourceScope::Test);
    }
    u.signals.python = Some(PythonFacts::default());
    for decl in children(root)
        .into_iter()
        .map(definition)
        .filter(|n| n.kind() == "class_definition")
    {
        let mut ty = u.clone();
        class(ext, decl, source, &mut ty);
        if let Some(body) = decl.child_by_field_name("body") {
            functions(ext, body, source, &mut ty, &HashMap::new());
            flow::fields(body, source, &mut ty);
        }
        siblings.push(ty);
    }
    let prefixes = (ext.prefixes)(root, source, u);
    functions(ext, root, source, u, &prefixes);
    scope::observe(root, source, u);
}

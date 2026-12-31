//! PHP language driver (Laravel, Symfony, Eloquent, Doctrine).
mod frameworks;
use crate::{
    analysis::{classify::rule::*, core::traits::*, resolve::*, shared::backend::*, syntax::*},
    model::*,
};
use frameworks::Library;
use tree_sitter::{Language, Node};

pub(super) const FAMILY: super::Family = super::Family {
    driver: &Php,
    frameworks: &[&Library("laravel"), &Library("symfony")],
};

struct Php;

static RULES: &[&dyn ClassifyRule] = &[
    &Rule("php.entry", Priority::Language, 99, ENTRY, |c| {
        !c.unit().routes.is_empty()
    }),
    &Rule("php.database", Priority::Language, 96, EXIT, |c| {
        !c.unit().tables.is_empty()
            || c.unit()
                .signals
                .annotations
                .iter()
                .any(|a| a == "doctrine-repository")
    }),
    &Rule("php.contract", Priority::Language, 91, Role::Support, |c| {
        c.unit().signals.contract
    }),
    &Rule("php.data", Priority::Language, 88, Role::Data, |c| {
        c.unit().declaration_kind == "enum"
            || c.unit()
                .signals
                .annotations
                .iter()
                .any(|a| matches!(a.as_str(), "eloquent-model" | "doctrine-entity"))
            || (c.unit().declaration_kind == "class"
                && c.unit().methods.is_empty()
                && c.unit().routes.is_empty())
    }),
    &Rule("php.orchestration", Priority::Language, 74, CORE, |c| {
        let prefix = format!("{}#", c.unit().id);
        c.unit().methods.iter().any(|m| {
            m.calls.iter().any(|v| {
                v.resolution.as_deref() == Some("resolved")
                    && !v
                        .resolved_method_id
                        .as_deref()
                        .is_some_and(|id| id.starts_with(&prefix))
            })
        })
    }),
    &Rule("php.utility", Priority::Language, 20, Role::Support, |c| {
        !c.unit().methods.is_empty()
    }),
];

fn ns_of(u: &CodeUnit) -> &str {
    u.fqn.rsplit_once('\\').map(|v| v.0).unwrap_or("")
}

fn in_scope_route(from: &CodeUnit, to: &CodeUnit, owner: &str) -> bool {
    if to.stack != "php" {
        return false;
    }
    if owner.is_empty() {
        return ns_of(from) == ns_of(to)
            || from.signals.imports.iter().any(|i| {
                i.source == to.fqn || i.source.ends_with(&format!("\\{}", to.symbol))
            });
    }
    let short = owner.rsplit('\\').next().unwrap_or(owner);
    if let Some(imp) = from.signals.imports.iter().find(|i| i.local == short) {
        return imp.source == to.fqn || imp.source.ends_with(&format!("\\{}", to.symbol));
    }
    to.symbol == short || to.fqn == owner
}

fn in_scope_call(from: &CodeUnit, to: &CodeUnit, owner: &str) -> bool {
    to.stack == "php"
        && (owner.is_empty() && ns_of(from) == ns_of(to)
            || to.symbol == owner
            || from
                .signals
                .imports
                .iter()
                .any(|i| i.local == owner || i.source.ends_with(&format!("\\{}", to.symbol))))
}

impl LanguageDriver for Php {
    fn id(&self) -> &'static str {
        "php"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["php"]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["php"]
    }
    fn manifest_names(&self) -> &'static [&'static str] {
        &["composer.json"]
    }
    fn excluded_dirs(&self) -> &'static [&'static str] {
        &["vendor", "node_modules"]
    }
    fn skip_file(&self, file: &str) -> bool {
        file.ends_with("Test.php")
            || file.ends_with("Tests.php")
            || file.contains("/tests/")
            || file.starts_with("tests/")
            || file.contains("/migrations/")
            || file.contains("/seeders/")
            || file.contains("/factories/")
            || file.starts_with("config/")
            || file.starts_with("public/")
            || file.starts_with("storage/")
            || file.starts_with("bootstrap/")
    }
    fn manifest_hint(&self, line: &str) -> bool {
        line.starts_with("use ")
            || line.starts_with("namespace ")
            || line.starts_with("#[")
            || line.contains("Route::")
    }
    fn emits_unit(&self, u: &CodeUnit) -> bool {
        !u.methods.is_empty() || !u.routes.is_empty() || !u.signals.route_templates.is_empty()
    }
    fn grammar(&self, _: &str) -> (&'static str, Language) {
        ("php", tree_sitter_php::LANGUAGE_PHP.into())
    }
    fn baseline_rules(&self) -> &'static [&'static dyn ClassifyRule] {
        RULES
    }
    fn index(&self, r: &mut Resolver, i: usize) {
        r.index_functions(i)
    }
    fn resolve(
        &self,
        r: &Resolver,
        i: usize,
        c: &Call,
        _: Option<(&str, usize)>,
    ) -> CallResolution {
        r.backend_call(i, c, |v| {
            in_scope_call(&r.units[i], v, c.owner.as_deref().unwrap_or(""))
        })
    }
    fn bind_declarations(
        &self,
        units: &mut [CodeUnit],
        _: &mut [crate::analysis::facts::Observations],
    ) {
        bind_routes(units, "php", |u, v, o, _| in_scope_route(u, v, o));
    }
    fn extract(
        &self,
        root: Node,
        s: &str,
        u: &mut CodeUnit,
        others: &mut Vec<CodeUnit>,
        active: &ActiveFrameworks,
    ) {
        let mut ns = String::new();
        for n in nodes(root) {
            if n.kind() == "namespace_definition" {
                let raw = field(n, "name", s);
                if !raw.is_empty() {
                    ns = raw.to_owned();
                }
            } else if n.kind() == "namespace_use_clause" {
                let raw = text(n, s).trim();
                let (src, alias) = if let Some((a, b)) = raw.split_once(" as ") {
                    (a.trim(), b.trim())
                } else {
                    (raw, raw.rsplit('\\').next().unwrap_or(raw))
                };
                if !src.is_empty() {
                    u.signals.imports.push(Import {
                        source: src.into(),
                        local: alias.into(),
                        imported: src.rsplit('\\').next().unwrap_or("*").into(),
                    });
                }
            }
        }
        if !ns.is_empty() {
            u.fqn = format!("{ns}\\{}", u.symbol);
        }
        let base = u.clone();

        for n in nodes(root).filter(|n| {
            matches!(
                n.kind(),
                "class_declaration"
                    | "interface_declaration"
                    | "trait_declaration"
                    | "enum_declaration"
            )
        }) {
            let Some(mut ty) = extract_php_type(&base, &ns, n, s) else {
                continue;
            };
            for plugin in active {
                plugin.declaration(n, s, &mut ty);
            }
            others.push(ty);
        }
        // Top-level route files (e.g. routes/api.php)
        for plugin in active {
            plugin.declaration(root, s, u);
        }
    }
}

fn extract_php_type(base: &CodeUnit, ns: &str, n: Node, s: &str) -> Option<CodeUnit> {
    let name = field(n, "name", s);
    if name.is_empty() {
        return None;
    }
    let kind = match n.kind() {
        "interface_declaration" => "interface",
        "trait_declaration" => "trait",
        "enum_declaration" => "enum",
        _ => "class",
    };
    let mut ty = declaration(base, name, kind, n);
    if !ns.is_empty() {
        ty.fqn = format!("{ns}\\{name}");
        ty.id = format!("{}:php:{}", ty.project_id.0, ty.fqn);
    }
    if matches!(kind, "interface" | "trait") {
        ty.signals.contract = true;
    }
    // PHP 8 attributes `#[Route(...)]`, `#[ORM\Entity]`
    for attr_list in children(n)
        .into_iter()
        .filter(|c| c.kind() == "attribute_list")
    {
        for attr in nodes(attr_list).filter(|c| c.kind() == "attribute") {
            let aname = children(attr)
                .into_iter()
                .find(|c| matches!(c.kind(), "name" | "qualified_name"))
                .map(|c| text(c, s))
                .unwrap_or("");
            let short = aname.rsplit('\\').next().unwrap_or(aname);
            if !short.is_empty() && !ty.signals.annotations.iter().any(|a| a == short) {
                ty.signals.annotations.push(short.to_owned());
            }
        }
    }
    for clause in children(n)
        .into_iter()
        .filter(|c| matches!(c.kind(), "base_clause" | "class_interface_clause"))
    {
        for tid in nodes(clause).filter(|c| matches!(c.kind(), "name" | "qualified_name")) {
            let raw = text(tid, s).trim();
            if !raw.is_empty() {
                ty.signals.super_types.push(raw.to_owned());
            }
        }
    }
    if let Some(body) = n.child_by_field_name("body") {
        for member in children(body) {
            if member.kind() == "property_declaration" {
                let ptype = field(member, "type", s);
                for prop in nodes(member).filter(|c| c.kind() == "property_element") {
                    let pname = text(prop, s)
                        .split('=')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .trim_start_matches('$');
                    if !pname.is_empty() {
                        ty.fields.push(FieldFact {
                            name: pname.into(),
                            ty: ptype.into(),
                            visibility: Some("public".into()),
                            modifiers: vec![],
                            attributes: vec![],
                        });
                    }
                }
            } else if member.kind() == "method_declaration" {
                if let Some(m) = extract_php_method(member, s, &ty.fields) {
                    ty.methods.push(m);
                }
            }
        }
    }
    Some(ty)
}

fn extract_php_method(n: Node, s: &str, fields: &[FieldFact]) -> Option<Method> {
    let name = field(n, "name", s);
    if name.is_empty() {
        return None;
    }
    let mut m = Method {
        origin: None,
        name: name.into(),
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
            start_line: n.start_position().row + 1,
            end_line: n.end_position().row + 1,
        }),
        size: None,
        throws: vec![],
        literals: vec![],
    };
    if let Some(body) = n.child_by_field_name("body") {
        for call in nodes(body).filter(|c| {
            matches!(
                c.kind(),
                "member_call_expression" | "scoped_call_expression"
            )
        }) {
            let target = field(call, "name", s);
            if target.is_empty() {
                continue;
            }
            let owner_raw = call
                .child_by_field_name("object")
                .or_else(|| call.child_by_field_name("scope"))
                .map(|o| text(o, s).trim())
                .unwrap_or("");
            let owner = if owner_raw == "$this" {
                None
            } else if let Some(prop) = owner_raw.strip_prefix("$this->") {
                fields
                    .iter()
                    .find(|f| f.name == prop && !f.ty.is_empty())
                    .map(|f| f.ty.trim_start_matches('?').rsplit('\\').next().unwrap_or(&f.ty).to_owned())
                    .or_else(|| Some(prop.to_owned()))
            } else if !owner_raw.is_empty() {
                Some(owner_raw.trim_start_matches('$').rsplit('\\').next().unwrap_or(owner_raw).to_owned())
            } else {
                None
            };
            m.calls.push(Call {
                target: target.to_owned(),
                owner: owner.clone(),
                local: owner.is_none(),
                trigger: None,
                receiver: None,
                argument_types: vec![],
                resolution: None,
                resolved_method_id: None,
                candidates: vec![],
                reason: None,
                line: Some(call.start_position().row + 1),
            });
        }
    }
    Some(m)
}

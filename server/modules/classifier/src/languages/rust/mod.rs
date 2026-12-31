//! Static Rust declarations. Do not infer dispatch from trait method names.
mod frameworks;
use crate::{
    analysis::{classify::rule::*, core::traits::*, resolve::*, shared::backend::*, syntax::*},
    model::*,
};
use frameworks::Library;
use tree_sitter::{Language, Node};
pub(super) const FAMILY: super::Family = super::Family {
    driver: &Rust,
    frameworks: &[
        &Library("axum", "axum"),
        &Library("actix-web", "actix_web"),
        &Library("sqlx-rust", "sqlx"),
        &Library("sea-orm", "sea_orm"),
        &Library("diesel", "diesel"),
        &Library("tonic", "tonic"),
    ],
};
struct Rust;
static RULES: &[&dyn ClassifyRule] = &[
    &Rule("rust.handler", Priority::Language, 99, ENTRY, |c| {
        !c.unit().routes.is_empty()
    }),
    &Rule("rust.database", Priority::Language, 96, EXIT, |c| {
        !c.unit().tables.is_empty()
    }),
    &Rule("rust.entity", Priority::Language, 92, Role::Data, |c| {
        c.unit().signals.annotations.iter().any(|a| a == "orm-entity")
    }),
    &Rule(
        "rust.contract",
        Priority::Language,
        90,
        Role::Support,
        |c| c.unit().signals.contract,
    ),
    &Rule(
        "rust.infrastructure",
        Priority::Language,
        85,
        Role::Support,
        |c| {
            c.unit().routes.is_empty()
                && c.unit().tables.is_empty()
                && c.unit().signals.super_types.iter().any(|t| {
                    let base = t
                        .split('<')
                        .next()
                        .unwrap_or(t)
                        .rsplit("::")
                        .next()
                        .unwrap_or(t);
                    matches!(
                        base,
                        "Error"
                            | "IntoResponse"
                            | "FromRequest"
                            | "FromRequestParts"
                            | "ResponseError"
                    )
                })
        },
    ),
    &Rule("rust.value", Priority::Language, 81, Role::Data, |c| {
        matches!(
            c.unit().declaration_kind.as_str(),
            "struct" | "enum" | "type"
        ) && c.unit().methods.is_empty()
    }),
    &Rule("rust.orchestration", Priority::Language, 76, CORE, |c| {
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
    &Rule("rust.utility", Priority::Language, 20, Role::Support, |c| {
        !c.unit().methods.is_empty() || c.unit().declaration_kind == "module"
    }),
];
fn root(u: &CodeUnit) -> &str {
    u.file.split_once("/src/").map(|v| v.0).unwrap_or("")
}
fn matches_scope(u: &CodeUnit, v: &CodeUnit, owner: &str, name: &str) -> bool {
    if root(u) != root(v) || v.signals.scope == Some(SourceScope::Test) {
        return false;
    }
    if owner.is_empty() {
        if u.file == v.file
            && v.declaration_kind == "module"
            && (u.fqn == v.fqn || u.fqn.strip_suffix(&format!("::{}", u.symbol)) == Some(&v.fqn))
        {
            return true;
        }
        return u
            .signals
            .imports
            .iter()
            .any(|i| i.local == name && i.source.rsplit("::").next() == Some(&v.symbol));
    }
    let owner = owner.rsplit('.').next().unwrap_or(owner);
    let ty = u
        .fields
        .iter()
        .find(|f| f.name == owner)
        .map(|f| f.ty.trim_start_matches('&'))
        .unwrap_or(owner);
    v.symbol == ty
        && (u.file == v.file
            || v.declaration_kind == "module"
            || u.signals.imports.iter().any(|i| i.local == ty))
}
impl LanguageDriver for Rust {
    fn id(&self) -> &'static str {
        "rust"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["rs"]
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["rust"]
    }
    fn manifest_hint(&self, line: &str) -> bool {
        line.starts_with("use ") || line.starts_with("pub use ") || line.starts_with("#[")
    }
    fn manifest_names(&self) -> &'static [&'static str] {
        &["Cargo.toml"]
    }
    fn skip_file(&self, file: &str) -> bool {
        file.ends_with(".pb.rs")
            || file.starts_with("generated/")
            || file.contains("/generated/")
    }
    fn declaration(&self) -> &'static str {
        "module"
    }
    fn strict_exit_scope(&self) -> bool {
        true
    }
    fn link_calls(&self) -> bool {
        true
    }
    fn emits_unit(&self, u: &CodeUnit) -> bool {
        !u.methods.is_empty()
            || !u.signals.route_templates.is_empty()
            || !u.referenced_symbols.is_empty()
    }
    fn grammar(&self, _: &str) -> (&'static str, Language) {
        ("rust", tree_sitter_rust::LANGUAGE.into())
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
            matches_scope(&r.units[i], v, c.owner.as_deref().unwrap_or(""), &c.target)
        })
    }
    fn bind_declarations(
        &self,
        units: &mut [CodeUnit],
        _: &mut [crate::analysis::facts::Observations],
    ) {
        bind_routes(units, "rust", matches_scope);
    }
    fn extract(
        &self,
        root: Node,
        s: &str,
        u: &mut CodeUnit,
        others: &mut Vec<CodeUnit>,
        active: &ActiveFrameworks,
    ) {
        if u.file.starts_with("tests/") || u.file.contains("/tests/") {
            u.signals.scope = Some(SourceScope::Test);
        }
        if u.symbol == "mod" {
            if let Some((dir, _)) = u.file.rsplit_once('/') {
                u.symbol = dir.rsplit('/').next().unwrap_or(dir).into();
            }
        }
        module(root, s, u, others, active);
    }
}

fn module(
    root: Node,
    s: &str,
    u: &mut CodeUnit,
    others: &mut Vec<CodeUnit>,
    active: &ActiveFrameworks,
) {
    let decls = children(root);
    for n in decls
        .iter()
        .copied()
        .filter(|n| n.kind() == "use_declaration")
    {
        let path = field(n, "argument", s);
        if let Some((prefix, tail)) = path.rsplit_once("::") {
            for name in tail
                .trim_matches(['{', '}'])
                .split(',')
                .map(str::trim)
                .filter(|v| !v.is_empty())
            {
                let (imported, local) = name.split_once(" as ").unwrap_or((name, name));
                u.signals.imports.push(Import {
                    source: prefix.into(),
                    local: local.into(),
                    imported: imported.into(),
                });
            }
        }
    }
    let base = u.clone();
    let mut types = std::collections::HashMap::new();
    for n in decls.iter().copied() {
        let kind = match n.kind() {
            "trait_item" => "trait",
            "enum_item" => "enum",
            "struct_item" => "struct",
            "type_item" => "type",
            "mod_item" => "module",
            _ => continue,
        };
        let name = field(n, "name", s);
        if name.is_empty() {
            continue;
        }
        u.referenced_symbols.push(name.into());
        let mut item = declaration(&base, name, kind, n);
        if kind == "module" {
            if name == "tests" {
                item.signals.scope = Some(SourceScope::Test);
            }
            if let Some(body) = n.child_by_field_name("body") {
                module(body, s, &mut item, others, active);
                others.push(item);
            }
            continue;
        }
        if let Some(body) = n.child_by_field_name("body") {
            if kind == "struct" {
                item.fields = typed_fields(body, s);
                let mut prev = n.prev_named_sibling();
                while let Some(attr) = prev.filter(|a| a.kind() == "attribute_item") {
                    let raw = text(attr, s);
                    if raw.contains("sea_orm")
                        || raw.contains("DeriveEntityModel")
                        || raw.contains("diesel(")
                        || (raw.contains("derive(")
                            && (raw.contains("Queryable") || raw.contains("Insertable")))
                    {
                        if !item.signals.annotations.iter().any(|a| a == "orm-entity") {
                            item.signals.annotations.push("orm-entity".into());
                        }
                    }
                    prev = attr.prev_named_sibling();
                }
            }
            if kind == "trait" {
                for f in children(body)
                    .into_iter()
                    .filter(|f| matches!(f.kind(), "function_item" | "function_signature_item"))
                {
                    item.methods
                        .push(function(f, s, field(f, "name", s), &[], true));
                }
            }
        }
        types.insert(name, others.len());
        others.push(item);
    }
    for n in decls {
        if n.kind() == "function_item" {
            add_method(n, s, u, active);
            continue;
        }
        if n.kind() != "impl_item" {
            continue;
        }
        let ty = field(n, "type", s)
            .split('<')
            .next()
            .unwrap_or("")
            .rsplit("::")
            .next()
            .unwrap_or("");
        if ty.is_empty() {
            continue;
        }
        let pos = *types.entry(ty).or_insert_with(|| {
            others.push(declaration(&base, ty, "impl", n));
            others.len() - 1
        });
        let target = &mut others[pos];
        if let Some(tr) = n.child_by_field_name("trait") {
            target.signals.super_types.push(text(tr, s).into());
        }
        let mut is_tonic_service = false;
        let mut prev = n.prev_named_sibling();
        while let Some(attr) = prev.filter(|a| a.kind() == "attribute_item") {
            if text(attr, s).contains("tonic::async_trait") {
                is_tonic_service = true;
                break;
            }
            prev = attr.prev_named_sibling();
        }
        let trait_short = n
            .child_by_field_name("trait")
            .map(|tr| {
                text(tr, s)
                    .split('<')
                    .next()
                    .unwrap_or("")
                    .rsplit("::")
                    .next()
                    .unwrap_or("")
            })
            .unwrap_or("");
        for f in n
            .child_by_field_name("body")
            .into_iter()
            .flat_map(children)
            .filter(|f| f.kind() == "function_item")
        {
            add_method(f, s, target, active);
            if is_tonic_service && !trait_short.is_empty() {
                let fn_name = field(f, "name", s);
                if !fn_name.is_empty() {
                    route(target, "GRPC", &format!("/{trait_short}/{fn_name}"), fn_name);
                }
            }
        }
    }
}
fn add_method(n: Node, s: &str, u: &mut CodeUnit, active: &ActiveFrameworks) {
    let name = field(n, "name", s);
    if name.is_empty() {
        return;
    }
    let mut m = function(
        n,
        s,
        name,
        &u.fields,
        children(n)
            .iter()
            .any(|v| v.kind() == "visibility_modifier"),
    );
    let mut prev = n.prev_named_sibling();
    while let Some(attr) = prev.filter(|a| a.kind() == "attribute_item") {
        m.annotations.push(text(attr, s).into());
        prev = attr.prev_named_sibling();
    }
    if m.annotations
        .iter()
        .any(|a| a == "#[test]" || a.ends_with("::test]"))
    {
        return;
    }
    u.methods.push(m);
    for plugin in active {
        plugin.declaration(n, s, u)
    }
}

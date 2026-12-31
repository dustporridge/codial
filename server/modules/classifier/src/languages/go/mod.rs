//! Package functions and receiver types are separate units. A receiver with
//! multiple possible implementations is not a static call target.
mod frameworks;
use crate::{
    analysis::{classify::rule::*, core::traits::*, resolve::*, shared::backend::*, syntax::*},
    model::*,
};
use frameworks::Library;
use tree_sitter::{Language, Node};
pub(super) const FAMILY: super::Family = super::Family {
    driver: &Go,
    frameworks: &[
        &Library("net-http", "net/http"),
        &Library("gorilla-mux", "gorilla/mux"),
        &Library("gin", "gin-gonic/gin"),
        &Library("echo", "labstack/echo"),
        &Library("fiber", "gofiber/fiber"),
        &Library("chi", "go-chi/chi"),
        &Library("gorm", "gorm.io/"),
        &Library("sqlx-go", "jmoiron/sqlx"),
        &Library("database-sql", "database/sql"),
        &Library("grpc-go", "google.golang.org/grpc"),
    ],
};
struct Go;
static RULES: &[&dyn ClassifyRule] = &[
    &Rule("go.handler", Priority::Language, 99, ENTRY, |c| {
        !c.unit().routes.is_empty()
    }),
    &Rule("go.database", Priority::Language, 96, EXIT, |c| {
        !c.unit().tables.is_empty()
            || c.unit()
                .exit_points
                .iter()
                .any(|p| p.kind == ExitKind::Table)
            || c.unit()
                .signals
                .annotations
                .iter()
                .any(|a| a == "gorm-factory")
    }),
    &Rule("go.contract", Priority::Language, 91, Role::Support, |c| {
        c.unit().signals.contract
    }),
    &Rule("go.type_alias", Priority::Language, 82, Role::Support, |c| {
        c.unit().declaration_kind == "type" && c.unit().methods.is_empty()
    }),
    &Rule("go.record", Priority::Language, 80, Role::Data, |c| {
        c.unit().declaration_kind == "struct" && c.unit().methods.is_empty()
    }),
    &Rule("go.orchestration", Priority::Language, 74, CORE, |c| {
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
    &Rule("go.utility", Priority::Language, 20, Role::Support, |c| {
        !c.unit().methods.is_empty()
    }),
];
fn package(u: &CodeUnit) -> &str {
    u.file.rsplit_once('/').map(|v| v.0).unwrap_or("")
}
fn in_scope(from: &CodeUnit, to: &CodeUnit, owner: &str) -> bool {
    if from.signals.scope != Some(SourceScope::Test) && to.signals.scope == Some(SourceScope::Test)
    {
        return false;
    }
    if owner.is_empty() {
        return package(from) == package(to) && to.declaration_kind == "module";
    }
    if let Some(import) = from.signals.imports.iter().find(|i| i.local == owner) {
        let path = package(to);
        return !path.is_empty()
            && (import.source == path || import.source.ends_with(&format!("/{path}")))
            && to.declaration_kind == "module";
    }
    let ty = from
        .fields
        .iter()
        .find(|f| f.name == owner)
        .map(|f| f.ty.trim_start_matches('*'))
        .unwrap_or(owner);
    to.symbol == ty && to.declaration_kind == "struct" && package(from) == package(to)
}
impl LanguageDriver for Go {
    fn id(&self) -> &'static str {
        "go"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["go"]
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["go"]
    }
    fn manifest_hint(&self, line: &str) -> bool {
        // A Go import block can contain package aliases.
        if let Some((alias, rest)) = line.split_once('"') {
            return alias
                .trim()
                .chars()
                .all(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '.'))
                && rest.contains('"');
        }
        false
    }
    fn manifest_names(&self) -> &'static [&'static str] {
        &["go.mod", "go.work"]
    }
    fn skip_file(&self, file: &str) -> bool {
        file.ends_with(".pb.go")
            || file.ends_with("_test.go")
            || file.split('/').any(|v| v == "vendor")
    }
    fn declaration(&self) -> &'static str {
        "module"
    }
    fn link_calls(&self) -> bool {
        true
    }
    fn strict_exit_scope(&self) -> bool {
        true
    }
    fn emits_unit(&self, u: &CodeUnit) -> bool {
        !u.methods.is_empty() || !u.signals.route_templates.is_empty()
    }
    fn grammar(&self, _: &str) -> (&'static str, Language) {
        ("go", tree_sitter_go::LANGUAGE.into())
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
            in_scope(&r.units[i], v, c.owner.as_deref().unwrap_or(""))
        })
    }
    fn bind_declarations(
        &self,
        units: &mut [CodeUnit],
        _: &mut [crate::analysis::facts::Observations],
    ) {
        frameworks::bind_group_mounts(units);
        bind_routes(units, "go", |u, v, o, _| in_scope(u, v, o));
        frameworks::bind_grpc(units);
    }
    fn extract(
        &self,
        root: Node,
        s: &str,
        u: &mut CodeUnit,
        others: &mut Vec<CodeUnit>,
        active: &ActiveFrameworks,
    ) {
        if u.file.ends_with("_test.go") {
            u.signals.scope = Some(SourceScope::Test);
        }
        for n in nodes(root).filter(|n| n.kind() == "import_spec") {
            let path = literal(field(n, "path", s)).trim_matches(char::from(96));
            let name = field(n, "name", s);
            let local = if name.is_empty() {
                path.split('/')
                    .rev()
                    .find(|p| {
                        !p.strip_prefix('v')
                            .is_some_and(|n| n.parse::<u16>().is_ok())
                    })
                    .unwrap_or(path)
            } else {
                name
            };
            u.signals.imports.push(Import {
                source: path.into(),
                local: local.into(),
                imported: "*".into(),
            });
        }
        let base = u.clone();
        for n in children(root)
            .into_iter()
            .filter(|n| n.kind() == "type_declaration")
            .flat_map(children)
            .filter(|n| n.kind() == "type_spec")
        {
            let name = field(n, "name", s);
            let Some(body) = n.child_by_field_name("type") else {
                continue;
            };
            let kind = match body.kind() {
                "struct_type" => "struct",
                "interface_type" => "interface",
                _ => "type",
            };
            let mut ty = declaration(&base, name, kind, n);
            ty.fields = typed_fields(body, s);
            if body.kind() == "struct_type" {
                for fd in nodes(body).filter(|c| c.kind() == "field_declaration") {
                    if fd.child_by_field_name("name").is_none() {
                        if let Some(ft) = fd.child_by_field_name("type") {
                            let embedded = text(ft, s).trim().trim_start_matches('*');
                            if !embedded.is_empty()
                                && !ty.signals.super_types.iter().any(|t| t == embedded)
                            {
                                ty.signals.super_types.push(embedded.to_owned());
                            }
                        }
                    }
                }
            }
            for spec in children(body)
                .into_iter()
                .filter(|n| n.kind() == "method_elem")
            {
                ty.methods
                    .push(function(spec, s, field(spec, "name", s), &[], true));
            }
            others.push(ty);
        }
        for n in children(root)
            .into_iter()
            .filter(|n| matches!(n.kind(), "function_declaration" | "method_declaration"))
        {
            let key = field(n, "name", s);
            if key.is_empty() {
                continue;
            }
            let receiver = n
                .child_by_field_name("receiver")
                .and_then(|v| v.named_child(0));
            let target = if let Some(recv) = receiver {
                let ty = field(recv, "type", s)
                    .trim_start_matches('*')
                    .split('[')
                    .next()
                    .unwrap_or("");
                if ty.is_empty() {
                    continue;
                }
                let pos = others
                    .iter()
                    .position(|o| o.symbol == ty)
                    .unwrap_or_else(|| {
                        others.push(declaration(&base, ty, "struct", n));
                        others.len() - 1
                    });
                &mut others[pos]
            } else {
                &mut *u
            };
            let mut m = function(
                n,
                s,
                key,
                &target.fields,
                key.starts_with(char::is_uppercase),
            );
            for call in &mut m.calls {
                if receiver.is_some_and(|r| call.owner.as_deref() == Some(field(r, "name", s))) {
                    call.local = true;
                    call.owner = Some(target.symbol.clone());
                }
            }
            target.methods.push(m);
            for plugin in active {
                plugin.declaration(n, s, target)
            }
        }
    }
}

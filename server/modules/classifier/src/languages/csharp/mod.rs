//! C# (.NET) language driver (ASP.NET Core, Entity Framework Core, Dapper).
mod frameworks;
use crate::{
    analysis::{classify::rule::*, core::traits::*, resolve::*, shared::backend::*, syntax::*},
    model::*,
};
use frameworks::Library;
use tree_sitter::{Language, Node};

pub(super) const FAMILY: super::Family = super::Family {
    driver: &CSharp,
    frameworks: &[
        &Library("aspnet-core"),
        &Library("ef-core"),
        &Library("dapper"),
    ],
};

struct CSharp;

static RULES: &[&dyn ClassifyRule] = &[
    &Rule("csharp.entry", Priority::Language, 99, ENTRY, |c| {
        !c.unit().routes.is_empty()
    }),
    &Rule("csharp.handler", Priority::Language, 97, CORE, |c| {
        c.unit().signals.super_types.iter().any(|t| {
            let short = t.split('<').next().unwrap_or(t).rsplit('.').next().unwrap_or(t);
            matches!(short, "IRequestHandler" | "INotificationHandler")
        })
    }),
    &Rule("csharp.database", Priority::Language, 96, EXIT, |c| {
        !c.unit().tables.is_empty()
            || c.unit()
                .signals
                .annotations
                .iter()
                .any(|a| a == "ef-dbcontext")
    }),
    &Rule("csharp.contract", Priority::Language, 91, Role::Support, |c| {
        c.unit().signals.contract
    }),
    &Rule("csharp.data", Priority::Language, 88, Role::Data, |c| {
        matches!(
            c.unit().declaration_kind.as_str(),
            "record" | "enum" | "struct"
        ) || (c.unit().declaration_kind == "class" && c.unit().methods.is_empty())
    }),
    &Rule("csharp.orchestration", Priority::Language, 74, CORE, |c| {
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
    &Rule("csharp.utility", Priority::Language, 20, Role::Support, |c| {
        !c.unit().methods.is_empty()
    }),
];

fn ns_of(u: &CodeUnit) -> &str {
    u.fqn.rsplit_once('.').map(|v| v.0).unwrap_or("")
}

fn in_scope(from: &CodeUnit, to: &CodeUnit, owner: &str) -> bool {
    to.stack == "csharp"
        && (owner.is_empty() && ns_of(from) == ns_of(to)
            || to.symbol == owner
            || from
                .signals
                .imports
                .iter()
                .any(|i| ns_of(to) == i.source || i.local == owner))
}

impl LanguageDriver for CSharp {
    fn id(&self) -> &'static str {
        "csharp"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["csharp"]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["cs"]
    }
    fn manifest_names(&self) -> &'static [&'static str] {
        &["Directory.Build.props", "global.json"]
    }
    fn excluded_dirs(&self) -> &'static [&'static str] {
        &["bin", "obj", ".vs", "TestResults", "Migrations"]
    }
    fn skip_file(&self, file: &str) -> bool {
        file.ends_with("Tests.cs")
            || file.ends_with("Test.cs")
            || file.ends_with(".Designer.cs")
            || file.ends_with(".g.cs")
            || file.contains("/Tests/")
            || file.contains(".Tests/")
            || file.starts_with("Tests/")
            || file.contains("/Migrations/")
    }
    fn manifest_hint(&self, line: &str) -> bool {
        line.starts_with("using ")
            || line.starts_with('[')
            || line.contains(".MapGet(")
            || line.contains(".MapPost(")
            || line.contains(".MapPut(")
            || line.contains(".MapDelete(")
            || line.contains("DbContext")
    }
    fn emits_unit(&self, u: &CodeUnit) -> bool {
        !u.methods.is_empty() || !u.routes.is_empty() || !u.signals.route_templates.is_empty()
    }
    fn grammar(&self, _: &str) -> (&'static str, Language) {
        ("c_sharp", tree_sitter_c_sharp::LANGUAGE.into())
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
        bind_routes(units, "csharp", |u, v, o, _| in_scope(u, v, o));
    }
    fn extract(
        &self,
        root: Node,
        s: &str,
        u: &mut CodeUnit,
        others: &mut Vec<CodeUnit>,
        active: &ActiveFrameworks,
    ) {
        for imp in nodes(root).filter(|n| n.kind() == "using_directive") {
            let raw = text(imp, s)
                .trim()
                .trim_start_matches("global")
                .trim()
                .trim_start_matches("using")
                .trim()
                .trim_start_matches("static")
                .trim()
                .trim_end_matches(';')
                .trim();
            if raw.is_empty() {
                continue;
            }
            let (local, source) = if let Some((alias, src)) = raw.split_once('=') {
                (alias.trim(), src.trim())
            } else {
                (raw.rsplit('.').next().unwrap_or(raw), raw)
            };
            u.signals.imports.push(Import {
                source: source.into(),
                local: local.into(),
                imported: "*".into(),
            });
        }
        let mut ns = String::new();
        for n in nodes(root) {
            if matches!(
                n.kind(),
                "namespace_declaration" | "file_scoped_namespace_declaration"
            ) {
                let name = field(n, "name", s);
                if !name.is_empty() {
                    ns = name.to_owned();
                    break;
                }
            }
        }
        if !ns.is_empty() {
            u.fqn = format!("{ns}.{}", u.symbol);
        }
        let base = u.clone();

        for n in nodes(root).filter(|n| {
            matches!(
                n.kind(),
                "class_declaration"
                    | "record_declaration"
                    | "struct_declaration"
                    | "interface_declaration"
                    | "enum_declaration"
            )
        }) {
            let Some(mut ty) = extract_cs_type(&base, &ns, n, s) else {
                continue;
            };
            for plugin in active {
                plugin.declaration(n, s, &mut ty);
            }
            others.push(ty);
        }
        // Top-level statements (Minimal API Program.cs)
        for plugin in active {
            plugin.declaration(root, s, u);
        }
    }
}

fn extract_cs_type(base: &CodeUnit, ns: &str, n: Node, s: &str) -> Option<CodeUnit> {
    let name = field(n, "name", s);
    if name.is_empty() {
        return None;
    }
    let kind = match n.kind() {
        "record_declaration" => "record",
        "struct_declaration" => "struct",
        "interface_declaration" => "interface",
        "enum_declaration" => "enum",
        _ => "class",
    };
    let mut ty = declaration(base, name, kind, n);
    if !ns.is_empty() {
        ty.fqn = format!("{ns}.{name}");
        ty.id = format!("{}:csharp:{}", ty.project_id.0, ty.fqn);
    }
    if kind == "interface" {
        ty.signals.contract = true;
    }
    for attr_list in children(n)
        .into_iter()
        .filter(|c| c.kind() == "attribute_list")
    {
        for attr in nodes(attr_list).filter(|c| c.kind() == "attribute") {
            let aname = field(attr, "name", s);
            let clean = aname.trim_end_matches("Attribute");
            if !clean.is_empty() && !ty.signals.annotations.iter().any(|a| a == clean) {
                ty.signals.annotations.push(clean.to_owned());
            }
        }
    }
    if let Some(bases) = children(n).into_iter().find(|c| c.kind() == "base_list") {
        for b in children(bases) {
            let raw = text(b, s).trim();
            if !raw.is_empty() {
                ty.signals.super_types.push(raw.to_owned());
            }
        }
    }
    if let Some(body) = n.child_by_field_name("body") {
        for member in children(body) {
            match member.kind() {
                "property_declaration" => {
                    let pname = field(member, "name", s);
                    let ptype = field(member, "type", s);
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
                "field_declaration" => {
                    if let Some(vd) = children(member)
                        .into_iter()
                        .find(|c| c.kind() == "variable_declaration")
                    {
                        let ptype = field(vd, "type", s);
                        for v in children(vd)
                            .into_iter()
                            .filter(|c| c.kind() == "variable_declarator")
                        {
                            let pname = field(v, "name", s);
                            if !pname.is_empty() {
                                ty.fields.push(FieldFact {
                                    name: pname.into(),
                                    ty: ptype.into(),
                                    visibility: Some("private".into()),
                                    modifiers: vec![],
                                    attributes: vec![],
                                });
                            }
                        }
                    }
                }
                "method_declaration" => {
                    if let Some(m) = extract_cs_method(member, s, &ty.fields) {
                        ty.methods.push(m);
                    }
                }
                _ => {}
            }
        }
    }
    Some(ty)
}

fn extract_cs_method(n: Node, s: &str, fields: &[FieldFact]) -> Option<Method> {
    let name = field(n, "name", s);
    if name.is_empty() {
        return None;
    }
    let ret = field(n, "returns", s);
    let mut m = Method {
        origin: None,
        name: name.into(),
        key: None,
        params: vec![],
        annotations: vec![],
        calls: vec![],
        visibility: "public".into(),
        returns: (!ret.is_empty()).then(|| ret.into()),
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
    for attr_list in children(n)
        .into_iter()
        .filter(|c| c.kind() == "attribute_list")
    {
        for attr in nodes(attr_list).filter(|c| c.kind() == "attribute") {
            let clean = field(attr, "name", s).trim_end_matches("Attribute");
            if !clean.is_empty() {
                m.annotations.push(clean.to_owned());
            }
        }
    }
    if let Some(body) = n.child_by_field_name("body") {
        for inv in nodes(body).filter(|c| c.kind() == "invocation_expression") {
            let Some(callee) = inv.child_by_field_name("function") else {
                continue;
            };
            let raw = text(callee, s).trim();
            let (owner, target) = if let Some((o, t)) = raw.rsplit_once('.') {
                let owner_base = o.trim_start_matches('_').rsplit('.').next().unwrap_or(o);
                let resolved_owner = fields
                    .iter()
                    .find(|f| {
                        f.name.trim_start_matches('_') == owner_base && !f.ty.is_empty()
                    })
                    .map(|f| f.ty.trim_end_matches('?').split('<').next().unwrap_or(&f.ty))
                    .unwrap_or(owner_base);
                (Some(resolved_owner.to_owned()), t.split('<').next().unwrap_or(t).to_owned())
            } else {
                (None, raw.split('<').next().unwrap_or(raw).to_owned())
            };
            if target.is_empty() {
                continue;
            }
            m.calls.push(Call {
                target,
                owner: owner.clone(),
                local: owner.is_none(),
                trigger: None,
                receiver: None,
                argument_types: vec![],
                resolution: None,
                resolved_method_id: None,
                candidates: vec![],
                reason: None,
                line: Some(inv.start_position().row + 1),
            });
        }
    }
    Some(m)
}

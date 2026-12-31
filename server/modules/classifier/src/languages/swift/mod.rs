//! Swift language driver (SwiftUI, UIKit, AppKit, URLSession, Alamofire, Moya, SwiftData, CoreData, GRDB).
mod frameworks;
use crate::{
    analysis::{classify::rule::*, core::traits::*, resolve::*, shared::backend::*, syntax::*},
    model::*,
};
use frameworks::Library;
use tree_sitter::{Language, Node};

pub(super) const FAMILY: super::Family = super::Family {
    driver: &Swift,
    frameworks: &[
        &Library("apple-ui"),
        &Library("swift-network"),
        &Library("swift-storage"),
    ],
};

struct Swift;

static RULES: &[&dyn ClassifyRule] = &[
    &Rule("swift.entry", Priority::Language, 99, ENTRY, |c| {
        !c.unit().routes.is_empty()
    }),
    &Rule("swift.database", Priority::Language, 96, EXIT, |c| {
        !c.unit().tables.is_empty()
            || c.unit().signals.annotations.iter().any(|a| {
                matches!(a.as_str(), "swift-http-client" | "swift-storage")
            })
    }),
    &Rule("swift.contract", Priority::Language, 91, Role::Support, |c| {
        c.unit().signals.contract || c.unit().declaration_kind == "extension"
    }),
    &Rule("swift.data", Priority::Language, 88, Role::Data, |c| {
        c.unit()
            .signals
            .annotations
            .iter()
            .any(|a| a == "swift-model")
            || c.unit().declaration_kind == "enum"
            || (c.unit().declaration_kind == "struct"
                && c.unit().methods.is_empty()
                && c.unit().routes.is_empty())
    }),
    &Rule("swift.viewmodel", Priority::Language, 86, CORE, |c| {
        c.unit()
            .signals
            .annotations
            .iter()
            .any(|a| a == "Observable")
            || c.unit().signals.super_types.iter().any(|t| {
                let short = t.rsplit('.').next().unwrap_or(t);
                matches!(short, "ObservableObject")
            })
            || c.unit().symbol.ends_with("ViewModel")
            || c.unit().symbol.ends_with("Store")
    }),
    &Rule("swift.orchestration", Priority::Language, 74, CORE, |c| {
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
    &Rule("swift.utility", Priority::Language, 20, Role::Support, |c| {
        !c.unit().methods.is_empty()
    }),
];

fn in_scope(from: &CodeUnit, to: &CodeUnit, owner: &str) -> bool {
    to.stack == "swift"
        && (owner.is_empty()
            || to.symbol == owner
            || from.file.rsplit_once('/').map(|v| v.0) == to.file.rsplit_once('/').map(|v| v.0))
}

impl LanguageDriver for Swift {
    fn id(&self) -> &'static str {
        "swift"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["swift"]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["swift"]
    }
    fn manifest_names(&self) -> &'static [&'static str] {
        &["Package.swift", "Podfile", "Cartfile"]
    }
    fn excluded_dirs(&self) -> &'static [&'static str] {
        &[".build", "Pods", "DerivedData", ".swiftpm"]
    }
    fn skip_file(&self, file: &str) -> bool {
        file.ends_with("Tests.swift")
            || file.ends_with("Test.swift")
            || file.ends_with("Mock.swift")
            || file.contains("/Tests/")
            || file.contains("/UnitTests/")
            || file.contains("/UITests/")
            || file.starts_with("Tests/")
            || file.starts_with("UnitTests/")
            || file.starts_with("UITests/")
            || file == "Package.swift"
    }
    fn manifest_hint(&self, line: &str) -> bool {
        line.starts_with("import ")
            || line.starts_with('@')
            || line.contains("URLSession")
            || line.contains("NSManagedObject")
            || line.contains("ObservableObject")
    }
    fn emits_unit(&self, u: &CodeUnit) -> bool {
        !u.methods.is_empty() || !u.routes.is_empty() || !u.signals.route_templates.is_empty()
    }
    fn grammar(&self, _: &str) -> (&'static str, Language) {
        ("swift", tree_sitter_swift::LANGUAGE.into())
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
        bind_routes(units, "swift", |u, v, o, _| in_scope(u, v, o));
    }
    fn extract(
        &self,
        root: Node,
        s: &str,
        u: &mut CodeUnit,
        others: &mut Vec<CodeUnit>,
        active: &ActiveFrameworks,
    ) {
        for imp in children(root)
            .into_iter()
            .filter(|n| n.kind() == "import_declaration")
        {
            let raw = text(imp, s)
                .trim()
                .trim_start_matches("import")
                .trim();
            let mod_name = raw.split_whitespace().last().unwrap_or(raw);
            if !mod_name.is_empty() {
                u.signals.imports.push(Import {
                    source: mod_name.into(),
                    local: mod_name.into(),
                    imported: "*".into(),
                });
            }
        }
        let base = u.clone();

        for n in children(root) {
            match n.kind() {
                "class_declaration" | "protocol_declaration" => {
                    let Some(mut ty) = extract_swift_type(&base, n, s) else {
                        continue;
                    };
                    for plugin in active {
                        plugin.declaration(n, s, &mut ty);
                    }
                    others.push(ty);
                }
                "function_declaration" => {
                    if let Some(m) = extract_swift_method(n, s, &u.fields) {
                        u.methods.push(m);
                        for plugin in active {
                            plugin.declaration(n, s, u);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn extract_swift_type(base: &CodeUnit, n: Node, s: &str) -> Option<CodeUnit> {
    let name = children(n)
        .into_iter()
        .find(|c| c.kind() == "type_identifier" || c.kind() == "user_type")
        .map(|c| text(c, s))
        .unwrap_or("");
    if name.is_empty() {
        return None;
    }
    let header = text(n, s).split('{').next().unwrap_or("");
    let kind = if n.kind() == "protocol_declaration" {
        "protocol"
    } else if header.contains("struct ") {
        "struct"
    } else if header.contains("enum ") {
        "enum"
    } else if header.contains("actor ") {
        "actor"
    } else if header.contains("extension ") {
        "extension"
    } else {
        "class"
    };
    let mut ty = declaration(base, name, kind, n);
    if kind == "protocol" {
        ty.signals.contract = true;
    }
    for mod_node in children(n)
        .into_iter()
        .filter(|c| matches!(c.kind(), "modifiers" | "attribute"))
    {
        for attr in nodes(mod_node).filter(|c| c.kind() == "attribute") {
            let raw = text(attr, s).trim().trim_start_matches('@');
            let clean = raw.split('(').next().unwrap_or(raw).trim();
            if !clean.is_empty() && !ty.signals.annotations.iter().any(|a| a == clean) {
                ty.signals.annotations.push(clean.to_owned());
            }
        }
    }
    for inh in children(n)
        .into_iter()
        .filter(|c| c.kind() == "inheritance_specifier")
    {
        let raw = text(inh, s).split('<').next().unwrap_or("").trim();
        if !raw.is_empty() {
            ty.signals.super_types.push(raw.to_owned());
        }
    }
    if let Some(body) = children(n)
        .into_iter()
        .find(|c| matches!(c.kind(), "class_body" | "enum_class_body" | "protocol_body"))
    {
        for member in children(body) {
            match member.kind() {
                "property_declaration" => {
                    let pname = nodes(member)
                        .find(|c| c.kind() == "simple_identifier")
                        .map(|c| text(c, s))
                        .unwrap_or("");
                    let ptype = nodes(member)
                        .find(|c| c.kind() == "type_annotation")
                        .map(|c| text(c, s).trim_start_matches(':').trim())
                        .unwrap_or("");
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
                "function_declaration" | "protocol_function_declaration" => {
                    if let Some(m) = extract_swift_method(member, s, &ty.fields) {
                        ty.methods.push(m);
                    }
                }
                _ => {}
            }
        }
    }
    Some(ty)
}

fn extract_swift_method(n: Node, s: &str, fields: &[FieldFact]) -> Option<Method> {
    let name = children(n)
        .into_iter()
        .find(|c| c.kind() == "simple_identifier")
        .map(|c| text(c, s))
        .unwrap_or("");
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
    if let Some(body) = children(n)
        .into_iter()
        .find(|c| c.kind() == "function_body")
    {
        for call in nodes(body).filter(|c| c.kind() == "call_expression") {
            let Some(callee) = call.named_child(0) else {
                continue;
            };
            let raw = text(callee, s).trim();
            let (owner, target) = if let Some((o, t)) = raw.rsplit_once('.') {
                let owner_base = o.rsplit('.').next().unwrap_or(o);
                let resolved_owner = fields
                    .iter()
                    .find(|f| f.name == owner_base && !f.ty.is_empty())
                    .map(|f| f.ty.trim_end_matches('?').split('<').next().unwrap_or(&f.ty))
                    .unwrap_or(owner_base);
                (Some(resolved_owner.to_owned()), t.to_owned())
            } else {
                (None, raw.to_owned())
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
                line: Some(call.start_position().row + 1),
            });
        }
    }
    Some(m)
}

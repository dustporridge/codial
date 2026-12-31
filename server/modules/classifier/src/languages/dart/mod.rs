//! Dart / Flutter language driver (Widget, GoRouter, Bloc/Riverpod, Dio/http, Drift/Sqflite).
mod frameworks;
use crate::{
    analysis::{classify::rule::*, core::traits::*, resolve::*, shared::backend::*, syntax::*},
    model::*,
};
use frameworks::Library;
use tree_sitter::{Language, Node};

pub(super) const FAMILY: super::Family = super::Family {
    driver: &Dart,
    frameworks: &[
        &Library("flutter"),
        &Library("dart-network"),
        &Library("dart-storage"),
    ],
};

struct Dart;

static RULES: &[&dyn ClassifyRule] = &[
    &Rule("dart.entry", Priority::Language, 99, ENTRY, |c| {
        !c.unit().routes.is_empty()
    }),
    &Rule("dart.database", Priority::Language, 96, EXIT, |c| {
        !c.unit().tables.is_empty()
            || c.unit()
                .signals
                .annotations
                .iter()
                .any(|a| matches!(a.as_str(), "flutter-http" | "flutter-storage"))
    }),
    &Rule("dart.contract", Priority::Language, 91, Role::Support, |c| {
        c.unit().signals.contract
    }),
    &Rule("dart.data", Priority::Language, 88, Role::Data, |c| {
        c.unit().declaration_kind == "enum"
            || c.unit()
                .signals
                .annotations
                .iter()
                .any(|a| matches!(a.as_str(), "freezed" | "JsonSerializable" | "dart-model"))
            || (c.unit().declaration_kind == "class"
                && c.unit().methods.is_empty()
                && c.unit().routes.is_empty())
    }),
    &Rule("dart.state", Priority::Language, 86, CORE, |c| {
        c.unit().signals.super_types.iter().any(|t| {
            let short = t.split('<').next().unwrap_or(t).trim();
            matches!(
                short,
                "Bloc"
                    | "Cubit"
                    | "HydratedBloc"
                    | "HydratedCubit"
                    | "ChangeNotifier"
                    | "StateNotifier"
                    | "AsyncNotifier"
                    | "Notifier"
                    | "GetxController"
            )
        }) || c.unit().symbol.ends_with("Bloc")
            || c.unit().symbol.ends_with("Cubit")
            || c.unit().symbol.ends_with("Notifier")
    }),
    &Rule("dart.orchestration", Priority::Language, 74, CORE, |c| {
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
    &Rule("dart.utility", Priority::Language, 20, Role::Support, |c| {
        !c.unit().methods.is_empty()
    }),
];

fn in_scope(from: &CodeUnit, to: &CodeUnit, owner: &str) -> bool {
    to.stack == "dart"
        && (owner.is_empty()
            || to.symbol == owner
            || from.file.rsplit_once('/').map(|v| v.0) == to.file.rsplit_once('/').map(|v| v.0))
}

impl LanguageDriver for Dart {
    fn id(&self) -> &'static str {
        "dart"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["dart"]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["dart"]
    }
    fn manifest_names(&self) -> &'static [&'static str] {
        &["pubspec.yaml"]
    }
    fn excluded_dirs(&self) -> &'static [&'static str] {
        &[".dart_tool", "build", ".fvm"]
    }
    fn skip_file(&self, file: &str) -> bool {
        file.ends_with("_test.dart")
            || file.ends_with(".g.dart")
            || file.ends_with(".freezed.dart")
            || file.ends_with(".mocks.dart")
            || file.contains("/test/")
            || file.starts_with("test/")
            || file.contains("/integration_test/")
            || file.starts_with("integration_test/")
            || file.starts_with("ios/")
            || file.starts_with("android/")
            || file.starts_with("macos/")
            || file.starts_with("windows/")
            || file.starts_with("linux/")
            || file.starts_with("web/")
    }
    fn manifest_hint(&self, line: &str) -> bool {
        line.starts_with("import ")
            || line.starts_with("export ")
            || line.starts_with('@')
            || line.contains("GoRoute(")
            || line.contains("StatelessWidget")
            || line.contains("StatefulWidget")
    }
    fn emits_unit(&self, u: &CodeUnit) -> bool {
        !u.methods.is_empty() || !u.routes.is_empty() || !u.signals.route_templates.is_empty()
    }
    fn grammar(&self, _: &str) -> (&'static str, Language) {
        ("dart", tree_sitter_dart_orchard::LANGUAGE.into())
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
        bind_routes(units, "dart", |u, v, o, _| in_scope(u, v, o));
    }
    fn extract(
        &self,
        root: Node,
        s: &str,
        u: &mut CodeUnit,
        others: &mut Vec<CodeUnit>,
        active: &ActiveFrameworks,
    ) {
        for imp in nodes(root).filter(|n| n.kind() == "import_specification") {
            if let Some(str_node) = nodes(imp).find(|v| v.kind() == "string_literal") {
                let src = literal(text(str_node, s));
                if !src.is_empty() {
                    let local = src
                        .rsplit('/')
                        .next()
                        .unwrap_or(src)
                        .trim_end_matches(".dart");
                    u.signals.imports.push(Import {
                        source: src.into(),
                        local: local.into(),
                        imported: "*".into(),
                    });
                }
            }
        }
        let base = u.clone();

        for n in children(root) {
            match n.kind() {
                "class_definition" | "enum_declaration" | "mixin_declaration" => {
                    let Some(mut ty) = extract_dart_type(&base, n, s) else {
                        continue;
                    };
                    for plugin in active {
                        plugin.declaration(n, s, &mut ty);
                    }
                    others.push(ty);
                }
                _ => {}
            }
        }
        // Top-level router definitions (e.g. GoRouter)
        for plugin in active {
            plugin.declaration(root, s, u);
        }
    }
}

fn extract_dart_type(base: &CodeUnit, n: Node, s: &str) -> Option<CodeUnit> {
    let name = children(n)
        .into_iter()
        .find(|c| c.kind() == "identifier")
        .map(|c| text(c, s))
        .unwrap_or("");
    if name.is_empty() {
        return None;
    }
    let header = text(n, s).split('{').next().unwrap_or("");
    let kind = if n.kind() == "enum_declaration" {
        "enum"
    } else if n.kind() == "mixin_declaration" {
        "mixin"
    } else {
        "class"
    };
    let mut ty = declaration(base, name, kind, n);
    if header.trim_start().starts_with("abstract ") || kind == "mixin" {
        ty.signals.contract = true;
    }
    // Annotations preceding the class
    let mut prev = n.prev_named_sibling();
    while let Some(p) = prev.filter(|p| p.kind() == "annotation") {
        let raw = text(p, s).trim().trim_start_matches('@');
        let clean = raw.split('(').next().unwrap_or(raw).trim();
        if !clean.is_empty() && !ty.signals.annotations.iter().any(|a| a == clean) {
            ty.signals.annotations.push(clean.to_owned());
        }
        prev = p.prev_named_sibling();
    }
    // Supertypes (extends / implements / with)
    for clause in children(n)
        .into_iter()
        .filter(|c| matches!(c.kind(), "superclass" | "interfaces" | "mixins"))
    {
        for tid in nodes(clause).filter(|c| c.kind() == "type_identifier") {
            let t = text(tid, s).trim();
            if !t.is_empty() && !ty.signals.super_types.iter().any(|x| x == t) {
                ty.signals.super_types.push(t.to_owned());
            }
        }
    }
    // Methods inside class_body
    if let Some(body) = children(n).into_iter().find(|c| c.kind() == "class_body") {
        for member in nodes(body).filter(|c| c.kind() == "method_signature") {
            let mname = nodes(member)
                .find(|c| c.kind() == "identifier")
                .map(|c| text(c, s))
                .unwrap_or("");
            if mname.is_empty() || mname == name {
                continue;
            }
            let mut m = Method {
                origin: None,
                name: mname.into(),
                key: None,
                params: vec![],
                annotations: vec![],
                calls: vec![],
                visibility: if mname.starts_with('_') {
                    "private".into()
                } else {
                    "public".into()
                },
                returns: None,
                helper: false,
                requests: vec![],
                tables: vec![],
                doc: None,
                span: Some(LineSpan {
                    start_line: member.start_position().row + 1,
                    end_line: member.end_position().row + 1,
                }),
                size: None,
                throws: vec![],
                literals: vec![],
            };
            if let Some(fn_body) = member
                .next_named_sibling()
                .filter(|s| s.kind() == "function_body")
            {
                m.span = Some(LineSpan {
                    start_line: member.start_position().row + 1,
                    end_line: fn_body.end_position().row + 1,
                });
                for sel in nodes(fn_body).filter(|c| c.kind() == "selector") {
                    let raw = text(sel, s);
                    if let Some(rest) = raw.strip_prefix('.') {
                        let target = rest.split('(').next().unwrap_or("").trim();
                        if !target.is_empty()
                            && target
                                .chars()
                                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
                        {
                            m.calls.push(Call {
                                target: target.to_owned(),
                                owner: None,
                                local: false,
                                trigger: None,
                                receiver: None,
                                argument_types: vec![],
                                resolution: None,
                                resolved_method_id: None,
                                candidates: vec![],
                                reason: None,
                                line: Some(sel.start_position().row + 1),
                            });
                        }
                    }
                }
            }
            ty.methods.push(m);
        }
    }
    Some(ty)
}

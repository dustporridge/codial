//! Kotlin language driver (Android Jetpack, Retrofit, Spring Boot, Ktor).
mod frameworks;
use crate::{
    analysis::{classify::rule::*, core::traits::*, resolve::*, shared::backend::*, syntax::*},
    model::*,
};
use frameworks::Library;
use tree_sitter::{Language, Node};

pub(super) const FAMILY: super::Family = super::Family {
    driver: &Kotlin,
    frameworks: &[
        &Library("android-jetpack"),
        &Library("retrofit"),
        &Library("spring-kotlin"),
        &Library("ktor"),
        &Library("exposed"),
    ],
};

struct Kotlin;

static RULES: &[&dyn ClassifyRule] = &[
    &Rule("kotlin.entry", Priority::Language, 99, ENTRY, |c| {
        !c.unit().routes.is_empty()
    }),
    &Rule("kotlin.database", Priority::Language, 96, EXIT, |c| {
        !c.unit().tables.is_empty()
            || c.unit().signals.annotations.iter().any(|a| {
                matches!(
                    a.as_str(),
                    "room-dao" | "retrofit-api" | "Repository"
                )
            })
    }),
    &Rule("kotlin.screen", Priority::Language, 93, ENTRY, |c| {
        c.unit()
            .signals
            .annotations
            .iter()
            .any(|a| a == "ComposableScreen")
            || c.unit().signals.super_types.iter().any(|t| {
                let short = t.split('<').next().unwrap_or(t).rsplit('.').next().unwrap_or(t);
                matches!(
                    short,
                    "Activity"
                        | "AppCompatActivity"
                        | "ComponentActivity"
                        | "FragmentActivity"
                        | "Fragment"
                        | "DialogFragment"
                        | "BottomSheetDialogFragment"
                        | "BroadcastReceiver"
                        | "Worker"
                        | "CoroutineWorker"
                )
            })
    }),
    &Rule("kotlin.contract", Priority::Language, 91, Role::Support, |c| {
        c.unit().signals.contract
    }),
    &Rule("kotlin.data", Priority::Language, 88, Role::Data, |c| {
        matches!(c.unit().declaration_kind.as_str(), "data_class" | "enum")
            || c.unit()
                .signals
                .annotations
                .iter()
                .any(|a| {
                    matches!(
                        a.as_str(),
                        "room-entity" | "jpa-entity" | "exposed-table" | "exposed-entity"
                    )
                })
            || (c.unit().declaration_kind == "class" && c.unit().methods.is_empty())
    }),
    &Rule("kotlin.viewmodel", Priority::Language, 86, CORE, |c| {
        c.unit()
            .signals
            .annotations
            .iter()
            .any(|a| matches!(a.as_str(), "HiltViewModel" | "Service"))
            || c.unit().signals.super_types.iter().any(|t| {
                let short = t.split('<').next().unwrap_or(t).rsplit('.').next().unwrap_or(t);
                matches!(short, "ViewModel" | "AndroidViewModel")
            })
    }),
    &Rule("kotlin.di", Priority::Language, 84, Role::Support, |c| {
        c.unit()
            .signals
            .annotations
            .iter()
            .any(|a| matches!(a.as_str(), "Module" | "Configuration" | "Application"))
            || c.unit().signals.super_types.iter().any(|t| {
                let short = t.split('<').next().unwrap_or(t).rsplit('.').next().unwrap_or(t);
                matches!(short, "Application" | "RoomDatabase")
            })
    }),
    &Rule("kotlin.orchestration", Priority::Language, 74, CORE, |c| {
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
    &Rule("kotlin.utility", Priority::Language, 20, Role::Support, |c| {
        !c.unit().methods.is_empty()
    }),
];

fn package_of(u: &CodeUnit) -> &str {
    u.fqn.rsplit_once('.').map(|v| v.0).unwrap_or("")
}

fn in_scope(from: &CodeUnit, to: &CodeUnit, owner: &str) -> bool {
    to.stack == "kotlin"
        && (owner.is_empty() && package_of(from) == package_of(to)
            || to.symbol == owner
            || from
                .signals
                .imports
                .iter()
                .any(|i| i.local == owner || i.source.ends_with(&format!(".{}", to.symbol))))
}

impl LanguageDriver for Kotlin {
    fn id(&self) -> &'static str {
        "kotlin"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["kotlin"]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["kt", "kts"]
    }
    fn manifest_names(&self) -> &'static [&'static str] {
        &["build.gradle.kts", "build.gradle", "pom.xml", "settings.gradle.kts"]
    }
    fn excluded_dirs(&self) -> &'static [&'static str] {
        &["build", ".gradle", ".idea", "out"]
    }
    fn skip_file(&self, file: &str) -> bool {
        file.ends_with("Test.kt")
            || file.ends_with("Tests.kt")
            || file.ends_with("Spec.kt")
            || file.ends_with(".gradle.kts")
            || file.contains("/test/")
            || file.contains("/androidTest/")
            || file.starts_with("test/")
            || file.starts_with("androidTest/")
    }
    fn manifest_hint(&self, line: &str) -> bool {
        line.starts_with("package ")
            || line.starts_with("import ")
            || line.starts_with('@')
            || line.contains("routing {")
            || line.contains("NavHost(")
    }
    fn emits_unit(&self, u: &CodeUnit) -> bool {
        !u.methods.is_empty() || !u.routes.is_empty() || !u.signals.route_templates.is_empty()
    }
    fn grammar(&self, _: &str) -> (&'static str, Language) {
        ("kotlin", tree_sitter_kotlin_ng::LANGUAGE.into())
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
        bind_routes(units, "kotlin", |u, v, o, _| in_scope(u, v, o));
    }
    fn extract(
        &self,
        root: Node,
        s: &str,
        u: &mut CodeUnit,
        others: &mut Vec<CodeUnit>,
        active: &ActiveFrameworks,
    ) {
        let mut pkg = String::new();
        for n in children(root) {
            if n.kind() == "package_header" {
                let raw = text(n, s)
                    .trim()
                    .trim_start_matches("package")
                    .trim()
                    .trim_end_matches(';');
                if !raw.is_empty() {
                    pkg = raw.to_owned();
                }
            } else if matches!(n.kind(), "import_list" | "import_header" | "import") {
                for imp in nodes(n).filter(|v| matches!(v.kind(), "import_header" | "import")) {
                    let raw = text(imp, s)
                        .trim()
                        .trim_start_matches("import")
                        .trim()
                        .trim_end_matches(';');
                    if raw.is_empty() {
                        continue;
                    }
                    let (source, local) = if let Some((src, alias)) = raw.split_once(" as ") {
                        (src.trim(), alias.trim())
                    } else {
                        let tail = raw.rsplit('.').next().unwrap_or(raw);
                        (raw, tail)
                    };
                    u.signals.imports.push(Import {
                        source: source.into(),
                        local: local.into(),
                        imported: source.rsplit('.').next().unwrap_or("*").into(),
                    });
                }
            }
        }
        if !pkg.is_empty() {
            u.fqn = format!("{pkg}.{}", u.symbol);
        }
        let base = u.clone();

        for n in nodes(root) {
            let parent_is_class_body = n
                .parent()
                .is_some_and(|p| matches!(p.kind(), "class_body" | "enum_class_body" | "function_body" | "lambda_literal"));
            if parent_is_class_body {
                continue;
            }
            match n.kind() {
                "class_declaration" | "object_declaration" => {
                    let Some(mut ty) = extract_class(&base, &pkg, n, s) else {
                        continue;
                    };
                    for plugin in active {
                        plugin.declaration(n, s, &mut ty);
                    }
                    others.push(ty);
                }
                "function_declaration" => {
                    if let Some(m) = extract_kt_method(n, s, &u.fields) {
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

fn extract_class(base: &CodeUnit, pkg: &str, n: Node, s: &str) -> Option<CodeUnit> {
    let name = children(n)
        .into_iter()
        .find(|c| matches!(c.kind(), "type_identifier" | "simple_identifier" | "identifier"))
        .map(|c| text(c, s))
        .unwrap_or("");
    if name.is_empty() {
        return None;
    }
    let header_text = text(n, s)
        .split('{')
        .next()
        .unwrap_or("");
    let kind = if n.kind() == "object_declaration" {
        "object"
    } else if header_text.contains("interface ") {
        "interface"
    } else if header_text.contains("enum class ") {
        "enum"
    } else if header_text.contains("data class ") {
        "data_class"
    } else {
        "class"
    };
    let mut ty = declaration(base, name, kind, n);
    if !pkg.is_empty() {
        ty.fqn = format!("{pkg}.{name}");
        ty.id = format!("{}:kotlin:{}", ty.project_id.0, ty.fqn);
    }
    if kind == "interface" {
        ty.signals.contract = true;
    }
    // Annotations on class (AST + preceding @ lines fallback for tree-sitter-kotlin-ng quirks)
    for (ann_name, _) in collect_node_annotations_with_arg(n, s) {
        if !ann_name.is_empty() && !ty.signals.annotations.iter().any(|a| a == &ann_name) {
            ty.signals.annotations.push(ann_name);
        }
    }
    // Supertypes (direct or nested under delegation_specifiers)
    for del in nodes(n).filter(|c| c.kind() == "delegation_specifier") {
        let raw = text(del, s)
            .split('(')
            .next()
            .unwrap_or("")
            .split('<')
            .next()
            .unwrap_or("")
            .trim();
        if !raw.is_empty() && !ty.signals.super_types.iter().any(|t| t == raw) {
            ty.signals.super_types.push(raw.to_owned());
        }
    }
    // Primary constructor properties & class body members
    for param in nodes(n).filter(|c| c.kind() == "class_parameter") {
        let pname = children(param)
            .into_iter()
            .find(|c| matches!(c.kind(), "simple_identifier" | "identifier"))
            .map(|c| text(c, s))
            .unwrap_or("");
        let ptype = children(param)
            .into_iter()
            .find(|c| c.kind() == "user_type" || c.kind() == "nullable_type")
            .map(|c| text(c, s))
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
    if let Some(body) = children(n)
        .into_iter()
        .find(|c| c.kind() == "class_body" || c.kind() == "enum_class_body")
    {
        for member in children(body) {
            match member.kind() {
                "function_declaration" => {
                    if let Some(m) = extract_kt_method(member, s, &ty.fields) {
                        ty.methods.push(m);
                    }
                }
                "property_declaration" => {
                    if let Some(vd) = children(member)
                        .into_iter()
                        .find(|c| c.kind() == "variable_declaration")
                    {
                        let pname = children(vd)
                            .into_iter()
                            .find(|c| matches!(c.kind(), "simple_identifier" | "identifier"))
                            .map(|c| text(c, s))
                            .unwrap_or("");
                        let ptype = children(vd)
                            .into_iter()
                            .find(|c| c.kind() == "user_type" || c.kind() == "nullable_type")
                            .map(|c| text(c, s))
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
                }
                _ => {}
            }
        }
    }
    Some(ty)
}

pub(super) fn collect_node_annotations_with_arg(n: Node<'_>, s: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    for mod_node in children(n).into_iter().filter(|c| c.kind() == "modifiers") {
        for ann in nodes(mod_node).filter(|c| c.kind() == "annotation") {
            let name = extract_annotation_name(ann, s);
            let arg = nodes(ann)
                .find(|v| v.kind() == "string_literal" || v.kind() == "line_string_literal")
                .map(|v| literal(text(v, s)).to_owned());
            if !name.is_empty() {
                out.push((name, arg));
            }
        }
    }
    // Fallback: scan immediately preceding `@Annotation(...)` lines in source
    let lines: Vec<&str> = s.lines().collect();
    let mut row = n.start_position().row;
    while row > 0 {
        row -= 1;
        let line = lines.get(row).map(|l| l.trim()).unwrap_or("");
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if !line.starts_with('@') {
            break;
        }
        let rest = line.trim_start_matches('@');
        let head = rest.split('(').next().unwrap_or(rest).trim();
        let name = head
            .split(':')
            .last()
            .unwrap_or(head)
            .rsplit('.')
            .next()
            .unwrap_or(head)
            .trim()
            .to_owned();
        let arg = rest.find('"').and_then(|lo| {
            let tail = &rest[lo + 1..];
            tail.find('"').map(|hi| tail[..hi].to_owned())
        });
        if !name.is_empty() && !out.iter().any(|(k, _)| k == &name) {
            out.push((name, arg));
        }
    }
    out
}

pub(super) fn extract_annotation_name(ann: Node, s: &str) -> String {
    let raw = text(ann, s).trim().trim_start_matches('@');
    let head = raw.split('(').next().unwrap_or(raw).trim();
    let head = head.split(':').last().unwrap_or(head).trim();
    head.rsplit('.').next().unwrap_or(head).to_owned()
}

fn extract_kt_method(n: Node, s: &str, fields: &[FieldFact]) -> Option<Method> {
    let name = children(n)
        .into_iter()
        .find(|c| matches!(c.kind(), "simple_identifier" | "identifier"))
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
    for mod_node in children(n).into_iter().filter(|c| c.kind() == "modifiers") {
        let mod_text = text(mod_node, s);
        if mod_text.contains("private") {
            m.visibility = "private".into();
        } else if mod_text.contains("protected") {
            m.visibility = "protected".into();
        } else if mod_text.contains("internal") {
            m.visibility = "internal".into();
        }
        for ann in nodes(mod_node).filter(|c| c.kind() == "annotation") {
            let ann_name = extract_annotation_name(ann, s);
            if !ann_name.is_empty() {
                m.annotations.push(ann_name);
            }
        }
    }
    // Extract calls from function_body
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

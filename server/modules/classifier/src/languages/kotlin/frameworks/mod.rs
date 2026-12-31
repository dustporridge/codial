use crate::{
    analysis::{
        core::traits::FrameworkAnalyzer, detect::Manifest, exits, shared::backend::*, sql,
        syntax::*,
    },
    model::*,
};
use tree_sitter::Node;

pub(super) struct Library(pub &'static str);

impl FrameworkAnalyzer for Library {
    fn id(&self) -> &'static str {
        self.0
    }
    fn language(&self) -> &'static str {
        "kotlin"
    }
    fn detect(&self, m: &Manifest) -> bool {
        match self.0 {
            "android-jetpack" => m.has(&[
                "androidx.",
                "android.",
                "dagger.hilt",
                "RoomDatabase",
                "ViewModel",
                "@Composable",
                "@Dao",
                "@Entity",
            ]),
            "retrofit" => m.has(&["retrofit2", "okhttp3"]),
            "spring-kotlin" => m.has(&["org.springframework"]),
            "ktor" => m.has(&["io.ktor"]),
            "exposed" => m.has(&["org.jetbrains.exposed"]),
            _ => false,
        }
    }
    fn declaration(&self, n: Node, s: &str, u: &mut CodeUnit) {
        match self.0 {
            "android-jetpack" => android_jetpack(n, s, u),
            "retrofit" => retrofit(n, s, u),
            "spring-kotlin" => spring_kotlin(n, s, u),
            "ktor" => ktor(n, s, u),
            "exposed" => exposed(n, s, u),
            _ => {}
        }
    }
}

fn first_string_arg(ann: Node, s: &str) -> Option<String> {
    nodes(ann)
        .find(|v| v.kind() == "string_literal" || v.kind() == "line_string_literal")
        .map(|v| literal(text(v, s)).to_owned())
}

fn android_jetpack(n: Node, s: &str, u: &mut CodeUnit) {
    // 1. Class-level Room @Dao / @Entity / Activity / Fragment
    if matches!(n.kind(), "class_declaration" | "object_declaration") {
        let is_dao = u.signals.annotations.iter().any(|a| a == "Dao");
        let is_entity = u.signals.annotations.iter().any(|a| a == "Entity");
        if is_entity && !u.signals.annotations.iter().any(|a| a == "room-entity") {
            u.signals.annotations.push("room-entity".into());
        }
        if is_dao {
            u.signals.contract = false;
            if !u.signals.annotations.iter().any(|a| a == "room-dao") {
                u.signals.annotations.push("room-dao".into());
            }
            for fn_node in nodes(n).filter(|c| c.kind() == "function_declaration") {
                let fn_name = children(fn_node)
                    .into_iter()
                    .find(|c| matches!(c.kind(), "simple_identifier" | "identifier"))
                    .map(|c| text(c, s))
                    .unwrap_or("");
                let line = fn_node.start_position().row + 1;
                for ann in children(fn_node)
                    .into_iter()
                    .filter(|c| c.kind() == "modifiers")
                    .flat_map(|m| nodes(m).filter(|c| c.kind() == "annotation"))
                {
                    let aname = super::extract_annotation_name(ann, s);
                    if aname == "Query" {
                        if let Some(q) = first_string_arg(ann, s) {
                            for p in sql::table_exits(&q, "room", fn_name, line) {
                                table(u, p);
                            }
                        }
                    } else if matches!(aname.as_str(), "Insert" | "Update" | "Delete" | "Upsert") {
                        table(
                            u,
                            exits::point(
                                ExitKind::Table,
                                "room",
                                fn_name,
                                &aname.to_ascii_uppercase(),
                                Some(&u.symbol),
                                line,
                            ),
                        );
                    }
                }
            }
        }
        // Activity / Fragment entry routes
        let is_android_screen = u.signals.super_types.iter().any(|t| {
            let short = t.split('<').next().unwrap_or(t).rsplit('.').next().unwrap_or(t);
            matches!(
                short,
                "Activity"
                    | "AppCompatActivity"
                    | "ComponentActivity"
                    | "FragmentActivity"
                    | "Fragment"
                    | "DialogFragment"
            )
        });
        if is_android_screen {
            let handler = u
                .methods
                .iter()
                .find(|m| matches!(m.name.as_str(), "onCreate" | "onCreateView" | "onViewCreated"))
                .map(|m| m.name.clone())
                .unwrap_or_else(|| u.symbol.clone());
            route(u, "SCREEN", &format!("/{}", u.symbol), &handler);
        }
    }
    // 2. Top-level or member @Composable screens & NavHost composable("route")
    if n.kind() == "function_declaration" {
        let fn_name = children(n)
            .into_iter()
            .find(|c| matches!(c.kind(), "simple_identifier" | "identifier"))
            .map(|c| text(c, s))
            .unwrap_or("");
        let is_composable = children(n)
            .into_iter()
            .filter(|c| c.kind() == "modifiers")
            .flat_map(|m| nodes(m).filter(|c| c.kind() == "annotation"))
            .any(|a| super::extract_annotation_name(a, s) == "Composable");
        if is_composable
            && (fn_name.ends_with("Screen")
                || fn_name.ends_with("Route")
                || fn_name.ends_with("Page")
                || fn_name.ends_with("App"))
        {
            if !u.signals.annotations.iter().any(|a| a == "ComposableScreen") {
                u.signals.annotations.push("ComposableScreen".into());
            }
            route(u, "SCREEN", &format!("/{fn_name}"), fn_name);
        }
        for call in nodes(n).filter(|c| c.kind() == "call_expression") {
            let Some(callee) = call.named_child(0) else {
                continue;
            };
            if text(callee, s).rsplit('.').next() == Some("composable") {
                if let Some(route_str) = first_string_arg(call, s) {
                    let path = format!("/{}", route_str.trim_start_matches('/'));
                    route(u, "SCREEN", &path, fn_name);
                }
            }
        }
    }
}

fn retrofit(n: Node, s: &str, u: &mut CodeUnit) {
    if n.kind() != "class_declaration" {
        return;
    }
    let mut found = false;
    for fn_node in nodes(n).filter(|c| c.kind() == "function_declaration") {
        let fn_name = children(fn_node)
            .into_iter()
            .find(|c| matches!(c.kind(), "simple_identifier" | "identifier"))
            .map(|c| text(c, s))
            .unwrap_or("");
        let line = fn_node.start_position().row + 1;
        for ann in children(fn_node)
            .into_iter()
            .filter(|c| c.kind() == "modifiers")
            .flat_map(|m| nodes(m).filter(|c| c.kind() == "annotation"))
        {
            let verb = super::extract_annotation_name(ann, s);
            if matches!(
                verb.as_str(),
                "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "HEAD" | "OPTIONS"
            ) {
                found = true;
                let target = first_string_arg(ann, s);
                table(
                    u,
                    exits::point(
                        ExitKind::Http,
                        "retrofit",
                        fn_name,
                        &verb,
                        target.as_deref(),
                        line,
                    ),
                );
            }
        }
    }
    if found {
        u.signals.contract = false;
        if !u.signals.annotations.iter().any(|a| a == "retrofit-api") {
            u.signals.annotations.push("retrofit-api".into());
        }
    }
}

fn spring_kotlin(n: Node, s: &str, u: &mut CodeUnit) {
    if n.kind() != "class_declaration" {
        return;
    }
    let is_controller = u
        .signals
        .annotations
        .iter()
        .any(|a| matches!(a.as_str(), "RestController" | "Controller"));
    if u.signals.annotations.iter().any(|a| a == "Entity")
        && !u.signals.annotations.iter().any(|a| a == "jpa-entity")
    {
        u.signals.annotations.push("jpa-entity".into());
    }
    if !is_controller {
        return;
    }
    let mut base = String::new();
    for (aname, arg) in super::collect_node_annotations_with_arg(n, s) {
        if aname == "RequestMapping" {
            if let Some(p) = arg {
                base = p;
            }
        }
    }
    for fn_node in nodes(n).filter(|c| c.kind() == "function_declaration") {
        let fn_name = children(fn_node)
            .into_iter()
            .find(|c| matches!(c.kind(), "simple_identifier" | "identifier"))
            .map(|c| text(c, s))
            .unwrap_or("");
        for (aname, arg) in super::collect_node_annotations_with_arg(fn_node, s) {
            let verb = match aname.as_str() {
                "GetMapping" => "GET",
                "PostMapping" => "POST",
                "PutMapping" => "PUT",
                "DeleteMapping" => "DELETE",
                "PatchMapping" => "PATCH",
                "RequestMapping" => "ALL",
                _ => continue,
            };
            let sub = arg.unwrap_or_default();
            let full = format!(
                "/{}",
                [base.trim_matches('/'), sub.trim_matches('/')]
                    .into_iter()
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>()
                    .join("/")
            );
            route(u, verb, &full, fn_name);
        }
    }
}

fn ktor(n: Node, s: &str, u: &mut CodeUnit) {
    if n.kind() != "function_declaration" {
        return;
    }
    let fn_name = children(n)
        .into_iter()
        .find(|c| matches!(c.kind(), "simple_identifier" | "identifier"))
        .map(|c| text(c, s))
        .unwrap_or("");
    let mut route_scopes: Vec<(usize, usize, String)> = Vec::new();
    for call in nodes(n).filter(|c| c.kind() == "call_expression") {
        let Some(callee) = call.named_child(0) else {
            continue;
        };
        let raw_callee = text(callee, s).split('(').next().unwrap_or("");
        let op = raw_callee.rsplit('.').next().unwrap_or("");
        if op == "route" {
            if let Some(sub) = first_string_arg(call, s) {
                let parent_prefix = route_scopes
                    .iter()
                    .rev()
                    .find(|(lo, hi, _)| call.start_byte() >= *lo && call.end_byte() <= *hi)
                    .map(|(_, _, p)| p.as_str())
                    .unwrap_or("");
                let combined = format!("{}/{}", parent_prefix.trim_end_matches('/'), sub.trim_start_matches('/'));
                route_scopes.push((call.start_byte(), call.end_byte(), combined));
            }
            continue;
        }
        let verb = op.to_uppercase();
        if !http(&verb) {
            continue;
        }
        let parent_prefix = route_scopes
            .iter()
            .rev()
            .find(|(lo, hi, _)| call.start_byte() >= *lo && call.end_byte() <= *hi)
            .map(|(_, _, p)| p.as_str())
            .unwrap_or("");
        let sub = first_string_arg(call, s).unwrap_or_default();
        if parent_prefix.is_empty() && sub.is_empty() {
            continue;
        }
        let full = if sub.is_empty() {
            parent_prefix.to_owned()
        } else if parent_prefix.is_empty() {
            format!("/{}", sub.trim_start_matches('/'))
        } else {
            format!(
                "{}/{}",
                parent_prefix.trim_end_matches('/'),
                sub.trim_start_matches('/')
            )
        };
        route(u, &verb, &full, fn_name);
    }
}

fn exposed(n: Node, s: &str, u: &mut CodeUnit) {
    if matches!(n.kind(), "class_declaration" | "object_declaration") {
        let is_table = u.signals.super_types.iter().any(|t| {
            let short = t.split('<').next().unwrap_or(t).rsplit('.').next().unwrap_or(t);
            matches!(
                short,
                "Table"
                    | "IntIdTable"
                    | "LongIdTable"
                    | "UUIDTable"
                    | "IdTable"
                    | "CompositeIdTable"
            )
        });
        if is_table && !u.signals.annotations.iter().any(|a| a == "exposed-table") {
            u.signals.annotations.push("exposed-table".into());
        }
        let is_entity = u.signals.super_types.iter().any(|t| {
            let short = t.split('<').next().unwrap_or(t).rsplit('.').next().unwrap_or(t);
            matches!(short, "IntEntity" | "LongEntity" | "UUIDEntity" | "Entity")
        });
        if is_entity && !u.signals.annotations.iter().any(|a| a == "exposed-entity") {
            u.signals.annotations.push("exposed-entity".into());
        }
        let has_exposed = u
            .signals
            .imports
            .iter()
            .any(|i| i.source.starts_with("org.jetbrains.exposed"));
        if !has_exposed || is_table || is_entity {
            return;
        }
        for fn_node in nodes(n).filter(|c| c.kind() == "function_declaration") {
            let fn_name = children(fn_node)
                .into_iter()
                .find(|c| matches!(c.kind(), "simple_identifier" | "identifier"))
                .map(|c| text(c, s))
                .unwrap_or("");
            for call in nodes(fn_node).filter(|c| c.kind() == "call_expression") {
                let Some(callee) = call.named_child(0) else {
                    continue;
                };
                let raw = text(callee, s);
                let (owner, op) = raw
                    .rsplit_once('.')
                    .map(|(o, f)| (o.trim(), f.trim()))
                    .unwrap_or(("", raw.trim()));
                let line = call.start_position().row + 1;
                if matches!(
                    op,
                    "select"
                        | "selectAll"
                        | "selectWhere"
                        | "insert"
                        | "insertAndGetId"
                        | "update"
                        | "deleteWhere"
                        | "deleteAll"
                        | "upsert"
                        | "batchInsert"
                        | "all"
                        | "find"
                        | "findById"
                        | "new"
                ) && !owner.is_empty()
                    && owner
                        .rsplit('.')
                        .next()
                        .is_some_and(|t| t.starts_with(char::is_uppercase))
                {
                    let target = owner.rsplit('.').next().unwrap_or(owner);
                    table(
                        u,
                        exits::point(
                            ExitKind::Table,
                            "exposed",
                            fn_name,
                            &op.to_ascii_uppercase(),
                            Some(target),
                            line,
                        ),
                    );
                } else if matches!(
                    op,
                    "transaction"
                        | "suspendedTransactionAsync"
                        | "newSuspendedTransaction"
                        | "inTopLevelSuspendTransaction"
                ) {
                    table(
                        u,
                        exits::point(
                            ExitKind::Table,
                            "exposed",
                            fn_name,
                            &op.to_ascii_uppercase(),
                            None,
                            line,
                        ),
                    );
                }
            }
        }
    }
}

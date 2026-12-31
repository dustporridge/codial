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
        "dart"
    }
    fn detect(&self, m: &Manifest) -> bool {
        match self.0 {
            "flutter" => m.has(&[
                "flutter",
                "go_router",
                "flutter_bloc",
                "riverpod",
                "provider",
                "StatelessWidget",
                "StatefulWidget",
            ]),
            "dart-network" => m.has(&["dio", "package:http/http.dart", "http:", "retrofit"]),
            "dart-storage" => m.has(&[
                "drift",
                "sqflite",
                "isar",
                "hive",
                "shared_preferences",
                "DriftDatabase",
            ]),
            _ => false,
        }
    }
    fn declaration(&self, n: Node, s: &str, u: &mut CodeUnit) {
        match self.0 {
            "flutter" => flutter(n, s, u),
            "dart-network" => dart_network(n, s, u),
            "dart-storage" => dart_storage(n, s, u),
            _ => {}
        }
    }
}

fn flutter(n: Node, s: &str, u: &mut CodeUnit) {
    // 1. GoRoute(path: '/...', ...)
    if n.kind() == "program" {
        let raw = text(n, s);
        if raw.contains("GoRoute(") {
            for (idx, line) in raw.lines().enumerate() {
                let trimmed = line.trim();
                if let Some(pos) = trimmed.find("path:") {
                    let tail = trimmed[pos + 5..].trim();
                    if let Some(quote) = tail.chars().next().filter(|c| *c == '\'' || *c == '"') {
                        if let Some(end) = tail[1..].find(quote) {
                            let path = &tail[1..1 + end];
                            if path.starts_with('/') {
                                let handler = format!("GoRoute {}", path);
                                if !u.methods.iter().any(|m| m.name == handler) {
                                    u.methods.push(Method {
                                        origin: Some(MethodOrigin::FrameworkGenerated),
                                        name: handler.clone(),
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
                                            start_line: idx + 1,
                                            end_line: idx + 1,
                                        }),
                                        size: None,
                                        throws: vec![],
                                        literals: vec![],
                                    });
                                }
                                route(u, "SCREEN", path, &handler);
                            }
                        }
                    }
                }
            }
        }
        return;
    }

    // 2. Flutter Screen/Page/View/App Widgets
    if n.kind() == "class_definition" {
        let is_widget = u.signals.super_types.iter().any(|t| {
            matches!(
                t.as_str(),
                "StatelessWidget" | "StatefulWidget" | "ConsumerWidget" | "ConsumerStatefulWidget" | "HookWidget"
            )
        });
        if is_widget
            && (u.symbol.ends_with("Page")
                || u.symbol.ends_with("Screen")
                || u.symbol.ends_with("View")
                || u.symbol.ends_with("App"))
        {
            let handler = u
                .methods
                .iter()
                .find(|m| m.name == "build" || m.name == "createState")
                .map(|m| m.name.clone())
                .unwrap_or_else(|| "build".into());
            if !u.methods.iter().any(|m| m.name == handler) {
                u.methods.push(Method {
                    origin: Some(MethodOrigin::FrameworkGenerated),
                    name: handler.clone(),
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
                    span: u.span.clone(),
                    size: None,
                    throws: vec![],
                    literals: vec![],
                });
            }
            route(u, "SCREEN", &format!("/{}", u.symbol), &handler);
        }
    }
}

fn dart_network(n: Node, s: &str, u: &mut CodeUnit) {
    if n.kind() != "class_definition" {
        return;
    }
    let raw = text(n, s);
    let line = n.start_position().row + 1;
    let is_dio = raw.contains("Dio")
        || raw.contains(".get(") && raw.contains("Response")
        || raw.contains("dio.get(")
        || raw.contains("dio.post(")
        || raw.contains("dio.put(")
        || raw.contains("dio.delete(");
    let is_http = raw.contains("http.get(")
        || raw.contains("http.post(")
        || raw.contains("http.put(")
        || raw.contains("http.delete(")
        || raw.contains("http.Client");
    if is_dio || is_http {
        let via = if is_dio { "dio" } else { "http" };
        if !u.signals.annotations.iter().any(|a| a == "flutter-http") {
            u.signals.annotations.push("flutter-http".into());
        }
        table(
            u,
            exits::point(ExitKind::Http, via, &u.symbol, "HTTP", Some(&u.symbol), line),
        );
    }
}

fn dart_storage(n: Node, s: &str, u: &mut CodeUnit) {
    if n.kind() != "class_definition" {
        return;
    }
    let line = n.start_position().row + 1;
    let is_drift_table = u.signals.super_types.iter().any(|t| t == "Table");
    if is_drift_table && !u.signals.annotations.iter().any(|a| a == "dart-model") {
        u.signals.annotations.push("dart-model".into());
    }
    let raw = text(n, s);
    let is_storage = u.signals.annotations.iter().any(|a| a == "DriftDatabase")
        || raw.contains("SharedPreferences")
        || raw.contains("openDatabase(")
        || raw.contains("sqflite")
        || raw.contains("Hive.box")
        || raw.contains("Isar");
    if is_storage {
        if !u.signals.annotations.iter().any(|a| a == "flutter-storage") {
            u.signals.annotations.push("flutter-storage".into());
        }
        table(
            u,
            exits::point(
                ExitKind::Table,
                "dart-storage",
                &u.symbol,
                "STORAGE",
                Some(&u.symbol),
                line,
            ),
        );
    }
    for str_node in nodes(n).filter(|v| v.kind() == "string_literal") {
        let val = literal(text(str_node, s));
        if val.len() > 10 {
            for p in sql::table_exits(val, "sqflite", &u.symbol, str_node.start_position().row + 1) {
                table(u, p);
            }
        }
    }
}

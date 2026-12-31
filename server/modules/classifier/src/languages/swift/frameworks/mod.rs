use crate::{
    analysis::{core::traits::FrameworkAnalyzer, detect::Manifest, exits, shared::backend::*, syntax::*},
    model::*,
};
use tree_sitter::Node;

pub(super) struct Library(pub &'static str);

impl FrameworkAnalyzer for Library {
    fn id(&self) -> &'static str {
        self.0
    }
    fn language(&self) -> &'static str {
        "swift"
    }
    fn detect(&self, m: &Manifest) -> bool {
        match self.0 {
            "apple-ui" => m.has(&["SwiftUI", "UIKit", "AppKit", "Combine"]),
            "swift-network" => m.has(&["Alamofire", "Moya", "URLSession", "Foundation"]),
            "swift-storage" => m.has(&["SwiftData", "CoreData", "GRDB", "RealmSwift", "@Model", "NSManagedObject"]),
            _ => false,
        }
    }
    fn declaration(&self, n: Node, s: &str, u: &mut CodeUnit) {
        match self.0 {
            "apple-ui" => apple_ui(n, s, u),
            "swift-network" => swift_network(n, s, u),
            "swift-storage" => swift_storage(n, s, u),
            _ => {}
        }
    }
}

fn apple_ui(_n: Node, _s: &str, u: &mut CodeUnit) {
    let is_screen = u.signals.super_types.iter().any(|t| {
        let short = t.rsplit('.').next().unwrap_or(t);
        matches!(
            short,
            "View"
                | "App"
                | "UIViewController"
                | "UITableViewController"
                | "UICollectionViewController"
                | "UIApplicationDelegate"
                | "UISceneDelegate"
                | "NSViewController"
                | "NSWindowController"
                | "NSApplicationDelegate"
        )
    });
    if is_screen {
        let handler = u
            .methods
            .iter()
            .find(|m| matches!(m.name.as_str(), "viewDidLoad" | "loadView" | "application"))
            .map(|m| m.name.clone())
            .unwrap_or_else(|| "body".into());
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

fn swift_network(n: Node, s: &str, u: &mut CodeUnit) {
    let is_moya = u
        .signals
        .super_types
        .iter()
        .any(|t| t.rsplit('.').next() == Some("TargetType"));
    if is_moya {
        if !u.signals.annotations.iter().any(|a| a == "swift-http-client") {
            u.signals.annotations.push("swift-http-client".into());
        }
        table(
            u,
            exits::point(
                ExitKind::Http,
                "moya",
                &u.symbol,
                "REQUEST",
                Some(&u.symbol),
                n.start_position().row + 1,
            ),
        );
    }
    let has_session_field = u
        .fields
        .iter()
        .any(|f| f.ty.contains("URLSession") || f.name.to_ascii_lowercase().contains("session"));
    let is_web_repo = u
        .signals
        .super_types
        .iter()
        .any(|t| t.contains("WebRepository") || t.contains("APIClient") || t.contains("NetworkService"));
    if is_web_repo {
        if !u.signals.annotations.iter().any(|a| a == "swift-http-client") {
            u.signals.annotations.push("swift-http-client".into());
        }
        table(
            u,
            exits::point(
                ExitKind::Http,
                "urlsession",
                &u.symbol,
                "HTTP",
                Some(&u.symbol),
                n.start_position().row + 1,
            ),
        );
    }
    for call in nodes(n).filter(|c| c.kind() == "call_expression") {
        let Some(callee) = call.named_child(0) else {
            continue;
        };
        let raw = text(callee, s);
        let line = call.start_position().row + 1;
        if raw.ends_with(".dataTaskPublisher")
            || ((raw.contains("URLSession") || (has_session_field && raw.to_ascii_lowercase().contains("session")))
                && (raw.ends_with(".data")
                    || raw.ends_with(".dataTask")
                    || raw.ends_with(".upload")
                    || raw.ends_with(".download")))
        {
            if !u.signals.annotations.iter().any(|a| a == "swift-http-client") {
                u.signals.annotations.push("swift-http-client".into());
            }
            table(
                u,
                exits::point(ExitKind::Http, "urlsession", &u.symbol, "HTTP", None, line),
            );
        } else if (raw.starts_with("AF.") || raw.contains("Session.")) && raw.ends_with(".request") {
            if !u.signals.annotations.iter().any(|a| a == "swift-http-client") {
                u.signals.annotations.push("swift-http-client".into());
            }
            table(
                u,
                exits::point(ExitKind::Http, "alamofire", &u.symbol, "HTTP", None, line),
            );
        }
    }
}

fn swift_storage(n: Node, s: &str, u: &mut CodeUnit) {
    let is_model = u.signals.annotations.iter().any(|a| a == "Model")
        || u.signals.super_types.iter().any(|t| {
            let short = t.rsplit('.').next().unwrap_or(t);
            matches!(
                short,
                "NSManagedObject" | "FetchableRecord" | "PersistableRecord" | "TableRecord" | "Object"
            )
        });
    if is_model && !u.signals.annotations.iter().any(|a| a == "swift-model") {
        u.signals.annotations.push("swift-model".into());
    }
    let raw = text(n, s);
    if raw.contains("ModelContext")
        || raw.contains("NSManagedObjectContext")
        || raw.contains("NSFetchRequest")
        || raw.contains("DatabaseQueue")
        || raw.contains("DatabasePool")
    {
        if !u.signals.annotations.iter().any(|a| a == "swift-storage") {
            u.signals.annotations.push("swift-storage".into());
        }
        table(
            u,
            exits::point(
                ExitKind::Table,
                "swift-storage",
                &u.symbol,
                "QUERY",
                Some(&u.symbol),
                n.start_position().row + 1,
            ),
        );
    }
}

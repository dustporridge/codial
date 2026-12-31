use crate::{
    analysis::{
        core::traits::FrameworkAnalyzer, detect::Manifest, exits, shared::backend::*, sql,
        syntax::*,
    },
    model::{CodeUnit, ExitKind},
};
use tree_sitter::Node;
pub(super) struct Library(pub &'static str, pub &'static str);
impl FrameworkAnalyzer for Library {
    fn id(&self) -> &'static str {
        self.0
    }
    fn language(&self) -> &'static str {
        "rust"
    }
    fn detect(&self, m: &Manifest) -> bool {
        m.has(&[self.1, self.0])
    }
    fn declaration(&self, n: Node, s: &str, u: &mut CodeUnit) {
        let name = field(n, "name", s);
        if self.0 == "actix-web" {
            let mut prev = n.prev_named_sibling();
            while let Some(attr) = prev.filter(|a| a.kind() == "attribute_item") {
                prev = attr.prev_named_sibling();
                let Some(meta) = attr.named_child(0) else {
                    continue;
                };
                let Some(key) = meta.named_child(0) else {
                    continue;
                };
                let verb = text(key, s)
                    .rsplit("::")
                    .next()
                    .unwrap_or("")
                    .to_uppercase();
                if http(&verb) {
                    if let Some(path) = nodes(meta).find_map(|v| string(v, s)) {
                        route(u, &verb, &path, name)
                    }
                }
            }
        }
        let Some(body) = n.child_by_field_name("body") else {
            return;
        };
        for call in
            nodes(body).filter(|v| matches!(v.kind(), "call_expression" | "macro_invocation"))
        {
            if self.0 == "sqlx-rust" {
                let macro_call = call.kind() == "macro_invocation";
                let f = field(call, if macro_call { "macro" } else { "function" }, s);
                let f = f.split("::<").next().unwrap_or(f);
                let key = f.strip_prefix("sqlx::").unwrap_or(f);
                let has_sqlx_import = u
                    .signals
                    .imports
                    .iter()
                    .any(|i| i.source == "sqlx" || i.source.starts_with("sqlx::"));
                if !macro_call
                    && (key == "QueryBuilder::new"
                        || (has_sqlx_import && f.ends_with(".push")))
                {
                    if let Some(literal) = args(call).first().and_then(|v| string(*v, s)) {
                        for p in
                            sql::table_exits(&literal, "sqlx", name, call.start_position().row + 1)
                        {
                            table(u, p);
                        }
                    }
                    continue;
                }
                if !matches!(
                    key,
                    "query"
                        | "query_as"
                        | "query_scalar"
                        | "query_unchecked"
                        | "query_as_unchecked"
                        | "raw_sql"
                ) {
                    continue;
                }
                if !f.starts_with("sqlx::")
                    && !u
                        .signals
                        .imports
                        .iter()
                        .any(|i| i.local == key && i.source == "sqlx")
                {
                    continue;
                }
                let params = if macro_call {
                    children(call)
                        .into_iter()
                        .find(|a| a.kind() == "token_tree")
                        .map(children)
                        .unwrap_or_default()
                } else {
                    args(call)
                };
                let index = usize::from(macro_call && key.starts_with("query_as"));
                if let Some(literal) = params.get(index).and_then(|v| string(*v, s)) {
                    for p in sql::table_exits(&literal, "sqlx", name, call.start_position().row + 1)
                    {
                        table(u, p);
                    }
                }
                continue;
            }
            if self.0 == "sea-orm" {
                let f = field(call, "function", s);
                let f = f.split("::<").next().unwrap_or(f);
                let line = call.start_position().row + 1;
                let has_sea_orm = u
                    .signals
                    .imports
                    .iter()
                    .any(|i| i.source == "sea_orm" || i.source.starts_with("sea_orm::"));
                if let Some((owner, op)) = f.rsplit_once("::") {
                    let tail = owner.rsplit("::").next().unwrap_or(owner);
                    let is_entity = owner == "Entity"
                        || owner.ends_with("::Entity")
                        || (has_sea_orm
                            && tail.starts_with(char::is_uppercase)
                            && !matches!(
                                tail,
                                "Vec" | "Option" | "Result" | "HashMap" | "BTreeMap" | "String" | "Box" | "Arc"
                            ));
                    if matches!(
                        op,
                        "find"
                            | "find_by_id"
                            | "insert"
                            | "insert_many"
                            | "update"
                            | "update_many"
                            | "delete"
                            | "delete_by_id"
                            | "delete_many"
                    ) && is_entity
                    {
                        let target = owner
                            .strip_suffix("::Entity")
                            .and_then(|p| p.rsplit("::").next())
                            .unwrap_or(tail);
                        table(
                            u,
                            exits::point(
                                ExitKind::Table,
                                "sea-orm",
                                name,
                                &op.to_ascii_uppercase(),
                                Some(target),
                                line,
                            ),
                        );
                    }
                } else if let Some((_, op)) = f.rsplit_once('.') {
                    if has_sea_orm
                        && matches!(op, "insert" | "update" | "delete" | "save")
                        && args(call).len() == 1
                    {
                        table(
                            u,
                            exits::point(
                                ExitKind::Table,
                                "sea-orm",
                                name,
                                &op.to_ascii_uppercase(),
                                None,
                                line,
                            ),
                        );
                    }
                }
                continue;
            }
            if self.0 == "diesel" {
                let f = field(call, "function", s);
                let f = f.split("::<").next().unwrap_or(f);
                let line = call.start_position().row + 1;
                let key = f.strip_prefix("diesel::").unwrap_or(f);
                if matches!(key, "insert_into" | "update" | "delete") {
                    let target = args(call)
                        .first()
                        .map(|a| text(*a, s).rsplit("::").next().unwrap_or(text(*a, s)));
                    table(
                        u,
                        exits::point(
                            ExitKind::Table,
                            "diesel",
                            name,
                            &key.to_ascii_uppercase(),
                            target,
                            line,
                        ),
                    );
                } else if key == "sql_query" {
                    if let Some(literal) = args(call).first().and_then(|v| string(*v, s)) {
                        for p in sql::table_exits(&literal, "diesel", name, line) {
                            table(u, p);
                        }
                    }
                } else if let Some((_, op)) = f.rsplit_once('.') {
                    let has_diesel = u
                        .signals
                        .imports
                        .iter()
                        .any(|i| i.source == "diesel" || i.source.starts_with("diesel::"));
                    if has_diesel
                        && matches!(op, "load" | "first" | "get_result" | "get_results" | "execute")
                    {
                        let target = root_diesel_table(call, s);
                        table(
                            u,
                            exits::point(
                                ExitKind::Table,
                                "diesel",
                                name,
                                &op.to_ascii_uppercase(),
                                target.as_deref(),
                                line,
                            ),
                        );
                    }
                }
                continue;
            }
            if self.0 == "tonic" {
                continue;
            }
            if self.0 == "actix-web" {
                if call.kind() == "call_expression" {
                    let parent_is_field =
                        call.parent().is_some_and(|p| p.kind() == "field_expression");
                    if !parent_is_field {
                        let f = field(call, "function", s);
                        if f.ends_with(".service") || f.ends_with(".route") {
                            extract_actix_chain(call, s, u, "");
                        }
                    }
                }
                continue;
            }
            if !field(call, "function", s).ends_with(".route") {
                continue;
            }
            let a = args(call);
            let (Some(path), Some(&verbs)) = (a.first().and_then(|v| string(*v, s)), a.get(1))
            else {
                continue;
            };
            for reg in nodes(verbs).filter(|v| v.kind() == "call_expression") {
                let fn_name = field(reg, "function", s);
                let verb = if self.0 == "axum" {
                    fn_name.rsplit(['.', ':']).next().unwrap_or("")
                } else if let Some(prefix) = fn_name.strip_suffix("().to") {
                    prefix.rsplit("::").next().unwrap_or("")
                } else {
                    continue;
                };
                let verb = verb.to_uppercase();
                if !http(&verb) {
                    continue;
                }
                let Some(&arg) = args(reg).first() else {
                    continue;
                };
                if matches!(arg.kind(), "identifier" | "scoped_identifier") {
                    register(u, &verb, &path, text(arg, s));
                }
            }
        }
    }
}

fn join_actix_path(base: &str, seg: &str) -> String {
    let base = base.trim_end_matches('/');
    let seg = seg.trim();
    if base.is_empty() {
        if seg.starts_with('/') {
            seg.to_owned()
        } else if seg.is_empty() {
            "/".to_owned()
        } else {
            format!("/{seg}")
        }
    } else if seg.is_empty() || seg == "/" {
        base.to_owned()
    } else if seg.starts_with('/') {
        format!("{base}{seg}")
    } else {
        format!("{base}/{seg}")
    }
}

fn extract_actix_chain(node: Node, s: &str, u: &mut CodeUnit, inherited_prefix: &str) {
    // Collect call chain from innermost receiver to outermost call.
    let mut chain = Vec::new();
    let mut cur = node;
    while cur.kind() == "call_expression" {
        chain.push(cur);
        let Some(func) = cur.child_by_field_name("function") else {
            break;
        };
        if func.kind() == "field_expression" {
            if let Some(val) = func.child_by_field_name("value") {
                cur = val;
                continue;
            }
        }
        break;
    }
    chain.reverse();
    let mut prefix = inherited_prefix.to_owned();
    let mut is_resource = false;
    for call in chain {
        let f = field(call, "function", s);
        let a = args(call);
        if f.ends_with("::scope") || f == "scope" {
            if let Some(seg) = a.first().and_then(|v| string(*v, s)) {
                prefix = join_actix_path(&prefix, &seg);
            }
        } else if f.ends_with("::resource") || f == "resource" {
            if let Some(seg) = a.first().and_then(|v| string(*v, s)) {
                prefix = join_actix_path(&prefix, &seg);
                is_resource = true;
            }
        } else if f.ends_with(".service") {
            if let Some(&arg0) = a.first() {
                if arg0.kind() == "call_expression" {
                    extract_actix_chain(arg0, s, u, &prefix);
                }
            }
        } else if f.ends_with(".route") {
            if is_resource && a.len() == 1 {
                extract_actix_verbs(a[0], s, u, &prefix);
            } else if a.len() >= 2 {
                let sub = string(a[0], s).unwrap_or_else(|| {
                    let raw = text(a[0], s).trim().trim_start_matches('&');
                    let leaf = raw.rsplit('.').next().unwrap_or(raw).trim();
                    if leaf.is_empty() {
                        "/".to_owned()
                    } else {
                        format!("/{leaf}")
                    }
                });
                let full = join_actix_path(&prefix, &sub);
                extract_actix_verbs(a[1], s, u, &full);
            }
        }
    }
}

fn extract_actix_verbs(verbs: Node, s: &str, u: &mut CodeUnit, path: &str) {
    for reg in nodes(verbs).filter(|v| v.kind() == "call_expression") {
        let fn_name = field(reg, "function", s);
        let Some(prefix) = fn_name.strip_suffix("().to") else {
            continue;
        };
        let verb = prefix.rsplit("::").next().unwrap_or("").to_uppercase();
        if !http(&verb) {
            continue;
        }
        let Some(&arg) = args(reg).first() else {
            continue;
        };
        if matches!(arg.kind(), "identifier" | "scoped_identifier") {
            let handler = text(arg, s);
            if !u
                .signals
                .route_templates
                .iter()
                .any(|r| r.method == verb && r.path == path && r.handler == handler)
            {
                register(u, &verb, path, handler);
            }
        }
    }
}

fn root_diesel_table(call: Node, s: &str) -> Option<String> {
    let mut cur = call;
    while cur.kind() == "call_expression" {
        let func = cur.child_by_field_name("function")?;
        if func.kind() == "field_expression" {
            cur = func.child_by_field_name("value")?;
        } else {
            break;
        }
    }
    let raw = text(cur, s).rsplit("::").next().unwrap_or(text(cur, s));
    if raw.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !raw.is_empty() {
        Some(raw.to_owned())
    } else {
        None
    }
}

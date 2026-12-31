use crate::{
    analysis::{
        core::traits::FrameworkAnalyzer, detect::Manifest, shared::backend::*, sql, syntax::*,
    },
    model::CodeUnit,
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

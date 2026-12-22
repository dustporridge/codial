use crate::{
    core::traits::{LanguageDriver, Plugins},
    resolve::*,
};
use codial_domain::analysis::{Call, CodeUnit};
use tree_sitter::{Language, Node};
pub(crate) struct Driver;
impl LanguageDriver for Driver {
    fn baseline_rules(&self) -> &'static [&'static dyn crate::classify::ClassifyRule] {
        super::rules::RULES
    }
    fn id(&self) -> &'static str {
        "typescript"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["typescript", "vue", "react"]
    }
    fn manifest_names(&self) -> &'static [&'static str] {
        &["package.json"]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["ts", "js", "vue", "tsx", "jsx"]
    }
    fn stack(&self, ext: &str, known: &[String]) -> &'static str {
        match ext {
            "vue" => "vue",
            "tsx" | "jsx" => "react",
            _ if known.iter().any(|s| s == "vue") => "vue",
            _ if known.iter().any(|s| s == "react") => "react",
            _ => "typescript",
        }
    }
    fn language(&self, ext: &str) -> &'static str {
        if matches!(ext, "js" | "jsx") {
            "javascript"
        } else {
            "typescript"
        }
    }
    fn web(&self) -> bool {
        true
    }
    fn link_calls(&self) -> bool {
        true
    }
    fn binding_header(&self, u: &CodeUnit, h: &mut blake3::Hasher) {
        h.update(
            &serde_json::to_vec(
                &(u.signals
                    .frontend
                    .as_ref()
                    .and_then(|f| f.default_export.as_deref())),
            )
            .expect("serializable binding header"),
        );
    }
    fn grammar(&self, ext: &str) -> (&'static str, Language) {
        if matches!(ext, "jsx" | "tsx") {
            ("tsx", tree_sitter_typescript::LANGUAGE_TSX.into())
        } else {
            ("ts", tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
        }
    }
    fn extract(
        &self,
        n: Node,
        s: &str,
        u: &mut CodeUnit,
        _: &mut Vec<CodeUnit>,
        plugins: &Plugins,
    ) {
        super::frontend(n, s, u);
        if plugins.is_empty() {
            u.fields = super::typescript_fields(n, s);
            if !u.fields.is_empty() && u.methods.is_empty() {
                u.declaration_kind = "interface".into();
                u.kind = "dto".into()
            }
        }
    }
    fn resolve(
        &self,
        r: &Resolver,
        i: usize,
        c: &Call,
        _: Option<(&str, usize)>,
    ) -> CallResolution {
        r.module_call(i, c)
    }
}

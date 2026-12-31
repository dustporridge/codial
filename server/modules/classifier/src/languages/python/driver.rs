use crate::model::{Call, CodeUnit};
use crate::{
    analysis::core::traits::{ActiveFrameworks, LanguageDriver},
    analysis::resolve::*,
};
use tree_sitter::{Language, Node};
pub(crate) struct Driver;
impl LanguageDriver for Driver {
    fn baseline_rules(&self) -> &'static [&'static dyn crate::analysis::classify::ClassifyRule] {
        super::rules::RULES
    }
    fn id(&self) -> &'static str {
        "python"
    }
    fn manifest_names(&self) -> &'static [&'static str] {
        &["pyproject.toml", "requirements.txt", "Pipfile"]
    }
    fn excluded_dirs(&self) -> &'static [&'static str] {
        &[
            "venv",
            ".venv",
            "__pycache__",
            ".pytest_cache",
            ".mypy_cache",
            ".ruff_cache",
        ]
    }
    fn skip_file(&self, file: &str) -> bool {
        let base = file.rsplit('/').next().unwrap_or(file);
        file.starts_with("tests/")
            || file.contains("/tests/")
            || file.starts_with("test/")
            || file.contains("/test/")
            || file.starts_with("migrations/")
            || file.contains("/migrations/")
            || file.starts_with("alembic/")
            || file.contains("/alembic/")
            || base.starts_with("test_")
            || file.ends_with("_test.py")
            || base == "conftest.py"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["py"]
    }
    fn profile_key(&self, _stack: &str) -> Option<&'static str> {
        Some("python-web")
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["python"]
    }
    fn module_name(&self, stem: &str) -> String {
        stem.replace('/', ".")
    }
    fn declaration(&self) -> &'static str {
        "module"
    }
    fn link_calls(&self) -> bool {
        true
    }
    fn binding_header(&self, u: &CodeUnit, h: &mut blake3::Hasher) {
        h.update(
            &serde_json::to_vec(
                &(u.signals
                    .python
                    .as_ref()
                    .map(|p| (&p.abstract_methods, &p.generators, &p.asynchronous))),
            )
            .expect("serializable binding header"),
        );
    }
    fn grammar(&self, _: &str) -> (&'static str, Language) {
        ("python", tree_sitter_python::LANGUAGE.into())
    }
    fn extract(
        &self,
        n: Node,
        s: &str,
        u: &mut CodeUnit,
        others: &mut Vec<CodeUnit>,
        frameworks: &ActiveFrameworks,
    ) {
        let mut hooks = super::Extensions::default();
        for p in frameworks {
            p.configure(&mut hooks)
        }
        super::python(&hooks, n, s, u, others)
    }
    fn index(&self, r: &mut Resolver, i: usize) {
        for base in &r.units[i].signals.super_types {
            if let Some(parent) = r.py_type(i, base) {
                r.implementations.entry(parent).or_default().push(i);
            }
        }
    }
    fn project(
        &self,
        u: &mut CodeUnit,
        winner: Option<&str>,
        obs: &crate::analysis::facts::Observations,
    ) {
        let code = winner
            .and_then(|r| r.rsplit('.').next())
            .unwrap_or("insufficient_evidence");
        if let Some(f) = u.signals.python.as_mut() {
            f.role_evidence = Some(code.to_owned());
        }
        u.signals.function_method = if code == "orchestration" {
            obs.method.clone()
        } else {
            None
        };
    }
    fn observe(&self, c: &crate::analysis::classify::rule::Context) -> Option<String> {
        super::rules::orchestration(c)
    }
    fn local_first(&self) -> bool {
        false
    }
    fn resolve(
        &self,
        r: &Resolver,
        i: usize,
        c: &Call,
        site: Option<(&str, usize)>,
    ) -> CallResolution {
        r.python_call(i, c, site)
    }
}
impl Default for super::Extensions {
    fn default() -> Self {
        Self {
            model_base: |_| false,
            test_case: |_| false,
            marker: |_, _| false,
            assertion: |_, _| false,
            fixture: ("", ""),
            prefixes: |_, _, _| Default::default(),
            route: |_, _, _, _, _| {},
            finalize: |_, _| {},
            dependency: |_, _, _, _, _, _| {},
            connections: |_, _, _, _, _| {},
            resources: |_, _, _, _| {},
        }
    }
}

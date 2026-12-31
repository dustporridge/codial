//! Architecture checks run with cargo test. Parse Rust paths, including grouped imports.
use syn::{
    visit::{self, Visit},
    Expr, UseTree,
};

struct Boundary<'a> {
    file: &'a str,
    errors: Vec<String>,
}
impl Boundary<'_> {
    fn check(&mut self, path: &[String]) {
        let layer = self.file.split('/').next().unwrap();
        if path.first().is_some_and(|s| s == "codial_shared")
            && path.get(1).is_some_and(|s| s == "sqlite")
            && layer != "storage"
        {
            self.errors
                .push(format!("{} accesses SQLite outside storage", self.file));
        }
        let mut scope: Vec<&str> = self.file.trim_end_matches(".rs").split('/').collect();
        if scope.last() == Some(&"mod") {
            scope.pop();
        }
        for id in path {
            match id.as_str() {
                "crate" => scope.clear(),
                "self" => (),
                "super" => {
                    scope.pop();
                }
                _ => scope.push(id),
            }
        }
        let source = self.file.split('/').collect::<Vec<_>>();
        let forbidden = match scope.as_slice() {
            ["service" | "digest" | "facts" | "query" | "scans" | "views" | "source_stamp"
            | "ScanOptions", ..]
                if matches!(
                    layer,
                    "planning" | "enhancement" | "storage" | "incremental"
                ) =>
            {
                true
            }
            ["languages", ..] if source[0] != "languages" => {
                self.file != "analysis/core/registry.rs"
                    || scope.get(1).is_some_and(|name| *name != "BUILTINS")
            }
            ["languages", "Family"] => false,
            ["languages", family, rest @ ..]
                if source[0] == "languages" && self.file != "languages/mod.rs" =>
            {
                *family != source[1]
                    || (rest.first() == Some(&"frameworks")
                        && source.get(2) != Some(&"frameworks")
                        && source.get(2) != Some(&"mod.rs"))
            }
            ["analysis", "pipeline" | "scan", ..] | ["scan", ..] if layer == "languages" => true,
            ["storage", ..] if !matches!(layer, "service" | "storage" | "lib.rs") => true,
            ["planning" | "enhancement" | "review" | "analysis" | "scan", ..]
                if layer == "incremental" =>
            {
                true
            }
            ["service" | "planning" | "enhancement" | "review" | "diagnostics" | "digest"
            | "incremental" | "facts" | "query" | "scans" | "views" | "source_stamp"
            | "ScanOptions", ..]
                if matches!(layer, "languages" | "analysis" | "model") =>
            {
                true
            }
            ["analysis" | "scan" | "detect", ..] if matches!(layer, "model" | "storage") => true,
            _ => false,
        };
        if forbidden {
            self.errors
                .push(format!("{} -> {}", self.file, scope.join("::")));
        }
    }
    fn imports(&mut self, tree: &UseTree, path: &mut Vec<String>) {
        match tree {
            UseTree::Path(p) => {
                path.push(p.ident.to_string());
                self.imports(&p.tree, path);
                path.pop();
            }
            UseTree::Group(g) => {
                for item in &g.items {
                    self.imports(item, path)
                }
            }
            UseTree::Glob(_) => self.check(path),
            _ => {
                let id = match tree {
                    UseTree::Name(n) => &n.ident,
                    UseTree::Rename(n) => &n.ident,
                    _ => unreachable!(),
                };
                path.push(id.to_string());
                self.check(path);
                path.pop();
            }
        }
    }
}
impl<'ast> Visit<'ast> for Boundary<'_> {
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        self.imports(&item.tree, &mut vec![]);
    }
    fn visit_path(&mut self, path: &'ast syn::Path) {
        if path.segments.first().is_some_and(|s| {
            matches!(
                s.ident.to_string().as_str(),
                "crate" | "super" | "self" | "codial_shared"
            )
        }) {
            self.check(
                &path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect::<Vec<_>>(),
            );
        }
        visit::visit_path(self, path)
    }
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if self.file.contains("/frameworks/")
            && item.trait_.is_none()
            && matches!(&*item.self_ty,syn::Type::Path(ty) if ty.path.segments.last().is_some_and(|s|s.ident=="Resolver"))
        {
            self.errors
                .push(format!("{} adds methods to the shared resolver", self.file));
        }
        visit::visit_item_impl(self, item)
    }
    fn visit_expr_assign(&mut self, assign: &'ast syn::ExprAssign) {
        if self.file.starts_with("languages/")
            && matches!(&*assign.left,Expr::Field(f) if matches!(&f.member,syn::Member::Named(id) if id=="role"))
        {
            self.errors
                .push(format!("{} assigns a role outside arbitration", self.file));
        }
        visit::visit_expr_assign(self, assign)
    }
}
fn violations(file: &str, src: &str) -> Vec<String> {
    let mut check = Boundary {
        file,
        errors: vec![],
    };
    check.visit_file(&syn::parse_file(src).unwrap_or_else(|err| panic!("{file}: {err}")));
    check.errors
}
#[test]
fn classifier_boundaries() {
    let mut errors = vec![];
    for entry in walkdir::WalkDir::new("src") {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "rs") {
            let file = path
                .strip_prefix("src")
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            errors.extend(violations(&file, &std::fs::read_to_string(path).unwrap()));
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}
#[test]
fn rejects_layer_leaks() {
    for path in [
        "planning/modules.rs",
        "enhancement/review/overlay.rs",
        "incremental/mod.rs",
        "storage/mod.rs",
    ] {
        for bad in [
            "use crate::service::query;",
            "use crate::{query::items, digest::unit_neighbors};",
        ] {
            assert!(!violations(path, bad).is_empty());
        }
    }
    for (file, src) in [
        (
            "analysis/graph/mod.rs",
            "use crate::{storage::snapshot,model::CodeUnit};",
        ),
        (
            "analysis/pipeline/scan.rs",
            "fn f(){crate::review::apply_overlay();}",
        ),
        (
            "languages/python/driver.rs",
            "use crate::analysis::pipeline;",
        ),
        ("model/facts.rs", "use crate::analysis::scan;"),
        (
            "analysis/pipeline/scan.rs",
            "use crate::incremental::ChangeSet;",
        ),
        ("incremental/mod.rs", "use crate::planning::modules;"),
        (
            "planning/modules.rs",
            "use codial_shared::{sqlite::open_ro,ProjectId};",
        ),
        (
            "enhancement/review/mod.rs",
            "fn f(){codial_shared::sqlite::open_ro();}",
        ),
        (
            "languages/java/frameworks/spring/beans.rs",
            "impl Resolver<'_> {fn leak(&self){}}",
        ),
        (
            "analysis/graph/mod.rs",
            "use crate::{model::CodeUnit,languages::java as j};",
        ),
        ("languages/java/syntax.rs", "use super::frameworks::spring;"),
        (
            "languages/python/driver.rs",
            "fn f(){crate::languages::java::resolve();}",
        ),
        (
            "languages/python/frameworks/fastapi/mod.rs",
            "fn f(){u.role=role;}",
        ),
    ] {
        assert!(!violations(file, src).is_empty(), "{file}");
    }
}

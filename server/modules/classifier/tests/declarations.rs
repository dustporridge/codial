use anyhow::Result;
use codial_classifier::model::{Analysis, Role};
use codial_classifier::scan;
use std::{collections::BTreeSet, fs};

#[test]
fn vue_script_examples_inside_comments_do_not_own_methods() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    fs::write(
        tmp.path().join("Panel.vue"),
        r#"<!-- example <script setup> function fake() {} -->
<template><button/></template>
<script setup lang="ts">
function actual() {}
</script>"#,
    )?;
    let a = scan::project("demo", tmp.path(), &[])?;
    assert!(a.parse_issues.is_empty());
    assert_eq!(a.units[0].methods.len(), 1);
    assert_eq!(a.units[0].methods[0].name, "actual");
    assert_eq!(a.units[0].methods[0].span.as_ref().unwrap().start_line, 4);
    Ok(())
}

fn edges(a: &Analysis) -> BTreeSet<(&str, &str)> {
    a.method_edges
        .iter()
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect()
}

#[test]
fn python_uses_scoped_symbols_and_preserves_all_classes_on_cache_hits() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("generic"))?;
    fs::write(
        root.join("generic/service_repo_schema.py"),
        r#"
class First:
    def read(self): pass

class Second:
    def read(self): pass

def helper(): pass

class Holder:
    def __init__(self, dep: Second):
        self.dep = dep
    def run(self):
        def nested(): First().read()
        self.dep.read()
        self.helper()
        helper()
        unknown.read()
    def helper(self): pass
"#,
    )?;
    fs::write(
        root.join("generic/web.py"),
        r#"
from .service_repo_schema import First as Input, helper as action
@router.get("/x")
def handle(arg: Input):
    arg.read()
    action()
"#,
    )?;
    let first = scan::project("p", root, &[])?;
    let actual = edges(&first);
    let id = "p:python:generic.service_repo_schema";
    let has = |from: &str, to: &str| {
        actual
            .iter()
            .any(|(a, b)| a.ends_with(from) && *b == format!("{id}{to}"))
    };
    assert!(has("Holder#run", ".Second#read"), "{actual:?}");
    assert!(has("Holder#run", ".Holder#helper"));
    assert!(has("Holder#run", "#helper"));
    assert!(has("web#handle", ".First#read"));
    assert!(has("web#handle", "#helper"));
    assert_eq!(actual.len(), 5, "{actual:?}");
    let run = first
        .units
        .iter()
        .find(|u| u.symbol == "Holder")
        .unwrap()
        .methods
        .iter()
        .find(|m| m.name == "run")
        .unwrap();
    assert_eq!(
        run.calls
            .iter()
            .filter(|c| c.resolution.as_deref() == Some("resolved"))
            .count(),
        3
    );
    assert_eq!(run.calls.len(), 4);
    assert!(first
        .units
        .iter()
        .filter(|u| u.file.ends_with("schema.py"))
        .all(|u| u.role == Role::Unclassified));
    let second = scan::cached_project(
        "p",
        root,
        &[],
        first
            .units
            .iter()
            .map(|u| (u.id.clone(), u.clone()))
            .collect(),
    )?;
    assert_eq!(first.units.len(), second.reused);
    assert_eq!(edges(&second), actual);
    assert_eq!(
        scan::signature(&first.units),
        scan::signature(&second.units)
    );
    Ok(())
}

#[test]
fn java_top_level_types_have_distinct_calls_and_no_suffix_roles() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Group.java"),
        r#"
package sample;
class StrangeMapper {void run(){}}
class StrangeService {void run(){}}
class Group { StrangeMapper x; Group(StrangeMapper x){this.x=x;} void test(){x.run();} }
"#,
    )?;
    let a = scan::project("p", dir.path(), &[])?;
    assert_eq!(a.units.len(), 3);
    assert!(a
        .units
        .iter()
        .any(|u| u.symbol == "Group" && u.methods.iter().any(|m| m.name == "Group")));
    assert!(a.units.iter().all(|u| u.role == Role::Unclassified));
    assert_eq!(
        edges(&a),
        BTreeSet::from([(
            "p:java:sample.Group#test",
            "p:java:sample.StrangeMapper#run"
        )])
    );
    Ok(())
}

#[test]
fn contract_paths_follow_config_changes_without_prefix_accumulation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("a.py"),
        r#"router=APIRouter(prefix=f"{settings().BASE}/v1")
@router.get("/data")
def read(): pass
"#,
    )?;
    fs::write(root.join("b.py"), "class X:\n    BASE: str = '/api'\n")?;
    fs::write(root.join("c.ts"),"import axios from 'axios'; const base='/api'; const h=axios.create({baseURL:base});export default h;")?;
    fs::write(root.join("d.ts"),"import api from './c'; export const read=async()=>await api\n.get('/v1/data');export const abs=()=>api.get('https://elsewhere/data')")?;
    let a = scan::project("p", root, &[])?;
    assert_eq!(a.entries[0].route.path, "/api/v1/data");
    let points = &a
        .units
        .iter()
        .find(|u| u.file == "d.ts")
        .unwrap()
        .exit_points;
    assert_eq!(points[0].target.as_deref(), Some("/api/v1/data"));
    assert_eq!(points[0].raw_target.as_deref(), Some("/v1/data"));
    assert_eq!(points[1].target.as_deref(), Some("https://elsewhere/data"));
    fs::write(root.join("b.py"), "class X:\n    BASE: str = '/new'\n")?;
    let b = scan::cached_project(
        "p",
        root,
        &[],
        a.units.into_iter().map(|u| (u.id.clone(), u)).collect(),
    )?;
    assert_eq!(b.entries[0].route.path, "/new/v1/data");
    Ok(())
}

#[test]
fn local_proxy_evidence_and_feign_identity_survive_configuration_changes() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::write(
        root.join("application.yml"),
        "server:\n  port: ${PORT:8100}\n",
    )?;
    fs::write(
        root.join("App.java"),
        r#"@SpringBootApplication class App {}
    @FeignClient(name="provider",url="${remote.url:http://localhost:8200}") interface Remote {
        @GetMapping("/list") Object get();
    }"#,
    )?;
    fs::write(
        root.join("vite.config.ts"),
        r#"export default defineConfig({server:{proxy:{
        '/api':{target:process.env.TARGET || 'http://localhost:8100'},
        '/other':{target:'http://localhost:8100',rewrite:p=>p.slice(6)},
        '/external':'http://example.com:8100'
    }}})"#,
    )?;
    let a = scan::project("demo", root, &[])?;
    let client = a.units.iter().find(|u| u.symbol == "Remote").unwrap();
    let point = &client.exit_points[0];
    assert_eq!(point.service.as_deref(), Some("provider"));
    assert_eq!(
        point.service_url.as_deref(),
        Some("${remote.url:http://localhost:8200}")
    );
    let proxy = &a
        .units
        .iter()
        .find(|u| u.file == "vite.config.ts")
        .unwrap()
        .signals
        .proxy_ports;
    assert_eq!(proxy.len(), 1);
    assert_eq!(proxy["/api"], 8100);
    assert!(a.units.iter().any(|u| u.signals.server_port == Some(8100)));
    let digest = scan::signature(&a.units);
    fs::write(root.join("application.yml"), "server:\n  port: 8200\n")?;
    let b = scan::cached_project(
        "demo",
        root,
        &[],
        a.units.into_iter().map(|u| (u.id.clone(), u)).collect(),
    )?;
    assert_eq!(b.reused, 3);
    assert_ne!(scan::signature(&b.units), digest);
    assert!(b.units.iter().any(|u| u.signals.server_port == Some(8200)));
    Ok(())
}

use anyhow::Result;
use codial_domain::analysis::Analysis;
use codial_engine::scan;
use std::{collections::BTreeSet, fs};

fn check(label: &str, got: BTreeSet<String>, expected: &[&str]) {
    let want: BTreeSet<String> = expected.iter().map(|s| s.to_string()).collect();
    eprintln!(
        "{label} TP={} FP={} FN={}",
        got.intersection(&want).count(),
        got.difference(&want).count(),
        want.difference(&got).count()
    );
    assert_eq!(got, want);
}

fn verify(scan: &Analysis, language: &str) {
    assert!(scan.parse_issues.is_empty());
    let mut methods = BTreeSet::new();
    let mut sites = BTreeSet::new();
    let mut unresolved = vec![];
    for unit in &scan.units {
        for m in &unit.methods {
            assert!(methods.insert(format!("{}#{}", unit.file, m.key())));
            for (i, c) in m.calls.iter().enumerate() {
                assert!(c.line.is_some());
                if let Some(id) = &c.resolved_method_id {
                    let (uid, key) = id.rsplit_once('#').unwrap();
                    let target = scan.units.iter().find(|u| u.id == uid).unwrap();
                    assert_eq!(c.resolution.as_deref(), Some("resolved"));
                    sites.insert(format!("{}@{i}->{}#{key}", m.key(), target.file));
                } else {
                    assert_eq!(c.resolution.as_deref(), Some("unresolved"));
                    unresolved.push(c.target.as_str());
                }
            }
        }
    }
    let (source, target, other) = match language {
        "vue" => ("A.vue", "b.ts", "c.ts"),
        "java" => ("A.java", "B.java", "C.java"),
        _ => ("a.py", "b.py", "c.py"),
    };
    check(
        &format!("{language} declarations"),
        methods,
        &[
            &format!("{source}#run"),
            &format!("{target}#read"),
            &format!("{other}#read"),
        ],
    );
    check(
        &format!("{language} sites"),
        sites,
        &[
            &format!("run@0->{target}#read"),
            &format!("run@1->{target}#read"),
        ],
    );
    assert_eq!(unresolved, ["unknown"]);
    assert_eq!(scan.method_edges.len(), 1);
}

#[test]
fn same_name_and_repeated_calls_cold_and_cached() -> Result<()> {
    for (lang,files) in [
        ("vue",[("A.vue","<template><button @click='run'/></template>
<script setup>
import {read as x} from './b'
function run(){ x(); x(); unknown() }
</script>"),("b.ts","export function read(){}"),("c.ts","export function read(){}")]),
        ("java",[("A.java","@RestController class A { B b; @GetMapping() void run(){ b.read(); b.read(); unknown(); } }"),("B.java","class B { void read(){} }"),("C.java","class C { void read(){} }")]),
        ("python",[("a.py","from b import read as x
@router.get('/x')
async def run():
    await x()
    await x()
    unknown()
"),("b.py","async def read(): pass"),("c.py","async def read(): pass")])
    ]{
        let dir=tempfile::tempdir()?;
        for (file,src) in files{fs::write(dir.path().join(file),src)?;}
        let cold=scan::project("p",dir.path(),&[])?;
        verify(&cold,lang);
        let count=cold.units.len();
        let warm=scan::cached_project("p",dir.path(),&[],cold.units.into_iter().map(|u|(u.id.clone(),u)).collect())?;
        assert_eq!(warm.reused,count);
        verify(&warm,lang);
    }
    Ok(())
}

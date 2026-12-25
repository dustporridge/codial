use anyhow::Result;
use codial_classifier::model::Analysis;
use codial_classifier::scan;
use std::{fs, path::Path};

fn fixture(files: &[(&str, &str)]) -> Result<tempfile::TempDir> {
    let d = tempfile::tempdir()?;
    for (name, source) in files {
        fs::write(d.path().join(name), source)?;
    }
    Ok(d)
}

fn again(path: &Path, a: Analysis) -> Result<Analysis> {
    scan::cached_project(
        "p",
        path,
        &[],
        a.units.into_iter().map(|u| (u.id.clone(), u)).collect(),
    )
}

#[test]
fn stale_resources_do_not_leak_from_cached_callers() -> Result<()> {
    let d = fixture(&[
        (
            "db.py",
            "from sqlalchemy.orm import DeclarativeBase
class A(DeclarativeBase): pass
class B(A): __tablename__='one'",
        ),
        (
            "r.py",
            "import redis.asyncio as lib
async def factory() -> lib.Redis: pass",
        ),
        (
            "logic.py",
            "from sqlalchemy.ext.asyncio import AsyncSession as S
from sqlalchemy import select as query
from db import B as Item
from r import factory
async def work(s:S):
    client=await factory()
    await client.set('x', '1')
    return await s.execute(query(Item).where(Item.id==3))
async def unrelated(session, redis):
    redis.set('x', 2)
    session.execute(query(Item))
",
        ),
    ])?;
    let a = scan::project("p", d.path(), &[])?;
    let operations = |a: &Analysis| {
        a.units
            .iter()
            .flat_map(|u| &u.exit_points)
            .map(|p| {
                (
                    p.method.clone().unwrap(),
                    p.operation.clone(),
                    p.target.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    let before = operations(&a);
    assert_eq!(before.len(), 2, "{before:?}");
    assert!(before.iter().all(|v| v.0 == "work"));
    fs::write(d.path().join("r.py"), "async def factory() -> object: pass")?;
    fs::write(
        d.path().join("db.py"),
        "from sqlalchemy.orm import DeclarativeBase
class A(DeclarativeBase): pass
class B(A): __tablename__='two'",
    )?;
    let b = again(d.path(), a)?;
    assert!(b.reused > 0);
    assert_eq!(
        operations(&b),
        vec![("work".into(), "SELECT".into(), Some("two".into()))]
    );
    assert_eq!(
        operations(&b),
        operations(&scan::project("p", d.path(), &[])?)
    );
    Ok(())
}

#[test]
fn two_fastapi_mounts_survive_then_one_is_removed() -> Result<()> {
    let d = fixture(&[
        (
            "main.py",
            "import leaf
app.include_router(leaf.router,prefix='/a')
app.include_router(leaf.router,prefix='/b')",
        ),
        (
            "leaf.py",
            "router=APIRouter(prefix='/x')
@router.get('/y')
def f(): pass",
        ),
    ])?;
    let a = scan::project("p", d.path(), &[])?;
    assert_eq!(
        a.chains.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(),
        ["/a/x/y", "/b/x/y"]
    );
    fs::write(
        d.path().join("main.py"),
        "import leaf
app.include_router(leaf.router,prefix='/a')",
    )?;
    let b = again(d.path(), a)?;
    assert_eq!(b.chains.len(), 1);
    assert_eq!(b.chains[0].path, "/a/x/y");
    Ok(())
}

#[test]
fn explicit_unknown_qualifier_never_falls_back_to_primary() -> Result<()> {
    let d = fixture(&[
        ("P.java", "interface P { void go(); }"),
        (
            "X.java",
            "@Service @Primary class X implements P { public void go(){} }",
        ),
        (
            "Y.java",
            "@Service class Y implements P { public void go(){} }",
        ),
        (
            "C.java",
            r#"class C { @Qualifier("absent") P p; void work(){ p.go(); } }"#,
        ),
    ])?;
    let a = scan::project("p", d.path(), &[])?;
    let m = a
        .units
        .iter()
        .flat_map(|u| &u.methods)
        .find(|m| m.name == "work")
        .unwrap();
    assert_eq!(m.calls[0].reason.as_deref(), Some("unmatched_qualifier"));
    assert!(m.calls[0].resolved_method_id.is_none());
    Ok(())
}

#[test]
fn vue_click_and_mount_remain_distinct() -> Result<()> {
    let d = fixture(&[(
        "P.vue",
        r#"<template><button @click="act()">go</button></template>
<script setup>import {onMounted} from 'vue';function act(){} function load(){} onMounted(load)</script>"#,
    )])?;
    let a = scan::project("p", d.path(), &[])?;
    let sites = &a.units[0].signals.setup_calls;
    for (event, method, line) in [("@click", "act", 1), ("onMounted", "load", 2)] {
        assert!(
            sites.iter().any(|c| c.trigger.as_deref() == Some(event)
                && c.target == method
                && c.line == Some(line)
                && c.resolved_method_id.is_some()),
            "{sites:?}"
        );
    }
    Ok(())
}

#[test]
fn registry_is_not_a_call_and_rebinding_removes_it() -> Result<()> {
    let d = fixture(&[
        (
            "a.py",
            "slots={}
def provide(key):
    def apply(t):
        obj=t()
        slots[key]=obj
        return t
    return apply",
        ),
        (
            "b.py",
            "from a import provide as bind
@bind('sample')
class X:
    def compute(self): return sum([1,2])",
        ),
    ])?;
    let a = scan::project("p", d.path(), &[])?;
    assert!(a.links.iter().any(|l| l.via == "registration"));
    assert!(a.method_edges.is_empty());
    fs::write(
        d.path().join("a.py"),
        "def provide(key):
    def apply(t): return t
    return apply",
    )?;
    let b = again(d.path(), a)?;
    assert!(!b.links.iter().any(|l| l.via == "registration"));
    assert!(b
        .units
        .iter()
        .all(|u| u.signals.python.as_ref().unwrap().registrations.is_empty()));
    Ok(())
}

#[test]
fn removing_click_preserves_method_not_event() -> Result<()> {
    let d = fixture(&[
        (
            "router.ts",
            "createRouter({routes:[{path:'/x',component:()=>import('./P.vue')}]})",
        ),
        (
            "P.vue",
            r#"<template><button @click="send"/></template><script setup>function send(){fetch('/x')}</script>"#,
        ),
    ])?;
    let a = scan::project("p", d.path(), &[])?;
    assert_eq!(a.chains[0].trigger_paths.len(), 1);
    fs::write(
        d.path().join("P.vue"),
        "<template><button/></template><script setup>function send(){fetch('/x')}</script>",
    )?;
    let b = again(d.path(), a)?;
    assert!(b.chains[0].trigger_paths.is_empty());
    assert!(b
        .units
        .iter()
        .flat_map(|u| &u.methods)
        .any(|m| m.name == "send"));
    Ok(())
}

#[test]
fn declarations_scripts_and_shadowed_bases() -> Result<()> {
    let d=fixture(&[
        ("x.py","from __future__ import annotations\nclass A(RuntimeError): pass\n__all__=['A']"),
        ("y.py","from x import A as B\nclass C(B): pass\ndef go(): pass\nif __name__ == '__main__': go()"),
        ("z.py","class Exception: pass\nclass D(Exception): pass\n__all__=compute()\nif __name__ != '__main__': load()"),
        ("q.py","__all__=['a']\nf'{run()}'"),
    ])?;
    let a = scan::project("p", d.path(), &[])?;
    for a in [&a, &again(d.path(), scan::project("p", d.path(), &[])?)?] {
        let reason = |s: &str| {
            a.units
                .iter()
                .find(|u| u.symbol == s)
                .unwrap()
                .signals
                .python
                .as_ref()
                .unwrap()
                .role_evidence
                .as_deref()
                .unwrap()
        };
        assert_eq!(reason("x"), "namespace_only");
        assert_eq!(reason("C"), "exception_hierarchy");
        assert_eq!(reason("y"), "script_guard");
        for s in ["z", "D", "q"] {
            assert_eq!(reason(s), "insufficient_evidence");
        }
        assert_eq!(a.entries.len(), 1);
        assert_eq!(a.entries[0].kind, "script");
        assert_eq!(a.entries[0].route.handler, "go");
    }
    Ok(())
}

#[test]
fn sql_statement_requires_provenance_and_stable_binding() -> Result<()> {
    let d = fixture(&[(
        "x.py",
        r#"
from sqlalchemy.orm import Session as S, DeclarativeBase
from sqlalchemy import select as build
class Base(DeclarativeBase): pass
class T(Base): __tablename__='records'
def read(c:S):
    q=(build(T.a,T.b).where(T.a>0))
    return c.execute(q)
def changed(c:S):
    q=build(T)
    q=other()
    return c.execute(q)
def dynamic(c:S, value):
    return c.scalar(build(value))
def shadow(c:S,build):
    return c.execute(build(T))
def unknown(c):
    return c.execute(build(T))
"#,
    )])?;
    let a = scan::project("p", d.path(), &[])?;
    let points: Vec<_> = a
        .units
        .iter()
        .flat_map(|u| &u.exit_points)
        .map(|p| {
            (
                p.method.as_deref(),
                p.target.as_deref(),
                p.operation.as_str(),
            )
        })
        .collect();
    assert_eq!(
        points,
        [
            (Some("read"), Some("records"), "SELECT"),
            (Some("changed"), None, "EXECUTE"),
            (Some("dynamic"), None, "SELECT"),
            (Some("shadow"), None, "EXECUTE")
        ]
    );
    Ok(())
}

#[test]
fn lifecycle_requires_both_hooks_and_no_public_api() -> Result<()> {
    let d = fixture(&[(
        "any.py",
        r#"
class A:
    def __enter__(self): return self
    def __exit__(self,*exc): pass
class B:
    def __enter__(self): return self
class C:
    async def __aenter__(self): return self
    async def __aexit__(self,*exc): pass
    def run(self): pass
"#,
    )])?;
    let a = scan::project("p", d.path(), &[])?;
    let matches: Vec<_> = a
        .units
        .iter()
        .filter(|u| {
            u.signals.python.as_ref().unwrap().role_evidence.as_deref() == Some("context_manager")
        })
        .map(|u| u.symbol.as_str())
        .collect();
    assert_eq!(matches, ["A"]);
    Ok(())
}

#[test]
fn producer_scope_and_cache_invalidation() -> Result<()> {
    let d = fixture(&[
        (
            "origin.py",
            r#"
from contextlib import asynccontextmanager as wrap
from typing import AsyncIterator as Stream
from sqlalchemy.ext.asyncio import AsyncSession as S
class Product:
    def action(self): pass
def create() -> Product: return Product()
@wrap
async def acquire() -> Stream[S]:
    yield resource
async def ordinary() -> Stream[S]:
    yield resource
"#,
        ),
        (
            "use.py",
            r#"
from origin import acquire as opened, ordinary, create as build
class Product:
    def action(self): pass
class C:
    def __init__(self):
        self.slot=build()
    def run(self):
        self.slot.action()
def work():
    item=build()
    item.action()
def changed():
    item=build()
    item=other()
    item.action()
async def valid():
    async with opened() as c:
        await c.execute(query)
    await c.execute(query)
async def bad():
    async with ordinary() as c:
        await c.execute(query)
async def rewritten():
    async with opened() as c:
        c=other()
        await c.execute(query)
"#,
        ),
    ])?;
    let a = scan::project("p", d.path(), &[])?;
    let points: Vec<_> = a.units.iter().flat_map(|u| &u.exit_points).collect();
    assert_eq!(points.len(), 1, "{points:?}");
    assert_eq!(points[0].method.as_deref(), Some("valid"));
    for name in ["work", "run", "changed"] {
        let c = a
            .units
            .iter()
            .flat_map(|u| &u.methods)
            .find(|m| m.name == name)
            .unwrap()
            .calls
            .iter()
            .find(|c| c.target == "action")
            .unwrap();
        if name == "changed" {
            assert!(c.resolved_method_id.is_none())
        } else {
            assert!(
                c.resolved_method_id
                    .as_deref()
                    .is_some_and(|s| s.contains("origin.Product#action")),
                "{c:?}"
            );
        }
    }
    fs::write(
        d.path().join("origin.py"),
        "def create() -> object: pass\ndef acquire(): pass",
    )?;
    let after = again(d.path(), a)?;
    assert!(after.units.iter().all(|u| u.exit_points.is_empty()));
    assert!(!after
        .units
        .iter()
        .flat_map(|u| &u.methods)
        .flat_map(|m| &m.calls)
        .any(|c| c.target == "action" && c.resolved_method_id.is_some()));
    Ok(())
}

#[test]
fn contracts_remain_candidates_and_super_binds_to_base() -> Result<()> {
    let d = fixture(&[(
        "api.py",
        r#"
from abc import ABC, abstractmethod as required
class Contract(ABC):
    @required
    def perform(self): pass
    def inherited(self): pass
class One(Contract):
    def perform(self): super().inherited()
class Two(Contract):
    def perform(self): pass
def run(value:Contract): value.perform()
"#,
    )])?;
    let a = scan::project("p", d.path(), &[])?;
    let calls: Vec<_> = a
        .units
        .iter()
        .flat_map(|u| &u.methods)
        .flat_map(|m| &m.calls)
        .collect();
    let c = calls.iter().find(|c| c.target == "perform").unwrap();
    assert!(c.resolved_method_id.is_none());
    assert_eq!(c.candidates.len(), 2, "{c:?}");
    assert!(calls.iter().any(|c| c.target == "inherited"
        && c.resolved_method_id
            .as_deref()
            .is_some_and(|s| s.contains("Contract#inherited"))));
    Ok(())
}

#[test]
fn injection_is_a_binding_and_test_evidence_is_independent() -> Result<()> {
    let d = fixture(&[
        (
            "providers.py",
            "class T:\n    def invoke(self): pass\ndef supply()->T: return instance",
        ),
        (
            "web.py",
            r#"
from fastapi import APIRouter, Depends as inject
from providers import supply
router=APIRouter()
@router.get('/x')
def route(obj=inject(supply)): obj.invoke()
"#,
        ),
        (
            "sample.py",
            "import pytest as p\ndef case():\n    with p.raises(Exception): fail()",
        ),
        ("plain.py", "def case(): assert check()"),
    ])?;
    let a = scan::project("p", d.path(), &[])?;
    let unit = |s: &str| a.units.iter().find(|u| u.symbol == s).unwrap();
    let py = |s: &str| unit(s).signals.python.as_ref().unwrap();
    assert!(py("sample").test_evidence && !py("plain").test_evidence);
    assert_eq!(
        py("providers").role_evidence.as_deref(),
        Some("dependency_provider")
    );
    assert!(a.links.iter().any(|l| l.via == "dependency"));
    let calls = &unit("web").methods[0].calls;
    assert_eq!(calls.len(), 1);
    assert!(calls[0].resolved_method_id.is_some(), "{calls:?}");
    Ok(())
}

#[test]
fn engine_context_aliases_have_block_scope() -> Result<()> {
    let d = fixture(&[(
        "plain.py",
        r#"
from sqlalchemy.ext.asyncio import create_async_engine as maker
async def task():
    first=maker(uri)
    second=other()
    async with first.connect() as c:
        await c.execute(statement)
    async with second.connect() as c:
        await c.execute(statement)
    await c.execute(statement)
async def shadow(maker):
    engine=maker(uri)
    async with engine.connect() as c:
        await c.execute(statement)
async def reassigned():
    engine=maker(uri)
    async with engine.connect() as conn:
        conn=other()
        await conn.execute(statement)
"#,
    )])?;
    let a = scan::project("p", d.path(), &[])?;
    let points: Vec<_> = a.units.iter().flat_map(|u| &u.exit_points).collect();
    assert_eq!(points.len(), 1, "{points:?}");
    assert_eq!(points[0].line, 7);
    assert!(points[0].target.is_none());
    Ok(())
}

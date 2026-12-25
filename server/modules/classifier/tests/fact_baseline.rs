use anyhow::Result;
use codial_classifier::model::Analysis;
use codial_classifier::scan;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
};

fn check_metrics(label: &str, got: &BTreeSet<String>, expected: &[&str], forbidden: &[&str]) {
    let want: BTreeSet<String> = expected.iter().map(|s| s.to_string()).collect();
    let forbid: BTreeSet<String> = forbidden.iter().map(|s| s.to_string()).collect();
    let tp = got.intersection(&want).count();
    let fp = got.difference(&want).count();
    let fn_count = want.difference(got).count();
    let prec = if tp + fp == 0 {
        "N/A".to_string()
    } else {
        format!("{:.1}%", tp as f64 * 100.0 / (tp + fp) as f64)
    };
    let rec = if tp + fn_count == 0 {
        "N/A".to_string()
    } else {
        format!("{:.1}%", tp as f64 * 100.0 / (tp + fn_count) as f64)
    };
    eprintln!("{label} TP={tp} FP={fp} FN={fn_count} P={prec} R={rec}");
    let hit_forbidden: Vec<_> = got.intersection(&forbid).collect();
    assert!(
        hit_forbidden.is_empty(),
        "{label} produced forbidden edges: {hit_forbidden:?}"
    );
    assert_eq!(got, &want, "{label} mismatch");
}

fn collect_facts(
    scan: &Analysis,
) -> (
    BTreeSet<String>,
    BTreeSet<String>,
    BTreeSet<String>,
    Vec<String>,
) {
    let mut methods = BTreeSet::new();
    let mut sites = BTreeSet::new();
    let mut edges = BTreeSet::new();
    let mut unresolved = Vec::new();
    let file_of: BTreeMap<&str, &str> = scan
        .units
        .iter()
        .map(|u| (u.id.as_str(), u.file.as_str()))
        .collect();

    for unit in &scan.units {
        for m in &unit.methods {
            methods.insert(format!("{}#{}", unit.file, m.key()));
            for (i, c) in m.calls.iter().enumerate() {
                if let Some(id) = &c.resolved_method_id {
                    let (uid, key) = id.rsplit_once('#').unwrap();
                    let target_file = file_of[uid];
                    assert_eq!(c.resolution.as_deref(), Some("resolved"));
                    sites.insert(format!(
                        "{}#{}@{i}->{target_file}#{key}",
                        unit.file,
                        m.key()
                    ));
                } else {
                    assert!(matches!(
                        c.resolution.as_deref(),
                        Some("unresolved" | "candidate")
                    ));
                    unresolved.push(format!("{}#{}:{}", unit.file, m.key(), c.target));
                }
            }
        }
    }
    for e in scan.method_edges.iter().filter(|e| e.via == "resolved") {
        let (fu, fk) = e.from.rsplit_once('#').unwrap();
        let (tu, tk) = e.to.rsplit_once('#').unwrap();
        edges.insert(format!("{}#{fk}->{}#{tk}", file_of[fu], file_of[tu]));
    }
    unresolved.sort();
    (methods, sites, edges, unresolved)
}

fn normalized_snapshot(
    scan: &Analysis,
) -> (
    BTreeSet<String>,
    BTreeSet<String>,
    BTreeSet<String>,
    Vec<String>,
) {
    collect_facts(scan)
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
    check_metrics(
        &format!("{language} declarations"),
        &methods,
        &[
            &format!("{source}#run"),
            &format!("{target}#read"),
            &format!("{other}#read"),
        ],
        &[],
    );
    check_metrics(
        &format!("{language} sites"),
        &sites,
        &[
            &format!("run@0->{target}#read"),
            &format!("run@1->{target}#read"),
        ],
        &[
            &format!("run@0->{other}#read"),
            &format!("run@1->{other}#read"),
        ],
    );
    let stats = scan.diagnostics();
    assert_eq!(
        (stats.resolved, stats.candidates, stats.unresolved),
        // Vue also binds the template event to run().
        if language == "vue" {
            (3, 0, 1)
        } else {
            (2, 0, 1)
        }
    );
    let declared = scan.units.iter().map(|u| u.file.clone()).collect();
    check_metrics(
        &format!("{language} units"),
        &declared,
        &[source, target, other],
        &[],
    );
    let calls = scan
        .method_edges
        .iter()
        .map(|edge| {
            let file = |id: &str| {
                &scan
                    .units
                    .iter()
                    .find(|u| id.rsplit_once('#').unwrap().0 == u.id)
                    .unwrap()
                    .file
            };
            format!("{}->{}", file(&edge.from), file(&edge.to))
        })
        .collect();
    check_metrics(
        &format!("{language} method edges"),
        &calls,
        &[&format!("{source}->{target}")],
        &[&format!("{source}->{other}")],
    );
    assert_eq!(unresolved, ["unknown"]);
    assert_eq!(scan.method_edges.len(), 1);
}

#[test]
fn same_name_and_repeated_calls_cold_and_cached() -> Result<()> {
    for (lang, files) in [
        (
            "vue",
            [
                (
                    "A.vue",
                    "<template><button @click='run'/></template>
<script setup>
import {read as x} from './b'
function run(){ x(); x(); unknown() }
</script>",
                ),
                ("b.ts", "export function read(){}"),
                ("c.ts", "export function read(){}"),
            ],
        ),
        (
            "java",
            [
                (
                    "A.java",
                    "@RestController class A { B b; @GetMapping() void run(){ b.read(); b.read(); unknown(); } }",
                ),
                ("B.java", "class B { void read(){} }"),
                ("C.java", "class C { void read(){} }"),
            ],
        ),
        (
            "python",
            [
                (
                    "a.py",
                    "from b import read as x
@router.get('/x')
async def run():
    await x()
    await x()
    unknown()
",
                ),
                ("b.py", "async def read(): pass"),
                ("c.py", "async def read(): pass"),
            ],
        ),
    ] {
        let dir = tempfile::tempdir()?;
        for (file, src) in files {
            fs::write(dir.path().join(file), src)?;
        }
        let cold = scan::project("p", dir.path(), &[])?;
        verify(&cold, lang);
        let count = cold.units.len();
        let warm = scan::cached_project(
            "p",
            dir.path(),
            &[],
            cold.units.into_iter().map(|u| (u.id.clone(), u)).collect(),
        )?;
        assert_eq!(warm.reused, count);
        verify(&warm, lang);
        let replay=scan::rebuild(warm.units.clone(),&Default::default());
        verify(&replay,lang);
        let mut missing=warm.units;
        missing.retain(|u|!u.file.to_lowercase().starts_with("b."));
        let stale=scan::rebuild(missing,&Default::default());
        assert!(stale.method_edges.is_empty(),"{lang} must not redirect a missing target to the same-named decoy");
    }
    Ok(())
}

fn cache_from(analysis: Analysis) -> HashMap<String, codial_classifier::model::CodeUnit> {
    analysis
        .units
        .into_iter()
        .map(|u| (u.id.clone(), u))
        .collect()
}

fn assert_cached_matches_cold(label: &str, dir: &Path, prev: Analysis) -> Result<Analysis> {
    let cached = scan::cached_project("p", dir, &[], cache_from(prev))?;
    let fresh = scan::project("p", dir, &[])?;
    assert_eq!(
        normalized_snapshot(&cached),
        normalized_snapshot(&fresh),
        "{label}: cached rescan diverged from fresh cold scan"
    );
    Ok(cached)
}

#[test]
fn cache_consistency_across_five_mutation_steps() -> Result<()> {
    // Five-step cache matrix:
    // 1. Cold scan -> 2. Unmodified rescan -> 3. Modify callee -> 4. Delete callee -> 5. Add new same-name impl
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Caller.java"),
        "class Caller { PayService svc; void checkout() { svc.pay(); } }",
    )?;
    fs::write(
        dir.path().join("PayService.java"),
        "interface PayService { void pay(); }",
    )?;
    fs::write(
        dir.path().join("AliPay.java"),
        "class AliPay implements PayService { public void pay() {} }",
    )?;

    // Step 1: Cold scan (single impl resolves to AliPay)
    let s1 = scan::project("p", dir.path(), &[])?;
    let (_, _, edges1, _) = collect_facts(&s1);
    assert!(edges1.contains("Caller.java#checkout->AliPay.java#pay"));

    // Step 2: Unmodified rescan
    let s2 = assert_cached_matches_cold("step2-unmodified", dir.path(), s1)?;
    assert_eq!(s2.reused, 3);

    // Step 3: Modify only callee (add helper method to AliPay)
    fs::write(
        dir.path().join("AliPay.java"),
        "class AliPay implements PayService { public void pay() { log(); } private void log() {} }",
    )?;
    let s3 = assert_cached_matches_cold("step3-modify-callee", dir.path(), s2)?;
    assert_eq!(s3.reused, 2);

    // Step 4: Delete callee (AliPay removed -> Caller.checkout no longer points to AliPay)
    fs::remove_file(dir.path().join("AliPay.java"))?;
    let s4 = assert_cached_matches_cold("step4-delete-target", dir.path(), s3)?;
    let (_, _, edges4, _) = collect_facts(&s4);
    assert!(!edges4.contains("Caller.java#checkout->AliPay.java#pay"));

    // Step 5: Add two same-name implementations (ambiguous interface preserves both candidates, no single concrete edge)
    fs::write(
        dir.path().join("AliPay.java"),
        "class AliPay implements PayService { public void pay() {} }",
    )?;
    fs::write(
        dir.path().join("WechatPay.java"),
        "class WechatPay implements PayService { public void pay() {} }",
    )?;
    let s5 = assert_cached_matches_cold("step5-add-ambiguous-impls", dir.path(), s4)?;
    let (_, _, edges5, _) = collect_facts(&s5);
    assert!(!edges5.contains("Caller.java#checkout->AliPay.java#pay"));
    assert!(!edges5.contains("Caller.java#checkout->WechatPay.java#pay"));
    let caller_u = s5.units.iter().find(|u| u.symbol == "Caller").unwrap();
    let pay_call = &caller_u.methods[0].calls[0];
    assert_eq!(pay_call.resolution.as_deref(), Some("candidate"));
    assert_eq!(pay_call.reason.as_deref(), Some("multiple_implementations"));
    assert_eq!(pay_call.candidates.len(), 2);
    Ok(())
}

#[test]
fn spring_di_qualifiers_constructor_injection_and_overload_candidates() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("PayService.java"),
        "public interface PayService { void pay(); }",
    )?;
    fs::write(
        dir.path().join("AliPayService.java"),
        "@Service(\"aliPay\")\npublic class AliPayService implements PayService { public void pay() {} }",
    )?;
    fs::write(
        dir.path().join("WechatPayService.java"),
        "@Service(\"wechatPay\")\npublic class WechatPayService implements PayService { public void pay() {} }",
    )?;
    fs::write(
        dir.path().join("OverloadSvc.java"),
        "@Service\npublic class OverloadSvc { public void handle(String a) {} public void handle(Integer a) {} }",
    )?;
    fs::write(
        dir.path().join("OrderController.java"),
        r#"@RestController
@RequestMapping("/api/orders")
public class OrderController {
    private PayService ambiguousPay;
    @Qualifier("aliPay")
    private PayService fieldAliPay;
    @Resource(name = "wechatPay")
    private PayService resourceWechatPay;
    private final PayService ctorAliPay;
    private OverloadSvc overloadSvc;

    public OrderController(@Qualifier("aliPay") PayService ali) {
        this.ctorAliPay = ali;
    }

    @PostMapping("/ambiguous")
    public void payAmbiguous() { ambiguousPay.pay(); }

    @PostMapping("/field-ali")
    public void payFieldAli() { fieldAliPay.pay(); }

    @PostMapping("/resource-wechat")
    public void payResourceWechat() { resourceWechatPay.pay(); }

    @PostMapping("/ctor-ali")
    public void payCtorAli() { ctorAliPay.pay(); }

    @PostMapping("/overload")
    public void callAmbiguousOverload(Object x) { overloadSvc.handle(x); }
}"#,
    )?;

    let res = scan::project("spring-di", dir.path(), &["java".into()])?;
    let (_, _, edges, _) = collect_facts(&res);

    // Qualified & constructor-injected calls resolve uniquely; unqualified stays candidate
    check_metrics(
        "spring di qualified edges",
        &edges,
        &[
            "OrderController.java#payFieldAli->AliPayService.java#pay",
            "OrderController.java#payResourceWechat->WechatPayService.java#pay",
            "OrderController.java#payCtorAli->AliPayService.java#pay",
        ],
        &[
            "OrderController.java#payAmbiguous->AliPayService.java#pay",
            "OrderController.java#payAmbiguous->WechatPayService.java#pay",
            "OrderController.java#payFieldAli->WechatPayService.java#pay",
            "OrderController.java#payResourceWechat->AliPayService.java#pay",
            "OrderController.java#payCtorAli->WechatPayService.java#pay",
        ],
    );

    let ctrl = res
        .units
        .iter()
        .find(|u| u.symbol == "OrderController")
        .unwrap();
    let call_in = |name: &str| &ctrl.methods.iter().find(|m| m.name == name).unwrap().calls[0];

    let amb = call_in("payAmbiguous");
    assert_eq!(amb.resolution.as_deref(), Some("candidate"));
    assert_eq!(amb.reason.as_deref(), Some("multiple_implementations"));
    assert_eq!(amb.candidates.len(), 2);
    assert!(amb.resolved_method_id.is_none());

    let ov = call_in("callAmbiguousOverload");
    assert_eq!(ov.resolution.as_deref(), Some("candidate"));
    assert_eq!(ov.reason.as_deref(), Some("ambiguous_overload"));
    assert_eq!(ov.candidates.len(), 2);
    assert!(ov.resolved_method_id.is_none());

    // Controller @RequestMapping + @PostMapping path combination
    assert!(ctrl
        .routes
        .iter()
        .any(|r| r.method == "POST" && r.path == "/api/orders/ctor-ali"));
    Ok(())
}

#[test]
fn three_framework_anti_cases_preserve_boundaries() -> Result<()> {
    // 1. Vue 3: two pages share one api.ts; each page only reaches its own called endpoint
    {
        let dir = tempfile::tempdir()?;
        fs::write(
            dir.path().join("api.ts"),
            "export function createOrder() { return fetch('/api/orders', { method: 'POST' }); }\n\
             export function deleteOrder() { return fetch('/api/orders/1', { method: 'DELETE' }); }\n",
        )?;
        fs::write(
            dir.path().join("CreatePage.vue"),
            "<template><button @click='submit'/></template>\n\
             <script setup lang='ts'>\n\
             import { createOrder } from './api'\n\
             function submit() { return createOrder() }\n\
             </script>",
        )?;
        fs::write(
            dir.path().join("DeletePage.vue"),
            "<template><button @click='remove'/></template>\n\
             <script setup lang='ts'>\n\
             import { deleteOrder } from './api'\n\
             function remove() { return deleteOrder() }\n\
             </script>",
        )?;
        let res = scan::project("vue-shared-api", dir.path(), &[])?;
        let (_, _, edges, _) = collect_facts(&res);
        check_metrics(
            "vue shared-api isolation",
            &edges,
            &[
                "CreatePage.vue#submit->api.ts#createOrder",
                "DeletePage.vue#remove->api.ts#deleteOrder",
            ],
            &[
                "CreatePage.vue#submit->api.ts#deleteOrder",
                "DeletePage.vue#remove->api.ts#createOrder",
            ],
        );
    }

    // 2. Python / FastAPI: same-name methods in two modules never cross-wire
    {
        let dir = tempfile::tempdir()?;
        fs::write(
            dir.path().join("alpha.py"),
            "async def compute():\n    return 1\n",
        )?;
        fs::write(
            dir.path().join("beta.py"),
            "async def compute():\n    return 2\n",
        )?;
        fs::write(
            dir.path().join("routes.py"),
            "import alpha\nimport beta\n\
             async def run_alpha():\n    return await alpha.compute()\n\
             async def run_beta():\n    return await beta.compute()\n",
        )?;
        let res = scan::project("py-isolation", dir.path(), &[])?;
        let (_, _, edges, _) = collect_facts(&res);
        check_metrics(
            "python same-name isolation",
            &edges,
            &[
                "routes.py#run_alpha->alpha.py#compute",
                "routes.py#run_beta->beta.py#compute",
            ],
            &[
                "routes.py#run_alpha->beta.py#compute",
                "routes.py#run_beta->alpha.py#compute",
            ],
        );
    }

    // 3. P5 Vue 3: component rendering and emit registration must NOT create fake business method calls
    {
        let dir = tempfile::tempdir()?;
        fs::write(
            dir.path().join("ChildCard.vue"),
            "<template><button @click=\"$emit('save')\">Save</button></template>\n\
             <script setup lang='ts'>\n\
             const emit = defineEmits(['save'])\n\
             function save() { return fetch('/api/child-only') }\n\
             </script>",
        )?;
        fs::write(
            dir.path().join("ParentPage.vue"),
            "<template><ChildCard @save='onSaved'/></template>\n\
             <script setup lang='ts'>\n\
             import ChildCard from './ChildCard.vue'\n\
             function onSaved() { return fetch('/api/parent-saved') }\n\
             </script>",
        )?;
        let res = scan::project("vue-render-emit", dir.path(), &["vue".into()])?;
        let (_, _, edges, _) = collect_facts(&res);
        // Rendering ChildCard or listening to @save must NOT fabricate ParentPage#onSaved -> ChildCard#save
        assert!(
            !edges.contains("ParentPage.vue#onSaved->ChildCard.vue#save"),
            "component render/emit must not create direct business method call: {edges:?}"
        );
        assert!(
            !edges.contains("ChildCard.vue#save->ParentPage.vue#onSaved"),
            "emit registration must not fabricate reverse call: {edges:?}"
        );
    }

    // 4. P6 Python / FastAPI: nested include_router prefixes, inheritance, and Depends separation
    {
        let dir = tempfile::tempdir()?;
        fs::create_dir_all(dir.path().join("pkg"))?;
        fs::write(
            dir.path().join("pkg/base.py"),
            "class BaseEngine:\n    async def compute_core(self):\n        return 42\n",
        )?;
        fs::write(
            dir.path().join("pkg/engine.py"),
            r#"from .base import BaseEngine

class QuantEngine(BaseEngine):
    async def run_bar(self):
        return await self.compute_core()
"#,
        )?;
        fs::write(
            dir.path().join("pkg/items.py"),
            r#"from fastapi import APIRouter, Depends
from .engine import QuantEngine

router = APIRouter(prefix='/bars')

def provide_engine():
    return QuantEngine()

@router.post('/compute')
async def compute_bars(eng: QuantEngine = Depends(provide_engine)):
    return await eng.run_bar()
"#,
        )?;
        fs::write(
            dir.path().join("pkg/v1.py"),
            r#"from fastapi import APIRouter
from .items import router as bars_router

v1_router = APIRouter(prefix='/v1')
v1_router.include_router(bars_router, prefix='/quant')
"#,
        )?;
        fs::write(
            dir.path().join("main.py"),
            r#"from fastapi import FastAPI
from pkg.v1 import v1_router

app = FastAPI()
app.include_router(v1_router, prefix='/api')
"#,
        )?;
        let cold = scan::project("fastapi-nested", dir.path(), &["python".into()])?;
        let (_, _, edges, _) = collect_facts(&cold);
        check_metrics(
            "python nested router + inheritance + Depends",
            &edges,
            &[
                "pkg/items.py#compute_bars->pkg/engine.py#run_bar",
                "pkg/engine.py#run_bar->pkg/base.py#compute_core",
            ],
            // Depends(provide_engine) is dependency registration, not an explicit body call
            &["pkg/items.py#compute_bars->pkg/items.py#provide_engine"],
        );
        let items_unit = cold
            .units
            .iter()
            .find(|u| u.file == "pkg/items.py" && u.kind != "class")
            .unwrap();
        assert!(
            items_unit
                .routes
                .iter()
                .any(|r| r.method == "POST" && r.path == "/api/v1/quant/bars/compute"),
            "expected nested include_router final path /api/v1/quant/bars/compute, got {:?}",
            items_unit.routes
        );
        // Cache hit must NOT double-prefix the nested route
        let warm = scan::cached_project(
            "fastapi-nested",
            dir.path(),
            &["python".into()],
            cache_from(cold),
        )?;
        let warm_items = warm
            .units
            .iter()
            .find(|u| u.file == "pkg/items.py" && u.kind != "class")
            .unwrap();
        assert!(
            warm_items
                .routes
                .iter()
                .any(|r| r.method == "POST" && r.path == "/api/v1/quant/bars/compute"),
            "cached rescan must preserve exact nested path, got {:?}",
            warm_items.routes
        );
    }

    Ok(())
}

#[test]
fn explicit_vue_reexport_wins_over_star() -> Result<()> {
    let d = tempfile::tempdir()?;
    for (file, src) in [
        (
            "A.vue",
            "<script setup>import { run } from './index'; function submit(){ run() }</script>",
        ),
        (
            "index.ts",
            "export * from './one'; export { go as run } from './two'",
        ),
        ("one.ts", "export function run(){}"),
        ("two.ts", "export function go(){}"),
    ] {
        fs::write(d.path().join(file), src)?;
    }
    let a = scan::project("p", d.path(), &[])?;
    assert_eq!(a.method_edges.len(), 1);
    assert!(
        a.method_edges[0].to.ends_with("two#go"),
        "{:?}",
        a.method_edges
    );
    Ok(())
}

#[test]
fn python_dynamic_first_base_does_not_force_a_later_method() -> Result<()> {
    let d = tempfile::tempdir()?;
    fs::write(
        d.path().join("api.py"),
        "class Known:
    def process(self): pass

class Child(Unknown, Known):
    async def execute(self):
        return self.process()
",
    )?;
    let a = scan::project("p", d.path(), &[])?;
    let m = a
        .units
        .iter()
        .flat_map(|u| &u.methods)
        .find(|m| m.name == "execute")
        .unwrap();
    assert_eq!(m.calls[0].resolution.as_deref(), Some("unresolved"));
    Ok(())
}

#[test]
fn spring_multiple_implementations_select_declared_overload() -> Result<()> {
    let d = tempfile::tempdir()?;
    for (file,src) in [
        ("Port.java","interface Port { void send(String x); void send(int x); }"),
        ("A.java","@Service class A implements Port { public void send(String x){} public void send(int x){} }"),
        ("B.java","@Service class B implements Port { public void send(String x){} public void send(int x){} }"),
        ("C.java","@RestController class C { Port p; void run(){p.send(1);} }")
    ]{fs::write(d.path().join(file),src)?;}
    let a = scan::project("p", d.path(), &[])?;
    let edge = a.method_edges.iter().find(|e| e.via == "declared").unwrap();
    assert!(edge.to.ends_with("send(int)"), "{edge:?}");
    assert!(!a
        .method_edges
        .iter()
        .any(|e| e.to.ends_with("send(String)")));
    Ok(())
}

#[test]
#[ignore = "explicit timing baseline"]
fn scan_timing() -> Result<()> {
    let d = tempfile::tempdir()?;
    for i in 0..300 {
        fs::write(
            d.path().join(format!("U{i}.java")),
            format!("class U{i} {{ void a(){{ b(); }} void b(){{}} }}"),
        )?;
    }
    let t = std::time::Instant::now();
    let cold = scan::project("p", d.path(), &[])?;
    let elapsed = t.elapsed();
    assert_eq!(cold.method_edges.len(), 300);
    let cache = cache_from(cold);
    let t = std::time::Instant::now();
    let warm = scan::cached_project("p", d.path(), &[], cache)?;
    eprintln!(
        "300 Java files, cold={elapsed:?}, cached={:?}, reused={}",
        t.elapsed(),
        warm.reused
    );
    assert_eq!((warm.reused, warm.method_edges.len()), (300, 300));
    Ok(())
}

#[test]
fn entry_roles_follow_registration_not_names() -> Result<()> {
    use codial_classifier::model::Layer;
    for (language, entry, source, decoy, other) in [
        (
            "spring",
            "X.java",
            "@RestController class X { @GetMapping(\"/x\") public String go(){return \"ok\";} }",
            "OrderController.java",
            "class OrderController { String go(){return \"ok\";} }",
        ),
        (
            "fastapi",
            "x.py",
            "from fastapi import FastAPI\napp=FastAPI()\n@app.get('/x')\ndef go(): return 1",
            "controller.py",
            "def go(): return 1",
        ),
    ] {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join(entry), source)?;
        fs::write(dir.path().join(decoy), other)?;
        let a = scan::project("p", dir.path(), &[])?;
        assert!(a.parse_issues.is_empty());
        let entries = a
            .units
            .iter()
            .filter(|u| u.role.layer() == Some(Layer::Entry))
            .map(|u| u.file.clone())
            .collect();
        check_metrics(
            &format!("{language} entry roles"),
            &entries,
            &[entry],
            &[decoy],
        );
        let paths = a.chains.iter().map(|c| c.path.clone()).collect();
        check_metrics(&format!("{language} paths"), &paths, &["/x"], &[]);
    }
    Ok(())
}

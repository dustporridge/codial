//! Positive and negative fixtures independent of any specific application.
use anyhow::Result;
use codial_classifier::{model::*, review, scan};
use serde_json::json;
use std::fs;

fn scan_source(src: &str) -> Result<Analysis> {
    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join("Unrelated.java"), src)?;
    scan::project("fixture", tmp.path(), &[])
}
fn unit<'a>(a: &'a Analysis, name: &str) -> &'a CodeUnit {
    a.units
        .iter()
        .find(|u| u.fqn == name)
        .unwrap_or_else(|| panic!("missing {name}"))
}

#[test]
fn empty_and_nested_files_round_trip_without_phantom_units() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let f = tmp.path().join("Controller.java");
    let mut idx = ProjectIndex::default();
    let run = |idx: &mut ProjectIndex| {
        scan::indexed_project(
            "p",
            tmp.path(),
            &[],
            &Default::default(),
            &[],
            Default::default(),
            idx,
        )
    };
    fs::write(&f, "// class Controller {}")?;
    assert!(run(&mut idx)?.units.is_empty());
    assert!(run(&mut idx)?.units.is_empty() && idx.reparsed.is_empty());
    fs::write(
        &f,
        r#"package x;
    class A { enum B { V; B(){} public int code(){return 1;} }
        record C(int n){ C {if(n<0)throw new IllegalArgumentException();} }
        @interface D {int count() default 1;}
        class E { class F {} }
        void f(int i){} void f(String... args){}
    }
    class Other { class B {} }"#,
    )?;
    let a = run(&mut idx)?;
    assert_eq!(a.units.len(), 8);
    assert_eq!(
        unit(&a, "x.A.E.F").signals.owner_fqn.as_deref(),
        Some("x.A.E")
    );
    assert_eq!(unit(&a, "x.A.B").methods.len(), 2);
    assert_eq!(unit(&a, "x.A.C").methods[0].params[0].ty, "int");
    assert_eq!(unit(&a, "x.A.D").methods[0].name, "count");
    assert_eq!(unit(&a, "x.A.D").role, Role::Support);
    assert!(unit(&a, "x.A")
        .methods
        .iter()
        .any(|m| m.key() == "f(String[])"));
    assert!(a
        .units
        .iter()
        .flat_map(|u| &u.methods)
        .all(|m| m.origin == Some(MethodOrigin::Declared)));
    let warm = run(&mut idx)?;
    assert_eq!(warm.reused, 8);
    assert_eq!(json!(a.units), json!(warm.units));
    fs::write(&f, "package x;")?;
    assert!(run(&mut idx)?.units.is_empty());
    Ok(())
}

#[test]
fn contracts_scope_and_throwable_closure_are_independent_of_spring() -> Result<()> {
    let a = scan_source(
        r#"import org.junit.jupiter.api.Test;
    import javax.annotation.processing.Generated;
    interface P { void work(); }
    interface Q extends P {}
    @Service class Worker implements Q {public void work(){}}
    class First extends RuntimeException {}
    class Next extends First {}
    class X { @Test void a(){} class Nested{} }
    @Generated("tool") class Y {}
    class FakeTest {}
    "#,
    )?;
    assert!(unit(&a, "P").signals.contract);
    assert_eq!(
        unit(&a, "P").signals.implementations,
        [unit(&a, "Worker").id.clone()]
    );
    assert_eq!(unit(&a, "Next").role, Role::Support);
    assert_eq!(unit(&a, "X.Nested").signals.scope, Some(SourceScope::Test));
    assert_eq!(unit(&a, "Y").signals.scope, Some(SourceScope::Generated));
    assert!(unit(&a, "FakeTest").signals.scope.is_none());
    let data = json!({"units":a.units});
    let query = |q| review::classify_queue(&data, &Default::default(), &Default::default(), &q);
    let normal = query(Default::default())?;
    for reason in ["test-code", "generated-code", "abstract-contract"] {
        assert!(normal["reasonCounts"][reason].is_null());
        let selected = query(std::collections::HashMap::from([(
            "reasonTag".into(),
            reason.into(),
        )]))?;
        assert!(selected["total"].as_u64().unwrap() > 0);
    }
    let decoy = scan_source("import custom.RuntimeException; class X extends RuntimeException {}")?;
    assert_ne!(unit(&decoy, "X").role, Role::Support);
    Ok(())
}

#[test]
fn callbacks_are_not_http_or_whole_class_reclassification() -> Result<()> {
    let a = scan_source(
        r#"import org.springframework.boot.*;
    import org.springframework.context.event.EventListener;
    import java.util.concurrent.ScheduledExecutorService;
    @SpringBootApplication class Start {
        public static void main(String[] x){SpringApplication.run(Start.class,x);}
    }
    @Service class A implements CommandLineRunner {
        public void run(String... x){}
        public void run(int x){}
        @EventListener public void listen(Object x){}
    }
    @Component class B {
        ScheduledExecutorService pool;
        void wire(){pool.schedule(()->tick(),1,null);}
        private void tick(){}
    }
    class C { void run(){} void wire(Fake f){f.schedule(()->tick());} void tick(){} }
    @RestController @RequestMapping("/v") class Web { @GetMapping("/") String get(){return "";} }
    "#,
    )?;
    assert_eq!(unit(&a, "A").role.layer(), Some(Layer::Function));
    assert_eq!(a.entries.iter().filter(|e| e.kind == "startup").count(), 2);
    assert_eq!(a.entries.iter().filter(|e| e.kind == "event").count(), 1);
    assert_eq!(
        a.entries.iter().filter(|e| e.kind == "scheduled").count(),
        1
    );
    assert!(unit(&a, "C").routes.is_empty());
    let r = &unit(&a, "Web").routes[0];
    assert_eq!(r.raw_path.as_deref(), Some("/v/"));
    assert_eq!(r.path, "/v");
    assert_eq!(a.entries.iter().filter(|e| e.kind == "http").count(), 1);
    let replay = scan::rebuild(a.units.clone(), &Default::default());
    assert_eq!(json!(a.chains), json!(replay.chains));
    Ok(())
}

#[test]
fn typed_io_requires_execution_and_preserves_service_roles() -> Result<()> {
    let a = scan_source(
        r#"import java.net.http.HttpClient;
    import java.net.HttpURLConnection;
    import org.springframework.data.redis.core.StringRedisTemplate;
    @Component class A { HttpClient c; public void run(){send();} private void send(){c.sendAsync(req,h);} }
    class B { HttpClient c; void idle(){} }
    @Service class C { StringRedisTemplate r; public void work(){r.opsForValue().setIfAbsent(k,v);} }
    @Component class D { StringRedisTemplate r; public void work(){r.execute(script,keys);} }
    class E { public void work(HttpURLConnection c){c.getResponseCode();c.getInputStream();} }
    "#,
    )?;
    for n in ["A", "D", "E"] {
        assert_eq!(unit(&a, n).role.layer(), Some(Layer::Foundation), "{n}");
        assert_eq!(unit(&a, n).exit_points.len(), 1);
    }
    assert!(unit(&a, "A").exit_points[0].target.is_none());
    assert!(unit(&a, "B").exit_points.is_empty());
    assert_eq!(unit(&a, "C").role.layer(), Some(Layer::Function));
    let fake=scan_source("import example.HttpClient; import example.StringRedisTemplate; @Component class A { HttpClient c; StringRedisTemplate r; public void f(){c.send(a,b);r.execute(a,b);} }")?;
    assert!(unit(&fake, "A").exit_points.is_empty());
    Ok(())
}

#[test]
fn foreign_annotations_do_not_register_service_or_route() -> Result<()> {
    let a=scan_source("import foreign.Service;import foreign.GetMapping; @Service class A { @GetMapping public void f(){} }")?;
    assert_eq!(a.units[0].role, Role::Unclassified);
    assert!(a.entries.is_empty());
    Ok(())
}

#[test]
fn package_helper_stays_in_both_call_paths_without_becoming_a_feature() -> Result<()> {
    let a=scan_source("@Service class X { public void first(){work();} public void second(){work();} void work(){} }")?;
    let helper = a.units[0]
        .methods
        .iter()
        .find(|m| m.key() == "work")
        .unwrap();
    assert_eq!(helper.visibility, "package");
    assert_eq!(
        a.method_edges
            .iter()
            .filter(|e| e.to.ends_with("#work"))
            .count(),
        2
    );
    let mut data =
        json!({"units":a.units,"methodEdges":a.method_edges,"links":a.links,"chains":a.chains});
    let features = codial_classifier::views::derive_features(&mut data);
    assert_eq!(features.len(), 2);
    for feature in features {
        assert_ne!(feature["anchorMethod"], "work");
        assert!(feature["methodIds"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id.as_str().unwrap().ends_with("#work")));
    }
    Ok(())
}

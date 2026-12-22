//! Opt-in, local-only differential benchmark. Writes hashes, never source.
use anyhow::Result;
use codial_engine::scan;
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::PathBuf, time::Instant};
fn digest(x: Value) -> String {
    blake3::hash(x.to_string().as_bytes()).to_hex().to_string()
}
fn snapshot(a: &codial_domain::analysis::Analysis) -> BTreeMap<String, String> {
    let mut rows = BTreeMap::new();
    for u in &a.units {
        let mut unit = json!(u);
        unit.as_object_mut().unwrap().remove("sourceHash");
        unit["signals"]
            .as_object_mut()
            .unwrap()
            .remove("classification");
        rows.insert(format!("unit:{}", u.id), digest(unit));
        rows.insert(format!("role:{}", u.id), digest(json!([u.role, u.kind])));
        for m in &u.methods {
            rows.insert(format!("method:{}#{}", u.id, m.key()), digest(json!(m)));
        }
        for p in &u.exit_points {
            rows.insert(format!("exit:{}", p.id), digest(json!(p)));
        }
    }
    for (name, vs) in [
        ("link", json!(a.links)),
        ("call", json!(a.method_edges)),
        ("chain", json!(a.chains)),
        ("entry", json!(a.entries)),
        ("issue", json!(a.parse_issues)),
    ] {
        for v in vs.as_array().unwrap() {
            let h = digest(v.clone());
            let id = v["id"].as_str().unwrap_or(&h);
            let mut n = 0;
            while rows.contains_key(&format!("{name}:{id}:{n}")) {
                n += 1
            }
            rows.insert(format!("{name}:{id}:{n}"), h);
        }
    }
    rows
}
#[test]
#[ignore = "requires CODIAL_REFERENCE_ROOT and CODIAL_BASELINE_DIR"]
fn four_projects() -> Result<()> {
    let root = PathBuf::from(std::env::var("CODIAL_REFERENCE_ROOT")?);
    let out = PathBuf::from(std::env::var("CODIAL_BASELINE_DIR")?);
    std::fs::create_dir_all(&out)?;
    let mut changes = 0;
    for p in ["backend", "frontend", "quantor", "collector"] {
        let start = Instant::now();
        let mut index = codial_domain::analysis::ProjectIndex::default();
        let run = |cache: &mut codial_domain::analysis::ProjectIndex| {
            scan::indexed_project(
                p,
                &root.join(p),
                &[],
                &Default::default(),
                &[],
                Default::default(),
                cache,
            )
        };
        let a = run(&mut index)?;
        eprintln!(
            "{p} {:?} units={} methods={} edges={} chains={} exits={} issues={}",
            start.elapsed(),
            a.units.len(),
            a.units.iter().map(|u| u.methods.len()).sum::<usize>(),
            a.method_edges.len(),
            a.chains.len(),
            a.units.iter().map(|u| u.exit_points.len()).sum::<usize>(),
            a.parse_issues.len()
        );
        let rows = snapshot(&a);
        let warm_start = Instant::now();
        let warm = run(&mut index)?;
        eprintln!(
            "warm {:?} reused={} bindings={}",
            warm_start.elapsed(),
            warm.reused,
            index.hits
        );
        assert_eq!(warm.reused, a.units.len());
        assert!(index.reparsed.is_empty());
        let same = snapshot(&warm);
        assert!(rows == same, "{p} warm scan differs from cold");
        for (k, v) in a.units.iter().zip(&warm.units) {
            assert_eq!(
                json!(k.signals.classification),
                json!(v.signals.classification)
            );
        }
        let path = out.join(format!("{p}.json"));
        if std::env::var("CODIAL_CAPTURE").as_deref() == Ok("1") {
            use std::io::Write;
            std::fs::File::create_new(path)?.write_all(&serde_json::to_vec_pretty(&rows)?)?;
        } else {
            let before: BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(path)?)?;
            let diff = before
                .keys()
                .filter(|k| before.get(*k) != rows.get(*k))
                .chain(rows.keys().filter(|k| !before.contains_key(*k)))
                .collect::<Vec<_>>();
            for u in &a.units {
                if diff.iter().any(|k| k.as_str() == format!("role:{}", u.id)) {
                    eprintln!(
                        "role {} {} {:?} {:?}",
                        u.id, u.kind, u.role, u.signals.classification
                    );
                }
            }
            changes += diff.len();
            eprintln!(
                "{p} changed={} {:?}",
                diff.len(),
                diff.iter().take(8).collect::<Vec<_>>()
            );
        }
    }
    assert_eq!(changes, 0);
    Ok(())
}

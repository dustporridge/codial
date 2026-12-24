//! Compare stable analysis records without exporting project source.
use codial_classifier::model::Analysis;
use codial_classifier::scan;
use std::{path::PathBuf, time::Instant};
fn report(id: &str, mode: &str, a: &Analysis, start: Instant) {
    eprintln!(
        "{id} {mode} {}ms reused={}",
        start.elapsed().as_millis(),
        a.reused
    );
    macro_rules! section {
        ($key:ident) => {{
            let mut hashes = Vec::new();
            for row in &a.$key {
                let mut value = serde_json::to_value(row).unwrap();
                if let Some(obj) = value.as_object_mut() {
                    obj.remove("sourceHash");
                }
                hashes.push(
                    blake3::hash(&serde_json::to_vec(&value).unwrap())
                        .to_hex()
                        .to_string(),
                );
            }
            hashes.sort();
            println!(
                "{id} {mode} {} {} {}",
                stringify!($key),
                hashes.len(),
                blake3::hash(hashes.concat().as_bytes())
            );
        }};
    }
    section!(units);
    section!(links);
    section!(method_edges);
    section!(chains);
    section!(entries);
    section!(parse_issues);
}
fn main() -> anyhow::Result<()> {
    let paths: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    anyhow::ensure!(!paths.is_empty(), "supply project paths");
    for path in paths {
        let id = path.file_name().unwrap_or_default().to_string_lossy();
        let t = Instant::now();
        let mut index = codial_classifier::model::ProjectIndex::default();
        let run = |cache: &mut codial_classifier::model::ProjectIndex| {
            scan::indexed_project(
                &id,
                &path,
                &[],
                &Default::default(),
                &[],
                Default::default(),
                cache,
            )
        };
        let cold = run(&mut index)?;
        report(&id, "cold", &cold, t);
        let t = Instant::now();
        let hot = run(&mut index)?;
        eprintln!("{} binding hits {}", id, index.hits);
        report(&id, "warm", &hot, t);
    }
    Ok(())
}

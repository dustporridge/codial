use anyhow::Context;
use codial_classifier::scan;
fn main() -> anyhow::Result<()> {
    let root = std::env::args_os()
        .nth(1)
        .context("usage: role_audit <project directory>")?;
    let a = scan::project("audit", std::path::Path::new(&root), &[])?;
    println!("file\tkind\tsymbol\tmethods\trole\tbases\tevidence\tscope\tresolved\tcandidate\tunresolved");
    for u in &a.units {
        let py = u.signals.python.as_ref();
        let scope = match py {
            Some(f) if f.namespace_only => "declarations",
            Some(f) if f.test_evidence => "test_framework",
            Some(f) if f.script_line.is_some() => "script",
            _ => "other",
        };
        let count = |status: &str| {
            u.methods
                .iter()
                .flat_map(|m| &m.calls)
                .filter(|c| c.resolution.as_deref() == Some(status))
                .count()
        };
        println!(
            "{}\t{}\t{}\t{}\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}",
            u.file,
            u.kind,
            u.symbol,
            u.methods.len(),
            u.role,
            u.signals.super_types.join(","),
            u.signals
                .python
                .as_ref()
                .and_then(|f| f.role_evidence.as_deref())
                .unwrap_or("-"),
            scope,
            count("resolved"),
            count("candidate"),
            count("unresolved")
        );
    }
    Ok(())
}

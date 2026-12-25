use anyhow::Context;
use codial_classifier::{
    model::{MethodOrigin, SourceScope},
    scan,
};
fn main() -> anyhow::Result<()> {
    let root = std::env::args_os()
        .nth(1)
        .context("usage: role_audit <project directory>")?;
    let a = scan::project("audit", std::path::Path::new(&root), &[])?;
    println!("file\tkind\tsymbol\tmethods\trole\tbases\tevidence\tscope\tresolved\tcandidate\tunresolved\tfqn\tdeclaration\towner\tdeclared\tinherited\ttriggers\texits\twinner\timplementations\trawPaths");
    for u in &a.units {
        let py = u.signals.python.as_ref();
        let scope = match py {
            Some(f) if f.namespace_only => "declarations",
            Some(f) if f.test_evidence => "test_framework",
            Some(f) if f.script_line.is_some() => "script",
            _ => match u.signals.scope {
                Some(SourceScope::Test) => "test_framework",
                Some(SourceScope::Generated) => "generated",
                None if u.signals.contract => "contract",
                _ => "other",
            },
        };
        let count = |status: &str| {
            u.methods
                .iter()
                .flat_map(|m| &m.calls)
                .chain(&u.signals.setup_calls)
                .filter(|c| c.resolution.as_deref() == Some(status))
                .count()
        };
        println!(
            "{}\t{}\t{}\t{}\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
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
            count("unresolved"),
            u.fqn,
            u.declaration_kind,
            u.signals.owner_fqn.as_deref().unwrap_or(""),
            u.methods
                .iter()
                .filter(|m| m.origin == Some(MethodOrigin::Declared))
                .count(),
            u.methods
                .iter()
                .filter(|m| m.origin == Some(MethodOrigin::Inherited))
                .count(),
            u.routes
                .iter()
                .map(|r| format!("{} {}", r.method, r.handler))
                .collect::<Vec<_>>()
                .join(";"),
            u.exit_points
                .iter()
                .map(|e| format!("{}:{}", e.via, e.operation))
                .collect::<Vec<_>>()
                .join(";"),
            u.signals
                .classification
                .iter()
                .flat_map(|c| &c.matches)
                .filter(|m| m.selected)
                .map(|m| m.rule_id.as_str())
                .collect::<Vec<_>>()
                .join(","),
            u.signals.implementations.join(","),
            u.routes
                .iter()
                .filter_map(|r| r.raw_path.as_deref())
                .collect::<Vec<_>>()
                .join(";")
        );
    }
    Ok(())
}

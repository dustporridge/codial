//! Local observations. A provider can be absent from the workspace.
use codial_domain::analysis::{CodeUnit, ExitKind, ExitPoint};
use std::collections::HashMap;

pub(crate) fn point(
    kind: ExitKind,
    via: &str,
    scope: &str,
    operation: &str,
    target: Option<&str>,
    line: usize,
) -> ExitPoint {
    ExitPoint {
        id: String::new(),
        kind,
        via: via.into(),
        method: (!scope.is_empty()).then(|| scope.to_owned()),
        operation: operation.into(),
        target: target.map(str::to_owned),
        file: String::new(),
        line,
        service: None,
        service_url: None,
        raw_target: None,
    }
}

// Reordering unrelated methods or inserting a comment must not change IDs.
// Calls with identical contracts in the same method still have distinct IDs.
pub(crate) fn identify(unit: &mut CodeUnit) {
    let mut counts = HashMap::new();
    for p in &mut unit.exit_points {
        if p.file.is_empty() {
            p.file = unit.file.clone();
        }
        let mut hash = blake3::Hasher::new();
        for s in [
            p.method.as_deref().unwrap_or(""),
            &p.via,
            &p.operation,
            p.target.as_deref().unwrap_or(""),
            p.service.as_deref().unwrap_or(""),
        ] {
            hash.update(s.as_bytes());
            hash.update(&[0]);
        }
        let key = hash.finalize().to_hex()[..24].to_string();
        let occurrence = counts.entry(key.clone()).or_insert(0usize);
        p.id = format!("exit:{}:{key}:{occurrence}", unit.id);
        *occurrence += 1;
    }
}

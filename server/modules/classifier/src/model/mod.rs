pub use codial_shared::ProjectId;
use serde::{Deserialize, Serialize};

mod facts;
mod index;
mod projection;
mod python;
pub(crate) mod records;
mod roles;

pub use facts::*;
pub use index::*;
pub use projection::*;
pub use python::*;
pub use roles::*;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Analysis {
    /// Runtime measurements never participate in content hashes or snapshots.
    #[serde(skip)]
    pub timings: ScanTimings,
    pub units: Vec<CodeUnit>,
    pub entries: Vec<Entry>,
    pub chains: Vec<Chain>,
    pub links: Vec<Link>,
    pub method_edges: Vec<MethodEdge>,
    pub reused: usize,
    #[serde(default, rename = "parseIssues", skip_serializing_if = "Vec::is_empty")]
    pub parse_issues: Vec<ParseIssue>,
}

#[derive(Default, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanTimings {
    pub files_us: u64,
    pub binding_us: u64,
    pub classification_us: u64,
    pub chains_us: u64,
}

#[derive(Default, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanDiagnostics {
    pub resolved: usize,
    pub candidates: usize,
    pub unresolved: usize,
    pub unclassified: usize,
    pub test_units: usize,
    pub generated_units: usize,
    pub unclassified_contracts: usize,
    pub unclassified_production: usize,
    pub conflicts: usize,
    pub parse_issues: usize,
}

impl Analysis {
    /// Count sites (including setup and repeated calls), not deduplicated graph edges.
    pub fn diagnostics(&self) -> ScanDiagnostics {
        let mut d = ScanDiagnostics {
            parse_issues: self.parse_issues.len(),
            ..Default::default()
        };
        for unit in &self.units {
            match unit.signals.scope {
                Some(SourceScope::Test) => d.test_units += 1,
                Some(SourceScope::Generated) => d.generated_units += 1,
                None if unit.role == Role::Unclassified && unit.signals.contract => {
                    d.unclassified_contracts += 1
                }
                None if unit.role == Role::Unclassified => d.unclassified_production += 1,
                _ => {}
            }
            d.unclassified += usize::from(unit.role == Role::Unclassified);
            d.conflicts += usize::from(
                unit.signals
                    .classification
                    .as_ref()
                    .is_some_and(|t| t.conflict),
            );
            for call in unit
                .signals
                .setup_calls
                .iter()
                .chain(unit.methods.iter().flat_map(|m| &m.calls))
            {
                match call.resolution.as_deref() {
                    Some("resolved") if call.resolved_method_id.is_some() => d.resolved += 1,
                    Some("candidate") => d.candidates += 1,
                    _ => d.unresolved += 1,
                }
            }
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_shape_is_stable() {
        let json = serde_json::to_value(Role::Component {
            layer: Layer::Function,
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"category":"component","layer":"function"})
        );
        assert!(serde_json::from_str::<Role>(r#"{"category":"component"}"#).is_err());
        assert_eq!(Role::Data.layer(), None);
    }
}

pub mod planning;
pub mod review;

pub type UnitCache = std::collections::HashMap<String, CodeUnit>;

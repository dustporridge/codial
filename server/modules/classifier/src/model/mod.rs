pub use codial_shared::ProjectId;
use serde::{Deserialize, Serialize};

mod facts;
mod index;
mod projection;
mod python;
mod roles;

pub use facts::*;
pub use index::*;
pub use projection::*;
pub use python::*;
pub use roles::*;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Analysis {
    pub units: Vec<CodeUnit>,
    pub entries: Vec<Entry>,
    pub chains: Vec<Chain>,
    pub links: Vec<Link>,
    pub method_edges: Vec<MethodEdge>,
    pub reused: usize,
    #[serde(default, rename = "parseIssues", skip_serializing_if = "Vec::is_empty")]
    pub parse_issues: Vec<ParseIssue>,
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

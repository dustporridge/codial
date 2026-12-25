use super::*;

#[derive(Debug, Serialize, Deserialize)]
pub struct Link {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub via: String,
    pub confidence: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub project_id: ProjectId,
    pub stack: String,
    pub kind: String,
    pub owner_unit_id: String,
    pub label: String,
    #[serde(flatten)]
    pub route: Route,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainNode {
    pub unit_id: String,
    pub layer: Layer,
    pub file: String,
    pub label: String,
    pub next: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<MethodRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_methods: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MethodRef {
    pub id: String,
    pub unit_id: String,
    pub name: String,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MethodEdge {
    #[serde(
        default,
        rename = "declaredContractId",
        skip_serializing_if = "Option::is_none"
    )]
    pub declared_contract_id: Option<String>,
    pub from: String,
    pub to: String,
    pub via: String,
    pub confidence: f64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chain {
    /// Event-specific possible exits, independent of the page-wide summary.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trigger_paths: Vec<TriggerPath>,
    pub id: String,
    pub project_id: ProjectId,
    pub entry_id: String,
    pub stack: String,
    pub label: String,
    pub method: String,
    pub path: String,
    pub trigger: Entry,
    pub layers: Vec<ChainNode>,
    #[serde(default)]
    pub exit_point_ids: Vec<String>,
    /// Methods on actual upstream call paths, indexed by exit ID.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub exit_sources: std::collections::BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub support_unit_ids: Vec<String>,
    pub method_edges: Vec<MethodEdge>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_method: Option<MethodRef>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerPath {
    pub unit_id: String,
    pub trigger: String,
    pub line: Option<usize>,
    pub handler_id: String,
    pub exit_point_ids: Vec<String>,
}

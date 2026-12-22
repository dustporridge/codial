use codial_foundation::ProjectId;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDescriptor {
    pub id: ProjectId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchInput {
    pub projects: Vec<ProjectDescriptor>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub service_bindings: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EvidenceRef {
    pub kind: String,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModuleFeatureRef {
    pub chain_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

/// L3 Aggregate Root: a confirmed business module owned by a single project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BusinessModule {
    pub id: String,
    #[serde(default)]
    pub project_id: ProjectId,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub rationale: String,
    #[serde(default)]
    pub locked: bool,
    pub chain_ids: Vec<ModuleFeatureRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<EvidenceRef>,
}

fn default_member_role() -> String {
    "core".to_owned()
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DomainMember {
    pub project_id: String,
    pub module_id: String,
    pub scope: String,
    #[serde(default = "default_member_role")]
    pub role: String,
    #[serde(default)]
    pub chain_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub invalid: bool,
}

/// L5 Aggregate Root: a cross-project business domain referencing L3 modules.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BusinessDomain {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub rationale: String,
    pub members: Vec<DomainMember>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<EvidenceRef>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub dirty: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchProjectLane {
    pub id: ProjectId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchFeatureItem {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchModuleCard {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub summary: String,
    pub features: Vec<WorkbenchFeatureItem>,
    pub entries: usize,
    pub exits: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchEdge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub source_module_id: String,
    pub target_module_id: String,
    pub kind: String,
    pub label: String,
    pub candidate: bool,
    pub exit_id: String,
    pub entry_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchGraph {
    pub version: u32,
    pub projects: Vec<WorkbenchProjectLane>,
    pub modules: Vec<WorkbenchModuleCard>,
    pub edges: Vec<WorkbenchEdge>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineageFeatureRef {
    pub id: String,
    pub project_id: String,
    pub label: String,
    pub role: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineageModuleRef {
    pub id: String,
    pub project_id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineageDomainRef {
    pub id: String,
    pub name: String,
    pub role: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HierarchyLineage {
    pub kind: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<LineageFeatureRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<LineageModuleRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub domains: Vec<LineageDomainRef>,
}

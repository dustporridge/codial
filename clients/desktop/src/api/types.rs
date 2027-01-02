use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub ok: bool,
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub runtime: String,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub api_version: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRecord {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub has_workspace: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StatusDocAutoUpdate {
    #[serde(default = "default_true")]
    pub workspace: bool,
    #[serde(default = "default_true")]
    pub project: bool,
    #[serde(default)]
    pub module: bool,
}

fn default_true() -> bool {
    true
}

impl Default for StatusDocAutoUpdate {
    fn default() -> Self {
        Self {
            workspace: true,
            project: true,
            module: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceConfig {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub projects: Vec<WorkspaceProject>,
    #[serde(default)]
    pub status_docs: StatusDocAutoUpdate,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceProject {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub stack: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceInfo {
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub workspace: Option<WorkspaceConfig>,
    #[serde(default)]
    pub default_project_dir: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredProject {
    pub path: String,
    pub relative_path: String,
    pub name: String,
    #[serde(default)]
    pub stacks: Vec<String>,
    #[serde(default)]
    pub signals: Vec<String>,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub recommended: bool,
    #[serde(default)]
    pub already_imported: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryResult {
    pub root: String,
    pub mode: String,
    #[serde(default)]
    pub candidates: Vec<DiscoveredProject>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchProjectItem {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FactsSnapshot {
    #[serde(default)]
    pub project_versions: std::collections::HashMap<String,String>,
    #[serde(default)]
    pub impact: Value,
    #[serde(default)]
    pub workbench: Option<Workbench>,
    #[serde(default)]
    pub chains: Vec<SourceChain>,
    #[serde(default)]
    pub domains: DomainIndex,
    #[serde(default)]
    pub functional_chains: Vec<Feature>,
    #[serde(default)]
    pub units: Vec<CodeUnit>,
    #[serde(default)]
    pub entries: Vec<EntryItem>,
    #[serde(default)]
    pub links: Vec<CodeLink>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UnitRole {
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub role_source: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UnitMethod {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub helper: bool,
    #[serde(default)]
    pub params: Vec<Value>,
}

impl UnitMethod {
    pub fn method_key(&self) -> &str {
        self.key
            .as_deref()
            .filter(|k| !k.is_empty())
            .unwrap_or(&self.name)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServiceContractBinding {
    #[serde(default)]
    #[serde(alias = "unitId")]
    pub interface_id: String,
    #[serde(default)]
    pub interface_name: Option<String>,
    #[serde(default)]
    pub methods: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UnitSignals {
    #[serde(default)]
    pub interface: bool,
    #[serde(default)]
    pub service_contracts: Vec<ServiceContractBinding>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CodeUnit {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub project_id: String,
    #[serde(default)]
    pub stack: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub symbol: String,
    #[serde(default)]
    pub fqn: String,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub role: UnitRole,
    #[serde(default)]
    pub methods: Vec<UnitMethod>,
    #[serde(default)]
    pub signals: UnitSignals,
}

impl CodeUnit {
    pub fn display_name(&self) -> &str {
        if !self.symbol.is_empty() {
            &self.symbol
        } else if !self.fqn.is_empty() {
            self.fqn.rsplit('.').next().unwrap_or(&self.fqn)
        } else if !self.file.is_empty() {
            self.file.rsplit(['/', '\\']).next().unwrap_or(&self.file)
        } else {
            &self.id
        }
    }

    pub fn tree_category(&self) -> &'static str {
        match self.role.category.as_str() {
            "component" => match self.role.layer.as_deref() {
                Some("entry") => "entry",
                Some("function") => "function",
                Some("foundation") => "foundation",
                _ => "unclassified",
            },
            "support" => "support",
            "data" => "data",
            _ => "unclassified",
        }
    }

    pub fn is_java_interface(&self) -> bool {
        self.stack == "java" && self.signals.interface
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EntryItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub project_id: String,
    #[serde(default)]
    pub owner_unit_id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub handler: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CodeLink {
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub via: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelationMethod {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub unit_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub order: usize,
    #[serde(default)]
    pub on_chain: bool,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub helper: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelationField {
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "type")]
    pub ty: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelationNode {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub unit_kind: Option<String>,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub fqn: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub role: UnitRole,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub depth: i32,
    #[serde(default)]
    pub direction: Option<String>,
    #[serde(default)]
    pub fields: Vec<RelationField>,
    #[serde(default)]
    pub siblings: Vec<RelationMethod>,
}

impl RelationNode {
    pub fn effective_layer(&self) -> &'static str {
        if let Some(layer) = self.layer.as_deref().or(self.role.layer.as_deref()) {
            match layer {
                "entry" => return "entry",
                "function" => return "function",
                "foundation" | "table" => return "foundation",
                "support" => return "support",
                "data" => return "data",
                _ => {}
            }
        }
        if self.kind == "table" {
            return "foundation";
        }
        match self.role.category.as_str() {
            "support" => "support",
            "data" => "data",
            _ => "unclassified",
        }
    }

    pub fn is_contract(&self) -> bool {
        self.unit_kind.as_deref() == Some("contract")
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelationMount {
    #[serde(default)]
    pub unit_id: String,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub via: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelationEdge {
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub via: Option<String>,
    #[serde(default)]
    pub direction: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelationView {
    #[serde(default)]
    pub feature_focus: std::collections::HashMap<String, FeatureFocus>,
    #[serde(default)]
    pub center: Option<RelationNode>,
    #[serde(default)]
    pub nodes: Vec<RelationNode>,
    #[serde(default)]
    pub edges: Vec<RelationEdge>,
    #[serde(default)]
    pub mounts: Vec<RelationMount>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UnitDetail {
    #[serde(default)]
    pub unit: Option<CodeUnit>,
    #[serde(default)]
    pub upstream: Vec<CodeLink>,
    #[serde(default)]
    pub downstream: Vec<CodeLink>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_relation_view_with_contract_and_implements_edge() {
        let raw = serde_json::json!({
            "center": {
                "id": "p:KlineServiceImpl",
                "kind": "unit",
                "unitKind": "service",
                "label": "KlineServiceImpl",
                "role": { "category": "component", "layer": "function" },
                "layer": "function",
                "depth": 0,
                "siblings": [
                    { "id": "p:KlineServiceImpl#list@1", "unitId": "p:KlineServiceImpl", "name": "list", "order": 0, "onChain": true, "active": false, "helper": false }
                ]
            },
            "nodes": [
                {
                    "id": "p:KlineService",
                    "kind": "unit",
                    "unitKind": "contract",
                    "label": "KlineService",
                    "role": { "category": "component", "layer": "function" },
                    "layer": "function",
                    "depth": 1,
                    "direction": "up",
                    "siblings": []
                }
            ],
            "edges": [
                { "from": "p:KlineServiceImpl", "to": "p:KlineService", "kind": "implements", "via": "implements", "direction": "out" }
            ]
        });
        let view: RelationView = serde_json::from_value(raw).expect("relation view parses");
        assert_eq!(view.center.as_ref().unwrap().label, "KlineServiceImpl");
        assert!(view.nodes[0].is_contract());
        assert_eq!(view.edges[0].kind, "implements");
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct FeatureFocus {
    pub nodes: std::collections::HashSet<String>,
    pub methods: std::collections::HashSet<String>,
    pub edges: Vec<[String; 2]>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct DomainIndex {
    pub domains: Vec<BusinessModule>,
}
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct BusinessModule {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub summary: Option<String>,
    pub status: String,
    pub confirmed_by: Option<String>,
    pub chain_ids: Vec<FeatureRef>,
}
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct FeatureRef {
    pub chain_id: String,
    pub name: Option<String>,
    pub belong: String,
}
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Feature {
    pub unit_ids: Vec<String>,
    pub id: String,
    pub project_id: String,
    pub label: String,
    pub anchor_unit_id: String,
    pub source_chain_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct SourceChain {
    pub id: String,
    pub layers: Vec<SourceLayer>,
}
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct SourceLayer {
    pub unit_id: String,
    pub method: Option<UnitMethod>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Workbench {
    pub revision: String,
    pub projects: Vec<BoardProject>,
    pub modules: Vec<BoardModule>,
    pub edges: Vec<BoardEdge>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BoardProject {
    pub id: String,
    pub name: String,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardModule {
    #[serde(default)]
    pub progress: Value,
    #[serde(default)]
    pub mounted_specs: Vec<Value>,
    pub id: String,
    pub name: String,
    pub project_id: String,
    pub features: Vec<BoardFeature>,
    pub entries: usize,
    pub exits: usize,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BoardFeature {
    pub id: String,
    pub name: String,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BoardEdge {
    pub from: String,
    pub to: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiDesignSummary {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub source_type: String,
    pub project_id: Option<String>,
    pub target_unit_id: Option<String>,
    pub target_unit_name: Option<String>,
    pub external_url: Option<String>,
    pub status: String,
    pub current_revision: i64,
    pub spec_id: Option<String>,
    pub description: String,
    pub open_pin_count: i64,
    pub total_pin_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiDesignRevision {
    pub version: i64,
    pub source_type: String,
    pub html: String,
    pub image_data_url: String,
    pub external_url: String,
    pub note: String,
    pub created_by: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiDesignRevisionSummary {
    pub version: i64,
    pub source_type: String,
    pub note: String,
    pub created_by: String,
    pub created_at: String,
    pub has_html: bool,
    pub has_image: bool,
    pub has_external_url: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiDesignPin {
    pub id: String,
    pub design_id: String,
    pub revision: i64,
    pub x: f64,
    pub y: f64,
    pub selector: String,
    pub comment: String,
    pub resolved: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiDesignDetail {
    pub design: UiDesignSummary,
    pub current: Option<UiDesignRevision>,
    pub revisions: Vec<UiDesignRevisionSummary>,
    pub pins: Vec<UiDesignPin>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiDesignListResponse {
    pub designs: Vec<UiDesignSummary>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiApiMockRule {
    pub method: String,
    pub url_pattern: String,
    pub status: u16,
    pub body: Value,
    pub delay_ms: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiProjectMockConfig {
    pub project_id: String,
    pub route_params: Value,
    pub route_query: Value,
    pub store_patch: Value,
    pub api_mocks: Vec<UiApiMockRule>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiComponentPreset {
    pub id: String,
    pub project_id: String,
    pub file: String,
    pub name: String,
    pub props: Value,
    pub route_params: Value,
    pub route_query: Value,
    pub store_patch: Value,
    pub api_mocks: Vec<UiApiMockRule>,
    pub viewport_width: Option<u32>,
    pub viewport_height: Option<u32>,
    pub is_default: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiComponentPresetListResponse {
    pub presets: Vec<UiComponentPreset>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiSnapshotItem {
    pub id: String,
    pub kind: String,
    pub selector: String,
    pub tag: String,
    pub source_hint: String,
    pub x: f64,
    pub y: f64,
    pub comment: String,
    pub before_text: Option<String>,
    pub after_text: Option<String>,
    pub style_before: Option<Value>,
    pub style_after: Option<Value>,
    pub computed_box: Option<Value>,
    pub selected: bool,
    pub applied: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiSnapshot {
    pub id: String,
    pub project_id: String,
    pub file: String,
    pub component_name: String,
    pub title: String,
    pub preset_id: Option<String>,
    pub preset_name: Option<String>,
    pub viewport: String,
    pub items: Vec<UiSnapshotItem>,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiSnapshotListResponse {
    pub snapshots: Vec<UiSnapshot>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectFileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectFilesResponse {
    pub project_id: String,
    pub dir: String,
    pub entries: Vec<ProjectFileEntry>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectFileContent {
    pub project_id: String,
    pub path: String,
    pub name: String,
    pub language: String,
    pub size: u64,
    pub lines: usize,
    pub truncated: bool,
    pub binary: bool,
    pub content: String,
}

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UiDesignKind {
    #[default]
    Page,
    Component,
}

impl UiDesignKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Component => "component",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "component" => Self::Component,
            _ => Self::Page,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UiSourceType {
    #[default]
    Prototype,
    ExternalLink,
    Image,
}

impl UiSourceType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prototype => "prototype",
            Self::ExternalLink => "external_link",
            Self::Image => "image",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "external_link" | "external" | "link" | "figma" | "modao" => Self::ExternalLink,
            "image" | "screenshot" => Self::Image,
            _ => Self::Prototype,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UiDesignStatus {
    #[default]
    Draft,
    Approved,
    Synced,
}

impl UiDesignStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Approved => "approved",
            Self::Synced => "synced",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "approved" => Self::Approved,
            "synced" => Self::Synced,
            _ => Self::Draft,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiDesignSummary {
    pub id: String,
    pub title: String,
    pub kind: UiDesignKind,
    pub source_type: UiSourceType,
    pub project_id: Option<String>,
    pub target_unit_id: Option<String>,
    pub target_unit_name: Option<String>,
    pub external_url: Option<String>,
    pub status: UiDesignStatus,
    pub current_revision: i64,
    pub spec_id: Option<String>,
    pub description: String,
    pub open_pin_count: i64,
    pub total_pin_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiDesignRevision {
    pub version: i64,
    pub source_type: UiSourceType,
    pub html: String,
    pub image_data_url: String,
    pub external_url: String,
    pub note: String,
    pub created_by: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiDesignDetail {
    pub design: UiDesignSummary,
    pub current: Option<UiDesignRevision>,
    pub revisions: Vec<UiDesignRevisionSummary>,
    pub pins: Vec<UiDesignPin>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiDesignRevisionSummary {
    pub version: i64,
    pub source_type: UiSourceType,
    pub note: String,
    pub created_by: String,
    pub created_at: String,
    pub has_html: bool,
    pub has_image: bool,
    pub has_external_url: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateUiDesignInput {
    pub id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub kind: UiDesignKind,
    #[serde(default)]
    pub source_type: UiSourceType,
    pub project_id: Option<String>,
    pub target_unit_id: Option<String>,
    pub target_unit_name: Option<String>,
    pub external_url: Option<String>,
    pub spec_id: Option<String>,
    #[serde(default)]
    pub description: String,
    pub initial_html: Option<String>,
    pub initial_image_data_url: Option<String>,
    pub initial_note: Option<String>,
    pub created_by: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateUiDesignInput {
    pub title: Option<String>,
    pub kind: Option<UiDesignKind>,
    pub source_type: Option<UiSourceType>,
    pub project_id: Option<Option<String>>,
    pub target_unit_id: Option<Option<String>>,
    pub target_unit_name: Option<Option<String>>,
    pub external_url: Option<Option<String>>,
    pub status: Option<UiDesignStatus>,
    pub spec_id: Option<Option<String>>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveUiRevisionInput {
    pub source_type: Option<UiSourceType>,
    #[serde(default)]
    pub html: String,
    #[serde(default)]
    pub image_data_url: String,
    #[serde(default)]
    pub external_url: String,
    #[serde(default)]
    pub note: String,
    pub created_by: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateUiPinInput {
    pub revision: Option<i64>,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub selector: String,
    pub comment: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateUiPinInput {
    pub comment: Option<String>,
    pub resolved: Option<bool>,
}

// ── Scenario Presets & Project Shared Mock ─────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiApiMockRule {
    #[serde(default = "default_mock_method")]
    pub method: String,
    pub url_pattern: String,
    #[serde(default = "default_mock_status")]
    pub status: u16,
    #[serde(default)]
    pub body: serde_json::Value,
    #[serde(default)]
    pub delay_ms: u32,
}

fn default_mock_method() -> String {
    "ALL".to_string()
}

fn default_mock_status() -> u16 {
    200
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiProjectMockConfig {
    pub project_id: String,
    #[serde(default)]
    pub route_params: serde_json::Value,
    #[serde(default)]
    pub route_query: serde_json::Value,
    #[serde(default)]
    pub store_patch: serde_json::Value,
    #[serde(default)]
    pub api_mocks: Vec<UiApiMockRule>,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveProjectMockInput {
    pub project_id: String,
    #[serde(default)]
    pub route_params: serde_json::Value,
    #[serde(default)]
    pub route_query: serde_json::Value,
    #[serde(default)]
    pub store_patch: serde_json::Value,
    #[serde(default)]
    pub api_mocks: Vec<UiApiMockRule>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiComponentPreset {
    pub id: String,
    pub project_id: String,
    pub file: String,
    pub name: String,
    #[serde(default)]
    pub props: serde_json::Value,
    #[serde(default)]
    pub route_params: serde_json::Value,
    #[serde(default)]
    pub route_query: serde_json::Value,
    #[serde(default)]
    pub store_patch: serde_json::Value,
    #[serde(default)]
    pub api_mocks: Vec<UiApiMockRule>,
    pub viewport_width: Option<u32>,
    pub viewport_height: Option<u32>,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveComponentPresetInput {
    pub id: Option<String>,
    pub project_id: String,
    pub file: String,
    pub name: String,
    #[serde(default)]
    pub props: serde_json::Value,
    #[serde(default)]
    pub route_params: serde_json::Value,
    #[serde(default)]
    pub route_query: serde_json::Value,
    #[serde(default)]
    pub store_patch: serde_json::Value,
    #[serde(default)]
    pub api_mocks: Vec<UiApiMockRule>,
    pub viewport_width: Option<u32>,
    pub viewport_height: Option<u32>,
    #[serde(default)]
    pub is_default: bool,
}

// ── Design Change Snapshots (Inspect + Pin + Live Text/Style Override) ─────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSnapshotItem {
    pub id: String,
    /// `"pin"` | `"text_edit"` | `"style_edit"` | `"inspect"`
    #[serde(default = "default_item_kind")]
    pub kind: String,
    #[serde(default)]
    pub selector: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub source_hint: String,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub before_text: Option<String>,
    #[serde(default)]
    pub after_text: Option<String>,
    #[serde(default)]
    pub style_before: Option<serde_json::Value>,
    #[serde(default)]
    pub style_after: Option<serde_json::Value>,
    #[serde(default)]
    pub computed_box: Option<serde_json::Value>,
    #[serde(default = "default_true")]
    pub selected: bool,
    #[serde(default)]
    pub applied: bool,
}

fn default_item_kind() -> String {
    "pin".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSnapshot {
    pub id: String,
    pub project_id: String,
    pub file: String,
    pub component_name: String,
    pub title: String,
    pub preset_id: Option<String>,
    pub preset_name: Option<String>,
    #[serde(default = "default_viewport")]
    pub viewport: String,
    #[serde(default)]
    pub items: Vec<UiSnapshotItem>,
    /// `"draft"` | `"submitted"` | `"applied"`
    #[serde(default = "default_snapshot_status")]
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

fn default_viewport() -> String {
    "desktop".to_string()
}

fn default_snapshot_status() -> String {
    "draft".to_string()
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveUiSnapshotInput {
    pub id: Option<String>,
    pub project_id: String,
    pub file: String,
    #[serde(default)]
    pub component_name: String,
    pub title: String,
    pub preset_id: Option<String>,
    pub preset_name: Option<String>,
    pub viewport: Option<String>,
    #[serde(default)]
    pub items: Vec<UiSnapshotItem>,
    pub status: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateUiSnapshotInput {
    pub title: Option<String>,
    pub items: Option<Vec<UiSnapshotItem>>,
    pub status: Option<String>,
}

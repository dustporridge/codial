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

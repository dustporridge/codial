use super::*;
use std::collections::BTreeMap;

pub const CLASSIFY_SCHEMA_VERSION: &str = "unit-classify-v1";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AttributeFact {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FieldFact {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<AttributeFact>,
}

impl From<Parameter> for FieldFact {
    fn from(p: Parameter) -> Self {
        Self {
            name: p.name,
            ty: p.ty,
            visibility: None,
            modifiers: Vec::new(),
            attributes: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyIdentity {
    pub id: String,
    pub project_id: String,
    pub language: String,
    pub file: String,
    pub fqn: String,
    pub symbol: String,
    pub declaration_kind: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyMethod {
    pub name: String,
    pub visibility: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<AttributeFact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<Parameter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returns: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branches: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyStats {
    pub field_count: usize,
    pub method_count: usize,
    pub public_method_ratio: f32,
    pub avg_method_lines: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyEntryPoint {
    pub kind: String,
    pub operation: String,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyExitPoint {
    pub kind: String,
    pub operation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyFacts {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<AttributeFact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub super_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub imports: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldFact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub methods: Vec<ClassifyMethod>,
    pub stats: ClassifyStats,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entry_points: Vec<ClassifyEntryPoint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exit_points: Vec<ClassifyExitPoint>,
}

/// Pure topological neighborhood context without rule-derived hop distances.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyGraphContext {
    pub in_degree: usize,
    pub out_degree: usize,
    pub type_ref_count: usize,
    pub caller_packages: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub caller_samples: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub callee_samples: Vec<String>,
}

/// Leak-free standard feature payload X shared by offline evaluation/training and online inference.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UnitClassifyInput {
    pub schema_version: String,
    pub identity: ClassifyIdentity,
    pub facts: ClassifyFacts,
    pub graph_context: ClassifyGraphContext,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClassifyLabel {
    Entry,
    Function,
    Foundation,
    Data,
    Support,
}

impl ClassifyLabel {
    pub const ALL: [Self; 5] = [
        Self::Entry,
        Self::Function,
        Self::Foundation,
        Self::Data,
        Self::Support,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Entry => "entry",
            Self::Function => "function",
            Self::Foundation => "foundation",
            Self::Data => "data",
            Self::Support => "support",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "entry" => Some(Self::Entry),
            "function" => Some(Self::Function),
            "foundation" => Some(Self::Foundation),
            "data" => Some(Self::Data),
            "support" => Some(Self::Support),
            _ => None,
        }
    }

    pub fn from_role(role: Role) -> Option<Self> {
        match role {
            Role::Component {
                layer: Layer::Entry,
            } => Some(Self::Entry),
            Role::Component {
                layer: Layer::Function,
            } => Some(Self::Function),
            Role::Component {
                layer: Layer::Foundation,
            } => Some(Self::Foundation),
            Role::Data => Some(Self::Data),
            Role::Support => Some(Self::Support),
            Role::Unclassified => None,
        }
    }

    pub fn to_role(self) -> Role {
        match self {
            Self::Entry => Role::Component {
                layer: Layer::Entry,
            },
            Self::Function => Role::Component {
                layer: Layer::Function,
            },
            Self::Foundation => Role::Component {
                layer: Layer::Foundation,
            },
            Self::Data => Role::Data,
            Self::Support => Role::Support,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClassifySampleMeta {
    pub label_source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_role: Option<String>,
    pub rule_source: String,
    pub rule_confidence: f32,
}

/// One JSONL record exported for offline zero-shot evaluation, calibration, or fine-tuning.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClassifySample {
    pub input: UnitClassifyInput,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<ClassifyLabel>,
    pub meta: ClassifySampleMeta,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelPrediction {
    pub role: ClassifyLabel,
    pub confidence: f32,
    pub margin: f32,
    pub probs: BTreeMap<String, f32>,
}

impl ModelPrediction {
    pub fn from_probs(probs: BTreeMap<String, f32>) -> Option<Self> {
        let mut ranked: Vec<(ClassifyLabel, f32)> = probs
            .iter()
            .filter_map(|(k, &v)| Some((ClassifyLabel::parse(k)?, v)))
            .collect();
        if ranked.is_empty() {
            return None;
        }
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        let (role, top1) = ranked[0];
        let top2 = ranked.get(1).map(|x| x.1).unwrap_or(0.0);
        Some(Self {
            role,
            confidence: top1,
            margin: (top1 - top2).max(0.0),
            probs,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AuditConflictRecord {
    pub unit_id: String,
    pub rule_role: Option<ClassifyLabel>,
    pub rule_confidence: f32,
    pub model_role: ClassifyLabel,
    pub model_confidence: f32,
    pub model_probs: BTreeMap<String, f32>,
    pub audit_reason: String,
}

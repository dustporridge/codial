//! Decoupled L1-L4 classification hierarchy and aggregate roots.
//!
//! Design principles:
//! 1. Horizontal decoupling: static facts, resolve state, classification decisions,
//!    and graph relations are modeled as independent structures linked by typed IDs.
//! 2. Vertical decoupling: upper layers only reference lower layers by ID without
//!    copying lower-layer payloads.
//! 3. Unified provenance: Rule / ExpertModel / Agent / Human share one decision model.

use crate::{
    analysis::{
        AttributeFact, ClassifyLabel, CodeUnit, Entry, ExitPoint, FieldFact, LineSpan, Link,
        Method, MethodEdge, ModelPrediction, Role, Route, Signals, UnitClassifyInput,
    },
    workspace::ProjectId,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt};

macro_rules! define_id {
    ($name:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_owned())
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

// ---------------------------------------------------------------------------
// L0: Strong Typed IDs
// ---------------------------------------------------------------------------

define_id!(UnitId);
define_id!(MethodId);
define_id!(EntryId);
define_id!(ExitId);
define_id!(FeatureId);
define_id!(ModuleId);
define_id!(DomainId);

// ---------------------------------------------------------------------------
// Unified Decision & Provenance Model
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DecisionSource {
    Rule {
        rule_id: String,
    },
    ExpertModel {
        model: String,
        version: String,
    },
    Agent {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
    },
    Human,
}

impl DecisionSource {
    /// Precedence rank: Human (3) > Agent (2) >= ExpertModel (2) > Rule (1).
    pub fn rank(&self) -> u8 {
        match self {
            Self::Rule { .. } => 1,
            Self::ExpertModel { .. } | Self::Agent { .. } => 2,
            Self::Human => 3,
        }
    }

    pub fn can_replace(&self, existing: &Self) -> bool {
        self.rank() >= existing.rank()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EvidenceRef {
    pub kind: String,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionRecord<T> {
    pub value: T,
    pub source: DecisionSource,
    pub confidence: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probs: Option<BTreeMap<String, f32>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<EvidenceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_at: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
}

// ---------------------------------------------------------------------------
// L1: Decoupled CodeUnit Sub-Structures & Symbol Graph
// ---------------------------------------------------------------------------

/// L1-A: Pure static identity of a code unit.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitIdentity {
    pub id: UnitId,
    pub project_id: ProjectId,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub language: String,
    pub stack: String,
    pub file: String,
    pub fqn: String,
    pub symbol: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub declaration_kind: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<LineSpan>,
}

/// L1-B: Static structural facts owned by the declaration.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitFacts {
    pub unit_id: UnitId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<AttributeFact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldFact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub methods: Vec<Method>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<Route>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exit_points: Vec<ExitPoint>,
}

/// L1-C: Classification judgment decoupled from static facts.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitClassification {
    pub unit_id: UnitId,
    pub role: Role,
    pub kind: String,
    pub rule_source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probs: Option<BTreeMap<String, f32>>,
}

/// L1-D: Parser/linker intermediate state (isolated from expert model & upper layers).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitResolveState {
    pub unit_id: UnitId,
    pub source_hash: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub referenced_symbols: Vec<String>,
    pub signals: Signals,
}

/// Decomposed view of a `CodeUnit` split by lifecycle and writer.
#[derive(Clone, Debug)]
pub struct UnitParts {
    pub identity: UnitIdentity,
    pub facts: UnitFacts,
    pub classification: UnitClassification,
    pub resolve_state: UnitResolveState,
}

impl CodeUnit {
    /// Decomposes a flat `CodeUnit` record into 4 decoupled L1 sub-structures linked by `UnitId`.
    pub fn decompose(&self) -> UnitParts {
        let unit_id = UnitId::from(self.id.as_str());
        UnitParts {
            identity: UnitIdentity {
                id: unit_id.clone(),
                project_id: self.project_id.clone(),
                language: self.language.clone(),
                stack: self.stack.clone(),
                file: self.file.clone(),
                fqn: self.fqn.clone(),
                symbol: self.symbol.clone(),
                declaration_kind: self.declaration_kind.clone(),
                modifiers: self.modifiers.clone(),
                doc: self.doc.clone(),
                span: self.span.clone(),
            },
            facts: UnitFacts {
                unit_id: unit_id.clone(),
                attributes: self.attributes.clone(),
                fields: self.fields.clone(),
                methods: self.methods.clone(),
                routes: self.routes.clone(),
                exit_points: self.exit_points.clone(),
            },
            classification: UnitClassification {
                unit_id: unit_id.clone(),
                role: self.role,
                kind: self.kind.clone(),
                rule_source: self.role_source().to_owned(),
                confidence: None,
                probs: None,
            },
            resolve_state: UnitResolveState {
                unit_id,
                source_hash: self.source_hash.clone(),
                referenced_symbols: self.referenced_symbols.clone(),
                signals: self.signals.clone(),
            },
        }
    }
}

/// Independent L1 symbol graph (entries, exits, unit links, method edges).
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolGraph {
    pub entries: Vec<Entry>,
    pub exits: Vec<ExitPoint>,
    pub unit_links: Vec<Link>,
    pub method_edges: Vec<MethodEdge>,
}

// ---------------------------------------------------------------------------
// External Expert-Model Plugin Contract (Sidecar / HTTP / Local)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifierPluginMeta {
    pub name: String,
    pub model: String,
    pub version: String,
    pub schema_version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyBatchRequest {
    pub schema_version: String,
    pub items: Vec<UnitClassifyInput>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyPredictionItem {
    pub unit_id: UnitId,
    pub prediction: ModelPrediction,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyBatchResponse {
    pub model: String,
    pub version: String,
    pub predictions: Vec<ClassifyPredictionItem>,
}

impl ClassifyPredictionItem {
    pub fn to_decision_record(
        &self,
        model: &str,
        version: &str,
        input_fingerprint: Option<String>,
        decided_at: Option<String>,
    ) -> DecisionRecord<ClassifyLabel> {
        DecisionRecord {
            value: self.prediction.role,
            source: DecisionSource::ExpertModel {
                model: model.to_owned(),
                version: version.to_owned(),
            },
            confidence: self.prediction.confidence,
            probs: Some(self.prediction.probs.clone()),
            evidence: Vec::new(),
            input_fingerprint,
            decided_at,
            stale: false,
        }
    }
}

// ---------------------------------------------------------------------------
// L2: Feature Chain Aggregate (Functional Chains)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MethodRole {
    Core,
    Helper,
    Related,
    Review,
}

impl MethodRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Helper => "helper",
            Self::Related => "related",
            Self::Review => "review",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "core" => Some(Self::Core),
            "helper" => Some(Self::Helper),
            "related" => Some(Self::Related),
            "review" => Some(Self::Review),
            _ => None,
        }
    }
}

/// L2 Aggregate Root: a business feature anchored on a function/entry method.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureChain {
    pub id: FeatureId,
    pub project_id: ProjectId,
    pub anchor_unit_id: UnitId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_method_id: Option<MethodId>,
    pub label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entry_ids: Vec<EntryId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unit_ids: Vec<UnitId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub method_ids: Vec<MethodId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub direct_exit_ids: Vec<ExitId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub called_feature_ids: Vec<FeatureId>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub method_roles: BTreeMap<MethodId, MethodRole>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContractStatus {
    Matched,
    Candidate,
    Ambiguous,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossProjectContract {
    pub id: String,
    pub from_project: ProjectId,
    pub from_feature: FeatureId,
    pub exit_id: ExitId,
    pub to_project: ProjectId,
    pub to_feature: FeatureId,
    pub entry_id: EntryId,
    pub protocol: String,
    pub label: String,
    pub status: ContractStatus,
}

// ---------------------------------------------------------------------------
// L3: Single-Project Business Module Aggregate
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModuleFeatureRef {
    pub chain_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

/// L3 Aggregate Root: a business module owned by a single project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BusinessModule {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub rationale: String,
    pub chain_ids: Vec<ModuleFeatureRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<EvidenceRef>,
}

// ---------------------------------------------------------------------------
// L4: Cross-Project Business Domain Aggregate & Workbench Read Projection
// ---------------------------------------------------------------------------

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
}

/// L4 Aggregate Root: a cross-project business domain referencing L3 modules.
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

/// Pure read-only workbench canvas projection derived from L2 + L3 + L4.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchGraph {
    pub version: u32,
    pub projects: Vec<WorkbenchProjectLane>,
    pub modules: Vec<WorkbenchModuleCard>,
    pub edges: Vec<WorkbenchEdge>,
}

// ---------------------------------------------------------------------------
// 4-Tier Bidirectional Lineage (Unit <-> Feature <-> Module <-> Domain)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineageFeatureRef {
    pub id: String,
    pub project_id: String,
    pub label: String,
    pub role: String, // "anchor" | "core" | "support" | "data"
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
    pub role: String, // "core" | "support"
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::Layer;

    #[test]
    fn decision_source_precedence_protects_human_overrides() {
        let rule = DecisionSource::Rule {
            rule_id: "spring.service".into(),
        };
        let model = DecisionSource::ExpertModel {
            model: "pplx-decider-flash".into(),
            version: "v1".into(),
        };
        let agent = DecisionSource::Agent { session_id: None };
        let human = DecisionSource::Human;

        assert!(model.can_replace(&rule));
        assert!(agent.can_replace(&model));
        assert!(model.can_replace(&agent));
        assert!(!model.can_replace(&human));
        assert!(!agent.can_replace(&human));
        assert!(human.can_replace(&model));
    }

    #[test]
    fn typed_ids_serialize_transparently() {
        let uid = UnitId::from("backend:OrderService");
        assert_eq!(serde_json::to_string(&uid).unwrap(), "\"backend:OrderService\"");
        assert_eq!(MethodRole::parse("core"), Some(MethodRole::Core));
        assert_eq!(
            ClassifyLabel::from_role(Role::Component {
                layer: Layer::Function
            }),
            Some(ClassifyLabel::Function)
        );
    }
}

use codial_foundation::{NodeRef, Revision, SpecId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeDoc {
    pub node: NodeRef,
    pub node_key: String,
    pub content: String,
    pub content_digest: String,
    pub fact_digest: String,
    pub revision: Revision,
    pub invalid_ref: bool,
    pub mirror_pending: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProposalStatus {
    Pending,
    Adopted,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeProposal {
    pub id: String,
    pub node: NodeRef,
    pub node_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_spec_id: Option<SpecId>,
    pub base_revision: Revision,
    pub base_fact_digest: String,
    pub proposed_content: String,
    pub rationale: String,
    pub status: ProposalStatus,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct CreateProposalInput {
    pub node: NodeRef,
    pub source_spec_id: Option<SpecId>,
    pub base_fact_digest: String,
    pub proposed_content: String,
    pub rationale: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeMirrorDrift {
    pub node_key: String,
    pub db_content: String,
    pub disk_content: String,
}

pub fn text_digest(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

pub fn mirror_filename(node_key: &str) -> String {
    let safe: String = node_key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{safe}.md")
}

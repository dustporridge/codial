use crate::WorkspaceServices;
use codial_foundation::{Result, Revision, SpecId};
use codial_knowledge::{CreateProposalInput, KnowledgeProposal};
use codial_spec::{Actor, SpecRecord};

#[derive(Debug)]
pub struct AcceptanceOutcome {
    pub spec: SpecRecord,
    pub proposals: Vec<KnowledgeProposal>,
}

/// Human-only Spec acceptance that generates per-node Knowledge proposals for all valid bound nodes.
/// Rejecting any proposal later never revokes the accepted Spec.
pub fn accept_spec_and_propose_knowledge(
    svcs: &WorkspaceServices,
    spec_id: &SpecId,
    expected_revision: Revision,
    actor: Actor,
    fact_digest: &str,
) -> Result<AcceptanceOutcome> {
    let accepted = svcs.spec.accept(spec_id, expected_revision, actor)?;
    let mut proposals = Vec::new();
    for binding in &accepted.nodes {
        if binding.invalid {
            continue;
        }
        let existing = svcs
            .knowledge
            .get(&binding.node)?
            .map(|d| d.content)
            .unwrap_or_default();
        let next_content = if existing.is_empty() {
            format!(
                "# {}\n\n- Accepted Spec: {} ({})\n",
                binding.node.canonical_key(),
                accepted.title,
                accepted.id
            )
        } else {
            format!(
                "{existing}\n- Accepted Spec: {} ({})\n",
                accepted.title, accepted.id
            )
        };
        let prop = svcs.knowledge.create_proposal(CreateProposalInput {
            node: binding.node.clone(),
            source_spec_id: Some(accepted.id.clone()),
            base_fact_digest: fact_digest.to_owned(),
            proposed_content: next_content,
            rationale: format!("Spec {} accepted", accepted.id),
        })?;
        proposals.push(prop);
    }
    Ok(AcceptanceOutcome {
        spec: accepted,
        proposals,
    })
}

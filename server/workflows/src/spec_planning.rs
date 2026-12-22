use crate::WorkspaceServices;
use codial_foundation::{CodialError, NodeRef, Result};
use codial_spec::{canonical_task_example, CreateDraftInput, SpecRecord};

/// Validates that all bound nodes exist in the workspace/workbench before creating a Spec draft.
pub fn create_validated_draft(
    svcs: &WorkspaceServices,
    input: CreateDraftInput,
) -> Result<SpecRecord> {
    let projects = svcs.workspace.list_projects()?;
    let domains = svcs.workbench.list_domains()?;
    for node in &input.nodes {
        match node {
            NodeRef::Workspace => {}
            NodeRef::Project { project_id } => {
                if !projects.iter().any(|p| &p.id == project_id) {
                    return Err(CodialError::not_found(format!(
                        "关联的工程节点不存在：{project_id}"
                    )));
                }
            }
            NodeRef::Domain { domain_id } => {
                if !domains.iter().any(|d| d.id == domain_id.as_str()) {
                    return Err(CodialError::not_found(format!(
                        "关联的业务域节点不存在：{domain_id}"
                    )));
                }
            }
            NodeRef::Module { project_id, .. } => {
                if !projects.iter().any(|p| &p.id == project_id) {
                    return Err(CodialError::not_found(format!(
                        "关联模块所属工程不存在：{project_id}"
                    )));
                }
            }
        }
    }
    svcs.spec.create_draft(input)
}

pub fn build_spec_prompt(requirement_summary: &str) -> String {
    format!(
        "请根据以下需求生成规范的 Spec 需求文档与开发文档草稿（仅建稿，不直接改源码）：\n\
         需求：{requirement_summary}\n\
         任务行必须使用标准格式，例如：{}\n",
        canonical_task_example()
    )
}

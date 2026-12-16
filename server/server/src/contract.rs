use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use utoipa::{OpenApi, ToSchema};

pub const API_VERSION: u32 = 1;

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub ok: bool,
    pub root: String,
    pub runtime: String,
    pub preview: bool,
    pub read_only: bool,
    pub api_version: u32,
}

#[derive(Deserialize, ToSchema)]
pub struct AddProject {
    /// Analyze only the newly registered project before publishing the workspace.
    #[serde(default)]
    pub scan: bool,
    pub id: Option<String>,
    pub name: Option<String>,
    pub path: String,
    pub stacks: Option<Vec<String>>,
}

#[derive(Deserialize, ToSchema)]
pub struct RemoveProject {
    pub id: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceProject {
    pub id: String,
    pub name: Option<String>,
    pub path: String,
    pub absolute_path: String,
    pub exists: bool,
    pub stacks: Vec<String>,
}

pub fn describe() -> Value {
    use crate::http;
    #[derive(OpenApi)]
    #[openapi(
        paths(
            http::health,
            http::projects,
            http::add_project,
            http::remove_project,
            http::scan,
            http::detail,
            http::relations,
            http::project_units,
            http::events
        ),
        components(schemas(Health, AddProject, RemoveProject, WorkspaceProject))
    )]
    struct Api;
    let mut spec = json!(Api::openapi());
    spec["x-codial-api-version"] = json!(API_VERSION);
    // 同一查询处理器分派的集合路由，返回数据与历史工作区兼容。
    for key in [
        "drivers",
        "tbls/status",
        "connections/{id}/info",
        "databases/{id}/snapshot",
        "directories",
        "plan",
        "requirements",
        "view/tree",
        "fchains/{id}/units",
        "modules/{id}/fchains",
        "module-overview/{id}",
        "domain-view/{id}",
        "context/{id}",
        "profiles",
        "intent",
        "domains",
        "functional-chains",
        "exit-points",
        "contract-matches",
        "projects/{id}/profile",
        "search",
        "databases",
        "taxonomy",
        "graph",
        "drift",
        "classify/queue",
        "classify/explain",
        "annotations",
        "target-context",
        "activity",
        "workspace",
        "workspaces",
        "status",
        "units",
        "facts",
        "entries",
        "chains",
        "modules",
        "links",
        "tables",
    ] {
        let schema = match key {
            "drivers"
            | "tbls/status"
            | "connections/{id}/info"
            | "databases/{id}/snapshot"
            | "directories"
            | "plan"
            | "view/tree"
            | "modules/{id}/fchains"
            | "module-overview/{id}"
            | "domain-view/{id}"
            | "context/{id}"
            | "profiles"
            | "intent"
            | "domains"
            | "taxonomy"
            | "graph"
            | "workspace"
            | "status"
            | "facts"
            | "exit-points"
            | "contract-matches"
            | "projects/{id}/profile"
            | "classify/explain"
            | "target-context"
            | "activity" => {
                json!({"type":"object"})
            }
            _ => json!({"type":"array","items":{"type":"object"}}),
        };
        spec["paths"][format!("/api/{key}")] = json!({"get":{
            "operationId":key,"responses":{"200":{"description":"OK","content":{"application/json":{"schema":schema}}}}
        }});
        if key == "classify/queue" {
            spec["paths"]["/api/classify/queue"]["get"]["parameters"] = json!([
                {"name":"projectId","in":"query","schema":{"type":"string"}},
                {"name":"stack","in":"query","schema":{"type":"string"}},
                {"name":"reasonTag","in":"query","schema":{"type":"string","enum":["unclassified","stale-override","low-confidence","conflicted-methods"]}}
            ]);
        } else if key == "classify/explain" {
            spec["paths"]["/api/classify/explain"]["get"]["parameters"] = json!([
                {"name":"unitId","in":"query","required":true,"schema":{"type":"string"}}
            ]);
        } else if matches!(key, "exit-points" | "contract-matches") {
            spec["paths"][format!("/api/{key}")]["get"]["parameters"]=Value::Array(codial_application::query::BOUNDARY_FILTERS.iter().map(|k|
                json!({"name":k,"in":"query","schema":{"type":if matches!(*k,"offset"|"limit"){"integer"}else{"string"}}})
            ).collect());
        } else if key.contains("{id}") {
            spec["paths"][format!("/api/{key}")]["get"]["parameters"] =
                json!([{"name":"id","in":"path","required":true,"schema":{"type":"string"}}]);
        }
    }
    for (op, path) in [
        ("saveDatabase", "databases"),
        ("removeDatabase", "databases/remove"),
        ("snapshotDatabase", "databases/snapshot"),
        ("saveConnection", "connections/save"),
        ("testConnection", "connections/test"),
        ("initializeWorkspace", "workspace/init"),
        ("pickDirectory", "pick/directory"),
        ("pickFile", "pick/file"),
        ("createAnnotationDoc", "annotations/doc"),
        ("createAnnotationSkill", "annotations/skill"),
        ("proposePlan", "plan/propose"),
        ("applyPlan", "plan/apply"),
        ("saveProfiles", "profiles"),
        ("saveIntent", "intent"),
        ("proposeDomains", "domains"),
        ("applyDomains", "domains/apply"),
        ("classifyUnits", "classify/units"),
        ("revertClassification", "classify/revert"),
        ("upsertAnnotation", "annotations"),
        ("removeAnnotation", "annotations/remove"),
        ("revertActivity", "activity/revert"),
        ("switchWorkspace", "workspace"),
        ("createWorkspace", "workspaces"),
        ("createDefaultWorkspace", "workspaces/create"),
        ("renameWorkspace", "workspaces/update"),
        ("removeWorkspace", "workspaces/remove"),
        ("reorderWorkspaces", "workspaces/reorder"),
        ("renameCurrent", "workspace/rename"),
    ] {
        let output = if matches!(op, "saveDatabase" | "removeDatabase" | "reorderWorkspaces") {
            json!({"type":"array","items":{"type":"object"}})
        } else {
            json!({"type":"object"})
        };
        spec["paths"][format!("/api/{path}")]["post"] = json!({"operationId":op,
            "requestBody":{"required":true,"content":{"application/json":{"schema":{"type":"object"}}}},
            "responses":{"200":{"description":"OK","content":{"application/json":{"schema":output}}}}});
    }
    spec
}

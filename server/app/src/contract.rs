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
    /// With create=true, path is a single new directory name created under parentDir (or defaultProjectDir).
    #[serde(default)]
    pub create: bool,
    pub root: Option<String>,
    /// Optional parent directory when create=true. Defaults to remembered defaultProjectDir (`~/CodialProjects`).
    #[serde(default, rename = "parentDir")]
    pub parent_dir: Option<String>,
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

#[derive(Deserialize, ToSchema)]
pub struct DiscoverProjects {
    pub root: Option<String>,
    pub path: String,
}

#[derive(Deserialize, ToSchema)]
pub struct BatchProjectItem {
    pub path: String,
    pub id: Option<String>,
    pub name: Option<String>,
    pub stacks: Option<Vec<String>>,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize, ToSchema)]
pub struct BatchAddProjects {
    pub root: Option<String>,
    #[serde(default = "default_true")]
    pub scan: bool,
    pub projects: Vec<BatchProjectItem>,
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
        "module-plan-context",
        "workbench",
        "facts",
        "entries",
        "chains",
        "modules",
        "links",
        "tables",
    ] {
        let schema = match key {
            "classify/queue" => json!({
                "type":"object",
                "required":["items","total","offset","limit","nextOffset","nextCursor","reasonCounts","snapshot"],
                "properties":{
                    "items":{"type":"array","items":{"type":"object","additionalProperties":true}},
                    "total":{"type":"integer"},
                    "offset":{"type":"integer"},
                    "limit":{"type":"integer"},
                    "nextOffset":{"type":["integer","null"]},
                    "nextCursor":{"type":["string","null"]},
                    "reasonCounts":{"type":"object","additionalProperties":{"type":"integer"}},
                    "snapshot":{"type":["string","null"]}
                }
            }),
            "directories"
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
            | "module-plan-context"
            | "workbench"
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
                {"name":"reasonTag","in":"query","schema":{"type":"string","enum":codial_classifier::review::QUEUE_REASONS}},
                {"name":"mode","in":"query","schema":{"type":"string","enum":["review","all"]}},
                {"name":"limit","in":"query","schema":{"type":"integer","minimum":1,"maximum":50}},
                {"name":"offset","in":"query","schema":{"type":"integer","minimum":0}},
                {"name":"cursor","in":"query","schema":{"type":"string"}}
            ]);
        } else if key == "classify/explain" {
            spec["paths"]["/api/classify/explain"]["get"]["parameters"] = json!([
                {"name":"unitId","in":"query","required":true,"schema":{"type":"string"}}
            ]);
        } else if matches!(key, "exit-points" | "contract-matches") {
            spec["paths"][format!("/api/{key}")]["get"]["parameters"]=Value::Array(codial_classifier::query::BOUNDARY_FILTERS.iter().map(|k|
                json!({"name":k,"in":"query","schema":{"type":if matches!(*k,"offset"|"limit"){"integer"}else{"string"}}})
            ).collect());
        } else if key.contains("{id}") {
            spec["paths"][format!("/api/{key}")]["get"]["parameters"] =
                json!([{"name":"id","in":"path","required":true,"schema":{"type":"string"}}]);
        }
    }
    for (op, path) in [
        ("initializeWorkspace", "workspace/init"),
        ("pickDirectory", "pick/directory"),
        ("pickFile", "pick/file"),
        ("createAnnotationDoc", "annotations/doc"),
        ("createAnnotationSkill", "annotations/skill"),
        ("saveProfiles", "profiles"),
        ("saveIntent", "intent"),
        ("proposePlan", "plan/propose"),
        ("applyPlan", "plan/apply"),
        ("discardPlan", "plan/discard"),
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
        let output = if op == "reorderWorkspaces" {
            json!({"type":"array","items":{"type":"object"}})
        } else {
            json!({"type":"object"})
        };
        spec["paths"][format!("/api/{path}")]["post"] = json!({"operationId":op,
            "requestBody":{"required":true,"content":{"application/json":{"schema":{"type":"object"}}}},
            "responses":{"200":{"description":"OK","content":{"application/json":{"schema":output}}}}});
    }
    for (op, verb, path) in [
        ("checkAgentUpdates", "post", "updates"),
        ("acpCapabilities", "get", "capabilities"),
        ("saveAcpCapabilities", "put", "capabilities"),
        ("testAcpMcp", "post", "mcp/{name}/test"),
        ("startAcpSetup", "post", "agents/{id}/tasks"),
        ("acpSetupTasks", "get", "tasks"),
        ("cancelAcpSetup", "post", "tasks/{id}/cancel"),
        ("acpSetupEvents", "get", "tasks/events"),
        ("configureAcpSession", "post", "sessions/{id}/config"),
        ("acpAgents", "get", "agents"),
        ("acpDiscover", "get", "discover"),
        ("acpSessions", "get", "sessions"),
        ("createAcpSession", "post", "sessions"),
        ("closeAcpSession", "delete", "sessions/{id}"),
        ("acpSessionEvents", "get", "sessions/{id}/events"),
        ("acpPrompt", "post", "sessions/{id}/prompt"),
        ("cancelAcpPrompt", "post", "sessions/{id}/cancel"),
        ("acpPermission", "post", "sessions/{id}/permission"),
        ("saveAcpAgent", "put", "agents/{id}"),
        ("deleteAcpAgent", "delete", "agents/{id}"),
        ("setDefaultAcpAgent", "post", "agents/{id}/default"),
        ("testAcpAgent", "post", "agents/{id}/test"),
        ("setupAcpAgent", "post", "agents/{id}/setup"),
    ] {
        let content = if path.ends_with("/events") {
            json!({"text/event-stream":{"schema":{"type":"string"}}})
        } else {
            json!({"application/json":{"schema":{"type":"object","additionalProperties":true}}})
        };
        let mut operation =
            json!({"operationId":op,"responses":{"200":{"description":"OK","content":content}}});
        if let Some(name) = path
            .split('/')
            .find_map(|s| s.strip_prefix('{')?.strip_suffix('}'))
        {
            operation["parameters"] =
                json!([{"name":name,"in":"path","required":true,"schema":{"type":"string"}}]);
        }
        if matches!(verb, "put" | "post")
            && !matches!(
                op,
                "setDefaultAcpAgent" | "testAcpAgent" | "cancelAcpPrompt"
            )
        {
            operation["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"type":"object","additionalProperties":true}}}});
        }
        spec["paths"][format!("/api/acp/{path}")][verb] = operation;
    }
    spec
}

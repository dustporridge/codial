use super::workspace::ProjectId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    Entry,
    Function,
    Foundation,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "category", rename_all = "lowercase")]
pub enum Role {
    Component { layer: Layer },
    Support,
    Data,
    Unclassified,
}
impl Role {
    pub fn layer(self) -> Option<Layer> {
        if let Self::Component { layer } = self {
            Some(layer)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LineSpan {
    pub start_line: usize,
    pub end_line: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MethodSize {
    pub lines: usize,
    pub branches: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParseIssue {
    pub project_id: ProjectId,
    pub file: String,
    pub language: String,
    pub stage: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Method {
    pub name: String,
    /// Only overloaded methods need a signature to identify the declaration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub params: Vec<Parameter>,
    pub annotations: Vec<String>,
    pub calls: Vec<Call>,
    pub visibility: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub returns: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub helper: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requests: Vec<HttpRequest>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<TableRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<LineSpan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<MethodSize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub throws: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub literals: Vec<String>,
}
impl Method {
    pub fn key(&self) -> &str {
        self.key.as_deref().unwrap_or(&self.name)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Parameter {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Route {
    pub method: String,
    pub path: String,
    pub handler: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Call {
    /// Registration or callback context. Absent on ordinary calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    pub target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receiver: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(rename = "self")]
    pub local: bool,
    /// Empty strings represent arguments with unknown static types.
    #[serde(
        default,
        rename = "argumentTypes",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub argument_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(
        default,
        rename = "resolvedMethodId",
        skip_serializing_if = "Option::is_none"
    )]
    pub resolved_method_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Import {
    pub source: String,
    pub local: String,
    pub imported: String,
}

/// Local syntax only. The empty method name denotes module / setup scope.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct FrontendFacts {
    pub component: bool,
    pub outlet: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_export: Option<String>,
    pub contracts: Vec<String>,
    pub bound_children: Vec<String>,
    pub event_children: Vec<String>,
    pub requests: Vec<RequestSite>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub client_bases: std::collections::BTreeMap<String, String>,
    pub http_clients: Vec<String>,
    pub navigation: Vec<String>,
    pub store_actions: Vec<String>,
    pub writes: Vec<StoreWrite>,
    pub unresolved: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RequestSite {
    pub method: String,
    pub binding: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    pub endpoint: Option<HttpRequest>,
    #[serde(default)]
    pub line: usize,
    #[serde(default)]
    pub operation: String,
}

/// An observation inside a unit, independent of its primary classification.
/// A declaration (e.g. Feign) only represents a call when a chain reaches it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExitPoint {
    pub id: String,
    pub kind: ExitKind,
    pub method: Option<String>,
    pub operation: String,
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_target: Option<String>,
    pub via: String,
    pub file: String,
    pub line: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExitKind {
    Http,
    Table,
    Cache,
    Storage,
    Message,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoreWrite {
    pub binding: String,
    pub method: String,
}

/// Recomputed from the current render and call graphs, including on cache hits.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ComponentInfo {
    pub evidence: Vec<String>,
    pub owner_unit_ids: Vec<String>,
    pub page_unit_ids: Vec<String>,
    pub review: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RouterMount {
    pub parent: String,
    pub child: String,
    pub prefix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Signals {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub python: Option<PythonFacts>,
    /// Local development routing evidence, independent from classification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_port: Option<u16>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub proxy_ports: std::collections::BTreeMap<String, u16>,
    /// A cache hit must contain every declaration from the same parse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_unit_count: Option<usize>,
    /// Explicit Spring bean name from @Service/@Component/@Repository/@Qualifier("...").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bean_name: Option<String>,
    /// DI qualifier per field name from @Qualifier/@Resource(name=...) or constructor injection.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub field_qualifiers: std::collections::BTreeMap<String, String>,
    /// FastAPI router mounts (`app.include_router(child, prefix=...)`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub router_mounts: Vec<RouterMount>,
    /// File-local evidence retained for incremental cross-file route resolution.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub path_defaults: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub route_templates: Vec<Route>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub service_contracts: Vec<ServiceContract>,
    /// Methods calling a known repository whose inherited operation has no local declaration.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub foundation_calls: std::collections::BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frontend: Option<FrontendFacts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<ComponentInfo>,
    pub annotations: Vec<String>,
    pub super_types: Vec<String>,
    /// Generic entity type arguments on repository supertypes (e.g. `BaseMapper<OrderEntity>`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entity_types: Vec<String>,
    #[serde(
        default,
        rename = "importBindings",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub imports: Vec<Import>,
    /// `export * from` (local = "*") and `export { imported as local } from`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reexports: Vec<Import>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rendered: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setup_calls: Vec<Call>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub interface: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub function_method: Option<String>,
}

/// Explicit implements relationship. Maps implementation keys to declaration keys.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceContract {
    pub unit_id: String,
    pub methods: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeUnit {
    pub id: String,
    pub project_id: ProjectId,
    pub stack: String,
    pub file: String,
    pub fqn: String,
    pub symbol: String,
    pub role: Role,
    pub kind: String,
    pub belong: String,
    pub methods: Vec<Method>,
    pub fields: Vec<Parameter>,
    pub signals: Signals,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exit_points: Vec<ExitPoint>,
    pub source_hash: String,
    pub referenced_symbols: Vec<String>,
    pub requests: Vec<HttpRequest>,
    pub tables: Vec<TableRef>,
    pub routes: Vec<Route>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<LineSpan>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TableRef {
    pub key: String,
    pub via: String,
    pub belong: String,
}

impl CodeUnit {
    pub fn role_source(&self) -> &'static str {
        if self.signals.function_method.is_some() || self.signals.component.is_some() {
            return "graph";
        }
        if self.role == Role::Unclassified {
            return "guess";
        }
        if matches!(self.kind.as_str(), "route-view" | "bootstrap" | "guard")
            || !self.routes.is_empty()
            || !self.tables.is_empty()
            || !self.requests.is_empty()
            || self.signals.annotations.iter().any(|s| {
                matches!(
                    s.as_str(),
                    "Entity"
                        | "TableName"
                        | "RestController"
                        | "Mapper"
                        | "Repository"
                        | "FeignClient"
                )
            })
        {
            return "fact";
        }
        if self
            .signals
            .annotations
            .iter()
            .any(|s| matches!(s.as_str(), "Service" | "Component"))
        {
            return "framework-hint";
        }
        "structure"
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Link {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub via: String,
    pub confidence: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub project_id: ProjectId,
    pub stack: String,
    pub kind: String,
    pub owner_unit_id: String,
    pub label: String,
    #[serde(flatten)]
    pub route: Route,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainNode {
    pub unit_id: String,
    pub layer: Layer,
    pub file: String,
    pub label: String,
    pub next: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<MethodRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_methods: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MethodRef {
    pub id: String,
    pub unit_id: String,
    pub name: String,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MethodEdge {
    #[serde(
        default,
        rename = "declaredContractId",
        skip_serializing_if = "Option::is_none"
    )]
    pub declared_contract_id: Option<String>,
    pub from: String,
    pub to: String,
    pub via: String,
    pub confidence: f64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chain {
    /// Event-specific possible exits, independent of the page-wide summary.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trigger_paths: Vec<TriggerPath>,
    pub id: String,
    pub project_id: ProjectId,
    pub entry_id: String,
    pub stack: String,
    pub label: String,
    pub method: String,
    pub path: String,
    pub trigger: Entry,
    pub layers: Vec<ChainNode>,
    #[serde(default)]
    pub exit_point_ids: Vec<String>,
    /// Methods on actual upstream call paths, indexed by exit ID.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub exit_sources: std::collections::BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub support_unit_ids: Vec<String>,
    pub method_edges: Vec<MethodEdge>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_method: Option<MethodRef>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Analysis {
    pub units: Vec<CodeUnit>,
    pub entries: Vec<Entry>,
    pub chains: Vec<Chain>,
    pub links: Vec<Link>,
    pub method_edges: Vec<MethodEdge>,
    pub reused: usize,
    #[serde(default, rename = "parseIssues", skip_serializing_if = "Vec::is_empty")]
    pub parse_issues: Vec<ParseIssue>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn role_shape_is_stable() {
        let json = serde_json::to_value(Role::Component {
            layer: Layer::Function,
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"category":"component","layer":"function"})
        );
        assert!(serde_json::from_str::<Role>(r#"{"category":"component"}"#).is_err());
        assert_eq!(Role::Data.layer(), None);
    }
}

/// A producer in this file's import scope. Site indexes the consumer's calls.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PythonBinding {
    pub method: String,
    pub site: Option<usize>,
    pub factory: String,
    pub kind: String,
}

/// File-local observations only. Cross-file bindings are recomputed on every scan.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PythonFacts {
    pub bindings: Vec<PythonBinding>,
    pub generators: Vec<String>,
    pub asynchronous: Vec<String>,
    pub abstract_methods: Vec<String>,
    pub test_evidence: bool,
    pub simple_accessors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script_line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_evidence: Option<String>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub registry_writes: std::collections::BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub registrations: Vec<String>,
    pub table: Option<String>,
    pub resources: Vec<PythonResource>,
    pub namespace_only: bool,
    pub data_declaration: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PythonResource {
    pub method: String,
    pub line: usize,
    pub operation: String,
    pub binding: String,
    pub factory_line: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerPath {
    pub unit_id: String,
    pub trigger: String,
    pub line: Option<usize>,
    pub handler_id: String,
    pub exit_point_ids: Vec<String>,
}

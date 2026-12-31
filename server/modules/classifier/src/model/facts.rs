use super::*;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MethodOrigin {
    Declared,
    Inherited,
    FrameworkGenerated,
    CompilerGenerated,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Method {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<MethodOrigin>,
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

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Parameter {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Route {
    #[serde(rename = "rawPath", default, skip_serializing_if = "Option::is_none")]
    pub raw_path: Option<String>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceScope {
    Test,
    Generated,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Signals {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<SourceScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_fqn: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub contract: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub implementations: Vec<String>,
    /// Derived explanation only. Never enters source fingerprints or symbol resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classification: Option<ClassificationTrace>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<AttributeFact>,
    pub role: Role,
    pub kind: String,
    pub methods: Vec<Method>,
    pub fields: Vec<FieldFact>,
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
                        | "Aspect"
                        | "ConfigurationProperties"
                        | "Configuration"
                        | "ControllerAdvice"
                        | "RestControllerAdvice"
                )
            })
            || self.signals.super_types.iter().any(|s| {
                matches!(
                    s.as_str(),
                    "OncePerRequestFilter"
                        | "Filter"
                        | "HandlerInterceptor"
                        | "WebMvcConfigurer"
                        | "BaseTypeHandler"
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassificationTrace {
    pub matches: Vec<RuleMatch>,
    pub conflict: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleMatch {
    pub rule_id: String,
    pub version: u16,
    pub origin: String,
    pub role: Role,
    pub strength: u8,
    pub selected: bool,
    pub evidence: Vec<RuleEvidence>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuleEvidence {
    pub kind: String,
    pub id: String,
}

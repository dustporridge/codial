use serde::{Deserialize, Serialize};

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

use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! define_id {
    ($name:ident) => {
        #[derive(
            Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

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

define_id!(WorkspaceId);
define_id!(ProjectId);
define_id!(UnitId);
define_id!(MethodId);
define_id!(EntryId);
define_id!(ExitId);
define_id!(FeatureId);
define_id!(ModuleId);
define_id!(DomainId);
define_id!(SpecId);

/// Monotonic optimistic-concurrency version counter.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Revision(pub u64);

impl Revision {
    pub fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    pub fn value(self) -> u64 {
        self.0
    }
}

impl fmt::Display for Revision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Typed 4-tier node reference scoped within a workspace.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NodeRef {
    Workspace,
    Project {
        #[serde(rename = "projectId")]
        project_id: ProjectId,
    },
    Domain {
        #[serde(rename = "domainId")]
        domain_id: DomainId,
    },
    Module {
        #[serde(rename = "projectId")]
        project_id: ProjectId,
        #[serde(rename = "moduleId")]
        module_id: ModuleId,
    },
}

impl NodeRef {
    pub fn canonical_key(&self) -> String {
        match self {
            Self::Workspace => "workspace".to_owned(),
            Self::Project { project_id } => format!("project:{project_id}"),
            Self::Domain { domain_id } => format!("domain:{domain_id}"),
            Self::Module {
                project_id,
                module_id,
            } => format!("module:{project_id}:{module_id}"),
        }
    }
}

/// Wire-compatible 4-tier node scope shared by Spec and Knowledge modules.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Scope {
    Workspace,
    Project {
        project_id: String,
    },
    Domain {
        domain_id: String,
    },
    Module {
        project_id: String,
        module_id: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Target {
    pub scope: Scope,
    pub label: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_ids_and_node_refs_roundtrip() {
        let uid = UnitId::from("backend:OrderService");
        assert_eq!(
            serde_json::to_string(&uid).unwrap(),
            "\"backend:OrderService\""
        );

        let node = NodeRef::Module {
            project_id: ProjectId::from("backend"),
            module_id: ModuleId::from("order"),
        };
        assert_eq!(node.canonical_key(), "module:backend:order");
        let raw = serde_json::to_string(&node).unwrap();
        let back: NodeRef = serde_json::from_str(&raw).unwrap();
        assert_eq!(back, node);
    }
}

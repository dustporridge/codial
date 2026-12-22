use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    Entry,
    Function,
    Foundation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

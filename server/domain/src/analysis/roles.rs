use super::*;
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

use crate::domain::project_tree::TreeInterfaceRef;

/// Active interface navigation popover state shown in the project tree pane.
#[derive(Debug, Clone)]
pub struct InterfacePopoverState {
    pub owner_unit_id: String,
    pub interfaces: Vec<TreeInterfaceRef>,
    pub active_index: usize,
}

impl InterfacePopoverState {
    pub fn active(&self) -> Option<&TreeInterfaceRef> {
        self.interfaces.get(self.active_index)
    }
}

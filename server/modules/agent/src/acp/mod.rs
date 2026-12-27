//! ACP protocol & local subprocess runtime adapter implementing `crate::AgentRuntime`.
pub mod adapter;
pub mod client;
#[cfg(windows)]
pub mod process_tree;
pub mod protocol;
pub mod runtime;
pub mod tasks;

pub use adapter::{AcpCommandSpec, AcpRuntime};
pub use protocol::detect_slash_command;
pub use runtime::{AcpManager, SessionInfo};

pub use crate::managed::{
    acp_chats, acp_config, agent_install, agent_versions, auth, capabilities, context, discover,
    mcp_probe,
};
pub use crate::{build_history_summary, TaskAction};

mod policy;

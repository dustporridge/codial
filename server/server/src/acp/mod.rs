//! HTTP facade. Agent process and session state live in the ACP adapter.
pub use codial_acp::AcpManager;
use codial_acp::{client, discover, mcp_probe, tasks};
use codial_agent::managed::context;
pub use codial_workflows::runtime::actions;
pub mod http;

//! HTTP facade. Agent process and session state live in the ACP adapter.
pub use codial_agent::acp::AcpManager;
use codial_agent::acp::{client, discover, mcp_probe, tasks};
use codial_agent::managed::context;
pub use codial_app::workflows::actions;
pub mod http;

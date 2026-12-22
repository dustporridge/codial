//! HTTP facade. Agent process and session state live in the infrastructure adapter.
use codial_application::agent::context;
pub use codial_infra::agent::AcpManager;
use codial_infra::agent::{client, discover, mcp_probe, tasks};
pub mod actions;
pub mod http;

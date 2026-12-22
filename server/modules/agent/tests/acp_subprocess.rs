use codial_agent::acp::{AcpCommandSpec, AcpRuntime};
use codial_agent::{AgentRuntime, PromptRequest, RuntimeEvent};
use codial_shared::WorkspaceId;
use std::{
    collections::{BTreeSet, HashMap},
    time::Duration,
};
use tokio::sync::mpsc;

const MOCK_ACP_SCRIPT: &str = r#"
const readline = require('readline');
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);
  if (msg.method === 'initialize') {
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: msg.id, result: { ok: true } }) + '\n');
  } else if (msg.method === 'auth/methods') {
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: msg.id, result: [{ id: 'oauth', name: 'OAuth' }] }) + '\n');
  } else if (msg.method === 'session/prompt') {
    if (msg.params.prompt === 'FAIL') {
      process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: msg.id, error: { code: -1, message: 'boom' } }) + '\n');
      return;
    }
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', method: 'session/tool_request', params: { toolCallId: 't1', toolName: 'codial_sync_state', title: 'Sync' } }) + '\n');
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', method: 'session/delta', params: { text: 'hello ' } }) + '\n');
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', method: 'session/delta', params: { text: 'acp' } }) + '\n');
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: msg.id, result: { done: true } }) + '\n');
  }
});
"#;

#[tokio::test]
async fn mock_acp_subprocess_handshake_stream_error_and_reap() {
    let rt = AcpRuntime::new(Duration::from_secs(5));
    rt.register_agent(
        "mock-acp",
        AcpCommandSpec {
            program: "node".into(),
            args: vec!["-e".into(), MOCK_ACP_SCRIPT.into()],
            env: HashMap::new(),
        },
    )
    .await;

    // Auth methods handshake
    let methods = rt.list_auth_methods("mock-acp").await.unwrap();
    assert_eq!(methods.len(), 1);
    assert_eq!(methods[0].id, "oauth");

    // Streaming prompt + tool request
    let handle = rt.open_session("mock-acp", ".").await.unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    rt.send_prompt(
        &handle,
        PromptRequest {
            workspace_id: WorkspaceId::new("ws-1"),
            chat_id: "c1".into(),
            agent_id: "mock-acp".into(),
            prompt: "hi".into(),
            allowed_tools: BTreeSet::new(),
            account_identity: None,
        },
        tx,
    )
    .await
    .unwrap();

    let mut deltas = String::new();
    let mut saw_tool = false;
    let mut saw_done = false;
    while let Ok(ev) = rx.try_recv() {
        match ev {
            RuntimeEvent::TextDelta { text } => deltas.push_str(&text),
            RuntimeEvent::ToolCallRequest { tool_name, .. } => {
                assert_eq!(tool_name, "codial_sync_state");
                saw_tool = true;
            }
            RuntimeEvent::Done => saw_done = true,
            _ => {}
        }
    }
    assert_eq!(deltas, "hello acp");
    assert!(saw_tool);
    assert!(saw_done);

    // Error propagation
    let (tx2, _rx2) = mpsc::unbounded_channel();
    assert!(rt
        .send_prompt(
            &handle,
            PromptRequest {
                workspace_id: WorkspaceId::new("ws-1"),
                chat_id: "c1".into(),
                agent_id: "mock-acp".into(),
                prompt: "FAIL".into(),
                allowed_tools: BTreeSet::new(),
                account_identity: None,
            },
            tx2,
        )
        .await
        .is_err());

    // Process cleanup
    rt.close_session(&handle).await.unwrap();
}

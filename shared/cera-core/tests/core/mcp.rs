//! Cera for AI agents end to end (`cera_core::mcp`): the app's server on its socket and `cera --mcp`'s pump, an agent's
//! whole conversation over them against a fake Proton, as an MCP client has it, asking Proton nothing.

use std::io::Cursor;
use std::os::unix::fs::PermissionsExt as _;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cera_core::agents::Gate;
use cera_core::mcp::accounts::Seen;
use cera_core::mcp::server::{Host, SOCKET, Server};
use cera_core::mcp::state::{WindowShown, state};
use cera_core::mcp::{Answer, Tool};
use serde_json::{Value, json};

use crate::views::{inbox_message, inbox_view, inbox_with, settled};

/// The app's side as a test has it: one account seen, one window, and a picture it cannot take.
struct TestHost {
    seen: Vec<Seen>,
    others: usize,
}

#[async_trait::async_trait]
impl Host for TestHost {
    async fn accounts(&self) -> (Vec<Seen>, usize) {
        (self.seen.clone(), self.others)
    }

    async fn interface(&self, tool: &'static Tool, _arguments: Value, seen: &[Seen], others: usize) -> Answer {
        match tool.name {
            "get_state" => {
                let mail = WindowShown { window: "mail", width: 1000, height: 700, front: true, shows: json!({ "place": "inbox" }) };
                Answer::own(state("test", seen, others, &[mail]))
            }
            _ => Answer::failed("No window to draw in a test."),
        }
    }
}

/// An agent's lines, in order, and the answers it got, by request id.
fn conversation(path: std::path::PathBuf, lines: Vec<Value>) -> Vec<Value> {
    let input: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let mut output = Vec::new();
    cera_core::mcp::pump::pump(&path, Cursor::new(input.into_bytes()), &mut output).expect("the pump ran");
    String::from_utf8(output).expect("text").lines().map(|line| serde_json::from_str(line).expect("JSON")).collect()
}

fn call(id: u64, name: &str, arguments: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": arguments } })
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_reads_the_inbox_through_cera_mcp_and_proton_is_asked_nothing() {
    let messages: Vec<_> = (0..2).map(|n| inbox_message(&format!("e2e-{n}"), &format!("Lab subject {n}"), 1_700_000_000 - n * 60, false)).collect();
    let fake = inbox_with(messages).await;
    let (_core, account) = fake.sign_in().await;
    let mut view = inbox_view(&account).await;
    settled(&mut view, 2).await;
    drop(view);
    let seen = vec![Seen { label: "Jane".into(), address: Some("jane@example.com".into()), open: Arc::new(account) }];
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("cera").join(SOCKET);
    let host: Arc<dyn Host> = Arc::new(TestHost { seen, others: 0 });
    let gate = Arc::new(Mutex::new(Gate::default()));
    let server = Server::start(&path, true, Arc::clone(&host), Arc::clone(&gate), &tokio::runtime::Handle::current()).expect("serving");

    // The user's alone: the folder 0700, the socket 0600.
    let mode = |path: &std::path::Path| std::fs::metadata(path).expect("there").permissions().mode() & 0o777;
    assert_eq!(mode(path.parent().expect("its folder")), 0o700);
    assert_eq!(mode(&path), 0o600);
    // One server a socket: a second Cera is refused, the first left serving.
    let second = Server::start(&path, true, Arc::clone(&host), Arc::clone(&gate), &tokio::runtime::Handle::current());
    assert_eq!(second.err().map(|error| error.kind()), Some(std::io::ErrorKind::AddrInUse));

    let before = fake.settled_count().await;
    let lines = vec![
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        call(3, "list_accounts", json!({})),
        call(4, "list_messages", json!({ "place": "inbox" })),
        call(5, "get_state", json!({})),
        call(6, "screenshot", json!({})),
        call(7, "list_messages", json!({ "account": "someone-else" })),
    ];
    let path_for_pump = path.clone();
    let answers = tokio::task::spawn_blocking(move || conversation(path_for_pump, lines)).await.expect("the agent's side");
    let by_id = |id: u64| answers.iter().find(|answer| answer["id"] == id).unwrap_or_else(|| panic!("an answer to {id}: {answers:?}"));
    assert_eq!(answers.len(), 7, "one answer a request, none to the notification");

    assert_eq!(by_id(1)["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(by_id(1)["result"]["serverInfo"]["name"], "cera");
    let tools: Vec<&str> = by_id(2)["result"]["tools"].as_array().expect("tools").iter().filter_map(|tool| tool["name"].as_str()).collect();
    assert!(tools.contains(&"read_message") && tools.contains(&"screenshot"), "{tools:?}");
    assert_eq!(by_id(3)["result"]["structuredContent"]["accounts"][0]["address"], "jane@example.com");
    let listed = &by_id(4)["result"];
    assert_eq!(listed["isError"], false);
    assert_eq!(listed["_meta"][cera_core::mcp::UNTRUSTED], true);
    let subjects: Vec<&str> =
        listed["structuredContent"]["messages"].as_array().expect("messages").iter().filter_map(|message| message["subject"].as_str()).collect();
    assert_eq!(subjects, ["Lab subject 0", "Lab subject 1"]);
    let shown = &by_id(5)["result"]["structuredContent"];
    assert_eq!(shown["windows"][0]["window"], "mail");
    assert_eq!(shown["accounts"][0]["label"], "Jane");
    assert_eq!(by_id(6)["result"]["isError"], true);
    let unknown = by_id(7)["result"]["content"][0]["text"].as_str().expect("words");
    assert!(unknown.contains("no account someone-else"), "{unknown}");
    assert_eq!(fake.settled_count().await - before, 0, "the agent's whole conversation asked Proton nothing");

    // Stopped, the socket goes, and `cera --mcp` finds nothing to talk to.
    drop(server);
    assert!(!path.exists());
    assert!(cera_core::mcp::pump::pump(&path, Cursor::new(Vec::new()), Vec::new()).is_err());
    assert!(cera_core::mcp::pump::connect_within(&path, Duration::from_millis(300)).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_sees_no_account_is_told_where_the_person_chooses() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join(SOCKET);
    let host: Arc<dyn Host> = Arc::new(TestHost { seen: Vec::new(), others: 1 });
    let server = Server::start(&path, false, host, Arc::new(Mutex::new(Gate::default())), &tokio::runtime::Handle::current()).expect("serving");
    let path_for_pump = path.clone();
    let answers = tokio::task::spawn_blocking(move || {
        conversation(path_for_pump, vec![json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }), call(2, "list_messages", json!({})), call(3, "screenshot", json!({}))])
    })
    .await
    .expect("the agent's side");
    let tools: Vec<&str> = answers[0]["result"]["tools"].as_array().expect("tools").iter().filter_map(|tool| tool["name"].as_str()).collect();
    assert!(!tools.contains(&"screenshot"), "no picture while an account open is not seen: {tools:?}");
    assert!(answers[1]["result"]["content"][0]["text"].as_str().expect("words").contains("Preferences, AI Agents"));
    assert_eq!(answers[2]["result"]["isError"], true);
    drop(server);
}

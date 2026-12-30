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

use crate::common::FakeProton;
use crate::remote;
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

/// The core process as the Mac runs it, with the AI agents' server on `mcp.sock` beside `core.sock`: Allow AI Agents
/// is `allowed` as the setting kept in the data folder says it, and no platform check beyond the user.
pub(crate) async fn agents_process(fake: &FakeProton, allowed: bool) -> cera_core::remote::Process {
    let preferences = cera_core::preferences::Preferences { ai_agents: allowed, ..Default::default() };
    preferences.save(&fake.paths().data.join(cera_core::preferences::FILE)).expect("kept");
    let opening = cera_core::remote::Opening {
        agents: Some(cera_core::remote::agents::Socket { path: agents_socket(fake), own_folder: true, peer: None }),
        ..remote::opening(fake)
    };
    let process = cera_core::remote::Process::start(opening).await.expect("the core process starts");
    if let Some(core) = process.core() {
        fake.watch_guard(core.guard());
    }
    process
}

pub(crate) fn agents_socket(fake: &FakeProton) -> std::path::PathBuf {
    fake.folder().join("group").join(SOCKET)
}

/// What an app's windows say to an agent, and the accounts the core told it the agent sees.
pub(crate) struct Windows {
    pub(crate) said: Vec<cera_wire::messages::Window>,
    pub(crate) picture: Vec<u8>,
    pub(crate) seen: Arc<Mutex<Vec<Vec<String>>>>,
}

/// An app of `kind` that answers an agent's looks as one window of its own would: `said` for what it shows, `picture`
/// for a picture of it (asked for as `front` or by `window`'s kind), nothing for any other.
pub(crate) async fn app_looking(
    process: &cera_core::remote::Process,
    kind: cera_wire::hello::App,
    window: &'static str,
    windows: Windows,
) -> Arc<cera_client::Client> {
    use cera_wire::messages::{Drawn, Look};
    let (client, mut events) = remote::app(process, kind).await;
    let client = Arc::new(client);
    let answering = Arc::clone(&client);
    tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            let cera_client::Event::Look { ask, look } = event else { continue };
            match look {
                Look::Windows { seen } => {
                    windows.seen.lock().expect("noted").push(seen);
                    let _ = answering.shown(ask, windows.said.clone()).await;
                }
                Look::Picture { window: which } if which == "front" || which == window => {
                    let drawn = Drawn::Picture { window: window.to_owned(), width: 900, height: 600 };
                    let _ = answering.drawn(ask, drawn, windows.picture.clone()).await;
                }
                Look::Picture { window: which } => {
                    let _ = answering.drawn(ask, Drawn::Nothing { words: format!("No {which} window here.") }, Vec::new()).await;
                }
            }
        }
    });
    client
}

pub(crate) fn mail_window() -> Windows {
    Windows {
        said: vec![cera_wire::messages::Window {
            window: "mail".into(),
            width: 900,
            height: 600,
            front: true,
            shows: json!({ "place": "inbox" }),
        }],
        // The first bytes of any PNG: what the app drew is carried as it is, in the frame's tail.
        picture: vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3],
        seen: Arc::new(Mutex::new(Vec::new())),
    }
}

/// An agent through the Mac's core process: its tools list and read what the core holds, and its windows are asked of
/// the apps over the wire, each drawn by the app it is in; where an app is not running, it is told so. It asks Proton
/// nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_looks_at_the_apps_windows_through_the_core_process() {
    use cera_wire::hello::App;
    let (fake, _) = remote::kept_inbox(&["m-0", "m-1"]).await;
    let process = agents_process(&fake, true).await;
    process.set_agents_see_every_account(true);
    let windows = mail_window();
    let (picture, seen) = (windows.picture.clone(), Arc::clone(&windows.seen));
    let _mail = app_looking(&process, App::Mail, "mail", windows).await;
    let before = fake.settled_count().await;

    let lines = vec![
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        call(2, "get_state", json!({})),
        call(3, "screenshot", json!({})),
        call(4, "screenshot", json!({ "window": "mail" })),
        call(5, "screenshot", json!({ "window": "calendar" })),
        call(6, "list_messages", json!({})),
    ];
    let path = agents_socket(&fake);
    let answers = tokio::task::spawn_blocking(move || conversation(path, lines)).await.expect("the agent's side");
    let by_id = |id: u64| answers.iter().find(|answer| answer["id"] == id).unwrap_or_else(|| panic!("an answer to {id}: {answers:?}"));

    let tools: Vec<&str> = by_id(1)["result"]["tools"].as_array().expect("tools").iter().filter_map(|tool| tool["name"].as_str()).collect();
    assert!(tools.contains(&"screenshot"), "a picture is offered while every account open is seen: {tools:?}");
    let state = &by_id(2)["result"]["structuredContent"];
    assert_eq!(state["platform"], "macos");
    assert_eq!(state["windows"].as_array().expect("windows").len(), 1, "only Cera Mail is running: {state}");
    assert_eq!(state["windows"][0]["window"], "mail");
    assert_eq!(state["windows"][0]["front"], true);
    assert_eq!(state["windows"][0]["shows"]["place"], "inbox");
    assert_eq!(state["accounts"].as_array().expect("accounts").len(), 1);
    assert_eq!(seen.lock().expect("noted")[0].len(), 1, "the app is told the accounts the agent sees, and no others");

    // The app's own drawing, carried as it was drawn.
    for id in [3, 4] {
        let result = &by_id(id)["result"];
        assert_eq!(result["isError"], false, "{result}");
        let image = &result["content"][0];
        assert_eq!(image["type"], "image");
        assert_eq!(image["mimeType"], "image/png");
        let bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, image["data"].as_str().expect("data")).expect("base64");
        assert_eq!(bytes, picture);
        assert!(result["content"][1]["text"].as_str().expect("words").contains("900 by 600"));
    }
    let not_running = by_id(5)["result"]["content"][0]["text"].as_str().expect("words");
    assert!(by_id(5)["result"]["isError"] == true && not_running.contains("Cera Calendar is not running"), "{not_running}");
    let subjects: Vec<&str> = by_id(6)["result"]["structuredContent"]["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .filter_map(|message| message["subject"].as_str())
        .collect();
    assert_eq!(subjects.len(), 2, "the core's own reads work beside it: {subjects:?}");
    assert_eq!(fake.settled_count().await - before, 0, "the agent's whole conversation asked Proton nothing");
    process.quit();
}

/// Allow AI Agents is the core's setting: off, nothing serves; switched on, the socket is there at once, and an agent
/// sees no account until the person chooses one (so no picture is offered, since one shows every account open); switched
/// off, the socket goes and the agent's connection ends.
#[tokio::test(flavor = "multi_thread")]
async fn allow_ai_agents_starts_and_stops_the_server_and_an_agent_sees_what_is_chosen() {
    let (fake, _) = remote::kept_inbox(&["m-0"]).await;
    let mut process = agents_process(&fake, false).await;
    let path = agents_socket(&fake);
    assert!(!path.exists(), "off by default: nothing serves");

    process.set_agents(true);
    assert!(path.exists(), "switched on, the server is there");
    let mode = std::fs::metadata(&path).expect("there").permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let lines = vec![
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        call(2, "list_accounts", json!({})),
        call(3, "get_state", json!({})),
    ];
    let first = path.clone();
    let answers = tokio::task::spawn_blocking(move || conversation(first, lines.clone())).await.expect("the agent's side");
    let tools: Vec<&str> = answers[0]["result"]["tools"].as_array().expect("tools").iter().filter_map(|tool| tool["name"].as_str()).collect();
    assert!(!tools.contains(&"screenshot"), "no picture while an account open is not seen: {tools:?}");
    assert!(
        answers[1]["result"]["content"][0]["text"].as_str().expect("words").contains("Preferences, AI Agents"),
        "all off at first: the agent is told where the person chooses"
    );
    assert_eq!(answers[2]["result"]["structuredContent"]["otherAccounts"], 1);
    assert_eq!(answers[2]["result"]["structuredContent"]["accounts"].as_array().expect("accounts").len(), 0);

    // Chosen, read at the next call.
    process.set_agents_see_every_account(true);
    let second = path.clone();
    let answers = tokio::task::spawn_blocking(move || conversation(second, vec![call(1, "list_accounts", json!({}))])).await.expect("the agent's side");
    assert_eq!(answers[0]["result"]["structuredContent"]["accounts"].as_array().expect("accounts").len(), 1);

    process.set_agents(false);
    assert!(!path.exists(), "switched off, the socket goes");
    assert!(cera_core::mcp::pump::pump(&path, Cursor::new(Vec::new()), Vec::new()).is_err());
    process.quit();
}

/// The platform's check of the stdio tool's code: a process that fails it is closed unanswered.
#[tokio::test(flavor = "multi_thread")]
async fn a_process_that_fails_the_platforms_check_is_closed_unanswered() {
    struct Refuses;
    impl cera_core::remote::PeerCheck for Refuses {
        fn check(&self, _socket: std::os::fd::RawFd) -> Result<String, String> {
            Err("not Cera's tool".to_owned())
        }
    }
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join(SOCKET);
    let host: Arc<dyn Host> = Arc::new(TestHost { seen: Vec::new(), others: 0 });
    let server = Server::start_checked(
        &path,
        false,
        host,
        Arc::new(Mutex::new(Gate::default())),
        &tokio::runtime::Handle::current(),
        Some(Arc::new(Refuses)),
    )
    .expect("serving");
    let for_pump = path.clone();
    let answers =
        tokio::task::spawn_blocking(move || conversation(for_pump, vec![json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })])).await;
    assert!(answers.expect("the agent's side").is_empty(), "closed with no answer");
    assert_eq!(server.connected(), 0);
    drop(server);
}

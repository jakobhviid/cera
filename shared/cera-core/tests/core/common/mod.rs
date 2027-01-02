//! A fake Proton for the core's end-to-end tests: a wiremock server playing Proton's API, with the real core and SDK on
//! Cera's side. The person's part (Proton's sign-in page) is played here too: reading the page's address as the page
//! does, and completing the fork with the key passphrase encrypted as the page encrypts it (version 3: AES-GCM with
//! "fork").
//!
//! Each test module uses part of this module, and some of it serves none of them now.
#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use base64::prelude::*;
use cera_core::core::{Core, OpenAccount, Paths, Server};
use cera_core::keyring::InMemory;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::{
    TEST_USER_ID, message_body_test_params, message_body_test_user_info, message_body_test_user_secret,
};
use mail_common::test_utils::test_context::MailTestContext;
use mail_core_api::services::proton::UserId;
use mail_core_common::test_utils::users::DEFAULT_USER_SETTINGS;
use proton_crypto_subtle::aead::AesGcmKey;
use serde_json::json;
use url::{Url, form_urlencoded};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub const SELECTOR: &str = "sel3ctorSel3ctorSel3";
pub const USER_CODE: &str = "7XK2M9QD";

/// What Proton's page reads from the address: the device code in the fragment's `payload`.
pub fn page_reads(url: &Url) -> (String, Vec<u8>, String) {
    let fragment = url.fragment().expect("a fragment");
    let payload = form_urlencoded::parse(fragment.as_bytes())
        .find(|(name, _)| name == "payload")
        .map(|(_, value)| value.into_owned())
        .expect("a payload");
    let parts: Vec<&str> = payload.split(':').collect();
    assert_eq!(parts.len(), 4, "{payload}");
    assert_eq!(parts[0], "0");
    (parts[1].to_owned(), BASE64_STANDARD.decode(parts[2]).expect("the key in base64"), parts[3].to_owned())
}

/// The fork's payload as Proton's page makes it (WebClients, `fork/blob.ts`, version 3).
pub fn page_encrypts(key: &[u8], key_password: &str) -> String {
    let key = AesGcmKey::from_bytes(key).expect("a 32-byte key");
    let json = json!({ "type": "default", "keyPassword": key_password }).to_string();
    BASE64_STANDARD.encode(key.encrypt(json.into_bytes(), Some("fork")).expect("encrypted").encode())
}

/// Proton's side of a fork: one is made on request, and a session can be ended.
pub async fn mock_fork(server: &MockServer) {
    Mock::given(method("DELETE"))
        .and(path_regex(r"/auth/v4$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"/auth/v4/sessions/forks$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Selector": SELECTOR, "UserCode": USER_CODE })))
        .mount(server)
        .await;
}

/// Nobody signed in on the page yet: Proton answers 422 to each poll, below any fork completed.
pub async fn fork_waiting(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path_regex(format!(r"/auth/v4/sessions/forks/{SELECTOR}$")))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "Fork not ready" })))
        .with_priority(9)
        .mount(server)
        .await;
}

/// The person signed in on the page as `user_id`: the fork carries a session and the key passphrase.
pub async fn fork_completed(server: &MockServer, user_id: &str, payload: String) {
    fork_completed_as(server, user_id, "forked-uid", 2, payload).await;
}

/// A fork that carries the session `uid`, answered once; a lower `priority` is matched first.
pub async fn fork_completed_as(server: &MockServer, user_id: &str, uid: &str, priority: u8, payload: String) {
    Mock::given(method("GET"))
        .and(path_regex(format!(r"/auth/v4/sessions/forks/{SELECTOR}$")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "Code": 1000,
            "UID": uid,
            "UserID": user_id,
            "AccessToken": "forked-access",
            "RefreshToken": "forked-refresh",
            "Scopes": ["full", "self", "user", "loggedin", "mail", "calendar"],
            "Payload": payload,
        })))
        .with_priority(priority)
        .up_to_n_times(1)
        .expect(1)
        .mount(server)
        .await;
}

/// The core on fresh folders, talking to `server`.
pub async fn open_core(server: &MockServer, folder: &tempfile::TempDir) -> Core {
    let paths = Paths { data: folder.path().join("data"), cache: folder.path().join("cache") };
    Core::open(&paths, Arc::new(InMemory::default()), Server::Custom(format!("{}/api", server.uri())))
        .await
        .expect("the core opens")
}

/// The text of a key passphrase, as the page hands it over.
pub fn key_password(secret: &mail_core_api::auth::UserKeySecret) -> String {
    String::from_utf8(secret.0.as_bytes().to_vec()).expect("the passphrase is text")
}

/// An event that changes nothing: the account is as it was at `event_id`.
pub fn quiet_event(event_id: &str) -> serde_json::Value {
    json!({ "Code": 1000, "EventID": event_id, "More": false, "Refresh": false })
}

/// Proton's answer to a poll of a product's events (`core`, `contacts`, `mail`) from `event_id`. It comes before the
/// quiet events every fake starts with.
pub async fn mock_event(server: &MockServer, product: &str, event_id: &str, event: serde_json::Value) {
    event_mock(product, event_id, event).mount(server).await;
}

fn event_mock(product: &str, event_id: &str, event: serde_json::Value) -> Mock {
    Mock::given(method("GET"))
        .and(path(format!("/api/{product}/v6/events/{event_id}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(event))
}

/// A fake Proton with one account on it, mocked with the SDK's own helpers and fixtures (`mail-common`'s
/// `test-utils`): the user, keys and address of its message-body tests, whose fixtures carry messages encrypted to
/// those keys. The SDK's test context holds the mock server; its own SDK context is never used.
pub struct FakeProton {
    pub proton: MailTestContext,
    folder: tempfile::TempDir,
    /// The request guards of the cores opened on this fake: a test whose requests trip one fails (`Drop`), so a loop
    /// shows in the gate before it reaches Proton (ARCHITECTURE.md, "The request guard").
    guards: std::sync::Mutex<Vec<Arc<cera_core::guard::Guard>>>,
    /// What tells each of those cores' work done, for [`FakeProton::settled_count`].
    settlings: std::sync::Mutex<Vec<cera_core::settle::Settling>>,
    /// Set by a test that trips the guard on purpose.
    stops_expected: std::sync::atomic::AtomicBool,
    /// The keyring every core opened on this fake shares, as one computer's does across runs.
    keyring: Arc<InMemory>,
    /// The account's Proton user ID: the SDK's fixtures' (`TEST_USER_ID`) unless the fake was made with another
    /// ([`FakeProton::with_user`]), so a test of two accounts can tell them apart.
    pub user_id: String,
    /// How many events each calendar's answers have made, by calendar ([`FakeProton::events_made`]).
    events_made: std::sync::Mutex<std::collections::HashMap<String, Arc<std::sync::atomic::AtomicUsize>>>,
}

impl Drop for FakeProton {
    fn drop(&mut self) {
        let guards = self.guards.lock().map(|guards| guards.clone()).unwrap_or_default();
        // The highest counts each core reached, for measuring the limits against (`CERA_GUARD_PEAKS=<file>`).
        if let Ok(file) = std::env::var("CERA_GUARD_PEAKS") {
            use std::io::Write as _;
            if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
                for guard in &guards {
                    let _ = writeln!(out, "{} {:?}", std::thread::current().name().unwrap_or("?"), guard.peaks(&self.user_id));
                }
            }
        }
        if std::thread::panicking() || self.stops_expected.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        for guard in guards {
            let stops = guard.stops_made();
            assert!(stops.is_empty(), "the request guard stopped requests this test made: {stops:#?}");
        }
    }
}

impl FakeProton {
    /// How many events Proton has been asked to make in `calendar`, shared by every answer this fake gives for it, so
    /// the events those answers name ("ev1", "ev2", in the order they were made) are never named twice.
    pub fn events_made(&self, calendar: &str) -> Arc<std::sync::atomic::AtomicUsize> {
        let mut made = self.events_made.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(made.entry(calendar.to_owned()).or_default())
    }

    /// Proton with the account's user, settings, address, labels and counters ready to be fetched once.
    pub async fn new() -> Self {
        Self::with(message_body_test_params()).await
    }

    pub async fn with(params: Params) -> Self {
        Self::with_user(params, TEST_USER_ID).await
    }

    /// [`FakeProton::with`], the account's user ID `user_id`: the same keys and address, another account to Cera.
    pub async fn with_user(mut params: Params, user_id: &str) -> Self {
        if let Some(user) = params.user_info.as_mut() {
            user.id = UserId::from(user_id);
        }
        let proton =
            MailTestContext::with_user_secret_and_user_id(message_body_test_user_secret(), UserId::from(user_id))
                .await;
        // The SDK's helpers expect each request once; the sign-in fetches the user and their settings once more,
        // before the account is opened.
        let user = json!({ "Code": 1000, "User": params.user_info.clone().unwrap_or_else(message_body_test_user_info) });
        let settings = json!({ "Code": 1000, "UserSettings": DEFAULT_USER_SETTINGS() });
        for (at, body, name) in [("/api/core/v4/users", user, "the sign-in's user"), ("/api/core/v4/settings", settings, "the sign-in's settings")] {
            Mock::given(method("GET"))
                .and(path(at))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .up_to_n_times(1)
                .with_priority(1)
                .expect(1)
                .named(name)
                .mount(proton.mock_server())
                .await;
        }
        proton.setup_user(params).await;
        mock_fork(proton.mock_server()).await;
        for product in ["core", "contacts", "mail"] {
            // Below wiremock's default priority, so a test's own event for the same poll comes first.
            event_mock(product, "0", quiet_event("0")).with_priority(10).mount(proton.mock_server()).await;
        }
        Self {
            proton,
            folder: tempfile::tempdir().expect("a folder"),
            guards: std::sync::Mutex::default(),
            settlings: std::sync::Mutex::default(),
            stops_expected: std::sync::atomic::AtomicBool::new(false),
            keyring: Arc::default(),
            user_id: user_id.to_owned(),
            events_made: Default::default(),
        }
    }

    /// Holds a core opened on this fake to its rules, as every core [`Self::sign_in`] and [`Self::restart`] open is, and
    /// one opened outside them (the core process's, `cera_core::remote`): a test whose requests trip its guard fails,
    /// its event loops' clock is held (each polls when its account opens and then only at [`Core::tick`]), and
    /// [`Self::settled_count`] waits for its work (ARCHITECTURE.md, "Counting requests").
    pub fn watch(&self, core: &Core) {
        core.hold_clock();
        self.guards.lock().expect("the guards").push(Arc::clone(core.guard()));
        self.settlings.lock().expect("the cores").push(core.settling());
    }

    /// Says this test trips the request guard on purpose.
    pub fn expect_stops(&self) {
        self.stops_expected.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn server(&self) -> &MockServer {
        self.proton.mock_server()
    }

    /// Opens the core, signs the account in through the browser, and opens it as Cera does after a sign-in.
    pub async fn sign_in(&self) -> (Core, OpenAccount) {
        self.sign_in_at(&self.server().uri()).await
    }

    /// As [`Self::sign_in`], the core reaching Proton through `line`, which a test can cut.
    pub async fn sign_in_through(&self, line: &Line) -> (Core, OpenAccount) {
        self.sign_in_at(&line.url).await
    }

    /// As [`Self::sign_in`], counted: the opening's work [`settled`](Self::settled_count) before it returns, rather
    /// than waited for by one request (ARCHITECTURE.md, "Counting requests").
    pub async fn sign_in_counted(&self) -> (Core, OpenAccount) {
        let opened = self.sign_in().await;
        self.settled_exactly().await;
        opened
    }

    async fn sign_in_at(&self, url: &str) -> (Core, OpenAccount) {
        let paths = Paths { data: self.folder.path().join("data"), cache: self.folder.path().join("cache") };
        let core = Core::open(&paths, self.keyring.clone(), Server::Custom(format!("{url}/api")))
            .await
            .expect("the core opens");
        self.watch(&core);
        let sign_in = core.begin_sign_in().await.expect("a fork from Proton");
        let (_, key, _) = page_reads(&sign_in.url());
        let payload = page_encrypts(&key, &key_password(&message_body_test_user_secret()));
        fork_completed(self.server(), &self.user_id, payload).await;
        let signed_in = sign_in.wait(Duration::from_millis(10), Duration::from_secs(10)).await.expect("signed in");
        assert_eq!(signed_in.user_id, self.user_id);
        let account = core.open_account(&self.user_id, true).await.expect("the account opens");
        // Opening ends with work in the background; its last request is the incoming defaults. Waiting for it keeps
        // a short test from ending before a request the SDK's helpers expect.
        let started = tokio::time::Instant::now();
        while self.requests("GET", "/mail/v4/incomingdefaults").await.is_empty() {
            assert!(started.elapsed() < Duration::from_secs(10), "the account never finished opening");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        (core, account)
    }

    /// A run of Cera after the one `core` was: `core` is closed, and a new core opens the same folders with the same
    /// keyring and the account kept in them, as the app starts again.
    pub async fn restart(&self, core: Core) -> (Core, OpenAccount) {
        drop(core);
        let paths = Paths { data: self.folder.path().join("data"), cache: self.folder.path().join("cache") };
        let core = Core::open(&paths, self.keyring.clone(), Server::Custom(format!("{}/api", self.server().uri())))
            .await
            .expect("the core opens again");
        self.watch(&core);
        let account = core.open_account(&self.user_id, false).await.expect("the kept account opens");
        (core, account)
    }

    /// As [`Self::restart`], counted: the start's work settled before it returns.
    pub async fn restart_counted(&self, core: Core) -> (Core, OpenAccount) {
        let started = self.restart(core).await;
        self.settled_exactly().await;
        started
    }

    /// How many requests Proton has had so far.
    pub async fn count(&self) -> usize {
        self.server().received_requests().await.expect("requests are recorded").len()
    }

    /// The requests Proton has had after the first `from`, as `METHOD path?query`, for a failing count to show.
    pub async fn requests_after(&self, from: usize) -> Vec<String> {
        let requests = self.server().received_requests().await.expect("requests are recorded");
        requests
            .iter()
            .skip(from)
            .map(|request| match request.url.query() {
                Some(query) => format!("{} {}?{query}", request.method, request.url.path()),
                None => format!("{} {}", request.method, request.url.path()),
            })
            .collect()
    }

    /// The keyring every core opened on this fake shares.
    pub fn keyring(&self) -> &Arc<InMemory> {
        &self.keyring
    }

    /// The core's folders, as `restart` opens them.
    pub fn paths(&self) -> Paths {
        Paths { data: self.folder.path().join("data"), cache: self.folder.path().join("cache") }
    }

    /// The folder the core's data and cache folders are in.
    pub fn folder(&self) -> &std::path::Path {
        self.folder.path()
    }

    /// The files under the core's folders that hold `text` as it is, and the stores still in plain SQLite.
    pub fn in_the_clear(&self, text: &str) -> Vec<std::path::PathBuf> {
        fn walk(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>, text: &[u8]) {
            for entry in std::fs::read_dir(folder).expect("a folder").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, found, text);
                } else if let Ok(bytes) = std::fs::read(&path) {
                    let plain_store = bytes.starts_with(b"SQLite format 3\0");
                    if plain_store || bytes.windows(text.len()).any(|window| window == text) {
                        found.push(path);
                    }
                }
            }
        }
        let mut found = Vec::new();
        walk(self.folder.path(), &mut found, text.as_bytes());
        found
    }

    /// The requests Proton got for `method` and a path ending in `path`.
    pub async fn requests(&self, method: &str, path: &str) -> Vec<wiremock::Request> {
        let requests = self.server().received_requests().await.expect("requests are recorded");
        requests
            .into_iter()
            .filter(|request| request.method.as_str() == method && request.url.path().ends_with(path))
            .collect()
    }

    /// Waits until the fake has had a request `is` holds for: the SDK's background work (the action queue's
    /// `prefetch_message` after a list) has made it. A request the fake expects (`.expect(1)`) is checked when the fake
    /// is dropped, so a short test waits for the request itself, not for the requests to go quiet, which a loaded
    /// machine can show before the first one is made.
    pub async fn waits_for(&self, what: &str, is: impl Fn(&wiremock::Request) -> bool) {
        self.waits_for_count(what, 1, is).await;
    }

    /// As [`waits_for`](Self::waits_for), until the fake has had `count` requests `is` holds for: a read that asks in
    /// several requests (an event's four kinds) has asked them all, so a step made next supersedes a read already made.
    pub async fn waits_for_count(&self, what: &str, count: usize, is: impl Fn(&wiremock::Request) -> bool) {
        let started = tokio::time::Instant::now();
        loop {
            let requests = self.server().received_requests().await.expect("requests are recorded");
            if requests.iter().filter(|request| is(request)).count() >= count {
                return;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "the SDK never made {what}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Waits until the account's three event loops (core, mail, contacts) have made their first poll, which opening the
    /// account starts and which a loaded machine can make long after [`sign_in`](Self::sign_in) returns: a count of
    /// requests taken before them would see them as requests a step made.
    pub async fn waits_for_first_polls(&self) {
        for loop_ in ["core", "mail", "contacts"] {
            let tail = format!("/{loop_}/v6/events/0");
            self.waits_for(&format!("the {loop_} event loop's first poll"), |request| request.url.path().ends_with(&tail)).await;
        }
    }

    /// How many requests Proton has had once the work of every core opened on it is done ([`Self::watch`]): nothing on
    /// its way, nothing due, no action queued (`cera_core::settle`), with the event loops' clock held, so no poll comes
    /// by the machine's pace. Exact at any load: no quiet moment is waited for (ARCHITECTURE.md, "Counting requests").
    ///
    /// `CERA_SETTLE_LATE=1` looks for work the core does not count: after the count, it waits for a quiet moment and
    /// prints what came after it (`cera-settle-late`, with the test's name). The count returned is the same.
    pub async fn settled_count(&self) -> usize {
        let settled = self.settled_exactly().await;
        if std::env::var_os("CERA_SETTLE_LATE").is_some() {
            let quiet = self.after_a_quiet_moment(settled).await;
            if quiet > settled {
                let test = std::thread::current().name().unwrap_or("?").to_owned();
                eprintln!("cera-settle-late {test}: {:?}", self.requests_after(settled).await);
            }
        }
        settled
    }

    async fn after_a_quiet_moment(&self, settled: usize) -> usize {
        let started = tokio::time::Instant::now();
        let mut count = settled;
        loop {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let now = self.settled_exactly().await;
            if now == count || started.elapsed() > Duration::from_secs(20) {
                return now;
            }
            count = now;
        }
    }

    /// As [`Self::settled_count`], with no quiet moment: for flows whose work the core counts whole
    /// (`tests/core/requests.rs`), where a count is exact and taken at once.
    pub async fn settled_exactly(&self) -> usize {
        let settlings = self.settlings.lock().expect("the cores").clone();
        for settling in &settlings {
            if let Err(unsettled) = cera_core::settle::settled(settling, Duration::from_secs(120)).await {
                panic!("{unsettled}");
            }
        }
        self.count().await
    }
}

/// The connection to the fake Proton, which a test can cut to play a person going offline, and mend again.
pub struct Line {
    pub url: String,
    open: Arc<std::sync::atomic::AtomicBool>,
    connections: Arc<std::sync::Mutex<Vec<tokio::task::JoinHandle<()>>>>,
    accepting: tokio::task::JoinHandle<()>,
}

impl Line {
    pub async fn to(server: &MockServer) -> Self {
        use std::sync::atomic::Ordering;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("http://{}", listener.local_addr().expect("an address"));
        let target = *server.address();
        let open = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let connections = Arc::new(std::sync::Mutex::new(Vec::new()));
        let accepting = tokio::spawn({
            let open = open.clone();
            let connections = connections.clone();
            async move {
                while let Ok((mut inbound, _)) = listener.accept().await {
                    if !open.load(Ordering::SeqCst) {
                        drop(inbound);
                        continue;
                    }
                    let task = tokio::spawn(async move {
                        if let Ok(mut outbound) = tokio::net::TcpStream::connect(target).await {
                            let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
                        }
                    });
                    connections.lock().expect("the connections").push(task);
                }
            }
        });
        Self { url, open, connections, accepting }
    }

    /// No connection gets through, and those open are dropped.
    pub fn cut(&self) {
        self.open.store(false, std::sync::atomic::Ordering::SeqCst);
        for task in self.connections.lock().expect("the connections").drain(..) {
            task.abort();
        }
    }

    pub fn mend(&self) {
        self.open.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

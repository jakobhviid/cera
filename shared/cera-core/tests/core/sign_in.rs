//! Signing in through the browser, end to end, against a mock of Proton's API: Cera's side is the real core and SDK;
//! the test plays the person and Proton's sign-in page, reading the page's address as the page does and completing
//! the fork with the key passphrase encrypted as the page encrypts it (version 3: AES-GCM with "fork").

use crate::common;

use std::sync::Arc;
use std::time::Duration;

use cera_core::core::{Core, Paths, Server};
use cera_core::keyring::InMemory;
use cera_core::sign_in::{SIGN_IN_ENDS, SignInError, SignedIn};
use crate::common::{USER_CODE, fork_completed, fork_completed_as, mock_fork, open_core, page_encrypts, page_reads};
use mail_core_common::test_utils::account::{TEST_USER_ID, testdata_user_secret};
use mail_core_common::test_utils::users::{DEFAULT_USER, DEFAULT_USER_SETTINGS};
use mail_core_common::test_utils::utils::mock_auth_endpoints;
use serde_json::json;
use wiremock::matchers::{method, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn mock_proton() -> MockServer {
    let server = MockServer::start().await;
    mock_auth_endpoints(&server).await;
    mock_fork(&server).await;
    Mock::given(method("GET"))
        .and(path_regex(r"/core/v4/users$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "User": DEFAULT_USER() })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"/core/v4/settings$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "UserSettings": DEFAULT_USER_SETTINGS() })))
        .mount(&server)
        .await;
    server
}

/// Proton answers 422 while nobody has signed in on the page.
async fn fork_pending(server: &MockServer, times: u64) {
    Mock::given(method("GET"))
        .and(path_regex(format!(r"/auth/v4/sessions/forks/{}$", common::SELECTOR)))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "Fork not ready" })))
        .up_to_n_times(times)
        .with_priority(1)
        .mount(server)
        .await;
}

/// [`fork_pending`], counting the questions as Proton gets them, for a test on Tokio's paused clock. Such a test must not
/// await the fake's own state (`received_requests`) between its steps: with nothing else ready, the runtime then jumps
/// the clock to the next timer, minutes ahead on a loaded machine, before the test's own advance, and the wait under
/// test sees that time pass. A count read without awaiting leaves the clock to the test.
async fn fork_pending_counted(server: &MockServer, times: u64) -> Arc<std::sync::atomic::AtomicUsize> {
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counting = Arc::clone(&asked);
    Mock::given(method("GET"))
        .and(path_regex(format!(r"/auth/v4/sessions/forks/{}$", common::SELECTOR)))
        .respond_with(move |_: &wiremock::Request| {
            counting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "Fork not ready" }))
        })
        .up_to_n_times(times)
        .with_priority(1)
        .mount(server)
        .await;
    asked
}

/// Whether Cera ended a session at Proton (`DELETE /auth/v4`), as signing out does.
async fn session_ended_at_proton(server: &MockServer) -> bool {
    !sessions_ended_at_proton(server).await.is_empty()
}

/// The sessions Cera ended at Proton, by the `x-pm-uid` each `DELETE /auth/v4` carried.
async fn sessions_ended_at_proton(server: &MockServer) -> Vec<String> {
    let requests = server.received_requests().await.unwrap();
    requests
        .iter()
        .filter(|request| request.method.as_str() == "DELETE" && request.url.path().ends_with("/auth/v4"))
        .map(|request| request.headers.get("x-pm-uid").map(|uid| uid.to_str().unwrap().to_owned()).unwrap_or_default())
        .collect()
}

async fn fork_questions(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path().contains("/auth/v4/sessions/forks/"))
        .count()
}

/// Give I/O a short real turn while Tokio's test clock stays paused.
async fn io_turn() {
    tokio::task::spawn_blocking(|| std::thread::sleep(Duration::from_millis(2))).await.unwrap();
}

fn key_password() -> String {
    common::key_password(&testdata_user_secret())
}

#[tokio::test(flavor = "multi_thread")]
async fn signs_in_through_the_browser() {
    let server = mock_proton().await;
    let folder = tempfile::tempdir().unwrap();
    let core = open_core(&server, &folder).await;

    let sign_in = core.begin_sign_in().await.expect("a fork from Proton");
    assert_eq!(sign_in.user_code(), USER_CODE);
    let url = sign_in.url();
    assert_eq!(url.as_str().split('#').next().unwrap(), "https://account.proton.me/desktop/login?app=mail&pv=3");

    // The page reads the code and the key, the person signs in, and the page completes the fork.
    let (user_code, key, client_id) = page_reads(&url);
    assert_eq!(user_code, USER_CODE);
    assert_eq!(client_id, cera_core::identity::client_id());
    fork_pending(&server, 2).await;
    fork_completed(&server, TEST_USER_ID, page_encrypts(&key, &key_password())).await;

    let signed_in = sign_in.wait(Duration::from_millis(10), Duration::from_secs(10)).await.expect("signed in");
    assert_eq!(signed_in.user_id, TEST_USER_ID);
    assert_eq!(core.account_ids().await.unwrap(), [TEST_USER_ID]);
    assert!(!session_ended_at_proton(&server).await);

    // Every request carried Cera's honest identity.
    for request in server.received_requests().await.unwrap() {
        let version = request.headers.get("x-pm-appversion").map(|value| value.to_str().unwrap().to_owned());
        assert!(
            version.as_deref().is_some_and(|version| version.starts_with(&format!("{}@", cera_core::identity::client_id()))),
            "{} sent {version:?}",
            request.url.path()
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_passphrase_that_does_not_unlock_the_keys_is_refused() {
    let server = mock_proton().await;
    let folder = tempfile::tempdir().unwrap();
    let core = open_core(&server, &folder).await;
    let sign_in = core.begin_sign_in().await.unwrap();
    let (_, key, _) = page_reads(&sign_in.url());
    fork_completed(&server, TEST_USER_ID, page_encrypts(&key, "not-the-passphrase")).await;
    let result = sign_in.wait(Duration::from_millis(10), Duration::from_secs(10)).await;
    assert!(matches!(result, Err(SignInError::Flow(_))), "{result:?}");
    assert!(core.account_ids().await.unwrap().is_empty());
    assert!(session_ended_at_proton(&server).await, "the forked session is ended at Proton");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_payload_under_another_key_is_refused() {
    let server = mock_proton().await;
    let folder = tempfile::tempdir().unwrap();
    let core = open_core(&server, &folder).await;
    let sign_in = core.begin_sign_in().await.unwrap();
    fork_completed(&server, TEST_USER_ID, page_encrypts(&[7; 32], &key_password())).await;
    let result = sign_in.wait(Duration::from_millis(10), Duration::from_secs(10)).await;
    assert!(matches!(result, Err(SignInError::Flow(_))), "{result:?}");
    assert!(core.account_ids().await.unwrap().is_empty());
    assert!(session_ended_at_proton(&server).await, "the forked session is ended at Proton");
}

/// Signs the test user in, then begins a second sign-in whose fork carries the session `second-uid` and the key
/// passphrase `key_password`, and waits for it.
async fn sign_in_twice(server: &MockServer, core: &Core, key_password: &str) -> Result<SignedIn, SignInError> {
    let first = core.begin_sign_in().await.unwrap();
    let (_, key, _) = page_reads(&first.url());
    fork_completed(server, TEST_USER_ID, page_encrypts(&key, &self::key_password())).await;
    first.wait(Duration::from_millis(10), Duration::from_secs(10)).await.expect("signed in");

    let again = core.begin_sign_in().await.unwrap();
    let (_, key, _) = page_reads(&again.url());
    fork_completed_as(server, TEST_USER_ID, "second-uid", 3, page_encrypts(&key, key_password)).await;
    again.wait(Duration::from_millis(10), Duration::from_secs(10)).await
}

/// The SDK keeps one session per account and replaces it as it pulls a fork. Signing in again to a signed-in account
/// gives that account its own session back and ends only the new one at Proton (ARCHITECTURE.md, "Using the SDK").
async fn the_account_keeps_its_session(server: &MockServer, core: &Core) {
    assert_eq!(core.account_ids().await.unwrap(), [TEST_USER_ID], "the kept account stays");
    assert_eq!(sessions_ended_at_proton(server).await, ["second-uid"], "only the new session is ended, once");
    assert_eq!(core.session_ids(TEST_USER_ID).await.unwrap(), ["forked-uid"], "the account keeps its own session");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_sign_in_again_keeps_the_account() {
    let server = mock_proton().await;
    let folder = tempfile::tempdir().unwrap();
    let core = open_core(&server, &folder).await;
    let result = sign_in_twice(&server, &core, "not-the-passphrase").await;
    assert!(matches!(result, Err(SignInError::Flow(_))), "{result:?}");
    the_account_keeps_its_session(&server, &core).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_in_to_a_signed_in_account_says_so() {
    let server = mock_proton().await;
    let folder = tempfile::tempdir().unwrap();
    let core = open_core(&server, &folder).await;
    let result = sign_in_twice(&server, &core, &key_password()).await;
    assert_eq!(result, Err(SignInError::AlreadySignedIn(TEST_USER_ID.to_owned())));
    the_account_keeps_its_session(&server, &core).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn gives_up_when_nobody_signs_in() {
    let server = mock_proton().await;
    let folder = tempfile::tempdir().unwrap();
    let core = open_core(&server, &folder).await;
    let sign_in = core.begin_sign_in().await.unwrap();
    fork_pending(&server, 1_000).await;
    let result = sign_in.wait(Duration::from_millis(10), Duration::from_millis(100)).await;
    assert!(matches!(result, Err(SignInError::TimedOut)), "{result:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_before_the_first_answer_stops_the_following_asking() {
    let server = mock_proton().await;
    let folder = tempfile::tempdir().unwrap();
    let core = open_core(&server, &folder).await;
    let sign_in = core.begin_sign_in().await.unwrap();
    Mock::given(method("GET"))
        .and(path_regex(format!(r"/auth/v4/sessions/forks/{}$", common::SELECTOR)))
        .respond_with(
            ResponseTemplate::new(422)
                .set_body_json(json!({ "Code": 2501, "Error": "Fork not ready" }))
                .set_delay(Duration::from_millis(300)),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;

    let cancel = Arc::new(tokio::sync::Notify::new());
    let waiting = {
        let cancel = Arc::clone(&cancel);
        tokio::spawn(async move {
            sign_in.wait_unless_cancelled(Duration::from_millis(50), Duration::from_secs(60), &cancel).await
        })
    };
    for _ in 0..100 {
        if fork_questions(&server).await == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(fork_questions(&server).await, 1, "the first question is in flight");
    cancel.notify_one();
    let result = tokio::time::timeout(Duration::from_secs(5), waiting).await.expect("ends").unwrap();
    assert_eq!(result, Err(SignInError::Cancelled));
    let asked = fork_questions(&server).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(fork_questions(&server).await, asked, "no question follows the first answer");
}

#[tokio::test(start_paused = true)]
async fn the_window_wait_ends_at_nine_minutes_not_one_second_before() {
    assert_eq!(SIGN_IN_ENDS, Duration::from_secs(9 * 60));
    let server = mock_proton().await;
    let folder = tempfile::tempdir().unwrap();
    let core = open_core(&server, &folder).await;
    let sign_in = core.begin_sign_in().await.unwrap();
    let asked = fork_pending_counted(&server, 1_000).await;
    let waiting = tokio::spawn(async move { sign_in.wait(Duration::from_secs(1), SIGN_IN_ENDS).await });

    let questions = || asked.load(std::sync::atomic::Ordering::SeqCst);
    // Real time bounds the waits on the machine; the test clock stays where the test puts it.
    let real = std::time::Instant::now();
    while questions() == 0 && real.elapsed() < Duration::from_secs(30) {
        io_turn().await;
    }
    assert_eq!(questions(), 1, "the first question has started");
    for _ in 0..10 {
        io_turn().await;
    }

    tokio::time::advance(SIGN_IN_ENDS - Duration::from_secs(1)).await;
    assert!(!waiting.is_finished(), "one second before the end is still waiting");
    tokio::time::advance(Duration::from_secs(1)).await;
    let real = std::time::Instant::now();
    while !waiting.is_finished() && real.elapsed() < Duration::from_secs(30) {
        io_turn().await;
    }
    assert!(waiting.is_finished(), "the wait ends at nine minutes");
    let result = waiting.await.expect("the wait finishes");
    assert_eq!(result, Err(SignInError::TimedOut));
}

/// Cancel on the waiting page: the asking stops at once (no request after it), nothing is kept, and the sign-in says
/// it was cancelled, so a person who signs in on the page afterwards finds nothing of Cera's waiting.
#[tokio::test(flavor = "multi_thread")]
async fn cancelling_stops_the_asking_and_keeps_nothing() {
    let server = mock_proton().await;
    let folder = tempfile::tempdir().unwrap();
    let core = open_core(&server, &folder).await;
    let sign_in = core.begin_sign_in().await.unwrap();
    fork_pending(&server, 1_000).await;
    let cancel = Arc::new(tokio::sync::Notify::new());
    let waiting = {
        let cancel = Arc::clone(&cancel);
        tokio::spawn(async move { sign_in.wait_unless_cancelled(Duration::from_millis(50), Duration::from_secs(60), &cancel).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    cancel.notify_one();
    let result = tokio::time::timeout(Duration::from_secs(5), waiting).await.expect("ends at once").unwrap();
    assert_eq!(result, Err(SignInError::Cancelled));
    // Its pace is the interval's: in 300 ms at 50 ms, a handful of questions to the fork, never one per loop turn.
    let forks = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path().contains("/auth/v4/sessions/forks/"))
        .count();
    assert!((2..=9).contains(&forks), "{forks} questions to the fork in 300 ms at 50 ms");
    let asked = server.received_requests().await.unwrap().len();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(server.received_requests().await.unwrap().len(), asked, "nothing is asked after Cancel");
    assert_eq!(core.account_ids().await.unwrap(), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_poll_interval_changes_while_open() {
    let server = mock_proton().await;
    let folder = tempfile::tempdir().unwrap();
    let core = open_core(&server, &folder).await;
    assert_eq!(core.poll_interval(), Some(cera_core::core::EVENT_INTERVAL));
    core.set_poll_interval(std::time::Duration::from_secs(300));
    assert_eq!(core.poll_interval(), Some(std::time::Duration::from_secs(300)));
}

/// Proton's answer to a client it will not serve, as it gave `external-mail-cera` on 2026-12-25.
async fn refusing_proton() -> MockServer {
    let server = MockServer::start().await;
    mock_auth_endpoints(&server).await;
    Mock::given(method("GET"))
        .and(path_regex(r"/auth/v4/sessions/forks$"))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(json!({ "Code": 5002, "Error": "Invalid app version", "Details": {} })),
        )
        .mount(&server)
        .await;
    server
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_client_says_so() {
    let server = refusing_proton().await;
    let folder = tempfile::tempdir().unwrap();
    let core = open_core(&server, &folder).await;
    let result = core.begin_sign_in().await;
    assert!(matches!(&result, Err(SignInError::ClientRefused { code: 5002, .. })), "{:?}", result.err());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_proton_is_offline() {
    // A port nothing listens on: wiremock keeps a dropped server answering, from its pool.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let folder = tempfile::tempdir().unwrap();
    let paths = Paths { data: folder.path().join("data"), cache: folder.path().join("cache") };
    let core = Core::open(&paths, Arc::new(InMemory::default()), Server::Custom(format!("http://127.0.0.1:{port}/api")))
        .await
        .expect("the core opens");
    let started = std::time::Instant::now();
    let result = core.begin_sign_in().await;
    assert!(matches!(&result, Err(SignInError::Offline(_))), "{:?}", result.err());
    assert!(started.elapsed() < Duration::from_secs(30), "took {:?}", started.elapsed());
}

/// KWallet's Secret Service gives an empty secret, and no error, for an item in a locked wallet (seen on KDE Plasma
/// 6.8, 2026-12-29). Cera then says the keyring is locked: it neither hands the SDK the empty key ("The length of the
/// key is invalid") nor takes it for no key, which would make a new key over the kept one and remove every store
/// made under it, signing every account out. Unlocked, the next start opens the account as kept, asking Proton nothing
/// more than a restart does.
#[tokio::test(flavor = "multi_thread")]
async fn a_locked_keyring_stops_the_start_and_loses_nothing() {
    use cera_core::keyring::{ExposeSecret as _, Keyring as _, Secret};
    let fake = common::FakeProton::new().await;
    let (core, _account) = fake.sign_in().await;
    drop(_account);
    drop(core);
    let keyring = fake.keyring();
    let key = keyring.load("session-key").expect("read").expect("kept").expose_secret().to_owned();
    keyring.store("session-key", Secret::from(String::new())).expect("emptied, as a locked wallet answers");

    let refused = Core::open(&fake.paths(), keyring.clone(), Server::Custom(format!("{}/api", fake.server().uri())))
        .await
        .err()
        .expect("the start stops");
    assert!(refused.to_string().contains("keyring is locked"), "{refused}");
    assert!(keyring.load("session-key").expect("read").expect("there").expose_secret().is_empty(), "no new key made");

    keyring.store("session-key", Secret::from(key)).expect("unlocked");
    let core = Core::open(&fake.paths(), keyring.clone(), Server::Custom(format!("{}/api", fake.server().uri())))
        .await
        .expect("the core opens");
    assert_eq!(core.accounts().await.expect("the accounts").len(), 1, "the account and its stores kept");
}

/// A keyring whose every call waits for ever, as a hung Secret Service did.
struct Silent;

impl cera_core::keyring::Keyring for Silent {
    fn load(&self, _name: &str) -> Result<Option<cera_core::keyring::Secret>, cera_core::keyring::KeyringError> {
        loop {
            std::thread::park();
        }
    }
    fn store(&self, _name: &str, _secret: cera_core::keyring::Secret) -> Result<(), cera_core::keyring::KeyringError> {
        loop {
            std::thread::park();
        }
    }
    fn delete(&self, _name: &str) -> Result<(), cera_core::keyring::KeyringError> {
        loop {
            std::thread::park();
        }
    }
}

fn silent() -> Arc<dyn cera_core::keyring::Keyring> {
    let limits = cera_core::keyring::Limits { answer: Duration::from_millis(300), prompt: Duration::from_secs(5) };
    Arc::new(cera_core::keyring::Timed::new(Arc::new(Silent), limits))
}

/// A keyring that never answers stops the start in its deadline, said as its own kind of error, never a start left at
/// "Opening…"; the account and its stores are kept for when it answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_keyring_that_never_answers_stops_the_start_in_time_and_loses_nothing() {
    use cera_core::keyring::Trouble;
    let fake = common::FakeProton::new().await;
    let (core, _account) = fake.sign_in().await;
    drop(_account);
    drop(core);
    let server = Server::Custom(format!("{}/api", fake.server().uri()));
    let started = std::time::Instant::now();
    let refused = Core::open(&fake.paths(), silent(), server.clone()).await.err().expect("the start stops");
    assert!(started.elapsed() < Duration::from_secs(5), "waited {:?}", started.elapsed());
    assert_eq!(Trouble::in_text(&refused.to_string()), Some(Trouble::NoAnswer), "{refused}");
    assert_eq!(cera_core::core::accounts_kept(&fake.paths()), 1);
    let core = Core::open(&fake.paths(), fake.keyring().clone(), server).await.expect("the keyring answers again");
    assert_eq!(core.accounts().await.expect("the accounts").len(), 1, "the account and its stores kept");
}

/// The way out of a keyring that will not give the key: Remove Accounts takes every account kept here off this
/// computer with the keyring never answering, and asks Proton nothing. A key missing from a keyring that answers is
/// said so, and nothing is removed until the person says to; after, the start makes a new key in its place.
#[tokio::test(flavor = "multi_thread")]
async fn removing_the_accounts_needs_no_keyring_and_asks_proton_nothing() {
    use cera_core::keyring::{Keyring as _, Secret, Trouble};
    let fake = common::FakeProton::new().await;
    let (core, _account) = fake.sign_in().await;
    drop(_account);
    drop(core);
    let server = Server::Custom(format!("{}/api", fake.server().uri()));

    // The key gone from a keyring that answers: said so, the stores kept.
    fake.keyring().delete("session-key").expect("gone");
    let refused = Core::open(&fake.paths(), fake.keyring().clone(), server.clone()).await.err().expect("stops");
    assert_eq!(Trouble::in_text(&refused.to_string()), Some(Trouble::Missing), "{refused}");
    assert!(fake.keyring().load("session-key").expect("read").is_none(), "no key made over the stores kept");
    assert_eq!(cera_core::core::accounts_kept(&fake.paths()), 1);
    // Something that is not a key: said so too.
    fake.keyring().store("session-key", Secret::from("not a key".to_owned())).expect("kept");
    let refused = Core::open(&fake.paths(), fake.keyring().clone(), server.clone()).await.err().expect("stops");
    assert_eq!(Trouble::in_text(&refused.to_string()), Some(Trouble::Unreadable), "{refused}");

    // Removed with the keyring silent: nothing of it is asked.
    let asked = fake.server().received_requests().await.expect("recorded").len();
    let started = std::time::Instant::now();
    cera_core::core::remove_kept_accounts(&fake.paths()).expect("removed");
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(cera_core::core::accounts_kept(&fake.paths()), 0);
    // The silent keyring still stops the start, with nothing left to remove.
    let refused = Core::open(&fake.paths(), silent(), server.clone()).await.err().expect("stops");
    assert_eq!(Trouble::in_text(&refused.to_string()), Some(Trouble::NoAnswer));

    // The keyring answering again, with the unreadable entry: the start makes a new key over it and opens empty.
    let core = Core::open(&fake.paths(), fake.keyring().clone(), server).await.expect("opens");
    assert!(core.accounts().await.expect("the accounts").is_empty(), "every account removed, to sign in again");
    let key = fake.keyring().load("session-key").expect("read").expect("kept");
    assert_ne!(cera_core::keyring::ExposeSecret::expose_secret(&key), "not a key", "a new key in place of the old");
    drop(core);
    let requests = fake.server().received_requests().await.expect("recorded");
    let asked: Vec<String> = requests[asked..].iter().map(|request| format!("{} {}", request.method, request.url.path())).collect();
    // The start's own, which every start asks before any account opens, and the first run's event loop winding down
    // after it closed; nothing else.
    let start = ["POST /api/auth/v4/sessions", "GET /api/feature/v2/frontend"];
    let asked: Vec<&String> = asked.iter().filter(|request| !request.ends_with("/events/0")).collect();
    assert!(asked.iter().all(|request| start.contains(&request.as_str())), "asked of Proton: {asked:?}");
}

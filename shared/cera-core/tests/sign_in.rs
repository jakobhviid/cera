//! Signing in through the browser, end to end, against a mock of Proton's API: Cera's side is the real core and SDK;
//! the test plays the person and Proton's sign-in page, reading the page's address as the page does and completing
//! the fork with the key passphrase encrypted as the page encrypts it (version 3: AES-GCM with "fork").

use std::sync::Arc;
use std::time::Duration;

use base64::prelude::*;
use cera_core::core::{Core, Paths, Server};
use cera_core::keyring::InMemory;
use cera_core::sign_in::SignInError;
use mail_core_common::test_utils::account::{TEST_USER_ID, testdata_user_secret};
use mail_core_common::test_utils::users::{DEFAULT_USER, DEFAULT_USER_SETTINGS};
use mail_core_common::test_utils::utils::mock_auth_endpoints;
use proton_crypto_subtle::aead::AesGcmKey;
use serde_json::json;
use url::{Url, form_urlencoded};
use wiremock::matchers::{method, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

const SELECTOR: &str = "sel3ctorSel3ctorSel3";
const USER_CODE: &str = "7XK2M9QD";

/// What Proton's page reads from the address: the device code in the fragment's `payload`.
fn page_reads(url: &Url) -> (String, Vec<u8>, String) {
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
fn page_encrypts(key: &[u8], key_password: &str) -> String {
    let key = AesGcmKey::from_bytes(key).expect("a 32-byte key");
    let json = json!({ "type": "default", "keyPassword": key_password }).to_string();
    BASE64_STANDARD.encode(key.encrypt(json.into_bytes(), Some("fork")).expect("encrypted").encode())
}

async fn mock_proton() -> MockServer {
    let server = MockServer::start().await;
    mock_auth_endpoints(&server).await;
    Mock::given(method("DELETE"))
        .and(path_regex(r"/auth/v4$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"/auth/v4/sessions/forks$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Selector": SELECTOR, "UserCode": USER_CODE })))
        .mount(&server)
        .await;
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
        .and(path_regex(format!(r"/auth/v4/sessions/forks/{SELECTOR}$")))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "Fork not ready" })))
        .up_to_n_times(times)
        .with_priority(1)
        .mount(server)
        .await;
}

/// The person signed in on the page: the fork carries a session and the key passphrase.
async fn fork_completed(server: &MockServer, payload: String) {
    Mock::given(method("GET"))
        .and(path_regex(format!(r"/auth/v4/sessions/forks/{SELECTOR}$")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "Code": 1000,
            "UID": "forked-uid",
            "UserID": TEST_USER_ID,
            "AccessToken": "forked-access",
            "RefreshToken": "forked-refresh",
            "Scopes": ["full", "self", "user", "loggedin", "mail", "calendar"],
            "Payload": payload,
        })))
        .with_priority(2)
        .expect(1)
        .mount(server)
        .await;
}

/// Whether Cera ended a session at Proton (`DELETE /auth/v4`), as signing out does.
async fn session_ended_at_proton(server: &MockServer) -> bool {
    let requests = server.received_requests().await.unwrap();
    requests.iter().any(|request| request.method.as_str() == "DELETE" && request.url.path().ends_with("/auth/v4"))
}

async fn open_core(server: &MockServer, folder: &tempfile::TempDir) -> Core {
    let paths = Paths { data: folder.path().join("data"), cache: folder.path().join("cache") };
    Core::open(&paths, Arc::new(InMemory::default()), Server::Custom(format!("{}/api", server.uri())))
        .await
        .expect("the core opens")
}

fn key_password() -> String {
    String::from_utf8(testdata_user_secret().0.as_bytes().to_vec()).expect("the passphrase is text")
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
    fork_completed(&server, page_encrypts(&key, &key_password())).await;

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
    fork_completed(&server, page_encrypts(&key, "not-the-passphrase")).await;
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
    fork_completed(&server, page_encrypts(&[7; 32], &key_password())).await;
    let result = sign_in.wait(Duration::from_millis(10), Duration::from_secs(10)).await;
    assert!(matches!(result, Err(SignInError::Flow(_))), "{result:?}");
    assert!(core.account_ids().await.unwrap().is_empty());
    assert!(session_ended_at_proton(&server).await, "the forked session is ended at Proton");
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

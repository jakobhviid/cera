//! Signing in through the browser, end to end, against a mock of Proton's API: Cera's side is the real core and SDK;
//! the test plays the person and Proton's sign-in page, reading the page's address as the page does and completing
//! the fork with the key passphrase encrypted as the page encrypts it (version 3: AES-GCM with "fork").

mod common;

use std::time::Duration;

use cera_core::sign_in::SignInError;
use common::{USER_CODE, fork_completed, mock_fork, open_core, page_encrypts, page_reads};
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

/// Whether Cera ended a session at Proton (`DELETE /auth/v4`), as signing out does.
async fn session_ended_at_proton(server: &MockServer) -> bool {
    let requests = server.received_requests().await.unwrap();
    requests.iter().any(|request| request.method.as_str() == "DELETE" && request.url.path().ends_with("/auth/v4"))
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

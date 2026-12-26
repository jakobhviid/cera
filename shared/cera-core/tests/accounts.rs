//! The kept accounts (`cera_core::core`) against a fake Proton: signing one out, and Proton signing one out.

mod common;

use std::time::Duration;

use cera_core::core::CoreError;
use cera_core::mail::MailError;
use cera_core::problem::Problem;
use common::FakeProton;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

/// Every file and folder under `root` whose path names `text`.
fn paths_naming(root: &std::path::Path, text: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.to_string_lossy().contains(text) {
                found.push(path.clone());
            }
            if path.is_dir() {
                folders.push(path);
            }
        }
    }
    found
}

/// Signing out ends the account's session at Proton, once, takes its mail off the disk, and drops it from the list.
#[tokio::test(flavor = "multi_thread")]
async fn signing_out_ends_the_session_and_leaves_nothing() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    let user_id = account.user_id.clone();
    let sessions = core.session_ids(&user_id).await.expect("the sessions");
    assert_eq!(sessions.len(), 1);
    assert!(!paths_naming(fake.folder(), &user_id).is_empty(), "the account has files");

    account.sign_out().await.expect("signed out");

    let ended: Vec<String> = fake
        .requests("DELETE", "/auth/v4")
        .await
        .iter()
        .map(|request| request.headers.get("x-pm-uid").map(|uid| uid.to_str().unwrap().to_owned()).unwrap_or_default())
        .collect();
    assert_eq!(ended, sessions, "the sessions ended at Proton");
    assert_eq!(core.account_ids().await.expect("the accounts"), Vec::<String>::new());
    assert_eq!(paths_naming(fake.folder(), &user_id), Vec::<std::path::PathBuf>::new());
}

/// Proton ending the session while Cera runs (revoked from another device): the next request is refused and the
/// refresh too. The poll waiting on it and the core both say the account is signed out, and it stays listed for Sign
/// In Again.
#[tokio::test(flavor = "multi_thread")]
async fn proton_ending_the_session_is_told_and_the_account_kept() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    let mut signed_out = core.signed_out();
    let refused = |status: u16, code: u32| ResponseTemplate::new(status).set_body_json(json!({ "Code": code }));
    Mock::given(method("GET"))
        .and(path("/api/core/v6/events/0"))
        .respond_with(refused(401, 401))
        .with_priority(1)
        .mount(fake.server())
        .await;
    Mock::given(method("POST"))
        .and(path("/api/auth/v4/refresh"))
        .respond_with(refused(422, 10013))
        .with_priority(1)
        .mount(fake.server())
        .await;

    let polled = account.catch_up(Duration::from_secs(10)).await;
    assert!(matches!(polled, Err(MailError::Proton(Problem::SignedOut))), "the poll says so: {polled:?}");

    let told = tokio::time::timeout(Duration::from_secs(10), signed_out.next()).await.expect("told in time");
    assert_eq!(told, account.user_id);
    assert_eq!(core.account_ids().await.expect("the accounts"), std::slice::from_ref(&account.user_id));
    assert!(matches!(core.open_account(&account.user_id, false).await, Err(CoreError::NotSignedIn(_))));
}

//! The kept accounts (`cera_core::core`) against a fake Proton: signing one out, and Proton signing one out.


use std::time::Duration;

use cera_core::core::CoreError;
use cera_core::mail::MailError;
use cera_core::problem::Problem;
use crate::common::FakeProton;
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

/// An account the windows hold is signed out once they let go of it: the wait ends as the last holder drops, and the
/// account's session ends at Proton.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_held_by_a_window_is_signed_out_when_it_lets_go() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    let user_id = account.user_id.clone();
    let held = std::sync::Arc::new(account);
    let window = std::sync::Arc::clone(&held);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        drop(window);
    });
    cera_core::core::OpenAccount::sign_out_alone(held, Duration::from_secs(10)).await.expect("signed out");
    assert_eq!(core.account_ids().await.expect("the accounts"), Vec::<String>::new());
    assert_eq!(paths_naming(fake.folder(), &user_id), Vec::<std::path::PathBuf>::new());
}

/// A Sign Out stops the account's background fills first and waits for them, so it answers at once: a contacts fill that
/// would hold the account for many seconds (hundreds of cards, two seconds between its requests) ends where it is, the
/// account is let go, and the account is signed out in well under the ten seconds it used to wait for.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_out_stops_the_fills_holding_the_account_and_answers_at_once() {
    let fake = crate::contacts::many_contacts(400).await;
    let (core, account) = fake.sign_in().await;
    let user_id = account.user_id.clone();
    let held = std::sync::Arc::new(account);
    let filling = tokio::spawn(cera_core::running::fills::contact_cards(
        vec![std::sync::Arc::clone(&held)],
        std::sync::Arc::clone(core.guard()),
        std::sync::Arc::new(|| false),
    ));
    // Let it begin: the first of its paced requests is under way.
    let began = tokio::time::Instant::now();
    while fake.requests("GET", "/contacts/v4/contacts/export").await.is_empty() {
        assert!(began.elapsed() < Duration::from_secs(10), "the fill never began");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let started = tokio::time::Instant::now();
    cera_core::core::OpenAccount::sign_out_alone(held, Duration::from_secs(10)).await.expect("signed out");
    assert!(started.elapsed() < Duration::from_secs(4), "answered in {:?}, not after the fill", started.elapsed());
    tokio::time::timeout(Duration::from_secs(5), filling).await.expect("the fill ended with it").expect("joined");
    assert_eq!(core.account_ids().await.expect("the accounts"), Vec::<String>::new());
    assert_eq!(paths_naming(fake.folder(), &user_id), Vec::<std::path::PathBuf>::new());
}

/// A window that never lets go leaves the account signed in: nothing is asked of Proton, and the account opens again.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_a_window_will_not_let_go_of_stays_signed_in() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    let user_id = account.user_id.clone();
    let held = std::sync::Arc::new(account);
    let _window = std::sync::Arc::clone(&held);
    let refused = cera_core::core::OpenAccount::sign_out_alone(held, Duration::from_millis(200)).await;
    assert!(refused.is_err());
    assert!(fake.requests("DELETE", "/auth/v4").await.is_empty(), "nothing was ended at Proton");
    assert_eq!(core.account_ids().await.expect("the accounts"), std::slice::from_ref(&user_id));
    drop(_window);
    core.open_account(&user_id, false).await.expect("opens again from its session");
}

/// An account Proton signed out is taken off this computer (its requests are counted in `guard.rs`), and one still
/// signed in is refused.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_proton_signed_out_can_be_forgotten() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    let user_id = account.user_id.clone();
    assert!(core.forget_account(&user_id).await.is_err(), "it still has a session");
    let mut signed_out = core.signed_out();
    let refused = |status: u16, code: u32| ResponseTemplate::new(status).set_body_json(json!({ "Code": code }));
    Mock::given(method("GET")).and(path("/api/core/v6/events/0")).respond_with(refused(401, 401)).with_priority(1).mount(fake.server()).await;
    Mock::given(method("POST")).and(path("/api/auth/v4/refresh")).respond_with(refused(422, 10013)).with_priority(1).mount(fake.server()).await;
    let _ = account.catch_up(Duration::from_secs(10)).await;
    tokio::time::timeout(Duration::from_secs(10), signed_out.next()).await.expect("told in time");
    drop(account);
    core.forget_account(&user_id).await.expect("forgotten");
    assert_eq!(core.account_ids().await.expect("the accounts"), Vec::<String>::new());
    assert_eq!(paths_naming(fake.folder(), &user_id), Vec::<std::path::PathBuf>::new());
}

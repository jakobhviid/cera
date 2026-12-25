//! The kept accounts (`cera_core::core`) against a fake Proton: signing one out.

mod common;

use common::FakeProton;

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

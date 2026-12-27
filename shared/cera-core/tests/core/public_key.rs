//! Attach Public Key (`cera_core::extras`) against a fake Proton: the account's setting attaches the sender's key as
//! a draft begins, and one draft can differ, with nothing asked of Proton until the draft is saved; a key waiting for
//! the draft's first save does not hold the send; a From change keeps the draft's choice for the new address, whatever
//! the account's setting (ARCHITECTURE.md, "Using the SDK").

use std::time::Duration;

use cera_core::composer::Document;
use cera_core::drafts::{DraftFields, FileState, OpenDraft};
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::message_body_test_params;
use serde_json::json;
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, ResponseTemplate};

use crate::attachments::uploaded;
use crate::common::FakeProton;
use crate::extras::mock_saved_again;
use crate::mail::{OUTSIDE, WAIT, mock_draft, no_keys};

const WORK: &str = "jane@work.example";

/// The fake's account, its setting to attach the public key as given, with a second address when `work`.
fn params(attach: bool, work: bool) -> Params {
    let mut params = message_body_test_params();
    let mut settings = params.mail_settings.clone().expect("mail settings");
    settings.attach_public_key = attach;
    params.mail_settings = Some(settings);
    if work {
        let mut second = params.addresses[0].clone();
        second.id = "work-address".into();
        second.email = WORK.to_owned();
        second.order = 1;
        params.addresses.push(second);
    }
    params
}

fn fields() -> DraftFields {
    DraftFields { to: vec![OUTSIDE.to_owned()], subject: "Hello".to_owned(), body: Document::from_text("A body."), ..Default::default() }
}

/// The names of the draft's public keys.
async fn keys(draft: &OpenDraft) -> Vec<String> {
    draft.files().await.expect("the files").into_iter().filter(|file| file.public_key).map(|file| file.name).collect()
}

/// Proton takes any upload, and any removal of one.
async fn mock_files(fake: &FakeProton) {
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(uploaded("publickey - rust_test@proton.ch - 0x00000000.asc", 700)))
        .mount(fake.server())
        .await;
    Mock::given(method("DELETE"))
        .and(path_regex("^/api/mail/v4/attachments/.+"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(fake.server())
        .await;
}

/// The account's setting attaches the key to a new draft, where it waits for the draft's first save. Turned off and
/// on again before then, nothing goes to Proton; saved, the key is uploaded; turned off then, Proton is asked to
/// take it off.
#[tokio::test(flavor = "multi_thread")]
async fn the_accounts_setting_is_the_default_and_a_draft_can_differ() {
    let fake = FakeProton::with(params(true, false)).await;
    let saved = mock_draft(&fake, OUTSIDE, no_keys()).await;
    mock_saved_again(&fake, &saved).await;
    mock_files(&fake).await;
    let (_core, account) = fake.sign_in().await;

    let draft = account.new_draft().await.expect("a new draft");
    assert!(draft.attaches_public_key().await.expect("read"), "the account's setting attached it");
    let files = draft.files().await.expect("the files");
    assert_eq!(files.len(), 1);
    assert!(files[0].name.starts_with("publickey - rust_test@proton.ch - 0x"), "{files:?}");
    assert_eq!(files[0].state, FileState::Waiting, "waiting for the draft's first save");
    draft.files_ready().await.expect("a key waiting for the first save holds no send");

    draft.set_public_key(false).await.expect("off");
    assert!(!draft.attaches_public_key().await.expect("read"));
    assert!(keys(&draft).await.is_empty());
    draft.set_public_key(true).await.expect("on again");
    assert!(draft.attaches_public_key().await.expect("read"), "{:?}", draft.files().await);
    assert_eq!(keys(&draft).await.len(), 1, "one key, not two");
    assert!(fake.requests("POST", "/mail/v4/attachments").await.is_empty(), "nothing asked of Proton before a save");

    draft.save(&fields()).await.expect("saved").done(WAIT).await.expect("Proton has the draft");
    let started = tokio::time::Instant::now();
    while draft.files().await.expect("the files").iter().any(|file| file.state != FileState::Uploaded) {
        assert!(started.elapsed() < Duration::from_secs(30), "the key was never uploaded");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(fake.requests("POST", "/mail/v4/attachments").await.len(), 1, "the key uploaded once, with the save");

    draft.set_public_key(false).await.expect("off");
    assert!(!draft.attaches_public_key().await.expect("read"));
    let started = tokio::time::Instant::now();
    while fake.server().received_requests().await.expect("recorded").iter().all(|request| {
        request.method.as_str() != "DELETE" || !request.url.path().starts_with("/api/mail/v4/attachments/")
    }) {
        assert!(started.elapsed() < Duration::from_secs(30), "Proton was never asked to take the key off");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// With the account's setting off, a new draft has no key; turned on, it waits for the first save as the SDK's own
/// does, so a new message with nothing written asks Proton nothing for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_turned_on_waits_for_the_first_save() {
    let fake = FakeProton::with(params(false, false)).await;
    mock_files(&fake).await;
    let (_core, account) = fake.sign_in().await;

    let draft = account.new_draft().await.expect("a new draft");
    assert!(!draft.attaches_public_key().await.expect("read"), "the account attaches none");
    draft.set_public_key(true).await.expect("on");
    let files = draft.files().await.expect("the files");
    assert!(files.len() == 1 && files[0].public_key && files[0].state == FileState::Waiting, "{files:?}");
    draft.files_ready().await.expect("ready to send: the send's save uploads it");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(fake.requests("POST", "/mail/v4/attachments").await.is_empty(), "no upload");
    assert!(fake.requests("POST", "/mail/v4/messages").await.is_empty(), "no draft saved");
}

/// The SDK swaps the key for the new address's on a From change only when the account's setting attaches one, and
/// then whether or not this draft carried it. The draft's choice stays, for the new address, either way.
#[tokio::test(flavor = "multi_thread")]
async fn a_from_change_keeps_the_drafts_choice() {
    for attach in [false, true] {
        let fake = FakeProton::with(params(attach, true)).await;
        let (_core, account) = fake.sign_in().await;
        let draft = account.new_draft().await.expect("a new draft");
        let first = draft.sender().await.expect("its sender");
        let fields = draft.fields().await.expect("its fields");

        // Carried, it is the new address's key, and the old one's goes.
        draft.set_public_key(true).await.expect("on");
        draft.change_sender(WORK, &fields).await.expect("moved");
        let now = keys(&draft).await;
        assert!(now.len() == 1 && now[0].starts_with(&format!("publickey - {WORK} - ")), "setting {attach}: {now:?}");
        assert!(draft.attaches_public_key().await.expect("read"));

        // Not carried, none comes back with the change.
        draft.set_public_key(false).await.expect("off");
        draft.change_sender(&first, &fields).await.expect("moved back");
        assert!(keys(&draft).await.is_empty(), "setting {attach}: {:?}", keys(&draft).await);
        assert!(!draft.attaches_public_key().await.expect("read"));
    }
}

//! Searching what messages say (`cera_core::content_search`; docs/design/caching.md, step 5) against a fake Proton
//! whose All Mail pages by anchor as Proton's does and whose batch endpoint (`POST mail/v4/messages/batch`) answers
//! as Proton's: each body an OpenPGP message in base64, binary, encrypted to the account's address key.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use base64::prelude::*;
use cera_core::content_search::Phase;
use cera_core::core::OpenAccount;
use mail_api::services::proton::common::{ConversationId, MessageId};
use mail_api::services::proton::response_data::{MessageMetadata, MessageSender};
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::message_body::{
    message_body_test_addresses, message_body_test_message_simple, message_body_test_user_info,
    message_body_test_user_secret,
};
use mail_core_api::services::proton::LabelId;
use mail_crypto_inbox::message::EncryptableDraft;
use mail_crypto_inbox::proton_crypto::crypto::{ArmorerSync as _, PGPProviderSync};
use mail_crypto_inbox::proton_crypto::new_pgp_provider;
use mail_crypto_inbox::proton_crypto_account::keys::{LocalAddressKey, LocalUserKey, UnlockedAddressKeys};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, Request, Respond, ResponseTemplate};

use crate::common::FakeProton;

pub(crate) struct Html(pub(crate) String);

impl EncryptableDraft for Html {
    fn plaintext_message_body(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

/// What message `n` says: a word of its own (`zebra{n}`), a word every seventh message shares (`topic{n % 7}`), and
/// one every message shares (`quarterly`).
pub(crate) fn said(n: usize) -> String {
    format!("<div>Message {n} about the quarterly report, topic{} and zebra{n}.</div>", n % 7)
}

/// The account's mailbox on the fake: each message's metadata, newest first, and its body as the batch sends it.
pub(crate) struct Mailbox {
    messages: Vec<(MessageMetadata, String)>,
    /// How many pages of All Mail and batches of bodies Proton was asked for, and the most bodies one batch asked.
    pub pages: AtomicUsize,
    pub batches: AtomicUsize,
    pub widest: AtomicUsize,
}

impl Mailbox {
    /// `count` messages in the inbox, newest first, their bodies [`said`] encrypted to the account's key.
    pub(crate) fn of(count: usize) -> Arc<Self> {
        let pgp = new_pgp_provider();
        let keys = address_keys(&pgp);
        let primary = keys.primary_for_mail().expect("a primary key");
        let messages = (0..count)
            .map(|n| {
                let mut message = message_body_test_message_simple().metadata;
                message.id = MessageId::from(format!("c-{n}"));
                message.conversation_id = ConversationId::from(format!("conversation-c-{n}"));
                message.subject = format!("Subject {n:05}");
                message.sender = MessageSender { address: "a@example.com".into(), name: "A".into(), ..MessageSender::default() };
                message.time = 1_700_000_000 - n as u64;
                // As Proton labels every message out of Spam and Trash: its place, All Mail and Almost All Mail.
                message.label_ids = vec![LabelId::inbox(), LabelId::all_mail(), LabelId::almost_all_mail()];
                let armored = Html(said(n)).encrypt_draft_body(&pgp, &primary).expect("encrypted").0;
                let binary = pgp.armorer().unarmor(&armored).expect("armored");
                (message, BASE64_STANDARD.encode(binary))
            })
            .collect();
        Arc::new(Self { messages, pages: AtomicUsize::new(0), batches: AtomicUsize::new(0), widest: AtomicUsize::new(0) })
    }

    /// Plays Proton's All Mail and batch endpoints on `fake`.
    pub(crate) async fn serve(self: &Arc<Self>, fake: &FakeProton) {
        Mock::given(method("GET"))
            .and(path("/api/mail/v4/messages"))
            .and(|request: &Request| {
                request.url.query_pairs().any(|(name, value)| name == "LabelID[0]" && value == LabelId::all_mail().to_string())
                    && !request.url.query_pairs().any(|(name, _)| name == "Keyword")
            })
            .respond_with(AllMail(Arc::clone(self)))
            .with_priority(1)
            .mount(fake.server())
            .await;
        Mock::given(method("POST"))
            .and(path("/api/mail/v4/messages/batch"))
            .respond_with(Batch(Arc::clone(self)))
            .mount(fake.server())
            .await;
    }
}

/// The account's address keys, unlocked as the SDK unlocks them.
pub(crate) fn address_keys<P: PGPProviderSync>(pgp: &P) -> UnlockedAddressKeys<P> {
    let user = &message_body_test_user_info().keys.0[0];
    let user_key = LocalUserKey { private_key: user.private_key.clone() }
        .unlock_and_assign_key_id(pgp, user.id.clone(), &message_body_test_user_secret().0)
        .expect("the user key");
    let address = &message_body_test_addresses()[0].keys.0[0];
    let address_key = LocalAddressKey {
        private_key: address.private_key.clone(),
        token: address.token.clone(),
        signature: address.signature.clone(),
        flags: address.flags.unwrap_or_default(),
        primary: address.primary,
    }
    .unlock_and_assign_key_id(pgp, address.id.clone(), &user_key)
    .expect("the address key");
    UnlockedAddressKeys::from(address_key)
}

/// All Mail, newest first: a page of `PageSize` from the start, or from the anchor's message on (itself included, as
/// Proton answers an `Anchor` and `AnchorID`).
struct AllMail(Arc<Mailbox>);

impl Respond for AllMail {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        self.0.pages.fetch_add(1, Ordering::SeqCst);
        let query = |name: &str| request.url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
        let size = query("PageSize").and_then(|size| size.parse::<usize>().ok()).unwrap_or(50);
        let from = query("AnchorID")
            .and_then(|anchor| self.0.messages.iter().position(|(message, _)| message.id.as_str() == anchor))
            .unwrap_or(0);
        let page: Vec<_> = self.0.messages.iter().skip(from).take(size).map(|(message, _)| message.clone()).collect();
        ResponseTemplate::new(200).set_body_json(json!({
            "Code": 1000,
            "Messages": page,
            "Total": self.0.messages.len(),
            "Stale": 0,
        }))
    }
}

/// `POST mail/v4/messages/batch`: the bodies of the messages asked for.
struct Batch(Arc<Mailbox>);

impl Respond for Batch {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        self.0.batches.fetch_add(1, Ordering::SeqCst);
        let asked: serde_json::Value = serde_json::from_slice(&request.body).expect("a JSON body");
        let ids: Vec<String> = asked["MessageIDs"]
            .as_array()
            .expect("MessageIDs")
            .iter()
            .map(|id| id.as_str().expect("an ID").to_owned())
            .collect();
        self.0.widest.fetch_max(ids.len(), Ordering::SeqCst);
        let messages: Vec<_> = self
            .0
            .messages
            .iter()
            .filter(|(message, _)| ids.iter().any(|id| id == message.id.as_str()))
            .map(|(message, body)| json!({ "ID": message.id, "Body": body, "MIMEType": "text/html" }))
            .collect();
        ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Messages": messages }))
    }
}

/// Waits until the account's fill is done, `wait` at most.
pub(crate) async fn until_done(account: &OpenAccount, wait: Duration) -> cera_core::content_search::ContentState {
    let started = tokio::time::Instant::now();
    loop {
        let state = account.content_search().await.expect("the state");
        if state.phase == Phase::Done {
            return state;
        }
        assert!(started.elapsed() < wait, "the fill did not finish in time: {state:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The batch's answer reads into what the SDK indexes: every body decrypted with the account's key and found by a
/// word only it says, from the store alone, with twenty bodies to a request.
#[tokio::test(flavor = "multi_thread")]
async fn the_batch_of_bodies_is_read_into_the_index() {
    let mailbox = Mailbox::of(45);
    let fake = FakeProton::new().await;
    mailbox.serve(&fake).await;
    let (core, account) = fake.sign_in().await;
    core.content_pace().set_gap(Duration::ZERO);

    // On by default, with no switch touched; nothing fetched until the fill starts.
    assert_eq!(account.content_search().await.expect("the state").phase, Phase::Waiting);
    assert!(account.searches_content().await);
    assert!(account.content_matches("zebra7", 5).await.expect("matches").is_empty(), "nothing indexed before the fill");
    assert!(account.start_content_search().await.expect("started"), "the fill starts with the switch on by default");
    let state = until_done(&account, Duration::from_secs(60)).await;
    assert_eq!(state.indexed, 45, "{state:?}");
    assert_eq!(state.total, Some(45));
    assert!(state.size > 0);
    assert_eq!(mailbox.widest.load(Ordering::SeqCst), 20, "twenty bodies to a request");
    assert_eq!(mailbox.batches.load(Ordering::SeqCst), 3);

    // The engine matches by trigrams: the message that says the word comes first, those that say a word like it after.
    for n in [0, 7, 19, 44] {
        let found = account.content_matches(&format!("zebra{n}"), 5).await.expect("matches");
        assert_eq!(found.first().map(|found| found.row.subject.clone()), Some(format!("Subject {n:05}")));
    }
    assert!(account.content_matches("xylophone", 5).await.expect("matches").is_empty(), "a word no message says");
    assert!(account.searches_content().await);

    // Off: the index is deleted, and nothing is found.
    account.set_content_search(false).await.expect("off");
    let off = account.content_search().await.expect("the state");
    assert_eq!((off.phase, off.size), (Phase::Off, 0), "{off:?}");
    assert!(account.content_matches("zebra7", 5).await.expect("matches").is_empty());
    assert!(!account.searches_content().await);

    // Turned off, it stays off: the default is given once, and the next start does not give it again.
    let (_core, account) = fake.restart(core).await;
    assert_eq!(account.content_search().await.expect("the state").phase, Phase::Off);
    assert!(!account.start_content_search().await.expect("started"), "a fill ran after the person turned it off");
}

/// Paused, the fill asks nothing more; resumed, it goes on from where it stopped and asks only for what is left.
#[tokio::test(flavor = "multi_thread")]
async fn a_paused_fill_asks_nothing_and_goes_on_from_where_it_stopped() {
    let mailbox = Mailbox::of(100);
    let fake = FakeProton::new().await;
    mailbox.serve(&fake).await;
    let (core, account) = fake.sign_in().await;
    // Slow enough to pause in the middle.
    core.content_pace().set_gap(Duration::from_millis(150));
    account.start_content_search().await.expect("started");
    let started = tokio::time::Instant::now();
    while mailbox.batches.load(Ordering::SeqCst) < 2 {
        assert!(started.elapsed() < Duration::from_secs(30), "the fill never began");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    account.pause_content_search().await.expect("paused");
    assert_eq!(account.content_search().await.expect("the state").phase, Phase::Paused);
    let asked = fake.settled_count().await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(fake.settled_count().await, asked, "a paused fill asked Proton");

    account.resume_content_search().await.expect("resumed");
    let state = until_done(&account, Duration::from_secs(60)).await;
    assert_eq!(state.indexed, 100, "{state:?}");
    // Five batches of twenty, and the one stopped by the pause asked again at most once.
    let batches = mailbox.batches.load(Ordering::SeqCst);
    assert!((5..=6).contains(&batches), "{batches} batches for 100 messages");
}

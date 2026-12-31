//! The lock in a message's head and Trust This Key (`cera_core::lock`) against a fake Proton: the lock read for an
//! opened message asks Proton what the SDK asks to check a signature, once; the sender's own Proton key is shown by
//! its fingerprint; Trust This Key finds the key of someone outside Proton, pins it in the sender's contact (made if
//! there is none), and Undo takes it back.

use std::time::Duration;

use cera_core::bodies::Showing;
use mail_core_api::services::proton::GetKeysAllResponse;
use mail_core_common::test_utils::addresses_public::{TEST_OTHER_USER_EMAIL, testdata_address_keys_other_user};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::common::FakeProton;
use crate::contacts::{Kept, Serve};

const WAIT: Duration = Duration::from_secs(10);

/// The inbox's one message, written by `sender`.
pub(crate) async fn inbox_from(sender: &str) -> FakeProton {
    let mut message = crate::bodies::message_with("<p>Hello there.</p>");
    message.metadata.sender.address = sender.to_owned().into();
    crate::bodies::inbox_holding(&message, |_| {}).await
}

async fn key_lookups(fake: &FakeProton, email: &str) -> usize {
    fake.requests("GET", "/core/v4/keys/all")
        .await
        .iter()
        .filter(|request| request.url.query_pairs().any(|(name, value)| name == "Email" && value == email))
        .count()
}

/// Proton's answer for an address outside Proton whose key a key server publishes: the key sits in the answer's
/// unverified group, as Proton's own server answers for WKD keys.
pub(crate) fn outside_key_published() -> GetKeysAllResponse {
    let mut answer = serde_json::to_value(testdata_address_keys_other_user()).expect("JSON");
    let keys = answer["Address"]["Keys"].take();
    let keys: Vec<Value> = keys
        .as_array()
        .expect("keys")
        .iter()
        .map(|key| {
            let mut key = key.clone();
            key["Source"] = json!(1);
            key
        })
        .collect();
    answer["Address"] = json!({ "Keys": [], "SignedKeyList": null });
    answer["Unverified"] = json!({ "Keys": keys });
    answer["ProtonMX"] = json!(false);
    serde_json::from_value(answer).expect("a keys answer")
}

/// A Proton sender's lock: said in words, with the key's fingerprint and no Trust This Key (Proton vouches for its
/// own); read again, the lookup is the SDK's cached one.
#[tokio::test(flavor = "multi_thread")]
async fn a_proton_senders_lock_shows_its_key_and_asks_once() {
    let fake = inbox_from(TEST_OTHER_USER_EMAIL).await;
    fake.proton.mock_get_keys_all(TEST_OTHER_USER_EMAIL, testdata_address_keys_other_user()).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    account.open(inbox[0].id, Showing::default()).await.expect("opened");
    let before = key_lookups(&fake, TEST_OTHER_USER_EMAIL).await;

    let lock = account.message_lock(inbox[0].id).await.expect("the lock");
    let first = key_lookups(&fake, TEST_OTHER_USER_EMAIL).await - before;
    let again = account.message_lock(inbox[0].id).await.expect("the lock again");
    let second = key_lookups(&fake, TEST_OTHER_USER_EMAIL).await - before - first;
    assert!(first <= 1 && second == 0, "the lookup is the SDK's, once while its cache is valid: {first} then {second}");
    assert_eq!(lock, again);
    assert!(!lock.lock.words().is_empty() && !lock.trust, "a Proton sender's key is Proton's to vouch for: {lock:?}");
    let key = lock.key.expect("Proton's key for the address");
    assert!(!key.trusted && key.fingerprint.split(' ').all(|group| group.len() == 4), "{key:?}");
}

/// Trust This Key for someone outside Proton: the key the lookup finds is pinned in a contact made for the sender,
/// signed and encrypting, and Undo deletes the contact it made.
#[tokio::test(flavor = "multi_thread")]
async fn trust_this_key_pins_the_key_a_lookup_finds_and_undo_takes_it_back() {
    const OUTSIDE: &str = "ada@example.com";
    let fake = inbox_from(OUTSIDE).await;
    fake.proton.mock_get_keys_all(OUTSIDE, outside_key_published()).await;
    let kept = Kept::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("PUT")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(Serve(kept.clone())).mount(fake.server()).await;
    Mock::given(method("PUT"))
        .and(path("/api/contacts/v4/contacts/delete"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": [{ "ID": "c-new", "Response": { "Code": 1000 } }] })))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    account.open(inbox[0].id, Showing::default()).await.expect("opened");

    let trusted = account.trust_sender_key(inbox[0].id).await.expect("trusted");
    assert_eq!((trusted.address.as_str(), trusted.made_contact), (OUTSIDE, true));
    let sent = kept.0.lock().expect("kept").clone();
    let signed = sent.as_array().expect("cards").iter().find(|card| card["Type"] == 2).expect("signed")["Data"].as_str().expect("text").to_owned();
    assert!(signed.contains("ITEM1.KEY;PREF=1:data:application/pgp-keys;base64,"), "the key is pinned in the card: {signed}");
    assert!(signed.contains("ITEM1.X-PM-ENCRYPT:true") && signed.contains("ITEM1.X-PM-SIGN:true"), "{signed}");
    let read = account.contact_encryption(trusted.contact).await.expect("read").expect("whole");
    assert_eq!(read.addresses[0].keys[0].fingerprint, trusted.fingerprint);

    account.untrust_sender_key(&trusted).await.expect("taken back");
    assert_eq!(fake.requests("PUT", "/contacts/v4/contacts/delete").await.len(), 1, "the contact Trust This Key made is deleted");
}

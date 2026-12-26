//! A draft's recipients as tokens with Proton's encryption state (`cera_core::recipients`, `OpenDraft::
//! set_recipients`, `watch_recipients`) against a fake Proton: each address looked up once, the SDK's states as
//! Cera's, and what the SDK leaves unsettled settled (ARCHITECTURE.md, "Using the SDK").

use std::time::Duration;

use cera_core::composer::Document;
use cera_core::drafts::{DraftFields, OpenDraft};
use cera_core::recipients::{Address, Field, Protection, RecipientWatch, Token, Wanted};
use crate::common::{FakeProton, Line};
use mail_core_api::services::proton::GetKeysAllResponse;
use mail_core_common::test_utils::addresses_public::{TEST_OTHER_USER_EMAIL, testdata_address_keys_other_user};
use mail_crypto_inbox::proton_crypto_account::keys::KeyFlag;

const WAIT: Duration = Duration::from_secs(20);

/// Someone outside Proton, with no key.
const OUTSIDE: &str = "someone@example.com";
/// A Proton address whose only key Proton marks as unable to encrypt.
const BROKEN: &str = "broken@proton.black";

fn person(email: &str) -> Wanted {
    Wanted::Person(Address { name: String::new(), email: email.to_owned() })
}

/// Proton's keys for the Proton address, none for the outside one, and a key that cannot encrypt for the broken.
async fn proton_knows_keys(fake: &FakeProton) {
    fake.proton.mock_get_keys_all(TEST_OTHER_USER_EMAIL, testdata_address_keys_other_user()).await;
    let mut outside: GetKeysAllResponse = testdata_address_keys_other_user();
    outside.address_keys.keys.clear();
    outside.address_keys.signed_key_list = None;
    outside.proton_mx = false;
    fake.proton.mock_get_keys_all(OUTSIDE, outside).await;
    let mut broken: GetKeysAllResponse = testdata_address_keys_other_user();
    for key in &mut broken.address_keys.keys {
        key.flags = KeyFlag::from(1_u8);
    }
    fake.proton.mock_get_keys_all(BROKEN, broken).await;
}

async fn key_lookups(fake: &FakeProton, email: &str) -> usize {
    fake.requests("GET", "/core/v4/keys/all")
        .await
        .iter()
        .filter(|request| request.url.query_pairs().any(|(name, value)| name == "Email" && value == email))
        .count()
}

/// The tokens of `field` once none is still being checked.
async fn settled(watch: &mut RecipientWatch, draft: &OpenDraft, field: Field) -> Vec<Token> {
    let started = tokio::time::Instant::now();
    loop {
        let tokens = draft.tokens(field).await.expect("the tokens");
        if !tokens.is_empty() && tokens.iter().all(|token| token.protection() != Protection::Checking) {
            // What the watch says agrees with the draft once settled.
            return tokens;
        }
        assert!(started.elapsed() < WAIT, "never settled: {tokens:?}");
        let _ = tokio::time::timeout(Duration::from_millis(200), watch.next()).await;
    }
}

fn protection_of<'t>(tokens: &'t [Token], email: &str) -> &'t Protection {
    tokens
        .iter()
        .find_map(|token| match token {
            Token::Person(person) if person.email == email => Some(&person.protection),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{email} not among {tokens:?}"))
}

/// A Proton address shows the lock and an outside one none, from the SDK's own checks; an address not written as
/// one is refused with no request. Each address is looked up as the SDK does, once for whether it exists and once
/// for its lock, when it becomes a token, and not again when it is taken off and put back.
#[tokio::test(flavor = "multi_thread")]
async fn each_token_shows_how_mail_to_it_goes() {
    let fake = FakeProton::new().await;
    proton_knows_keys(&fake).await;
    let (_core, account) = fake.sign_in().await;
    let draft = account.new_draft().await.expect("a draft");
    let mut watch = draft.watch_recipients();
    let first = watch.next().await.expect("every field first");
    assert_eq!(first.len(), 3);
    assert!(first.iter().all(|(_, tokens)| tokens.is_empty()));

    draft.set_recipients(Field::To, &[person(TEST_OTHER_USER_EMAIL), person(OUTSIDE), person("not an address")]).await.expect("set");
    let tokens = settled(&mut watch, &draft, Field::To).await;
    assert!(matches!(protection_of(&tokens, TEST_OTHER_USER_EMAIL), Protection::EndToEnd { .. }), "{tokens:?}");
    assert_eq!(protection_of(&tokens, OUTSIDE), &Protection::Plain { words: None });
    assert!(matches!(protection_of(&tokens, "not an address"), Protection::Invalid(_)));
    let lookups = key_lookups(&fake, TEST_OTHER_USER_EMAIL).await;
    assert!((1..=2).contains(&lookups), "the SDK's own: {lookups}");

    // Edited: taken off, then put back as it was. Nothing more is asked.
    draft.set_recipients(Field::To, &[person(OUTSIDE)]).await.expect("set");
    draft.set_recipients(Field::To, &[person(OUTSIDE), person(TEST_OTHER_USER_EMAIL)]).await.expect("set");
    let tokens = settled(&mut watch, &draft, Field::To).await;
    assert!(matches!(protection_of(&tokens, TEST_OTHER_USER_EMAIL), Protection::EndToEnd { .. }));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(key_lookups(&fake, TEST_OTHER_USER_EMAIL).await, lookups, "looked up again");
    // The same list again sets nothing.
    let outside = key_lookups(&fake, OUTSIDE).await;
    draft.set_recipients(Field::To, &[person(OUTSIDE), person(TEST_OTHER_USER_EMAIL)]).await.expect("set");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(key_lookups(&fake, OUTSIDE).await, outside);
    draft.discard().await.expect("discarded").done(WAIT).await.expect("done");
}

/// The SDK puts a lock it could not work out back as if never worked out, logging why: the token would say
/// "checking" for ever. Cera asks once what went wrong and shows it as a warning.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_problem_says_what_it_is() {
    let fake = FakeProton::new().await;
    proton_knows_keys(&fake).await;
    let (_core, account) = fake.sign_in().await;
    let draft = account.new_draft().await.expect("a draft");
    let mut watch = draft.watch_recipients();
    watch.next().await.expect("every field first");
    draft.set_recipients(Field::Cc, &[person(BROKEN)]).await.expect("set");
    let tokens = settled(&mut watch, &draft, Field::Cc).await;
    let protection = protection_of(&tokens, BROKEN);
    assert!(matches!(protection, Protection::Problem(_)), "{protection:?}");
    assert!(protection.can_send());
    draft.discard().await.expect("discarded").done(WAIT).await.expect("done");
}

/// A contact group is one token over its members, kept as a group in the draft: an address of it taken off goes
/// from the group (the SDK's `remove_single_recipient` would leave it), and the draft says every member.
#[tokio::test(flavor = "multi_thread")]
async fn a_group_is_one_token() {
    let fake = FakeProton::new().await;
    proton_knows_keys(&fake).await;
    let (_core, account) = fake.sign_in().await;
    let draft = account.new_draft().await.expect("a draft");
    let members = vec![
        Address { name: "Other".into(), email: TEST_OTHER_USER_EMAIL.into() },
        Address { name: "Someone".into(), email: OUTSIDE.into() },
    ];
    let group = Wanted::Group { name: "Team".into(), members, total: 2 };
    draft.set_recipients(Field::To, &[group, person(OUTSIDE)]).await.expect("set");
    let tokens = draft.tokens(Field::To).await.expect("tokens");
    assert_eq!(tokens.len(), 1, "the address in the group already is not added twice: {tokens:?}");
    assert!(matches!(&tokens[0], Token::Group { name, members, .. } if name == "Team" && members.len() == 2));
    let mut fields = draft.fields().await.expect("fields");
    assert_eq!(fields.to, [TEST_OTHER_USER_EMAIL, OUTSIDE]);
    // Saved with one address of the group taken off, as a composer's plain list would.
    fields.to = vec![TEST_OTHER_USER_EMAIL.to_owned()];
    fields.body = Document::from_text("Hello");
    let _ = draft.save(&fields).await.expect("saved here");
    let tokens = draft.tokens(Field::To).await.expect("tokens");
    assert!(matches!(&tokens[..], [Token::Group { members, .. }] if members.len() == 1), "{tokens:?}");
    draft.discard().await.expect("discarded").done(WAIT).await.expect("done");
}

/// Offline, the SDK leaves an address unchecked and never checks it again. Cera's watch checks it once the account
/// is online again.
#[tokio::test(flavor = "multi_thread")]
async fn an_address_not_checked_offline_is_checked_once_online() {
    let fake = FakeProton::new().await;
    proton_knows_keys(&fake).await;
    let line = Line::to(fake.server()).await;
    let (_core, account) = fake.sign_in_through(&line).await;
    let draft = account.new_draft().await.expect("a draft");
    let mut watch = draft.watch_recipients();
    watch.next().await.expect("every field first");

    line.cut();
    // The SDK knows it is offline only once a request has failed.
    let _ = draft.save(&DraftFields { subject: "Offline".into(), ..Default::default() }).await;
    let cut = tokio::time::Instant::now();
    while draft.online() {
        assert!(cut.elapsed() < Duration::from_secs(40), "the SDK never knew it was offline");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    draft.set_recipients(Field::To, &[person(TEST_OTHER_USER_EMAIL)]).await.expect("set offline");
    let tokens = settled(&mut watch, &draft, Field::To).await;
    assert_eq!(protection_of(&tokens, TEST_OTHER_USER_EMAIL), &Protection::NotChecked);

    line.mend();
    let mended = tokio::time::Instant::now();
    loop {
        let _ = tokio::time::timeout(Duration::from_secs(1), watch.next()).await;
        let tokens = draft.tokens(Field::To).await.expect("tokens");
        if matches!(protection_of(&tokens, TEST_OTHER_USER_EMAIL), Protection::EndToEnd { .. }) {
            break;
        }
        assert!(mended.elapsed() < Duration::from_secs(60), "never checked once online: {tokens:?}");
    }
    let _ = draft.discard().await;
}

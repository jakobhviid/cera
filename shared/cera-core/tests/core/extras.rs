//! Proton's extras on a draft (`cera_core::extras`) against a fake Proton: a password kept with its draft though the
//! SDK wipes it as a draft Proton has opens again, refused when too short, shown on the tokens of outside recipients
//! and sent as Proton's password-protected package; an expiry kept the same way, refused outside Proton's 15 minutes
//! to 28 days, a send refused while it would not reach a recipient the person has not seen named, and counted from a
//! scheduled send's own time (ARCHITECTURE.md, "Using the SDK").

use std::time::Duration;

use cera_core::composer::Document;
use cera_core::drafts::DraftFields;
use cera_core::extras::{ExpiryReach, Expiry, ExtraRefusal, Password};
use cera_core::mail::{MailError, SendFailure};
use mail_common::test_utils::messages::TestDraftSendRequest;
use cera_core::recipients::{Field, Protection};

use crate::common::FakeProton;
use crate::mail::{OUTSIDE, WAIT, mock_draft, mock_sent, no_keys};
use crate::sending::mock_scheduled_asking;

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("after 1970").as_secs()
}

/// Proton takes the draft saved again (the send saves it first).
pub(crate) async fn mock_saved_again(fake: &FakeProton, saved: &mail_api::services::proton::response_data::Message) {
    use wiremock::matchers::{method, path};
    wiremock::Mock::given(method("PUT"))
        .and(path(format!("/api/mail/v4/messages/{}", saved.metadata.id)))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({"Code": 1000, "Message": saved})))
        .mount(fake.server())
        .await;
}

/// Waits for a send's outcome, at most a minute.
async fn outcome(sending: &mut cera_core::sending::Sending) -> Result<cera_core::mail::Sent, std::sync::Arc<MailError>> {
    let started = tokio::time::Instant::now();
    loop {
        if let Some(outcome) = sending.outcome(Duration::from_secs(1)).await {
            return outcome;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "no outcome");
    }
}

fn to_outside() -> DraftFields {
    DraftFields { to: vec![OUTSIDE.to_owned()], subject: "Hello".to_owned(), body: Document::from_text("A body."), ..Default::default() }
}

/// Proton's modulus for a password-protected package, as the SDK's own send tests give it
/// (`mail-common/tests/draft_send.rs`).
async fn mock_modulus(fake: &FakeProton) {
    let modulus = "-----BEGIN PGP SIGNED MESSAGE-----\nHash: SHA256\n\nK1PSamH/akNYFuWcErjkcbASp3Cot0Y6HfefGGbuHNKNlBTcv+SaLxZOSj8cV0A2N/NsNit7DUBiBGcKVNvk/0zSDWWFWKYcE9EPs4vSTbf/dqW5GYyIo1l8wBzIItivnTD5xQC4smJSYBIFJpVGuvtbDrDZI0xb0P+FVB5iFDTyPRE1J+ugZK+4QZczLJcv2/UG50gu9pi7R+rhYE/Q/4xCNpBZLp8mpFHpIVgj95auS2mILKkQS6xN7DyNLDuJjZF6++Qg1hxi38/d6NiFbMFgKlVHhKAFj5TPfKtVnqmlJmzeVgOCPc52cRfLRTDjEnDsoaa4MmsKC5gT9kNanQ==\n-----BEGIN PGP SIGNATURE-----\nVersion: ProtonMail\nComment: https://protonmail.com\n\nwl4EARYIABAFAlwB1j4JEDUFhcTpUY8mAACghgEAotYZ/7iVaLKe52tP4CGF\nmdAAq2Dc6a7YLOnr4QLxC/8A/1UdoQQ/8PCueC41KEsrVktWSp1rB4lF4IvT\ntPvUc50G\n=+Zbf\n-----END PGP SIGNATURE-----\n";
    let id = "3ZJQXMBeonVrGHGEnuWG5zs0NHn8UNH8UH0TNswNWQYZJ10Fwp8vQVBGMHnmpWKmHKF6VlyMXCiMagSh8CGhkg==";
    fake.proton.core_test_context().mock_get_auth(id.to_owned(), modulus.to_owned()).await;
}

/// The protection of `field`'s first token once the SDK has checked it, at most half a minute.
async fn checked(draft: &cera_core::drafts::OpenDraft, field: Field) -> Protection {
    let started = tokio::time::Instant::now();
    loop {
        let tokens = draft.tokens(field).await.expect("the tokens");
        if let Some(token) = tokens.first()
            && !matches!(token.protection(), Protection::Checking | Protection::NotChecked)
        {
            return token.protection();
        }
        assert!(started.elapsed() < Duration::from_secs(30), "never checked: {tokens:?}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// The SDK keeps a draft's password only in its store, and opening a draft Proton has wipes it as Proton's copy
/// comes in: closed and opened again, the draft would be sent without it. It stays; the tokens of outside
/// recipients say it, and a password too short is refused in words.
#[tokio::test(flavor = "multi_thread")]
async fn a_password_stays_with_its_draft_opened_again() {
    let fake = FakeProton::new().await;
    let saved = mock_draft(&fake, OUTSIDE, no_keys()).await;
    fake.proton.mock_get_message(&saved.metadata.id, saved.clone()).await;
    let (_core, account) = fake.sign_in().await;

    let draft = account.new_draft().await.expect("a draft");
    draft.save(&to_outside()).await.expect("saved").done(WAIT).await.expect("Proton has it");
    assert_eq!(checked(&draft, Field::To).await, Protection::Plain { words: None });
    assert!(matches!(draft.set_password("short", None).await, Err(MailError::Extra(ExtraRefusal::PasswordTooShort))));
    assert_eq!(draft.password().await.expect("read"), None);
    draft.set_password("correct horse", Some("the usual")).await.expect("set");
    assert_eq!(draft.password().await.expect("read"), Some(Password { hint: Some("the usual".to_owned()) }));
    assert_eq!(checked(&draft, Field::To).await, Protection::PasswordProtected);
    let id = draft.id().await.expect("its ID");
    drop(draft);

    let again = account.open_draft(id).await.expect("opened again");
    assert_eq!(again.password().await.expect("read"), Some(Password { hint: Some("the usual".to_owned()) }), "kept");
    assert_eq!(checked(&again, Field::To).await, Protection::PasswordProtected);
    again.remove_password().await.expect("removed");
    assert_eq!(again.password().await.expect("read"), None);
    assert_eq!(checked(&again, Field::To).await, Protection::Plain { words: None });
}

/// A password goes with the send: the outside recipient's package is Proton's password-protected one (type 2), with
/// the hint.
#[tokio::test(flavor = "multi_thread")]
async fn a_password_goes_with_the_send() {
    let fake = FakeProton::new().await;
    let saved = mock_draft(&fake, OUTSIDE, no_keys()).await;
    mock_sent(&fake, &saved, 0).await;
    mock_modulus(&fake).await;
    let (_core, account) = fake.sign_in().await;

    let draft = account.new_draft().await.expect("a draft");
    draft.set_password("correct horse", Some("the usual")).await.expect("set");
    let mut sending = draft.send_now(&to_outside()).await.expect("queued");
    let started = tokio::time::Instant::now();
    let sent = loop {
        if let Some(outcome) = sending.outcome(Duration::from_secs(1)).await {
            break outcome;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "no outcome");
    };
    sent.expect("sent");
    let send = &fake.requests("POST", &format!("/mail/v4/messages/{}", saved.metadata.id)).await[0];
    let send: serde_json::Value = send.body_json().expect("a JSON send");
    let package = send["Packages"].as_array().expect("packages").iter().find_map(|package| package["Addresses"].get(OUTSIDE)).cloned();
    let package = package.unwrap_or_else(|| panic!("no package for the recipient: {send}"));
    assert_eq!(package["Type"], 2, "password protected: {package}");
    assert_eq!(package["PasswordHint"], "the usual");
}

/// The SDK measures its 28 days from the time chosen, not from now, so it lets any time through; Cera refuses a time
/// outside Proton's 15 minutes to 28 days in words. An expiry stays with its draft opened again, as a password does.
#[tokio::test(flavor = "multi_thread")]
async fn an_expiry_stays_with_its_draft_within_protons_range() {
    let fake = FakeProton::new().await;
    let saved = mock_draft(&fake, OUTSIDE, no_keys()).await;
    fake.proton.mock_get_message(&saved.metadata.id, saved.clone()).await;
    let (_core, account) = fake.sign_in().await;

    let draft = account.new_draft().await.expect("a draft");
    draft.save(&to_outside()).await.expect("saved").done(WAIT).await.expect("Proton has it");
    assert!(matches!(draft.set_expiry(Expiry::At(now() + 60)).await, Err(MailError::Extra(ExtraRefusal::ExpiryTooSoon))));
    assert!(matches!(draft.set_expiry(Expiry::At(now() + 29 * 86400)).await, Err(MailError::Extra(ExtraRefusal::ExpiryTooLate))));
    assert_eq!(draft.expiry().await.expect("read"), Expiry::Never);
    let week = now() + 7 * 86400;
    draft.set_expiry(Expiry::At(week)).await.expect("a week");
    assert_eq!(draft.expiry().await.expect("read"), Expiry::At(week));
    draft.set_expiry(Expiry::OneDay).await.expect("a day");
    let id = draft.id().await.expect("its ID");
    drop(draft);

    let again = account.open_draft(id).await.expect("opened again");
    assert_eq!(again.expiry().await.expect("read"), Expiry::OneDay, "kept");
    // A password reaches the outside recipient too, though the SDK's report then leaves them out altogether.
    assert_eq!(checked(&again, Field::To).await, Protection::Plain { words: None });
    assert_eq!(again.expiry_reach().await.expect("read").unreached, [OUTSIDE]);
    again.set_password("correct horse", None).await.expect("set");
    assert_eq!(again.expiry_reach().await.expect("read"), ExpiryReach::default());
}

/// An expiry cannot reach a recipient outside Proton without a password: Proton sends the message all the same and
/// it stays in their mailbox, with no word. The send is refused, naming them, until the person accepts it (or sets a
/// password, which reaches them); then it goes with its expiry.
#[tokio::test(flavor = "multi_thread")]
async fn an_expiry_that_misses_a_recipient_waits_for_the_person() {
    let fake = FakeProton::new().await;
    let saved = mock_draft(&fake, OUTSIDE, no_keys()).await;
    mock_saved_again(&fake, &saved).await;
    mock_sent(&fake, &saved, 0).await;
    let (_core, account) = fake.sign_in().await;

    let draft = account.new_draft().await.expect("a draft");
    draft.save(&to_outside()).await.expect("saved").done(WAIT).await.expect("Proton has it");
    assert_eq!(checked(&draft, Field::To).await, Protection::Plain { words: None });
    assert_eq!(draft.expiry_reach().await.expect("read"), ExpiryReach::default(), "nothing expires yet");
    draft.set_expiry(Expiry::OneDay).await.expect("set");
    assert_eq!(draft.expiry_reach().await.expect("read").unreached, [OUTSIDE]);
    let refused = draft.send_now(&to_outside()).await.err().expect("refused");
    assert!(matches!(&refused, MailError::Send(SendFailure::ExpiryUnreached(unreached)) if unreached == &[OUTSIDE]), "{refused:?}");
    assert!(fake.requests("POST", &format!("/mail/v4/messages/{}", saved.metadata.id)).await.is_empty());

    draft.accept_unexpiring(&[OUTSIDE.to_owned()]);
    let asked = now();
    let mut sending = draft.send_now(&to_outside()).await.expect("queued");
    outcome(&mut sending).await.expect("sent");
    let send = &fake.requests("POST", &format!("/mail/v4/messages/{}", saved.metadata.id)).await[0];
    let send: serde_json::Value = send.body_json().expect("a JSON send");
    let expires = send["ExpirationTime"].as_u64().unwrap_or_else(|| panic!("no expiry: {send}"));
    assert!((asked + 86400..asked + 86400 + 60).contains(&expires), "expires {expires}, asked {asked}");
}

/// The SDK counts "1 day" from when the send reaches Proton, so a message scheduled for tomorrow would expire before
/// it is delivered, or soon after. Cera counts it from the scheduled time.
#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_message_expires_counted_from_its_time() {
    let fake = FakeProton::new().await;
    let saved = mock_draft(&fake, OUTSIDE, no_keys()).await;
    let at = now() + 3 * 3600;
    let asked = TestDraftSendRequest { delivery_time: Some(at), expiration_time: Some(at + 86400), ..TestDraftSendRequest::default() };
    mock_scheduled_asking(&fake, &saved, at, asked).await;
    mock_saved_again(&fake, &saved).await;
    let (_core, account) = fake.sign_in().await;

    let draft = account.new_draft().await.expect("a draft");
    draft.save(&to_outside()).await.expect("saved").done(WAIT).await.expect("Proton has it");
    assert_eq!(checked(&draft, Field::To).await, Protection::Plain { words: None });
    draft.set_expiry(Expiry::OneDay).await.expect("set");
    draft.accept_unexpiring(&[OUTSIDE.to_owned()]);
    let mut sending = draft.schedule(&to_outside(), at).await.expect("queued");
    // Proton's fake takes the send only with the expiry a day after the scheduled time.
    outcome(&mut sending).await.expect("scheduled");
}

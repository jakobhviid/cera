//! Managing calendars against a fake Proton (`cera_core::calendar`, "adding"): a new calendar, a subscription and a
//! holiday calendar, each made with the requests and the keys the web calendar sends, read back as Proton would.

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use mail_common::test_utils::message_body::{message_body_test_addresses, message_body_test_user_info, message_body_test_user_secret};
use mail_crypto_inbox::proton_crypto::crypto::{
    DataEncoding, Decryptor as _, DecryptorSync as _, PGPProviderSync as _, SessionKeyAlgorithm, Verifier as _, VerifierSync as _,
};
use mail_crypto_inbox::proton_crypto::new_pgp_provider;
use mail_crypto_inbox::proton_crypto_account::keys::{LocalAddressKey, LocalUserKey, UnlockedAddressKey};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::common::FakeProton;

/// The test account's address key, unlocked, to read what Cera encrypted to it.
pub(crate) fn address_key<P: mail_crypto_inbox::proton_crypto::crypto::PGPProviderSync>(pgp: &P) -> UnlockedAddressKey<P> {
    let user = &message_body_test_user_info().keys.0[0];
    let user_key = LocalUserKey { private_key: user.private_key.clone() }
        .unlock_and_assign_key_id(pgp, user.id.clone(), &message_body_test_user_secret().0)
        .expect("the user key");
    let key = &message_body_test_addresses()[0].keys.0[0];
    LocalAddressKey {
        private_key: key.private_key.clone(),
        token: key.token.clone(),
        signature: key.signature.clone(),
        flags: key.flags.unwrap_or_default(),
        primary: key.primary,
    }
    .unlock_and_assign_key_id(pgp, key.id.clone(), &user_key)
    .expect("the address key")
}

/// The person's own calendar `first` as Proton lists it, and `others` after it.
pub(crate) fn listed(others: &[Value]) -> Value {
    let me = message_body_test_addresses()[0].email.clone();
    let mut calendars = vec![json!({ "ID": "first", "Type": 0, "CreateTime": 1, "Owner": { "Email": me }, "Members": [{
        "ID": "m-first", "CalendarID": "first", "AddressID": "a1", "Email": me, "Name": "Work", "Color": "#273EB2",
        "Description": "", "Display": 1, "Flags": 1, "Permissions": 127, "Priority": 1 }] })];
    calendars.extend(others.iter().cloned());
    json!({ "Code": 1000, "Calendars": calendars })
}

/// Proton taking a new calendar `made` and its key, its settings and the person's calendar settings, with the
/// person's calendars `list` and their calendar settings `settings` (`DefaultCalendarID` among them).
pub(crate) async fn making(fake: &FakeProton, made: &str, list: Value, settings: Value) {
    let ok = || ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 }));
    Mock::given(method("GET")).and(path("/api/calendar/v1")).respond_with(ResponseTemplate::new(200).set_body_json(list)).mount(fake.server()).await;
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/user-settings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "CalendarUserSettings": settings })))
        .mount(fake.server())
        .await;
    Mock::given(method("POST"))
        .and(path("/api/calendar/v1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Calendar": { "ID": made, "Members": [] } })))
        .mount(fake.server())
        .await;
    Mock::given(method("POST"))
        .and(path(format!("/api/calendar/v1/{made}/keys")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Passphrase": { "Flags": 1 } })))
        .mount(fake.server())
        .await;
    Mock::given(method("PUT")).and(path(format!("/api/calendar/v1/{made}/settings"))).respond_with(ok()).mount(fake.server()).await;
    Mock::given(method("PUT")).and(path("/api/calendar/v1/user-settings")).respond_with(ok()).mount(fake.server()).await;
}

/// The calendar settings of a person with a default calendar, or none.
pub(crate) fn calendar_settings(default: Option<&str>) -> Value {
    json!({ "AutoDetectPrimaryTimezone": 1, "AutoImportInvite": 0, "DefaultCalendarID": default, "DisplaySecondaryTimezone": 0,
        "DisplayWeekNumber": 0, "PrimaryTimezone": "Europe/Copenhagen", "SecondaryTimezone": null, "ViewPreference": 2, "WeekLength": 7 })
}

fn body(request: &wiremock::Request) -> Value {
    request.body_json().expect("JSON")
}

/// A new calendar is made as the web calendar's New Calendar makes it: the calendar with its name, colour and
/// description, its key, then the defaults for its events; a person with no default calendar gets one. What Proton
/// would refuse is refused unsent.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_calendar_is_made_with_the_web_calendars_defaults() {
    let fake = FakeProton::new().await;
    making(&fake, "cal-new", listed(&[]), calendar_settings(None)).await;
    let (_core, account) = fake.sign_in().await;

    assert!(account.new_calendar("   ", "#273EB2", "").await.is_err(), "no name");
    assert!(account.new_calendar("Lab", "blue", "").await.is_err(), "no colour Proton keeps");
    assert!(fake.requests("POST", "/calendar/v1").await.is_empty(), "nothing sent");

    assert_eq!(account.new_calendar("  Lab  ", "#0A77A6", " Where the lab goes ").await.expect("made"), "cal-new");
    let made = body(&fake.requests("POST", "/calendar/v1").await[0]);
    assert_eq!(made["Name"], "Lab");
    assert_eq!(made["Color"], "#0A77A6");
    assert_eq!(made["Description"], "Where the lab goes");
    assert_eq!(made["Display"], 1);
    assert!(made.get("URL").is_none());
    assert_eq!(made["AddressID"], message_body_test_addresses()[0].id.to_string());
    assert_eq!(fake.requests("POST", "/calendar/v1/cal-new/keys").await.len(), 1);
    let settings = body(&fake.requests("PUT", "/calendar/v1/cal-new/settings").await[0]);
    assert_eq!(settings, json!({
        "DefaultEventDuration": 30,
        "DefaultFullDayNotifications": [{ "Type": 1, "Trigger": "-PT15H" }, { "Type": 0, "Trigger": "-PT15H" }],
        "DefaultPartDayNotifications": [{ "Type": 1, "Trigger": "-PT15M" }, { "Type": 0, "Trigger": "-PT15M" }],
        "MakesUserBusy": 1,
    }));
    // The person had no default calendar: their first of their own becomes it, as the web calendar chooses.
    let default = body(&fake.requests("PUT", "/calendar/v1/user-settings").await[0]);
    assert_eq!(default, json!({ "DefaultCalendarID": "first" }));
}

/// A person with a default calendar keeps it.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_calendar_leaves_the_default_as_it_is() {
    let fake = FakeProton::new().await;
    making(&fake, "cal-new", listed(&[]), calendar_settings(Some("first"))).await;
    let (_core, account) = fake.sign_in().await;
    account.new_calendar("Lab", "#0A77A6", "").await.expect("made");
    assert!(fake.requests("PUT", "/calendar/v1/user-settings").await.is_empty());
}

/// An account with as many calendars as its plan keeps (the fake's is a paid Mail plan: 25) is at its limit: a new
/// calendar and a subscription are refused in the web calendar's words before anything is asked, as the web calendar
/// refuses them, never by Proton after the request.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_at_its_plans_limit_asks_nothing() {
    let fake = FakeProton::new().await;
    let first = listed(&[])["Calendars"][0].clone();
    let others: Vec<Value> = (2..=25)
        .map(|n| {
            let mut other = first.clone();
            other["ID"] = json!(format!("cal-{n}"));
            other["Members"][0]["ID"] = json!(format!("m-{n}"));
            other["Members"][0]["CalendarID"] = json!(format!("cal-{n}"));
            other
        })
        .collect();
    making(&fake, "cal-new", listed(&others), calendar_settings(Some("first"))).await;
    let (_core, account) = fake.sign_in().await;
    let why = account.calendars_limit(false).await.expect("read").expect("at the limit");
    assert_eq!(why, "You've reached the maximum number of calendars available in your plan. To add a new calendar, remove an existing one.");
    let refused = account.new_calendar("Lab", "#0A77A6", "").await.expect_err("refused");
    assert!(refused.to_string().contains("maximum number of calendars"), "{refused}");
    account.subscribe_calendar("https://example.org/lab.ics", "#0A77A6").await.expect_err("refused");
    assert!(fake.requests("POST", "/calendar/v1").await.is_empty());
    assert!(fake.requests("POST", "/calendar/v1/subscription/validate").await.is_empty());
}

/// A subscription: Proton checks the address first; one it refuses is said in the web calendar's words and nothing is
/// made; one it takes is made with its URL, named by the address as Proton names it, and given the defaults of a
/// calendar that makes no one busy.
#[tokio::test(flavor = "multi_thread")]
async fn a_subscription_is_checked_by_proton_before_it_is_made() {
    const FEED: &str = "https://example.org/lab.ics";
    const BROKEN: &str = "https://example.org/broken.ics";
    const UNREADABLE: &str = "not an address";
    let fake = FakeProton::new().await;
    making(&fake, "cal-feed", listed(&[]), calendar_settings(Some("first"))).await;
    Mock::given(method("POST"))
        .and(path("/api/calendar/v1/subscription/validate"))
        .respond_with(|request: &wiremock::Request| {
            let asked: Value = request.body_json().expect("JSON");
            match asked["URL"].as_str() {
                Some(BROKEN) => ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "ValidationResult": { "Result": 2 } })),
                Some(UNREADABLE) => ResponseTemplate::new(422).set_body_json(json!({ "Code": 2001, "Error": "Invalid input" })),
                _ => ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "ValidationResult": { "Result": 0 } })),
            }
        })
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    let refused = account.subscribe_calendar(BROKEN, "#0A77A6").await.expect_err("refused");
    assert!(refused.to_string().contains("Unsupported calendar format"), "{refused}");
    let refused = account.subscribe_calendar(UNREADABLE, "#0A77A6").await.expect_err("refused");
    assert!(refused.to_string().contains("Invalid URL"), "{refused}");
    assert!(fake.requests("POST", "/calendar/v1").await.is_empty(), "nothing made");

    assert_eq!(account.subscribe_calendar(&format!("  {FEED} "), "#0A77A6").await.expect("made"), "cal-feed");
    let checked = body(&fake.requests("POST", "/calendar/v1/subscription/validate").await[2]);
    assert_eq!(checked, json!({ "URL": FEED, "Mode": 1 }));
    let made = body(&fake.requests("POST", "/calendar/v1").await[0]);
    assert_eq!((made["Name"].as_str(), made["URL"].as_str(), made["Color"].as_str()), (Some(FEED), Some(FEED), Some("#0A77A6")));
    assert_eq!(fake.requests("POST", "/calendar/v1/cal-feed/keys").await.len(), 1);
    let settings = body(&fake.requests("PUT", "/calendar/v1/cal-feed/settings").await[0]);
    assert_eq!(settings["MakesUserBusy"], 0);
    assert!(fake.requests("PUT", "/calendar/v1/user-settings").await.is_empty(), "a subscription is never the default");
}

/// Proton's holiday directory entry for Denmark, with a session key of `key` and a passphrase.
pub(crate) fn denmark(key: &[u8]) -> Value {
    json!({ "CalendarID": "h-dk", "Country": "Denmark", "CountryCode": "dk", "Hidden": false, "Language": "Danish",
        "LanguageCode": "da", "Passphrase": "-----BEGIN PGP MESSAGE-----\nholidays\n-----END PGP MESSAGE-----",
        "SessionKey": { "Key": BASE64_STANDARD.encode(key), "Algorithm": "aes256" }, "Timezones": ["Europe/Copenhagen"] })
}

/// Proton with the holiday directory (Denmark, and a calendar it hides) and taking a join of Denmark's.
pub(crate) async fn directory(fake: &FakeProton, key: &[u8]) {
    let mut hidden = denmark(key);
    hidden["CalendarID"] = json!("h-hidden");
    hidden["Country"] = json!("Atlantis");
    hidden["Hidden"] = json!(true);
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/directory"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Calendars": [denmark(key), hidden] })))
        .mount(fake.server())
        .await;
    Mock::given(method("POST"))
        .and(wiremock::matchers::path_regex(r"^/api/calendar/v1/h-dk/invitations/[^/]+/join$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000,
            "Calendar": { "ID": "h-dk" }, "CalendarSettings": { "MakesUserBusy": 0 } })))
        .mount(fake.server())
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/calendar/v1/h-dk/settings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(fake.server())
        .await;
}

/// Holidays: the directory read once (the hidden left out), the person's zone suggesting a country, and one joined as
/// the web calendar joins it: the directory's key encrypted to the person's address, which opens it again, and the
/// passphrase signed with the address's key; the busy setting only sent when it differs from Proton's.
#[tokio::test(flavor = "multi_thread")]
async fn a_holiday_calendar_is_joined_with_a_key_the_address_opens() {
    let key = [7u8; 32];
    let fake = FakeProton::new().await;
    Mock::given(method("GET")).and(path("/api/calendar/v1")).respond_with(ResponseTemplate::new(200).set_body_json(listed(&[]))).mount(fake.server()).await;
    directory(&fake, &key).await;
    let (_core, account) = fake.sign_in().await;

    let found = account.holidays_directory().await.expect("read");
    account.holidays_directory().await.expect("kept");
    assert_eq!(fake.requests("GET", "/calendar/v1/directory").await.len(), 1, "read once");
    assert_eq!(fake.requests("GET", "/calendar/v1/directory").await[0].url.query(), Some("Type=2"));
    assert_eq!(found.iter().map(|calendar| calendar.country.as_str()).collect::<Vec<_>>(), ["Denmark"], "the hidden left out");
    let suggested = cera_core::calendar::suggested_holidays(&found, "Europe/Copenhagen", &["en_US".to_owned()]).expect("a suggestion");
    assert_eq!(suggested.calendar_id, "h-dk");

    let reminders = [cera_core::calendar::Reminder { minutes_before: 900, by_email: false }];
    assert_eq!(account.add_holidays(suggested, "#3CBB3A", &reminders, false).await.expect("joined"), "h-dk");
    let joins = fake.requests("POST", "/join").await;
    assert_eq!(joins.len(), 1);
    assert_eq!(joins[0].url.path(), format!("/api/calendar/v1/h-dk/invitations/{}/join", message_body_test_addresses()[0].id));
    let joined = body(&joins[0]);
    assert_eq!(joined["Color"], "#3CBB3A");
    assert_eq!(joined["DefaultFullDayNotifications"], json!([{ "Type": 1, "Trigger": "-PT15H" }]));
    assert!(joined.get("Priority").is_none());

    let pgp = new_pgp_provider();
    let address = address_key(&pgp);
    let packet = BASE64_STANDARD.decode(joined["PassphraseKeyPacket"].as_str().expect("a key packet")).expect("base64");
    let opened = pgp.new_decryptor().with_decryption_key(address.as_ref()).decrypt_session_key(packet).expect("the address opens it");
    let (bytes, algorithm) = pgp.session_key_export(&opened).expect("exported");
    assert_eq!((bytes.as_ref(), algorithm), (&key[..], SessionKeyAlgorithm::Aes256), "the directory's own key");
    let passphrase = denmark(&key)["Passphrase"].as_str().expect("text").to_owned();
    let public = pgp.private_key_to_public_key(address.as_ref()).expect("public");
    let verified = pgp
        .new_verifier()
        .with_verification_key(&public)
        .verify_detached(passphrase.as_bytes(), joined["Signature"].as_str().expect("signed").as_bytes(), DataEncoding::Armor);
    assert!(verified.is_ok(), "the passphrase signed by the address: {verified:?}");
    assert!(fake.requests("PUT", "/calendar/v1/h-dk/settings").await.is_empty(), "busy as Proton has it: nothing more");
}

/// A holiday calendar already among the person's calendars is refused unsent, and the busy setting is sent when it
/// differs from Proton's answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_holiday_calendar_joined_once_and_made_busy_after() {
    let key = [9u8; 32];
    let fake = FakeProton::new().await;
    let me = message_body_test_addresses()[0].email.clone();
    let joined = json!({ "ID": "h-dk", "Type": 2, "CreateTime": 1, "Owner": { "Email": "holidays@proton.me" }, "Members": [{
        "ID": "m-h", "CalendarID": "h-dk", "AddressID": "a1", "Email": me, "Name": "Holidays in Denmark", "Color": "#3CBB3A",
        "Description": "", "Display": 1, "Flags": 1, "Permissions": 96, "Priority": 2 }] });
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(listed(&[])))
        .up_to_n_times(1)
        .mount(fake.server())
        .await;
    Mock::given(method("GET")).and(path("/api/calendar/v1")).respond_with(ResponseTemplate::new(200).set_body_json(listed(&[joined]))).mount(fake.server()).await;
    directory(&fake, &key).await;
    let (_core, account) = fake.sign_in().await;
    let found = account.holidays_directory().await.expect("read");
    account.add_holidays(&found[0], "#3CBB3A", &[], true).await.expect("joined");
    assert_eq!(body(&fake.requests("PUT", "/calendar/v1/h-dk/settings").await[0]), json!({ "MakesUserBusy": 1 }));
    let again = account.add_holidays(&found[0], "#3CBB3A", &[], true).await.expect_err("already there");
    assert!(again.to_string().contains("You already added this holidays calendar"), "{again}");
    assert_eq!(fake.requests("POST", "/join").await.len(), 1, "the second never sent");
}

/// The directory's mock fits the shape of Proton's real answer, recorded from a lab account (`cera-dev contract`).
#[test]
fn the_directory_mock_fits_protons_recorded_answer() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contract");
    let recorded = cera_core::contract::recorded(&folder, "calendar-holidays-directory").expect("a recorded shape");
    let mock = json!({ "Code": 1000, "Calendars": [denmark(&[3u8; 32])] });
    let drift = cera_core::contract::fits(&recorded, &cera_core::contract::shape(&mock));
    assert!(drift.is_empty(), "{drift:?}");
}

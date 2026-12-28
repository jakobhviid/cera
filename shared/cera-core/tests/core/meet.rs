//! Proton Meet links against a fake Proton (`cera_core::calendar::meet`, `cera_calendar::conference`): a link made in
//! the web calendar's two requests and sealed so that only whoever holds it opens the meeting, written into an event as
//! the web calendar writes it, read back, renamed with the event and taken out of it again.

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use cera_core::calendar::{Conference, EventFields, Invitee};
use mail_common::test_utils::message_body::{
    message_body_test_addresses, message_body_test_user_info, message_body_test_user_secret,
};
use mail_calendar_api_v1::CalendarBootstrap;
use mail_crypto_inbox::proton_crypto::crypto::{
    DataEncoding, Decryptor as _, DecryptorSync as _, PGPProvider as _, PGPProviderSync as _, SessionKey as _, VerifiedData as _,
};
use mail_crypto_inbox::proton_crypto::new_pgp_provider;
use mail_crypto_inbox::proton_crypto::srp::{HashedPassword as _, SRPProvider as _};
use mail_crypto_inbox::proton_crypto_account::keys::LocalUserKey;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, Request, Respond, ResponseTemplate};

use crate::calendar::{CALENDAR, calendar, calendar_with, fields, kept, listing, sent};
use crate::common::FakeProton;

/// An SRP modulus signed by Proton, as the SDK's own fake server gives it
/// (`forks/muon/src/test/server/backend.rs`): Cera checks its signature before making a verifier on it.
const MODULUS: &str = "-----BEGIN PGP SIGNED MESSAGE-----\nHash: SHA256\n\nW2z5HBi8RvsfYzZTS7qBaUxxPhsfHJFZpu3Kd6s1JafNrCCH9rfvPLrfuqocxWPgWDH2R8neK7PkNvjxto9TStuY5z7jAzWRvFWN9cQhAKkdWgy0JY6ywVn22+HFpF4cYesHrqFIKUPDMSSIlWjBVmEJZ/MusD44ZT29xcPrOqeZvwtCffKtGAIjLYPZIEbZKnDM1Dm3q2K/xS5h+xdhjnndhsrkwm9U9oyA2wxzSXFL+pdfj2fOdRwuR5nW0J2NFrq3kJjkRmpO/Genq1UW+TEknIWAb6VzJJJA244K/H8cnSx2+nSNZO3bbo6Ys228ruV9A8m6DhxmS+bihN3ttQ==\n-----BEGIN PGP SIGNATURE-----\nVersion: ProtonMail\nComment: https://protonmail.com\n\nwl4EARYIABAFAlwB1j0JEDUFhcTpUY8mAAD8CgEAnsFnF4cF0uSHKkXa1GIa\nGO86yMV4zDZEZcDSJo0fgr8A/AlupGN9EdHlsrZLmTA1vhIx+rOgxdEff28N\nkvNM7qIK\n=q6vu\n-----END PGP SIGNATURE-----";

/// The link name the fake gives each meeting.
pub(crate) const LINK: &str = "ABCD1234EF";

/// The meetings the fake keeps, as Proton answers for them: made from Cera's request, read back by their link.
#[derive(Clone, Default)]
pub(crate) struct Meetings(Arc<Mutex<Vec<Value>>>);

impl Meetings {
    pub(crate) fn made(&self) -> Vec<Value> {
        self.0.lock().expect("the meetings").clone()
    }
}

/// Proton's answer to a new meeting: what was sent, kept with the meeting's ID and link name.
struct Made(Meetings);

impl Respond for Made {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: Value = request.body_json().expect("JSON");
        let meeting = json!({
            "ID": "meeting1", "MeetingLinkName": LINK, "MeetingName": body["Name"], "AddressID": body["AddressID"],
            "Password": body["Password"], "Salt": body["Salt"], "SessionKey": body["SessionKey"],
            "SRPModulusID": body["SRPModulusID"], "SRPSalt": body["SRPSalt"], "SRPVerifier": body["SRPVerifier"],
            "CalendarEventID": null, "CalendarID": null, "CreateTime": 1_798_000_000, "LastUsedTime": null,
            "StartTime": null, "EndTime": null, "RRule": null, "Timezone": null,
            "CustomPassword": body["CustomPassword"], "Type": body["Type"], "ProtonCalendar": body["ProtonCalendar"],
            "WaitingRoom": 0,
        });
        self.0.0.lock().expect("the meetings").push(meeting.clone());
        ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Meeting": meeting }))
    }
}

/// A meeting read by its link, as Proton gives the last one made.
struct ByLink(Meetings);

impl Respond for ByLink {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        match self.0.made().pop() {
            Some(meeting) => ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Meeting": meeting })),
            None => ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "Meeting does not exist" })),
        }
    }
}

/// Proton making meetings: the signed modulus, the meeting made, and read back by its link.
pub(crate) async fn meet(fake: &FakeProton) -> Meetings {
    let meetings = Meetings::default();
    Mock::given(method("GET"))
        .and(path("/api/core/v4/auth/modulus"))
        .respond_with(ResponseTemplate::new(200).set_body_json(modulus()))
        .mount(fake.server())
        .await;
    Mock::given(method("POST")).and(path("/api/meet/v1/meetings")).respond_with(Made(meetings.clone())).mount(fake.server()).await;
    Mock::given(method("GET"))
        .and(path(format!("/api/meet/v1/meetings/by-link/{LINK}")))
        .respond_with(ByLink(meetings.clone()))
        .mount(fake.server())
        .await;
    meetings
}

fn modulus() -> Value {
    json!({ "Code": 1000, "Modulus": MODULUS, "ModulusID": "modulus1" })
}

/// The meeting's session key, opened as a guest opens it: with the link's password and the meeting's salt.
fn session_key(meeting: &Value, password: &str) -> Option<Vec<u8>> {
    let pgp = new_pgp_provider();
    let salt = BASE64_STANDARD.decode(meeting["Salt"].as_str()?).ok()?;
    let hashed = mail_crypto_inbox::proton_crypto::new_srp_provider().mailbox_password(password, &salt).ok()?;
    let passphrase = String::from_utf8(hashed.password_hash().to_vec()).ok()?;
    let packets = BASE64_STANDARD.decode(meeting["SessionKey"].as_str()?).ok()?;
    let key = pgp.new_decryptor().with_passphrase(&passphrase).decrypt_session_key(packets).ok()?;
    Some(key.export().as_ref().to_vec())
}

/// A name sealed with the key Meet derives from the session key (`decryptMeetingName`).
fn opened_name(session_key: &[u8], sealed: &str) -> String {
    let key = proton_crypto_subtle::hkdf::derive_aes_gcm_key(session_key, &[0; 32], b"aeskey.link.meet.proton").expect("a key");
    let bytes = BASE64_STANDARD.decode(sealed).expect("base64");
    let sealed = proton_crypto_subtle::aead::AesGcmCiphertext::decode(&bytes).expect("a sealed name");
    String::from_utf8(key.decrypt(sealed, Some("metadata.meet.proton")).expect("opened").to_vec()).expect("text")
}

/// A Proton Meet link is made in the web calendar's two requests, and holds all a guest needs: the meeting's key opens
/// with its password, and the name with the key. The password goes to Proton only sealed to the person's own key,
/// signed in Meet's context, and never shows in a log.
#[tokio::test(flavor = "multi_thread")]
async fn a_meet_link_is_made_in_two_requests_and_opens_with_its_password() {
    let fake = calendar().await;
    let meetings = meet(&fake).await;
    let (_core, account) = fake.sign_in().await;

    let conference = account.create_meet_link(CALENDAR, " Lab review ").await.expect("made");
    assert_eq!(fake.requests("GET", "/core/v4/auth/modulus").await.len(), 1);
    let posted = fake.requests("POST", "/meet/v1/meetings").await;
    assert_eq!(posted.len(), 1);
    let body: Value = posted[0].body_json().expect("JSON");

    let address = &message_body_test_addresses()[0];
    assert_eq!(body["AddressID"], json!(address.id.to_string()));
    assert_eq!((&body["Type"], &body["CustomPassword"], &body["ProtonCalendar"]), (&json!(2), &json!(0), &json!(1)));
    assert_eq!(body["SRPModulusID"], "modulus1");
    for none in ["StartTime", "EndTime", "RRule", "Timezone"] {
        assert!(body[none].is_null(), "{none}");
    }
    assert!(body.get("WaitingRoom").is_none(), "sent only behind a flag of Proton's");

    let password = conference.meet_password().expect("a password").to_owned();
    assert_eq!(password.len(), 12);
    assert!(password.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    assert_eq!(conference.id, LINK);
    assert_eq!(conference.url, format!("https://meet.proton.me/join/id-{LINK}#pwd-{password}"));
    assert_eq!(conference.provider, Some(cera_calendar::conference::PROTON_MEET));
    assert_eq!(conference.host.as_deref(), Some(address.email.as_str()));
    assert!(!body.to_string().contains(&password), "the password in the clear");
    assert!(!format!("{conference:?}").contains(&password), "the password in a log");

    let meeting = &meetings.made()[0];
    let key = session_key(meeting, &password).expect("the key opens with the link's password");
    assert_eq!(opened_name(&key, body["Name"].as_str().expect("a name")), "Lab review");
    // Another password does not give the key. It may give something: OpenPGP's password-sealed key packet has no check
    // of its own beyond a valid cipher byte, so about one wrong password in a few hundred "opens" it to a different, useless
    // key; it is never the meeting's.
    assert_ne!(session_key(meeting, "AAAAAAAAAAAA"), Some(key.clone()), "the key opens with the password only");

    let pgp = new_pgp_provider();
    let user = &message_body_test_user_info().keys.0[0];
    let user_key = LocalUserKey { private_key: user.private_key.clone() }
        .unlock_and_assign_key_id(&pgp, user.id.clone(), &message_body_test_user_secret().0)
        .expect("the user key");
    let context = pgp.new_verification_context("pw.link.meet.proton".to_owned(), true, mail_crypto_inbox::proton_crypto::crypto::UnixTimestamp::zero());
    let sealed = pgp
        .new_decryptor()
        .with_decryption_key(&user_key.private_key)
        .with_verification_key(&user_key.public_key)
        .with_verification_context(&context)
        .decrypt(body["Password"].as_str().expect("the password sealed"), DataEncoding::Armor)
        .expect("the password opens with the user's key");
    assert_eq!(sealed.as_bytes(), password.as_bytes());
    assert!(sealed.verification_result().is_ok(), "signed in Meet's context");
}

/// The fake's answers fit the shapes Proton gave on a lab account (`cera-dev contract`).
#[tokio::test(flavor = "multi_thread")]
async fn the_meet_mocks_fit_protons_recorded_answers() {
    let fake = calendar().await;
    let meetings = meet(&fake).await;
    let (_core, account) = fake.sign_in().await;
    account.create_meet_link(CALENDAR, "Lab review").await.expect("made");
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contract");
    let meeting = json!({ "Code": 1000, "Meeting": meetings.made()[0] });
    for (name, mock) in [("auth-modulus", modulus()), ("meet-create", meeting.clone()), ("meet-by-link", meeting)] {
        let recorded = cera_core::contract::recorded(&folder, name).expect("a recorded shape");
        let drift = cera_core::contract::fits(&recorded, &cera_core::contract::shape(&mock));
        assert!(drift.is_empty(), "{name}: {drift:?}");
    }
}

/// The event `n` of the changes sent, as Proton keeps it, served for the next reads of it before any served earlier.
async fn served(fake: &FakeProton, n: usize, key_packet: &Value) -> Value {
    let event = kept(&sent(fake, n).await, key_packet);
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Event": event })))
        .with_priority(u8::try_from(4 - n).expect("a priority"))
        .mount(fake.server())
        .await;
    event
}

fn signed(sent: &Value) -> String {
    sent["Events"][0]["Event"]["SharedEventContent"][0]["Data"].as_str().expect("the signed part").to_owned()
}

/// An event holds its link as the web calendar writes it: the link's ID signed in the clear, the link with its
/// password only in the encrypted part, and a block in its notes for apps that read only those. It reads back with
/// the link and the notes as written, through a title change that renames the meeting with the event's change and
/// asks Proton nothing more; and with the link taken out, neither is left, and the meeting is not asked about.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_holds_its_meet_link_as_the_web_calendar_writes_it() {
    let keyed = crate::calendar::bootstrap();
    let fake = calendar_with(FakeProton::new().await, &keyed).await;
    let meetings = meet(&fake).await;
    let (_core, account) = fake.sign_in().await;
    let conference = account.create_meet_link(CALENDAR, "Lab review").await.expect("made");
    let password = conference.meet_password().expect("a password").to_owned();
    let review = EventFields { description: "Bring the numbers".to_owned(), conference: Some(conference.clone()), ..fields("Lab review", 10, 11) };

    account.create_event(CALENDAR, &review).await.expect("made");
    let created = sent(&fake, 0).await;
    let clear = signed(&created);
    assert!(clear.contains(&format!("X-PM-CONFERENCE-ID;X-PM-PROVIDER=2:{LINK}\r\n")), "{clear}");
    assert!(!created.to_string().contains(&password), "the password in the clear");
    assert!(created["Events"][0]["Event"]["VideoConferencingData"].is_null(), "the meeting has the event's title");
    let key_packet = created["Events"][0]["Event"]["SharedKeyPacket"].clone();

    let first = served(&fake, 0, &key_packet).await;
    let back = account.event(CALENDAR, "ev1").await.expect("read back");
    assert_eq!(back.conference.as_ref(), Some(&conference));
    assert_eq!(back.description, "Bring the numbers", "the block is the link's, not the notes'");
    let ics = sealed_text(&keyed, &first);
    assert!(ics.contains(&format!("X-PM-CONFERENCE-URL;X-PM-HOST={}:", message_body_test_addresses()[0].email)), "{ics}");
    assert!(ics.contains("Join Proton Meet: https://meet.proton.me/join/id-"), "the block in the notes: {ics}");

    let week = (crate::calendar::at(0), crate::calendar::at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
    listing(&fake, &first, 4).await;
    let shown = account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read");
    assert!(shown[0].conference, "a link the event holds");
    assert_eq!(shown[0].description.as_deref(), Some("Bring the numbers"));
    assert!(shown[0].link.as_deref().is_some_and(|link| link.starts_with("https://meet.proton.me/join/id-")));

    let later = EventFields { title: "Lab review, later".to_owned(), ..review.clone() };
    account.update_event(CALENDAR, "ev1", &later).await.expect("renamed");
    let renamed = sent(&fake, 1).await;
    let title = renamed["Events"][0]["Event"]["VideoConferencingData"]["MeetEncryptedTitle"].as_str().expect("the meeting renamed");
    let key = session_key(&meetings.made()[0], &password).expect("the key");
    assert_eq!(opened_name(&key, title), "Lab review, later");
    assert!(signed(&renamed).contains(&format!("X-PM-CONFERENCE-ID;X-PM-PROVIDER=2:{LINK}\r\n")), "the link kept");
    assert!(fake.requests("GET", &format!("/meet/v1/meetings/by-link/{LINK}")).await.is_empty(), "the key was kept");

    served(&fake, 1, &key_packet).await;
    let removed = EventFields { conference: None, ..later };
    account.update_event(CALENDAR, "ev1", &removed).await.expect("taken out");
    let taken = sent(&fake, 2).await;
    assert!(!signed(&taken).contains("X-PM-CONFERENCE"), "{}", signed(&taken));
    assert!(taken["Events"][0]["Event"]["VideoConferencingData"].is_null());
    let last = served(&fake, 2, &key_packet).await;
    let back = account.event(CALENDAR, "ev1").await.expect("read back");
    assert_eq!((back.conference, back.description.as_str()), (None, "Bring the numbers"));
    assert!(!sealed_text(&keyed, &last).contains("meet.proton.me"), "nothing of the link left");
    let asked: Vec<String> = fake.server().received_requests().await.expect("recorded").iter().map(|request| request.url.path().to_owned()).collect();
    assert!(!asked.iter().any(|path| path.starts_with("/api/meet/") && path != "/api/meet/v1/meetings"), "{asked:?}");
}

/// The parts of `event` as kept, the encrypted ones opened with the calendar's key from `bootstrap`, joined and
/// unfolded.
fn sealed_text(bootstrap: &CalendarBootstrap, event: &Value) -> String {
    use mail_crypto_calendar::{CalendarEventDecryptor, EncryptedIcsRef, KeyPacketRef, LockedCalendarKey};
    use mail_crypto_inbox::proton_crypto_account::keys::{LocalAddressKey, UnlockedAddressKeys};
    let pgp = new_pgp_provider();
    let user = &message_body_test_user_info().keys.0[0];
    let user_key = LocalUserKey { private_key: user.private_key.clone() }
        .unlock_and_assign_key_id(&pgp, user.id.clone(), &message_body_test_user_secret().0)
        .expect("the user key");
    let key = &message_body_test_addresses()[0].keys.0[0];
    let address_key = LocalAddressKey {
        private_key: key.private_key.clone(),
        token: key.token.clone(),
        signature: key.signature.clone(),
        flags: key.flags.unwrap_or_default(),
        primary: key.primary,
    }
    .unlock_and_assign_key_id(&pgp, key.id.clone(), &user_key)
    .expect("the address key");
    let address_keys: UnlockedAddressKeys<_> = UnlockedAddressKeys::from(address_key);
    let calendar_key = LockedCalendarKey::from_bootstrap(bootstrap).expect("a key").import(&pgp, &address_keys).expect("the calendar key");
    let packet = event["SharedKeyPacket"].as_str().expect("a key packet");
    let decryptor = CalendarEventDecryptor::for_calendar(&pgp, &address_keys, &calendar_key, KeyPacketRef::from_base64(packet)).expect("its key");
    let mut text = String::new();
    for card in event["SharedEvents"].as_array().into_iter().chain(event["CalendarEvents"].as_array()).flatten() {
        let data = card["Data"].as_str().unwrap_or_default();
        if card["Type"].as_u64().is_some_and(|kind| kind & 1 == 1) {
            let opened = decryptor.decrypt(&pgp, EncryptedIcsRef::from_base64(data), None).expect("opened");
            text.push_str(&String::from_utf8_lossy(opened.as_bytes()));
        } else {
            text.push_str(data);
        }
    }
    text.replace("\r\n ", "")
}

/// Proton's calendar settings, "Add Proton Meet Links Automatically" on (`2`, Proton Meet) or not (`1`, Zoom).
async fn settings(fake: &FakeProton, provider: u8) {
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/user-settings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "CalendarUserSettings": {
            "AutoAddConferenceLink": { "DisplayNotification": 1, "Provider": provider }, "AutoDetectPrimaryTimezone": 1,
            "AutoImportInvite": 0, "DefaultCalendarID": CALENDAR, "DisplaySecondaryTimezone": 0, "DisplayWeekNumber": 1,
            "InviteLocale": null, "PrimaryTimezone": "Europe/Copenhagen", "SecondaryTimezone": null, "ShareBusySchedule": 1,
            "ShowCancelled": 1, "ShowDeclined": 1, "ViewPreference": 2, "WeekLength": 7 } })))
        .mount(fake.server())
        .await;
}

fn invitee(email: &str) -> Invitee {
    Invitee { email: email.to_owned(), optional: false, answer: None }
}

fn with(people: &[&str]) -> EventFields {
    EventFields { attendees: people.iter().map(|email| invitee(email)).collect(), ..fields("Lab review", 10, 11) }
}

/// Proton's "Add Proton Meet Links Automatically" asks for a link when an event is given its first invitees, the
/// calendar's own address not counted, and never when the setting is off, the event has a video link or other
/// invitees had it before: asked with the settings read once, nothing more.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_is_added_automatically_only_as_protons_setting_says() {
    let fake = calendar().await;
    settings(&fake, 2).await;
    let (_core, account) = fake.sign_in().await;
    let own = message_body_test_addresses()[0].email.clone();

    assert!(account.adds_meet_link(CALENDAR, &[], &with(&["ada@example.com"])).await.expect("asked"));
    assert!(!account.adds_meet_link(CALENDAR, &[], &with(&[])).await.expect("asked"), "no invitees");
    assert!(!account.adds_meet_link(CALENDAR, &[], &with(&[&own])).await.expect("asked"), "only the calendar's own address");
    let before = [invitee("bo@example.com")];
    assert!(!account.adds_meet_link(CALENDAR, &before, &with(&["bo@example.com", "ada@example.com"])).await.expect("asked"), "not the first");
    let linked = EventFields { conference: Some(Conference::proton_meet(LINK, "AAAAAAAAAAAA", &own)), ..with(&["ada@example.com"]) };
    assert!(!account.adds_meet_link(CALENDAR, &[], &linked).await.expect("asked"), "a link already");
    let zoom = EventFields { location: "https://example.zoom.us/j/123456789".to_owned(), ..with(&["ada@example.com"]) };
    assert!(!account.adds_meet_link(CALENDAR, &[], &zoom).await.expect("asked"), "a video link already");
    assert_eq!(fake.requests("GET", "/calendar/v1/user-settings").await.len(), 1, "the settings read once");

    let off = calendar().await;
    settings(&off, 1).await;
    let (_other, account) = off.sign_in().await;
    assert!(!account.adds_meet_link(CALENDAR, &[], &with(&["ada@example.com"])).await.expect("asked"), "the setting off");
}

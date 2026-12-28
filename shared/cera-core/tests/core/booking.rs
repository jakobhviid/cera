//! Booking pages against a fake Proton (`cera_core::booking`): a page made as the web calendar makes it, its parts
//! opened here as a guest's browser and the person's other apps open them (the secret with the address's key, the
//! words with the password derived from the secret, each signature in its context), listed, read with its slots,
//! changed and deleted; and an event booked through a page marked as such. The answers' shapes fit the recorded ones
//! (`tests/contract/calendar-booking*.json`).

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use cera_core::booking::{BookingFields, MayMake, MinimumNotice};
use mail_common::test_utils::message_body::{
    message_body_test_addresses, message_body_test_user_info, message_body_test_user_secret,
};
use mail_crypto_inbox::proton_crypto::crypto::{
    DataEncoding, Decryptor as _, DecryptorSync as _, PGPProvider as _, PGPProviderSync, VerifiedData as _, Verifier as _, VerifierSync as _,
};
use mail_crypto_inbox::proton_crypto::new_pgp_provider;
use mail_crypto_inbox::proton_crypto_account::keys::{LocalAddressKey, LocalUserKey};
use serde_json::{Value, json};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, Request, Respond, ResponseTemplate};

use crate::calendar::{CALENDAR, calendar, fields, kept, listing, sent};
use crate::common::FakeProton;

/// The pages the fake keeps, each as Proton gives one page (`APIBooking`).
#[derive(Clone, Default)]
pub(crate) struct Pages(Arc<Mutex<Vec<Value>>>);

impl Pages {
    pub(crate) fn kept(&self) -> Vec<Value> {
        self.0.lock().expect("the pages").clone()
    }
}

/// A page made from what Cera sent, with Proton's own fields: its ID, times, and each slot's ID and key packets.
struct Made(Pages);

impl Respond for Made {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: Value = request.body_json().expect("JSON");
        let mut pages = self.0.0.lock().expect("the pages");
        let id = format!("page{}", pages.len() + 1);
        let slots: Vec<Value> = body["Slots"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(n, slot)| {
                json!({
                    "ID": format!("slot{n}"), "StartTime": slot["StartTime"], "EndTime": slot["EndTime"], "Timezone": slot["Timezone"],
                    "RRule": slot["RRule"], "DetachedSignature": slot["DetachedSignature"], "BookingKeyPacket": "", "SharedKeyPacket": "",
                })
            })
            .collect();
        let page = json!({
            "ID": id, "CalendarID": body["CalendarID"], "BookingUID": body["BookingUID"], "BookingKeySalt": body["BookingKeySalt"],
            "EncryptedSecret": body["EncryptedSecret"], "EncryptedContent": body["EncryptedContent"], "CreateTime": 1_798_000_000,
            "ModifyTime": 1_798_000_000, "Slots": slots, "MinimumNoticeMode": body["MinimumNoticeMode"],
            "ConflictCalendarIDs": body["ConflictCalendarIDs"],
        });
        pages.push(page.clone());
        ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "BookingPage": page }))
    }
}

/// The person's pages, as `GET calendar/v1/booking` lists them: without their slots or conflict calendars.
struct Listed(Pages);

impl Respond for Listed {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        let listed: Vec<Value> = self
            .0
            .kept()
            .into_iter()
            .map(|mut page| {
                if let Some(page) = page.as_object_mut() {
                    page.remove("Slots");
                    page.remove("ConflictCalendarIDs");
                }
                page
            })
            .collect();
        ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "BookingPages": listed }))
    }
}

/// One page read, changed or deleted by its ID; one Proton does not have is refused as Proton refuses it.
struct One(Pages);

impl Respond for One {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let id = request.url.path().rsplit('/').next().unwrap_or_default().to_owned();
        let mut pages = self.0.0.lock().expect("the pages");
        let Some(at) = pages.iter().position(|page| page["ID"] == json!(id)) else {
            return ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "Booking page does not exist" }));
        };
        match request.method.as_str() {
            "DELETE" => {
                pages.remove(at);
                ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 }))
            }
            "PUT" => {
                let body: Value = request.body_json().expect("JSON");
                let page = &mut pages[at];
                for key in ["EncryptedContent", "EncryptedSecret", "MinimumNoticeMode", "ConflictCalendarIDs"] {
                    page[key] = body[key].clone();
                }
                page["Slots"] = body["Slots"].clone();
                ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "BookingPage": page.clone() }))
            }
            _ => ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "BookingPage": pages[at].clone() })),
        }
    }
}

/// Proton keeping booking pages for the test calendar, which is listed as the person's own.
pub(crate) async fn bookings(fake: &FakeProton) -> Pages {
    let me = message_body_test_addresses()[0].email.clone();
    let member = json!({ "ID": "member1", "CalendarID": CALENDAR, "AddressID": "a1", "Email": me, "Name": "Mine", "Color": "#273EB2",
        "Description": "", "Display": 1, "Flags": 1, "Permissions": 127, "Priority": 1 });
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Calendars": [
            { "ID": CALENDAR, "Type": 0, "CreateTime": 1, "Owner": { "Email": me }, "Members": [member] }] })))
        .mount(fake.server())
        .await;
    let pages = Pages::default();
    Mock::given(method("POST")).and(path("/api/calendar/v1/booking")).respond_with(Made(pages.clone())).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/calendar/v1/booking")).respond_with(Listed(pages.clone())).mount(fake.server()).await;
    Mock::given(path_regex(r"^/api/calendar/v1/booking/[^/]+$")).respond_with(One(pages.clone())).mount(fake.server()).await;
    pages
}

/// A weekly page of Monday 9:00 to 11:00 in Copenhagen, the first week of 2027, in half hours.
pub(crate) fn page_fields() -> BookingFields {
    let at = |hour| jiff::civil::date(2027, 1, 4).at(hour, 0, 0, 0).in_tz("Europe/Copenhagen").expect("a time").timestamp().as_second();
    BookingFields {
        calendar_id: CALENDAR.to_owned(),
        title: "Intro call".to_owned(),
        description: " A first talk ".to_owned(),
        location: String::new(),
        with_meet_link: true,
        timezone: "Europe/Copenhagen".to_owned(),
        weekly: true,
        length: 30,
        ranges: vec![(at(9), at(11))],
        minimum_notice: MinimumNotice::TwoHours,
        conflict_calendars: vec![CALENDAR.to_owned()],
    }
}

/// The test address's key, unlocked as the person's other apps unlock it.
fn address_key<P: PGPProviderSync>(pgp: &P) -> mail_crypto_inbox::proton_crypto_account::keys::UnlockedAddressKey<P> {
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

fn shape_fits(name: &str, answer: &Value) {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contract");
    let recorded = cera_core::contract::recorded(&folder, name).expect("a recorded shape");
    let drift = cera_core::contract::fits(&recorded, &cera_core::contract::shape(answer));
    assert!(drift.is_empty(), "{name}: {drift:?}");
}

/// A page made holds all a guest and the person's other apps need, sealed as the web calendar seals it: the secret
/// only in the link and sealed to the address, the words under the password derived from the secret and the salt,
/// every signature in its context. Listed afresh, read with its slots, changed and deleted, each in one request.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_is_made_opened_listed_changed_and_deleted() {
    let fake = calendar().await;
    let pages = bookings(&fake).await;
    let (core, account) = fake.sign_in().await;
    assert_eq!(account.may_make_booking_page().await.expect("asked"), MayMake::Yes, "a paid Mail plan");

    let made = account.create_booking_page(&page_fields()).await.expect("made");
    assert_eq!(made.id, "page1");
    assert_eq!(made.name(), "Intro call");
    let posted = fake.requests("POST", "/calendar/v1/booking").await;
    assert_eq!(posted.len(), 1);
    let body: Value = posted[0].body_json().expect("JSON");
    assert_eq!(body["CalendarID"], CALENDAR);
    assert_eq!((&body["MinimumNoticeMode"], &body["ConflictCalendarIDs"]), (&json!(1), &json!([CALENDAR])));
    let text = body.to_string();
    assert!(!text.contains("Intro call") && !text.contains("first talk"), "the words never in the clear");

    // The link's secret gives the page's ID, as a guest's browser derives it.
    let secret = cera_core::booking::link_secret(&made.link).expect("a secret in the link");
    assert!(made.link.starts_with("https://calendar.proton.me/bookings#"));
    assert!(!text.contains(made.link.rsplit_once('#').expect("#").1), "the secret never reaches Proton in the clear");
    let uid = proton_crypto_subtle::hkdf::derive_aes_gcm_key(&secret, &[], b"bookings.booking_id").expect("derived");
    assert_eq!(body["BookingUID"], json!(BASE64_STANDARD.encode(uid.as_bytes())));
    let uid = body["BookingUID"].as_str().expect("a UID").to_owned();

    // The secret, sealed to the address and signed in its context.
    let pgp = new_pgp_provider();
    let key = address_key(&pgp);
    let context = pgp.new_verification_context(format!("bookings.secret.{CALENDAR}"), true, Default::default());
    let opened = pgp
        .new_decryptor()
        .with_decryption_key(&key.private_key)
        .with_verification_key(&key.public_key)
        .with_verification_context(&context)
        .decrypt(BASE64_STANDARD.decode(body["EncryptedSecret"].as_str().expect("sealed")).expect("base64"), DataEncoding::Bytes)
        .expect("opened");
    assert!(opened.is_verified(), "signed in the secret's context");
    assert_eq!(opened.as_bytes(), secret.as_slice());

    // The words, under the password derived from the secret and the salt, as JSON in the web app's order.
    let salt = BASE64_STANDARD.decode(body["BookingKeySalt"].as_str().expect("a salt")).expect("base64");
    assert_eq!(salt.len(), 32);
    let password = proton_crypto_subtle::hkdf::derive_aes_gcm_key(&secret, &salt, format!("bookings.booking_key.{CALENDAR}").as_bytes()).expect("derived");
    let password = BASE64_STANDARD.encode(password.as_bytes());
    let context = pgp.new_verification_context(format!("bookings.content.{uid}"), true, Default::default());
    let words = pgp
        .new_decryptor()
        .with_passphrase(&password)
        .with_verification_key(&key.public_key)
        .with_verification_context(&context)
        .decrypt(BASE64_STANDARD.decode(body["EncryptedContent"].as_str().expect("sealed")).expect("base64"), DataEncoding::Bytes)
        .expect("opened");
    assert!(words.is_verified(), "signed in the words' context");
    assert_eq!(
        String::from_utf8(words.as_bytes().to_vec()).expect("text"),
        r#"{"description":"A first talk","location":"","summary":"Intro call","withProtonMeetLink":true}"#
    );

    // Four slots of half an hour, weekly, each signed in its context.
    let slots = body["Slots"].as_array().expect("slots");
    assert_eq!(slots.len(), 4);
    let context = pgp.new_verification_context(format!("bookings.slot.{uid}"), true, Default::default());
    for slot in slots {
        assert_eq!(slot["RRule"], "FREQ=WEEKLY");
        assert_eq!(slot["EndTime"].as_i64().expect("an end") - slot["StartTime"].as_i64().expect("a start"), 1800);
        let signed = format!(
            r#"{{"EndTime":{},"RRule":"FREQ=WEEKLY","StartTime":{},"Timezone":"Europe/Copenhagen"}}"#,
            slot["EndTime"], slot["StartTime"]
        );
        let signature = BASE64_STANDARD.decode(slot["DetachedSignature"].as_str().expect("signed")).expect("base64");
        let verified = pgp.new_verifier().with_verification_key(&key.public_key).with_verification_context(&context).verify_detached(signed, signature, DataEncoding::Bytes);
        assert!(verified.is_ok(), "{verified:?}");
    }
    let signature = BASE64_STANDARD.decode(body["CalendarKeySignature"].as_str().expect("signed")).expect("base64");
    assert!(!signature.is_empty(), "the calendar key's fingerprints signed");

    // Listed afresh (another run), each page opened, its link given again.
    drop(account);
    let (_core, account) = fake.restart(core).await;
    let answer = account.booking_answer().await.expect("the list");
    shape_fits("calendar-booking", &answer);
    let listed = account.booking_pages().await.expect("listed");
    assert_eq!(listed.len(), 1);
    let page = &listed[0];
    assert_eq!((page.title.as_str(), page.description.as_str(), page.with_meet_link), ("Intro call", "A first talk", true));
    assert_eq!(page.link, made.link);
    assert!(page.verified, "the secret's and the words' signatures hold");
    assert_eq!(page.minimum_notice, MinimumNotice::TwoHours);
    assert_eq!(account.kept_booking_pages().await, listed, "kept, for the marks and the composer");

    // Read with its slots: the range they make, and its length.
    let read = fake.requests("GET", "/calendar/v1/booking/page1").await.len();
    let details = account.booking_details("page1").await.expect("read");
    assert_eq!(fake.requests("GET", "/calendar/v1/booking/page1").await.len(), read + 1, "one request");
    shape_fits("calendar-booking-page", &json!({ "Code": 1000, "BookingPage": pages.kept()[0] }));
    assert!(details.slots_verified);
    assert_eq!(details.ranges(), page_fields().ranges);
    assert_eq!((details.length(), details.weekly(), details.timezone().as_str()), (30, true, "Europe/Copenhagen"));
    assert_eq!(details.page.conflict_calendars, [CALENDAR]);

    // Changed: the words and the slots sealed anew, the secret as it was; the list kept says so at once.
    let longer = BookingFields { title: "Intro call, longer".to_owned(), length: 60, with_meet_link: false, location: "Room 4".to_owned(), ..BookingFields::of(&details) };
    let secret_before = pages.kept()[0]["EncryptedSecret"].clone();
    let changed = account.update_booking_page(&details, &longer).await.expect("changed");
    let put = fake.requests("PUT", "/calendar/v1/booking/page1").await;
    assert_eq!(put.len(), 1);
    let body: Value = put[0].body_json().expect("JSON");
    assert_eq!(body["EncryptedSecret"], secret_before, "the secret as it was, its signature holding");
    assert_eq!(body["Slots"].as_array().expect("slots").len(), 2, "two hours in hours");
    assert_eq!((changed.title.as_str(), changed.location.as_str(), changed.link.as_str()), ("Intro call, longer", "Room 4", made.link.as_str()));
    assert_eq!(account.kept_booking_pages().await[0].title, "Intro call, longer");
    let again = account.booking_details("page1").await.expect("read again");
    assert_eq!((again.page.title.as_str(), again.page.location.as_str(), again.page.with_meet_link), ("Intro call, longer", "Room 4", false));

    // Deleted: gone from the list kept; a page Proton does not have says so in the web calendar's words.
    account.delete_booking_page("page1").await.expect("deleted");
    assert!(account.kept_booking_pages().await.is_empty());
    assert!(pages.kept().is_empty());
    let gone = account.booking_details("page1").await.expect_err("gone");
    assert!(gone.to_string().contains("This booking page no longer exists."), "{gone}");
}

/// A page is not saved as it stands: Cera says why in the web calendar's words and asks Proton nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_cannot_be_saved_asks_nothing() {
    let fake = calendar().await;
    bookings(&fake).await;
    let (_core, account) = fake.sign_in().await;
    let untitled = BookingFields { title: String::new(), ..page_fields() };
    let refused = account.create_booking_page(&untitled).await.expect_err("refused");
    assert!(refused.to_string().contains("Add a title"), "{refused}");
    let no_time = BookingFields { ranges: Vec::new(), ..page_fields() };
    assert!(account.create_booking_page(&no_time).await.is_err());
    assert!(fake.requests("POST", "/calendar/v1/booking").await.is_empty());
}

/// An event booked through a page carries the page's UID, read for the windows' mark; one made otherwise has none.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_booked_through_a_page_is_marked() {
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    account.create_event(CALENDAR, &fields("Booked: Intro call", 10, 11)).await.expect("made");
    let created = sent(&fake, 0).await;
    let mut event = kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"]);
    // As the web calendar's booking page writes the property into the event's signed part.
    let signed = event["SharedEvents"][0]["Data"].as_str().expect("the signed part").replace("END:VEVENT", "X-PM-BOOKINGUID:niU8kWM1b5ca6_naaSkwYw5j9SWq2JxVFu-lrtYFfSQ=\r\nEND:VEVENT");
    event["SharedEvents"][0]["Data"] = json!(signed);
    listing(&fake, &event, 4).await;
    let from = crate::calendar::at(0);
    let to = from.checked_add(jiff::Span::new().days(1)).expect("a day");
    let found = account.occurrences(CALENDAR, &from, &to).await.expect("read");
    assert_eq!(found.len(), 1);
    let booked = found[0].booked.as_deref().expect("marked as booked");
    assert!(cera_core::booking::same_uid(booked, "niU8kWM1b5ca6/naaSkwYw5j9SWq2JxVFu+lrtYFfSQ="));
}

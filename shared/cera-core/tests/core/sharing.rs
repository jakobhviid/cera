//! Sharing a calendar against a fake Proton (`cera_core::calendar`, "sharing"): an invitation carries the calendar's
//! passphrase key for the invitee and the owner's signature of it, a link opens the calendar as the web calendar's
//! does, and what Proton would refuse is refused before anything is asked.

use base64::Engine as _;
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE};
use cera_core::calendar::{Access, LinkAccess, Standing};
use mail_common::test_utils::message_body::message_body_test_addresses;
use mail_core_common::test_utils::addresses_public::{TEST_OTHER_USER_EMAIL, testdata_address_keys_other_user};
use mail_crypto_inbox::proton_crypto::crypto::{
    AsPublicKeyRef as _, DataEncoding, Decryptor as _, DecryptorSync as _, KeyGenerator as _, KeyGeneratorSync as _, PGPMessage as _,
    PGPProvider as _, PGPProviderSync, SessionKey as _, VerifiedData as _, Verifier as _, VerifierSync as _,
};
use mail_crypto_inbox::proton_crypto::new_pgp_provider;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::calendar::{CALENDAR, bootstrap, calendar_with};
use crate::common::FakeProton;

/// A Proton user the tests share with, whose key is made in the test so what Cera encrypts to it can be opened.
pub(crate) const INVITEE: &str = "invitee@proton.black";

/// The passphrase's ID, which the SDK's bootstrap drops and a full link names.
const PASSPHRASE_ID: &str = "pass1";

/// The test account's calendar `cal1` as its owner's, as Proton lists it.
fn listed() -> Value {
    let me = message_body_test_addresses()[0].email.clone();
    json!({ "Code": 1000, "Calendars": [{ "ID": CALENDAR, "Type": 0, "CreateTime": 1, "Owner": { "Email": me }, "Members": [{
        "ID": "member1", "CalendarID": CALENDAR, "AddressID": message_body_test_addresses()[0].id, "Email": me, "Name": "My calendar",
        "Color": "#273EB2", "Description": "", "Display": 1, "Flags": 1, "Permissions": 127, "Priority": 1 }] }] })
}

/// Proton with the calendar, its people (`members`, the owner among them, and `invitations`) and its links (`urls`),
/// the other test user's keys, and taking invitations and links.
pub(crate) async fn sharing(members: Value, invitations: Value, urls: Value) -> (FakeProton, mail_calendar_api_v1::CalendarBootstrap) {
    let fake = FakeProton::new().await;
    let bootstrap = bootstrap();
    let fake = calendar_with(fake, &bootstrap).await;
    // Proton's own bootstrap has the passphrase's ID, which the SDK's type drops.
    let mut answer = serde_json::to_value(&bootstrap).expect("JSON");
    answer["Code"] = json!(1000);
    answer["Passphrase"]["ID"] = json!(PASSPHRASE_ID);
    answer["CalendarSettings"] = json!({ "DefaultEventDuration": 30 });
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/bootstrap")))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .with_priority(1)
        .mount(fake.server())
        .await;
    Mock::given(method("GET")).and(path("/api/calendar/v1")).respond_with(ResponseTemplate::new(200).set_body_json(listed())).mount(fake.server()).await;
    let me = message_body_test_addresses()[0].email.clone();
    let mut all = vec![json!({ "ID": "member1", "Email": me, "Permissions": 127 })];
    all.extend(members.as_array().cloned().unwrap_or_default());
    for (at, body) in [
        ("members/all", json!({ "Code": 1000, "Members": all })),
        ("invitations", json!({ "Code": 1000, "Invitations": invitations })),
        ("urls", json!({ "Code": 1000, "CalendarUrls": urls })),
    ] {
        Mock::given(method("GET"))
            .and(path(format!("/api/calendar/v1/{CALENDAR}/{at}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(fake.server())
            .await;
    }
    Mock::given(method("POST"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/members")))
        .respond_with(|request: &wiremock::Request| {
            let asked: Value = request.body_json().expect("JSON");
            let invitations: Vec<Value> = asked["Members"]
                .as_array()
                .expect("members")
                .iter()
                .enumerate()
                .map(|(n, member)| json!({ "CalendarInvitationID": format!("inv{n}"), "Email": member["Email"], "Permissions": member["Permissions"], "Status": 0 }))
                .collect();
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Invitations": invitations }))
        })
        .mount(fake.server())
        .await;
    Mock::given(method("POST"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/urls")))
        .respond_with(|request: &wiremock::Request| {
            let mut made: Value = request.body_json().expect("JSON");
            made["CalendarUrlID"] = json!("url1");
            made["CalendarID"] = json!(CALENDAR);
            made["CreateTime"] = json!(1_766_880_000);
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "CalendarUrl": made }))
        })
        .mount(fake.server())
        .await;
    fake.proton.mock_get_keys_all(TEST_OTHER_USER_EMAIL, testdata_address_keys_other_user()).await;
    (fake, bootstrap)
}

/// A key for [`INVITEE`], made here, which Proton gives for the address.
pub(crate) async fn invitee_key<P: PGPProviderSync>(fake: &FakeProton, pgp: &P) -> P::PrivateKey {
    let key = pgp.new_key_generator().with_user_id("Invitee", INVITEE).generate().expect("a key");
    let public = pgp.private_key_to_public_key(&key).expect("its public key");
    let armored = String::from_utf8(pgp.public_key_export(&public, DataEncoding::Armor).expect("exported").as_ref().to_vec()).expect("text");
    let mut keys = testdata_address_keys_other_user();
    keys.address_keys.keys.truncate(1);
    keys.address_keys.keys[0].public_key = armored;
    keys.address_keys.signed_key_list = None;
    fake.proton.mock_get_keys_all(INVITEE, keys).await;
    key
}

/// The calendar's passphrase session key, as the owner's address opens it.
fn passphrase_key(bootstrap: &mail_calendar_api_v1::CalendarBootstrap) -> Vec<u8> {
    let pgp = new_pgp_provider();
    let address = crate::managing::address_key(&pgp);
    let message = pgp
        .pgp_message_import(bootstrap.passphrase.member_passphrases[0].passphrase.as_bytes(), DataEncoding::Armor)
        .expect("the passphrase");
    let key = pgp.new_decryptor().with_decryption_key(&address.private_key).decrypt_session_key(message.as_key_packets()).expect("its key");
    key.export().as_ref().to_vec()
}

/// An invitation as the web calendar sends one: the owner's address, the passphrase key encrypted to the invitee's
/// key, the permission chosen, and the passphrase key signed by the address with the critical context
/// `calendar.sharing.invite`.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_carries_the_passphrase_key_for_the_invitee_and_the_owners_signature() {
    let (fake, bootstrap) = sharing(json!([]), json!([]), json!([])).await;
    let pgp = new_pgp_provider();
    let invitee = invitee_key(&fake, &pgp).await;
    let (_core, account) = fake.sign_in().await;
    let invited = account.share_calendar(CALENDAR, &[INVITEE.to_owned()], Access::Edit).await.expect("shared");
    assert_eq!(invited.len(), 1);
    assert_eq!((invited[0].email.as_str(), invited[0].access, invited[0].standing), (INVITEE, Access::Edit, Standing::Invited));

    let sent: Value = fake.requests("POST", &format!("/calendar/v1/{CALENDAR}/members")).await[0].body_json().expect("JSON");
    assert_eq!(sent["AddressID"], json!(message_body_test_addresses()[0].id));
    let member = &sent["Members"][0];
    assert_eq!(member["Email"], INVITEE);
    assert_eq!(member["Permissions"], 112);

    // The key packet opens, with the invitee's key, to the calendar's passphrase key.
    let packet = BASE64_STANDARD.decode(member["PassphraseKeyPacket"].as_str().expect("a key packet")).expect("base64");
    let opened = pgp.new_decryptor().with_decryption_key(&invitee).decrypt_session_key(&packet).expect("the invitee opens it");
    assert_eq!(opened.export().as_ref(), passphrase_key(&bootstrap).as_slice());
    // The signature is the owner's, over the passphrase key, in its context.
    let address = crate::managing::address_key(&pgp);
    let context = pgp.new_verification_context("calendar.sharing.invite".to_owned(), true, mail_crypto_inbox::proton_crypto::crypto::UnixTimestamp(0));
    pgp.new_verifier()
        .with_verification_key(address.as_public_key())
        .with_verification_context(&context)
        .verify_detached(passphrase_key(&bootstrap), sent["Signature"].as_str().expect("a signature").as_bytes(), DataEncoding::Armor)
        .expect("signed by the owner in the sharing context");
}

/// What Proton would refuse, or the web calendar refuses before asking, is refused with nothing sent: the person's
/// own address, someone already invited, an address that is not one.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_proton_would_refuse_sends_nothing() {
    let invited = json!([{ "CalendarInvitationID": "inv1", "Email": TEST_OTHER_USER_EMAIL, "Permissions": 96, "Status": 0 }]);
    let (fake, _) = sharing(json!([]), invited, json!([])).await;
    let (_core, account) = fake.sign_in().await;
    let me = message_body_test_addresses()[0].email.clone();
    let own = account.share_calendar(CALENDAR, &[me.to_uppercase()], Access::SeeAll).await.expect_err("one's own");
    assert!(own.to_string().contains("You already have access to this calendar"), "{own}");
    let again = account.share_calendar(CALENDAR, &[TEST_OTHER_USER_EMAIL.to_owned()], Access::SeeAll).await.expect_err("invited");
    assert!(again.to_string().contains("Already a member of this calendar"), "{again}");
    let typo = account.share_calendar(CALENDAR, &["jane@proton".to_owned()], Access::SeeAll).await.expect_err("no address");
    assert!(typo.to_string().contains("The address might be misspelled"), "{typo}");
    assert!(fake.requests("POST", &format!("/calendar/v1/{CALENDAR}/members")).await.is_empty());
}

/// The people listed as the web calendar lists them: the owner left out, an accepted invitation left out (it is a
/// member), a pending one and a declined one kept with their words.
#[tokio::test(flavor = "multi_thread")]
async fn the_people_are_listed_as_the_web_calendar_lists_them() {
    let members = json!([{ "ID": "m2", "Email": "a@proton.me", "Permissions": 112 }]);
    let invitations = json!([
        { "CalendarInvitationID": "i1", "Email": "a@proton.me", "Permissions": 112, "Status": 1 },
        { "CalendarInvitationID": "i2", "Email": "b@proton.me", "Permissions": 96, "Status": 0 },
        { "CalendarInvitationID": "i3", "Email": "c@proton.me", "Permissions": 96, "Status": 2 },
    ]);
    let (fake, _) = sharing(members, invitations, json!([])).await;
    let (_core, account) = fake.sign_in().await;
    let sharing = account.calendar_sharing(CALENDAR).await.expect("read");
    let people: Vec<(&str, Access, Option<&str>)> =
        sharing.people.iter().map(|person| (person.email.as_str(), person.access, person.status())).collect();
    assert_eq!(
        people,
        vec![("a@proton.me", Access::Edit, None), ("b@proton.me", Access::SeeAll, Some("Invite sent")), ("c@proton.me", Access::SeeAll, Some("Declined"))]
    );
    // A member's permission and a pending invitation's are each changed with their own request.
    account.change_access(CALENDAR, &sharing.people[0], Access::SeeAll).await.ok();
    account.change_access(CALENDAR, &sharing.people[1], Access::Edit).await.ok();
    assert_eq!(fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/members/m2/permission")).await.len(), 1);
    assert_eq!(fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/invitations/i2")).await.len(), 1);
    // A change to what it already is asks nothing.
    account.change_access(CALENDAR, &sharing.people[0], Access::Edit).await.expect("nothing to do");
    assert_eq!(fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/members/m2/permission")).await.len(), 1);
}

/// A full link as the web calendar makes one: its cache key's hash is of the salt and the key Proton is given
/// encrypted, the passphrase sealed with the key the link carries opens to the calendar's, and the passphrase's ID
/// is named. Read back, the same link is made again from Proton's answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_link_opens_the_calendar_and_is_made_again_from_protons_answer() {
    let (fake, bootstrap) = sharing(json!([]), json!([]), json!([])).await;
    let (_core, account) = fake.sign_in().await;
    let link = account.make_link(CALENDAR, LinkAccess::Full, "Family  ").await.expect("made");
    assert_eq!(link.label.as_deref(), Some("Family"));
    let sent: Value = fake.requests("POST", &format!("/calendar/v1/{CALENDAR}/urls")).await[0].body_json().expect("JSON");
    assert_eq!(sent["AccessLevel"], 1);
    assert_eq!(sent["PassphraseID"], PASSPHRASE_ID);

    let query: std::collections::HashMap<String, String> = url::Url::parse(&link.link).expect("a link").query_pairs().into_owned().collect();
    assert!(link.link.starts_with("https://calendar.proton.me/api/calendar/v1/url/url1/calendar.ics?CacheKey="), "{}", link.link);
    let cache_key = &query["CacheKey"];
    let salt = sent["CacheKeySalt"].as_str().expect("a salt");
    assert_eq!(BASE64_STANDARD.decode(salt).expect("base64").len(), 8);
    let hash = BASE64_STANDARD.encode(Sha256::digest(format!("{salt}{cache_key}").as_bytes()));
    assert_eq!(sent["CacheKeyHash"], hash);

    // The sealed passphrase, opened with the link's key, is the calendar's passphrase.
    let pgp = new_pgp_provider();
    let address = crate::managing::address_key(&pgp);
    let passphrase = pgp
        .new_decryptor()
        .with_decryption_key(&address.private_key)
        .decrypt(bootstrap.passphrase.member_passphrases[0].passphrase.as_bytes(), DataEncoding::Armor)
        .expect("the passphrase");
    let passphrase = BASE64_STANDARD.decode(passphrase.as_bytes()).expect("base64");
    let link_key = BASE64_URL_SAFE.decode(&query["PassphraseKey"]).expect("base64url");
    let sealed = BASE64_STANDARD.decode(sent["EncryptedPassphrase"].as_str().expect("sealed")).expect("base64");
    let opened: Vec<u8> = sealed.iter().zip(link_key.iter().cycle()).map(|(byte, key)| byte ^ key).collect();
    assert_eq!(opened, passphrase);

    // Read back from what Proton keeps, the same link and label.
    let mut kept: Value = sent.clone();
    kept["CalendarUrlID"] = json!("url1");
    kept["CreateTime"] = json!(1_766_880_000);
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/urls")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "CalendarUrls": [kept] })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    let read = account.calendar_sharing(CALENDAR).await.expect("read");
    assert_eq!(read.links.len(), 1);
    assert_eq!((read.links[0].link.as_str(), read.links[0].label.as_deref(), read.links[0].access), (link.link.as_str(), Some("Family"), LinkAccess::Full));
}

/// A limited link names neither the passphrase nor its key.
#[tokio::test(flavor = "multi_thread")]
async fn a_limited_link_carries_no_passphrase() {
    let (fake, _) = sharing(json!([]), json!([]), json!([])).await;
    let (_core, account) = fake.sign_in().await;
    let link = account.make_link(CALENDAR, LinkAccess::Limited, "").await.expect("made");
    assert!(!link.link.contains("PassphraseKey"), "{}", link.link);
    let sent: Value = fake.requests("POST", &format!("/calendar/v1/{CALENDAR}/urls")).await[0].body_json().expect("JSON");
    assert_eq!((sent["AccessLevel"].clone(), sent["EncryptedPassphrase"].clone(), sent["PassphraseID"].clone(), sent["EncryptedPurpose"].clone()),
        (json!(0), Value::Null, Value::Null, Value::Null));
}

/// The people's mocks fit the shapes of Proton's real answers, recorded from a lab account (`cera-dev contract`);
/// the lab's calendars are shared with no one, so the invitations' and links' items are the web calendar's.
#[test]
fn the_sharing_mocks_fit_protons_recorded_answers() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contract");
    let member = json!({ "ID": "m2", "CalendarID": CALENDAR, "AddressID": "a2", "Email": "a@proton.me", "Name": "Theirs",
        "Color": "#273EB2", "Description": "", "Display": 1, "Flags": 1, "Permissions": 112, "Priority": 1 });
    for (name, mock) in [
        ("calendar-members", json!({ "Code": 1000, "Members": [member] })),
        ("calendar-invitations", json!({ "Code": 1000, "Invitations": [] })),
        ("calendar-urls", json!({ "Code": 1000, "CalendarUrls": [] })),
    ] {
        let recorded = cera_core::contract::recorded(&folder, name).expect("a recorded shape");
        let drift = cera_core::contract::fits(&recorded, &cera_core::contract::shape(&mock));
        assert!(drift.is_empty(), "{name}: {drift:?}");
    }
}

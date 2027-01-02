//! An account's contacts against a fake Proton (`cera_core::contacts`).


use std::time::Duration;

use crate::common::FakeProton;
use mail_common::test_utils::message_body::message_body_test_params;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const WAIT: Duration = Duration::from_secs(10);

/// An account with two contacts, as Proton lists them at the account's opening.
pub(crate) async fn two_contacts() -> FakeProton {
    let mut params = message_body_test_params();
    let contact = |id: &str, name: &str| {
        json!({ "ID": id, "Name": name, "UID": format!("proton-web-{id}"), "Size": 100, "CreateTime": 1, "ModifyTime": 1, "LabelIDs": [] })
    };
    let email = |id: &str, contact: &str, address: &str, name: &str| {
        json!({
            "ID": id, "ContactID": contact, "Email": address, "CanonicalEmail": address, "Name": name, "Type": [],
            "Defaults": 1, "IsProton": 0, "LabelIDs": [], "LastUsedTime": 0, "Order": 1,
        })
    };
    params.contacts =
        serde_json::from_value(json!([contact("c-bob", "Bob Builder"), contact("c-alice", "alice Liddell")])).expect("contacts");
    params.emails = serde_json::from_value(json!([
        email("e-bob", "c-bob", "bob@example.com", "Bob Builder"),
        email("e-alice", "c-alice", "alice@example.com", "alice Liddell"),
    ]))
    .expect("emails");
    FakeProton::with(params).await
}

/// An account with two contacts, one contact group and a paid Mail plan, for the group budget tests.
pub(crate) async fn grouped_contacts() -> FakeProton {
    use mail_core_api::services::proton::{Label, LabelId, LabelType};
    let mut params = message_body_test_params();
    params.labels.insert(
        LabelType::ContactGroup,
        vec![Label {
            id: LabelId::from("g-friends"),
            name: "Friends".to_owned(),
            color: "#8080FF".to_owned(),
            label_type: LabelType::ContactGroup,
            ..Label::test_default()
        }],
    );
    let contact = |id: &str, name: &str| {
        json!({ "ID": id, "Name": name, "UID": format!("proton-web-{id}"), "Size": 100, "CreateTime": 1, "ModifyTime": 1, "LabelIDs": [] })
    };
    let email = |id: &str, contact: &str, address: &str, labels: &[&str]| {
        json!({
            "ID": id, "ContactID": contact, "Email": address, "CanonicalEmail": address, "Name": "", "Type": [],
            "Defaults": 1, "IsProton": 0, "LabelIDs": labels, "LastUsedTime": 0, "Order": 1,
        })
    };
    params.contacts = serde_json::from_value(json!([contact("c-bob", "Bob"), contact("c-alice", "Alice")])).expect("contacts");
    params.emails = serde_json::from_value(json!([
        email("e-bob", "c-bob", "bob@example.com", &["g-friends"]),
        email("e-alice", "c-alice", "alice@example.com", &[]),
    ]))
    .expect("emails");
    let mut user = params.user_info.clone().expect("a user");
    user.subscribed = 1;
    params.user_info = Some(user);
    FakeProton::with(params).await
}

/// The list comes from the store, by name whatever its case, with each contact's addresses.
#[tokio::test(flavor = "multi_thread")]
async fn contacts_are_listed_by_name() {
    let fake = two_contacts().await;
    let (_core, account) = fake.sign_in().await;
    let contacts = account.contacts().await.expect("the contacts");
    let names: Vec<(&str, &[String])> = contacts.iter().map(|row| (row.name.as_str(), row.emails.as_slice())).collect();
    assert_eq!(
        names,
        [("alice Liddell", &["alice@example.com".to_owned()][..]), ("Bob Builder", &["bob@example.com".to_owned()][..])]
    );
}

/// A deleted contact leaves the list at once, and Proton is asked to delete it.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_contact_goes() {
    let fake = two_contacts().await;
    Mock::given(method("PUT"))
        .and(path("/api/contacts/v4/contacts/delete"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "Code": 1001,
            // As Proton answers: the code alone (`third_party/patches/0011`).
            "Responses": [{ "ID": "c-bob", "Response": { "Code": 1000 } }],
        })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let bob = account.contacts().await.expect("the contacts").into_iter().find(|row| row.name == "Bob Builder").expect("Bob");

    let pending = account.delete_contacts(&[bob.id]).await.expect("deleted");
    let left: Vec<String> = account.contacts().await.expect("the contacts").into_iter().map(|row| row.name).collect();
    assert_eq!(left, ["alice Liddell"]);
    pending.done(WAIT).await.expect("Proton has it");
    let asked = &fake.requests("PUT", "/contacts/v4/contacts/delete").await[0];
    assert_eq!(asked.body_json::<serde_json::Value>().expect("JSON"), json!({ "IDs": ["c-bob"] }));
}

/// What the fake Proton keeps of the one contact made: the cards last sent.
#[derive(Clone, Default)]
pub(crate) struct Kept(pub(crate) std::sync::Arc<std::sync::Mutex<Value>>);

impl wiremock::Respond for Kept {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let body: Value = request.body_json().expect("JSON");
        let creating = request.method.as_str() == "POST";
        let cards = if creating { body["Contacts"][0]["Cards"].clone() } else { body["Cards"].clone() };
        *self.0.lock().expect("kept") = cards;
        let contact = json!({ "ID": "c-new", "Name": "", "UID": "u", "Size": 1, "CreateTime": 1, "ModifyTime": 1, "LabelIDs": [], "ContactEmails": [] });
        if creating {
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": [{ "Index": 0, "Response": { "Code": 1000, "Contact": contact } }] }))
        } else {
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": contact }))
        }
    }
}

/// The contact's name as Proton's server reads it from the signed card's FN: unescaped ("Jane Doe\\, PhD" is "Jane Doe,
/// PhD").
fn name_of(signed: &str) -> String {
    let written = signed.lines().find_map(|line| line.strip_prefix("FN:")).unwrap_or_default().trim();
    written.replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\")
}

/// Proton's answer for the contact: its name and addresses as its server reads them from the signed card.
pub(crate) struct Serve(pub(crate) Kept);

impl wiremock::Respond for Serve {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        let cards = self.0 .0.lock().expect("kept").clone();
        let signed = cards.as_array().expect("cards").iter().find(|card| card["Type"] == 2).expect("a signed card");
        let text = signed["Data"].as_str().expect("text").to_owned();
        let name = name_of(&text);
        let emails: Vec<Value> = text
            .lines()
            .filter(|line| line.contains(".EMAIL"))
            .map(|line| line.rsplit(':').next().unwrap_or_default().trim().to_owned())
            .enumerate()
            .map(|(n, address)| json!({
                "ID": format!("e{n}"), "ContactID": "c-new", "Email": address, "CanonicalEmail": address, "Name": name,
                "Type": [], "Defaults": 1, "IsProton": 0, "LabelIDs": [], "LastUsedTime": 0, "Order": n + 1,
            }))
            .collect();
        ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": {
            "ID": "c-new", "Name": name, "UID": "u", "Size": 1, "CreateTime": 1, "ModifyTime": 2, "LabelIDs": [],
            "ContactEmails": emails, "Cards": cards,
        } }))
    }
}

/// A contact made and changed: the name and addresses signed for Proton's server, the rest encrypted, and both read
/// back through the SDK's decryption; a change keeps what Cera does not show.
#[tokio::test(flavor = "multi_thread")]
async fn a_contact_is_made_and_changed() {
    use cera_core::contacts::{Birthday, ContactFields, PostalAddress};
    let fake = two_contacts().await;
    let kept = Kept::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("PUT")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(Serve(kept.clone())).mount(fake.server()).await;
    let (_core, account) = fake.sign_in().await;

    let ada = ContactFields {
        name: "Ada Lovelace".to_owned(),
        emails: vec!["ada@example.com".to_owned()],
        phones: vec!["+44 20 7946 0000".to_owned()],
        addresses: vec![PostalAddress {
            street: "12 St James's Square, first floor".to_owned(),
            postal_code: "SW1Y 4JH".to_owned(),
            city: "London".to_owned(),
            region: String::new(),
            country: "United Kingdom".to_owned(),
        }],
        birthday: Some(Birthday::Date { year: Some(1815), month: 12, day: 10 }),
        // Long enough that its line folds.
        picture: Some(cera_core::contacts::ContactPicture::Data { mime: "image/jpeg".to_owned(), data: (0..=255).collect() }),
        organizations: vec![cera_core::contacts::Organization::named("Analytical Engines")],
        notes: vec!["Met at the lab; likes numbers, mostly".to_owned()],
        ..ContactFields::default()
    };
    let id = account.create_contact(&ada).await.expect("made");
    let sent = kept.0.lock().expect("kept").clone();
    let types: Vec<u64> = sent.as_array().expect("cards").iter().map(|card| card["Type"].as_u64().expect("a type")).collect();
    assert_eq!(types, [2, 3]);
    let signed = sent[0]["Data"].as_str().expect("the signed card");
    assert!(signed.contains("FN:Ada Lovelace\r\n") && signed.contains("ITEM1.EMAIL;PREF=1:ada@example.com\r\n"), "{signed}");
    for private in ["Analytical", "London", "1815"] {
        assert!(!sent.to_string().contains(private), "{private} in the clear");
    }

    let card = account.contact(id).await.expect("read back");
    assert_eq!(card.name, "Ada Lovelace");
    assert_eq!(card.emails, ["ada@example.com"]);
    assert_eq!(card.phones, ["+44 20 7946 0000"]);
    assert_eq!(card.organizations, [cera_core::contacts::Organization::named("Analytical Engines")]);
    assert_eq!(card.notes, ["Met at the lab; likes numbers, mostly"]);
    assert_eq!(card.addresses, ada.addresses);
    assert_eq!(card.birthday, ada.birthday);
    assert_eq!(card.picture, ada.picture, "the picture reads back as written");
    assert!(account.contacts().await.expect("the list").iter().any(|row| row.id == id && row.name == "Ada Lovelace"));

    let ada_picture = ada.picture.clone();
    let mut addresses = ada.addresses.clone();
    addresses.push(PostalAddress { city: "Ockham".to_owned(), ..PostalAddress::default() });
    let changed = ContactFields {
        emails: vec!["ada@example.com".to_owned(), "countess@example.com".to_owned()],
        phones: vec![],
        addresses: addresses.clone(),
        birthday: Some(Birthday::Date { year: None, month: 12, day: 10 }),
        ..ada.clone()
    };
    account.update_contact(id, &ada, &changed).await.expect("changed");
    let card = account.contact(id).await.expect("read back");
    assert_eq!(card.emails, ["ada@example.com", "countess@example.com"]);
    assert!(card.phones.is_empty());
    // Proton's SDK reads them sorted.
    assert!(card.addresses.len() == 2 && addresses.iter().all(|address| card.addresses.contains(address)), "{:?}", card.addresses);
    assert_eq!(card.birthday, Some(Birthday::Date { year: None, month: 12, day: 10 }));
    assert_eq!(card.picture, ada_picture, "the picture stays");
    assert_eq!(card.notes, ["Met at the lab; likes numbers, mostly"]);
    let sent = kept.0.lock().expect("kept").clone();
    let signed = sent[0]["Data"].as_str().expect("the signed card");
    assert!(signed.contains("UID:cera-"), "the UID kept: {signed}");
    assert!(signed.contains("ITEM2.EMAIL;PREF=2:countess@example.com\r\n"), "{signed}");
}

/// The properties of the contact `id`'s cards as the store keeps them, as `(kind, line)`, the lines unfolded.
async fn card_lines(account: &cera_core::core::OpenAccount, id: u64) -> Vec<(&'static str, String)> {
    let mut lines = Vec::new();
    for (kind, text) in account.contact_vcards(id).await.expect("the cards") {
        let unfolded = text.replace("\r\n ", "");
        lines.extend(unfolded.lines().filter(|line| !line.starts_with("BEGIN") && !line.starts_with("END")).map(|line| (kind, line.to_owned())));
    }
    lines
}

/// A photo uploaded in Proton's web app (the maintainer's, 2026-12-29: a new contact with a JPEG, shown as initials):
/// the web app writes it in the encrypted and signed card as vCard text, its `data:` URI's comma escaped
/// (`PHOTO;PREF=1:data:image/jpeg;base64\,/9j/...`, as ical.js writes it; read on lab account B from a contact made
/// in the web app). The card's picture, the list's and the senders' are read from it, with nothing asked of Proton.
#[tokio::test(flavor = "multi_thread")]
async fn a_photo_the_web_app_wrote_with_its_comma_escaped_is_read() {
    use cera_core::contacts::{ContactFields, ContactPicture};
    let fake = two_contacts().await;
    let kept = Kept::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(Serve(kept.clone())).mount(fake.server()).await;
    let (_core, account) = fake.sign_in().await;

    let fields = ContactFields { name: "Web Photo".to_owned(), emails: vec!["web@example.com".to_owned()], ..ContactFields::default() };
    let id = account.create_contact_with(&fields, "PHOTO;PREF=1:data:image/jpeg;base64\\,/9j/4AEA\r\n").await.expect("made");
    let lines = card_lines(&account, id).await;
    assert!(
        lines.contains(&("encrypted and signed", "PHOTO;PREF=1:data:image/jpeg;base64\\,/9j/4AEA".to_owned())),
        "the photo as the web app keeps it: {lines:?}"
    );
    let jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x01, 0x00];
    let images = fake.requests("GET", "/core/v4/images").await.len();
    assert_eq!(account.stored_contact_picture(id).await, Some(jpeg.clone()), "the list's picture");
    let read = account.read_contact(id).await.expect("read");
    assert_eq!(read.card.picture, Some(ContactPicture::Data { mime: "image/jpeg".to_owned(), data: jpeg.clone() }));
    assert_eq!(read.picture, Some(jpeg), "the card's picture");
    assert_eq!(fake.requests("GET", "/core/v4/images").await.len(), images, "a picture in the card asks nothing");
}

/// A contact with its name in parts and its work fields, and every rarer field Proton keeps: the name shown made from
/// the parts and signed for Proton's server, the parts and the rest in the encrypted card, all read back; a change of
/// one part writes that alone anew and keeps what it did not change, and a property Cera does not know, as written.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_in_parts_and_the_work_fields_are_written_where_the_web_writes_them_and_kept() {
    use cera_core::contacts::{Birthday, ContactFields, NameParts, Organization};
    let fake = two_contacts().await;
    let kept = Kept::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("PUT")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(Serve(kept.clone())).mount(fake.server()).await;
    let (_core, account) = fake.sign_in().await;

    let jane = ContactFields {
        name_parts: NameParts { prefix: "Prof.".to_owned(), first: "Jane".to_owned(), last: "Doe".to_owned(), suffix: "PhD".to_owned(), ..NameParts::default() },
        emails: vec!["jane@example.com".to_owned()],
        roles: vec!["Supervisor".to_owned()],
        organizations: vec![Organization { name: "University of Southern Denmark".to_owned(), department: "Computer Science".to_owned() }],
        nicknames: vec!["Janie".to_owned()],
        websites: vec!["https://example.com/jane".to_owned()],
        anniversary: Some(Birthday::Date { year: Some(2010), month: 6, day: 12 }),
        gender: Some("Female".to_owned()),
        languages: vec!["da".to_owned()],
        time_zones: vec!["Europe/Copenhagen".to_owned()],
        ..ContactFields::default()
    };
    // A job title with its type and a property of another client's, as another client writes them.
    let id = account.create_contact_with(&jane, "TITLE;TYPE=work:Associate Professor\r\nX-OTHER-APP;X-WHY=1:keep me\r\n").await.expect("made");
    let lines = card_lines(&account, id).await;
    let signed: Vec<&str> = lines.iter().filter(|(kind, _)| *kind == "signed").map(|(_, line)| line.as_str()).collect();
    assert!(signed.contains(&"FN:Prof. Jane Doe\\, PhD"), "the name shown, made from the parts: {signed:?}");
    for private in ["N:", "TITLE", "ROLE", "ORG", "URL", "GENDER", "LANG", "TZ", "NICKNAME", "ANNIVERSARY", "X-OTHER-APP"] {
        assert!(!signed.iter().any(|line| line.starts_with(private)), "{private} is not signed in the clear: {signed:?}");
    }
    let sent = kept.0.lock().expect("kept").to_string();
    for private in ["Associate", "Southern", "Supervisor", "Copenhagen", "Janie", "example.com/jane"] {
        assert!(!sent.contains(private), "{private} in the clear");
    }
    let encrypted: Vec<&str> = lines.iter().filter(|(kind, _)| *kind == "encrypted and signed").map(|(_, line)| line.as_str()).collect();
    assert!(encrypted.contains(&"N:Doe;Jane;;Prof.;PhD"), "{encrypted:?}");
    assert!(encrypted.contains(&"ORG:University of Southern Denmark;Computer Science"), "the department as ORG's unit: {encrypted:?}");

    let card = account.contact(id).await.expect("read back");
    assert_eq!(card.name, "Prof. Jane Doe, PhD");
    assert_eq!(card.name_parts, jane.name_parts);
    assert_eq!(card.titles, ["Associate Professor"]);
    assert_eq!(card.roles, jane.roles);
    assert_eq!(card.organizations, jane.organizations);
    assert_eq!((card.nicknames.as_slice(), card.websites.as_slice()), (jane.nicknames.as_slice(), jane.websites.as_slice()));
    assert_eq!((card.anniversary.as_ref(), card.gender.as_deref()), (jane.anniversary.as_ref(), Some("Female")));
    assert_eq!((card.languages.as_slice(), card.time_zones.as_slice()), (jane.languages.as_slice(), jane.time_zones.as_slice()));
    assert!(account.contacts().await.expect("the list").iter().any(|row| row.id == id && row.name == "Prof. Jane Doe, PhD"));

    // A second degree and a department changed; the name shown, typed by no one, follows the parts.
    let shown = ContactFields::from(card);
    let parts = NameParts { suffix: "PhD, MD".to_owned(), ..shown.name_parts.clone() };
    let name = NameParts::follow(&shown.name, &shown.name_parts, &parts).expect("the name follows the parts");
    let organizations = vec![Organization { department: "Computer Science; Software".to_owned(), ..shown.organizations[0].clone() }];
    let changed = ContactFields { name, name_parts: parts, organizations, ..shown.clone() };
    account.update_contact(id, &shown, &changed).await.expect("changed");
    let lines: Vec<String> = card_lines(&account, id).await.into_iter().map(|(_, line)| line).collect();
    for line in [
        "FN:Prof. Jane Doe\\, PhD\\, MD",
        "N:Doe;Jane;;Prof.;PhD\\, MD",
        "ORG:University of Southern Denmark;Computer Science;Software",
        "TITLE;TYPE=work:Associate Professor",
        "X-OTHER-APP;X-WHY=1:keep me",
        "GENDER:F;Female",
        "ANNIVERSARY:20100612",
        "TZ:Europe/Copenhagen",
    ] {
        assert!(lines.iter().any(|kept| kept == line), "{line} in {lines:#?}");
    }
    let card = account.contact(id).await.expect("read back");
    assert_eq!((card.name.as_str(), card.name_parts.suffix.as_str()), ("Prof. Jane Doe, PhD, MD", "PhD, MD"));
    assert_eq!(card.organizations[0].department, "Computer Science; Software");
}

/// A card with only its name shown (FN), as Proton's web app and many clients make one: saved unchanged, or with
/// another field changed, it gets no N; the name split into its parts and saved, it gets the parts, and the name shown
/// stays as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_with_only_its_name_shown_gets_its_parts_only_when_they_are_saved() {
    use cera_core::contacts::{ContactFields, NameParts};
    let fake = two_contacts().await;
    let kept = Kept::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("PUT")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(Serve(kept.clone())).mount(fake.server()).await;
    let (_core, account) = fake.sign_in().await;

    let only = ContactFields { name: "Prof. Dr. Jane Doe, PhD".to_owned(), emails: vec!["jane@example.com".to_owned()], ..ContactFields::default() };
    let id = account.create_contact(&only).await.expect("made");
    let shown = ContactFields::from(account.contact(id).await.expect("read"));
    assert!(shown.name_parts.is_empty(), "no N: {:?}", shown.name_parts);
    let has_n = |lines: &[(&str, String)]| lines.iter().any(|(_, line)| line.starts_with("N:") || line.starts_with("N;"));
    assert!(!has_n(&card_lines(&account, id).await));

    let numbered = ContactFields { phones: vec!["+45 1234 5678".to_owned()], ..shown.clone() };
    account.update_contact(id, &shown, &numbered).await.expect("changed");
    assert!(!has_n(&card_lines(&account, id).await), "a change of another field writes no N");

    let split = NameParts::split(&numbered.name);
    assert_eq!(split, NameParts { prefix: "Prof. Dr.".to_owned(), first: "Jane".to_owned(), last: "Doe".to_owned(), suffix: "PhD".to_owned(), ..NameParts::default() });
    let parted = ContactFields { name_parts: split.clone(), ..numbered.clone() };
    account.update_contact(id, &numbered, &parted).await.expect("changed");
    let lines = card_lines(&account, id).await;
    assert!(lines.iter().any(|(_, line)| line == "N:Doe;Jane;;Prof. Dr.;PhD"), "{lines:#?}");
    let card = account.contact(id).await.expect("read back");
    assert_eq!((card.name.as_str(), &card.name_parts), ("Prof. Dr. Jane Doe, PhD", &split));
}

/// Proton's answer to a batch of contacts made (`POST contacts/v4/contacts` with several): each card set made a contact,
/// answered as Proton answers (its metadata and addresses, no cards), except a contact named "Refused", which Proton
/// does not take.
pub(crate) struct Batch;

impl wiremock::Respond for Batch {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(batch_answer(&request.body_json().expect("JSON")))
    }
}

/// [`Batch`]'s answer to the request `body`.
pub(crate) fn batch_answer(body: &Value) -> Value {
    let responses: Vec<Value> = body["Contacts"].as_array().expect("contacts").iter().enumerate().map(|(index, contact)| batch_item(index, contact)).collect();
    json!({ "Code": 1001, "Responses": responses })
}

/// Proton's answer for one contact of a batch (`Batch`), as Proton answers (the web app's `AddContactsApiResponse`):
/// the contact's metadata and each address as the web app's `ContactEmail` has it, without the cards, so the SDK cannot
/// read it as a whole contact; or refused when it is named "Refused".
fn batch_item(index: usize, contact: &Value) -> Value {
    let Some(mut answer) = made_whole(contact) else {
        return json!({ "Index": index, "Response": { "Code": 2501, "Error": "Contact is not allowed" } });
    };
    answer.as_object_mut().expect("a contact").remove("Cards");
    for email in answer["ContactEmails"].as_array_mut().expect("addresses") {
        let email = email.as_object_mut().expect("an address");
        email.remove("CanonicalEmail");
        email.remove("IsProton");
    }
    json!({ "Index": index, "Response": { "Code": 1000, "Contact": answer } })
}

/// The contact Proton makes of one card set, whole as `GET contacts/v4/contacts/{id}` serves it (its cards, and each
/// address as the SDK reads it), or `None` for one named "Refused", which Proton does not take.
fn made_whole(contact: &Value) -> Option<Value> {
    let cards = contact["Cards"].clone();
    let signed = cards.as_array().expect("cards").iter().find(|card| card["Type"] == 2).expect("a signed card");
    let text = signed["Data"].as_str().expect("text").to_owned();
    let name = name_of(&text);
    if name == "Refused" {
        return None;
    }
    let uid = text.lines().find_map(|line| line.strip_prefix("UID:")).unwrap_or_default().trim().to_owned();
    let id = format!("c-{uid}");
    let emails: Vec<Value> = text
        .lines()
        .filter(|line| line.contains(".EMAIL"))
        .map(|line| line.rsplit(':').next().unwrap_or_default().trim().to_owned())
        .enumerate()
        .map(|(n, address)| json!({
            "ID": format!("{id}-e{n}"), "ContactID": id, "Email": address, "CanonicalEmail": address, "Name": name,
            "Type": [], "Defaults": 1, "IsProton": 0, "LabelIDs": [], "LastUsedTime": 0, "Order": n + 1,
        }))
        .collect();
    Some(json!({
        "ID": id, "Name": name, "UID": uid, "Size": 1, "CreateTime": 1, "ModifyTime": 1, "LabelIDs": [],
        "ContactEmails": emails, "Cards": cards,
    }))
}

/// What Proton does after contacts are made (`POST contacts/v4/contacts`, answered by `Batch`): its next poll of the
/// contacts' events lists each as made (`Action` 1, the ID alone), and the SDK's event source then asks for each by
/// `GET contacts/v4/contacts/{id}`, as Proton's web app does for a contact event (`packages/mail/store/contacts/index.ts`),
/// whoever made the contact and though the answer to the `POST` already carried it; past six, the SDK loads Proton's
/// list once instead, as the web app does (`third_party/patches/0023`). The fake serves the events, the contacts, and
/// the list and its addresses holding the contacts made (the account's others left out: only the named are read from
/// it; behind a list a test mounts itself), and the test polls (`catch_up`). Returns the IDs announced.
pub(crate) async fn announce_made(server: &MockServer) -> Vec<String> {
    announce_made_and_deleted(server, &[]).await
}

/// [`announce_made`], the poll's event naming the contacts `deleted` too (`Action` 0), after those made.
pub(crate) async fn announce_made_and_deleted(server: &MockServer, deleted: &[&str]) -> Vec<String> {
    use crate::common::{mock_event, quiet_event};
    let mut made: Vec<(String, Value)> = Vec::new();
    for request in server.received_requests().await.expect("recorded") {
        if request.method.as_str() != "POST" || request.url.path() != "/api/contacts/v4/contacts" {
            continue;
        }
        let body: Value = request.body_json().expect("JSON");
        for contact in body["Contacts"].as_array().expect("contacts") {
            if let Some(contact) = made_whole(contact) {
                made.push((contact["ID"].as_str().expect("an ID").to_owned(), contact));
            }
        }
    }
    for (id, contact) in &made {
        Mock::given(method("GET"))
            .and(path(format!("/api/contacts/v4/contacts/{id}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": contact })))
            .mount(server)
            .await;
    }
    let listed: Vec<Value> = made
        .iter()
        .map(|(_, contact)| {
            let mut basic = contact.clone();
            let basic_fields = basic.as_object_mut().expect("a contact");
            basic_fields.remove("Cards");
            basic_fields.remove("ContactEmails");
            basic
        })
        .collect();
    let emails: Vec<Value> = made.iter().flat_map(|(_, contact)| contact["ContactEmails"].as_array().expect("addresses").clone()).collect();
    Mock::given(method("GET"))
        .and(path("/api/contacts/v4/contacts"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Total": listed.len(), "Contacts": listed })))
        .with_priority(2)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/contacts/v4/contacts/emails"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Total": emails.len(), "ContactEmails": emails })))
        .with_priority(2)
        .mount(server)
        .await;
    let actions: Vec<Value> = made
        .iter()
        .map(|(id, _)| json!({ "ID": id, "Action": 1 }))
        .chain(deleted.iter().map(|id| json!({ "ID": id, "Action": 0 })))
        .collect();
    let event = json!({ "Code": 1000, "EventID": "1", "More": false, "Refresh": false, "Contacts": actions });
    mock_event(server, "contacts", "0", event).await;
    for product in ["core", "contacts", "mail"] {
        mock_event(server, product, "1", quiet_event("1")).await;
    }
    made.into_iter().map(|(id, _)| id).collect()
}

/// A `.vcf` of `count` contacts named "Person 0", "Person 1" and so on, each with an address.
pub(crate) fn vcf_of(count: usize) -> String {
    (0..count)
        .map(|n| format!("BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Person {n}\r\nEMAIL;TYPE=INTERNET:person{n}@example.com\r\nTEL:+45 1234 56{n:02}\r\nEND:VCARD\r\n"))
        .collect()
}

/// Past six contacts named by one poll the SDK reads them from Proton's list (`third_party/patches/0023`), which has no
/// cards: a contact Proton's copy has not changed keeps the card the store holds, and one changed since (another
/// `ModifyTime`) is saved as the list has it, without its old card, so its card is fetched when it is read.
#[tokio::test(flavor = "multi_thread")]
async fn a_contact_changed_at_proton_among_many_named_is_kept_without_its_old_card() {
    let fake = two_contacts().await;
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(Batch).mount(fake.server()).await;
    let (_core, account) = fake.sign_in().await;
    let file = cera_core::contacts::read_vcards(vcf_of(8).as_bytes()).expect("a file");
    let imported = account.import_contacts(&file.cards, Duration::from_millis(1), |_, _| true).await;
    assert_eq!(imported.made.len(), 8, "{:?}", imported.stopped);
    let announced = announce_made(fake.server()).await;
    // Proton's list, where Person 0 was renamed since it was made.
    let listed: Vec<Value> = fake.requests("POST", "/contacts/v4/contacts").await.iter()
        .flat_map(|request| batch_answer(&request.body_json().expect("JSON"))["Responses"].as_array().expect("answers").clone())
        .map(|answer| {
            let mut contact = answer["Response"]["Contact"].clone();
            let fields = contact.as_object_mut().expect("a contact");
            fields.remove("ContactEmails");
            if fields["Name"] == "Person 0" {
                fields.insert("Name".to_owned(), json!("Person Zero"));
                fields.insert("ModifyTime".to_owned(), json!(2));
            }
            contact
        })
        .collect();
    assert_eq!(listed.len(), announced.len());
    Mock::given(method("GET"))
        .and(path("/api/contacts/v4/contacts"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Total": listed.len(), "Contacts": listed })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    account.catch_up(WAIT).await.expect("caught up");

    let rows = account.contacts().await.expect("the list");
    let renamed = rows.iter().find(|row| row.name == "Person Zero").expect("renamed as the list has it");
    assert_eq!(renamed.emails, ["person0@example.com"], "its address from the list's addresses");
    let unchanged = rows.iter().find(|row| row.name == "Person 1").expect("kept");
    let before = fake.settled_count().await;
    account.contact(unchanged.id).await.expect("read back");
    assert_eq!(fake.settled_count().await - before, 0, "an unchanged contact keeps its card");
    let card = account.contact(renamed.id).await.expect("read back");
    assert_eq!(card.phones, ["+45 1234 5600"]);
    assert_eq!(fake.settled_count().await - before, 1, "a changed contact's card fetched as it is read");
}

/// A file of contacts is made ten to a request with a pause between, each kept in the store from Proton's own answer,
/// a card Proton refuses is named and the rest go on, and what was made is read back and exported as it was written.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_of_contacts_is_imported_ten_to_a_request_and_kept_from_protons_answer() {
    use cera_core::contacts::read_vcards;
    let fake = two_contacts().await;
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(Batch).mount(fake.server()).await;
    let (_core, account) = fake.sign_in().await;
    let mut text = vcf_of(22);
    text.push_str("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Refused\r\nEND:VCARD\r\n");
    let file = read_vcards(text.as_bytes()).expect("a file");
    assert_eq!(file.cards.len(), 23);

    let gap = Duration::from_millis(60);
    let before = fake.settled_count().await;
    let started = std::time::Instant::now();
    let mut said = Vec::new();
    let imported = account
        .import_contacts(&file.cards, gap, |done, total| {
            said.push((done, total));
            true
        })
        .await;
    let took = started.elapsed();
    assert!(imported.stopped.is_none(), "{:?}", imported.stopped);
    assert_eq!((imported.made.len(), imported.failed.len(), imported.asked, imported.next), (22, 1, 3, 23));
    assert_eq!(imported.failed[0].name, "Refused");
    assert_eq!(imported.failed[0].position, 23);
    assert!(imported.failed[0].why.contains("not allowed"), "{}", imported.failed[0].why);
    assert_eq!(said, [(10, 23), (20, 23), (23, 23)]);
    assert!(took >= gap * 2, "a pause between requests: {took:?}");
    let posts = fake.requests("POST", "/contacts/v4/contacts").await;
    let sizes: Vec<usize> = posts.iter().map(|post| post.body_json::<Value>().expect("JSON")["Contacts"].as_array().expect("contacts").len()).collect();
    assert_eq!(sizes, [10, 10, 3]);
    assert_eq!(fake.settled_count().await - before, 3, "the creating, and nothing else");

    // Kept in the store: listed, read whole and exported with no request.
    let rows = account.contacts().await.expect("the list");
    assert_eq!(rows.len(), 24);
    let person = rows.iter().find(|row| row.name == "Person 7").expect("kept");
    assert_eq!(person.emails, ["person7@example.com"]);
    let card = account.contact(person.id).await.expect("read back");
    assert_eq!(card.phones, ["+45 1234 5607"]);
    let ids: Vec<u64> = imported.made[..2].to_vec();
    let exported = account.export_contacts(&ids).await.expect("exported");
    assert_eq!((exported.count, exported.asked, exported.left_out.len()), (2, 0, 0));
    assert_eq!(exported.text.matches("BEGIN:VCARD").count(), 2);
    let again = read_vcards(exported.text.as_bytes()).expect("read back");
    assert_eq!(again.cards.iter().map(|card| card.name.as_str()).collect::<Vec<_>>(), ["Person 0", "Person 1"]);
    assert!(exported.text.contains("TEL:+45 1234 5600"), "{}", exported.text);
    assert_eq!(fake.settled_count().await - before, 3, "exporting a card the store has asks nothing");
}

/// An import the person stops goes no further, and one that Proton cannot be reached for says where to go on from.
#[tokio::test(flavor = "multi_thread")]
async fn an_import_stops_when_asked_and_says_where_it_got_to_when_it_cannot_go_on() {
    use cera_core::contacts::read_vcards;
    let fake = two_contacts().await;
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(Batch).up_to_n_times(1).mount(fake.server()).await;
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(ResponseTemplate::new(503)).mount(fake.server()).await;
    let (_core, account) = fake.sign_in().await;
    let file = read_vcards(vcf_of(25).as_bytes()).expect("a file");

    let stopped = account.import_contacts(&file.cards, Duration::from_millis(5), |_, _| false).await;
    assert_eq!((stopped.made.len(), stopped.next, stopped.asked), (10, 10, 1));
    assert!(stopped.stopped.is_none());

    let failed = account.import_contacts(&file.cards[stopped.next..], Duration::from_millis(5), |_, _| true).await;
    assert!(failed.made.is_empty() && failed.stopped.is_some(), "{failed:?}");
    assert_eq!(failed.next, 0, "nothing of those was tried");
}

/// A change made on another device that the store has not had yet (the event loop's next poll would bring it)
/// survives a change made in Cera from the older card: a field the person left as shown takes what Proton has now.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_made_elsewhere_is_kept() {
    use cera_core::contacts::ContactFields;
    let fake = two_contacts().await;
    let kept = Kept::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("PUT")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(Serve(kept.clone())).mount(fake.server()).await;
    let (_core, account) = fake.sign_in().await;
    let grace = ContactFields { name: "Grace Hopper".to_owned(), emails: vec!["grace@example.com".to_owned()], ..ContactFields::default() };
    let id = account.create_contact(&grace).await.expect("made");

    // The other device's cards, made here, become what Proton keeps, while the store has the card before them.
    let with_phone = ContactFields { phones: vec!["+1 202 555 0100".to_owned()], ..grace.clone() };
    account.update_contact(id, &grace, &with_phone).await.expect("the phone number");
    let elsewhere = kept.0.lock().expect("kept").clone();
    account.update_contact(id, &with_phone, &grace).await.expect("back as it was");
    *kept.0.lock().expect("kept") = elsewhere;
    let shown: ContactFields = account.contact(id).await.expect("the card").into();
    assert!(shown.phones.is_empty(), "the store has not had the other device's change");

    let renamed = ContactFields { name: "Grace Brewster Hopper".to_owned(), ..shown.clone() };
    account.update_contact(id, &shown, &renamed).await.expect("renamed");
    let card = account.contact(id).await.expect("read back");
    assert_eq!(card.name, "Grace Brewster Hopper");
    assert_eq!(card.emails, ["grace@example.com"]);
    assert_eq!(card.phones, ["+1 202 555 0100"], "the other device's phone number stays");
}

/// Contact groups: listed from the store with their members, made, filled and emptied by address, and deleted, as
/// the web app does, each change in the store at once and asked of Proton once.
#[tokio::test(flavor = "multi_thread")]
async fn contact_groups_are_made_filled_and_deleted() {
    use mail_core_api::services::proton::{Label, LabelId, LabelType};
    let mut params = message_body_test_params();
    params.labels.insert(
        LabelType::ContactGroup,
        vec![Label {
            id: LabelId::from("g-friends"),
            name: "Friends".to_owned(),
            color: "#8080FF".to_owned(),
            label_type: LabelType::ContactGroup,
            ..Label::test_default()
        }],
    );
    let contact = |id: &str, name: &str| {
        json!({ "ID": id, "Name": name, "UID": format!("proton-web-{id}"), "Size": 100, "CreateTime": 1, "ModifyTime": 1, "LabelIDs": [] })
    };
    let email = |id: &str, contact: &str, address: &str, labels: &[&str]| {
        json!({
            "ID": id, "ContactID": contact, "Email": address, "CanonicalEmail": address, "Name": "", "Type": [],
            "Defaults": 1, "IsProton": 0, "LabelIDs": labels, "LastUsedTime": 0, "Order": 1,
        })
    };
    params.contacts = serde_json::from_value(json!([contact("c-bob", "Bob"), contact("c-alice", "Alice")])).expect("contacts");
    params.emails = serde_json::from_value(json!([
        email("e-bob", "c-bob", "bob@example.com", &["g-friends"]),
        email("e-alice", "c-alice", "alice@example.com", &[]),
    ]))
    .expect("emails");
    // A paid Mail plan, as contact groups need.
    let mut user = params.user_info.clone().expect("a user");
    user.subscribed = 1;
    params.user_info = Some(user);
    let fake = FakeProton::with(params).await;
    let work = json!({ "ID": "g-work", "Name": "Work", "Path": "Work", "Color": "#DB60D6", "Type": 2, "Display": 1, "Order": 2, "Sticky": 0, "Notify": 0 });
    let batch = |id: &str| json!({ "Code": 1001, "Responses": [{ "ID": id, "Response": { "Code": 1000 } }] });
    let mocks = [
        ("POST", "/api/core/v4/labels".to_owned(), json!({ "Code": 1000, "Label": work })),
        ("PUT", "/api/contacts/v4/contacts/emails/label".to_owned(), batch("e-alice")),
        ("PUT", "/api/contacts/v4/contacts/emails/unlabel".to_owned(), batch("e-bob")),
        ("DELETE", "/api/core/v4/labels/g-work".to_owned(), json!({ "Code": 1000 })),
    ];
    for (verb, at, answer) in mocks {
        Mock::given(method(verb)).and(path(at)).respond_with(ResponseTemplate::new(200).set_body_json(answer)).expect(1).mount(fake.server()).await;
    }
    let (_core, account) = fake.sign_in().await;
    async fn groups(account: &cera_core::core::OpenAccount) -> Vec<(String, usize)> {
        let groups = account.contact_groups().await.expect("the groups");
        groups.into_iter().map(|group| (group.name, group.members)).collect()
    }
    assert!(account.can_edit_contact_groups().await.expect("the plan"));
    assert_eq!(groups(&account).await, [("Friends".to_owned(), 1)]);
    let contacts = account.contacts().await.expect("contacts");
    let id = |name: &str| contacts.iter().find(|row| row.name == name).expect("the contact").id;
    let (alice, bob) = (id("Alice"), id("Bob"));
    assert_eq!(account.contact_group_members("g-friends").await.expect("members"), [bob], "the window lists a group's contacts from the store");
    assert!(account.contact_group_members("g-nobody").await.expect("members").is_empty());

    let created = account.create_contact_group("Work ", "#DB60D6").await.expect("made");
    assert_eq!(created, "g-work");
    let asked: Value = fake.requests("POST", "/core/v4/labels").await[0].body_json().expect("JSON");
    assert_eq!(asked, json!({ "Name": "Work", "Color": "#DB60D6", "Type": 2 }));
    assert_eq!(groups(&account).await, [("Friends".to_owned(), 1), ("Work".to_owned(), 0)]);

    let addresses = ["Alice@Example.com".to_owned()];
    account.set_contact_group(alice, "g-work", &addresses, true).await.expect("in");
    account.set_contact_group(alice, "g-work", &addresses, true).await.expect("in already: nothing asked");
    let asked: Value = fake.requests("PUT", "/contacts/v4/contacts/emails/label").await[0].body_json().expect("JSON");
    assert_eq!(asked, json!({ "LabelID": "g-work", "ContactEmailIDs": ["e-alice"] }));
    let alice_groups = account.contact_addresses(alice).await.expect("Alice's addresses");
    assert_eq!(alice_groups[0].groups, ["g-work"]);

    account.set_contact_group(bob, "g-friends", &["bob@example.com".to_owned()], false).await.expect("out");
    assert!(account.contact_addresses(bob).await.expect("Bob's addresses")[0].groups.is_empty());
    assert_eq!(groups(&account).await, [("Friends".to_owned(), 0), ("Work".to_owned(), 1)]);
    assert_eq!(account.contact_group_members("g-work").await.expect("members"), [alice]);
    assert!(account.contact_group_members("g-friends").await.expect("members").is_empty());

    account.delete_contact_group("g-work").await.expect("deleted");
    assert_eq!(groups(&account).await, [("Friends".to_owned(), 0)]);
}

/// A card's picture on the web is fetched once by the contacts' fill, through Proton's image proxy at the address the
/// card gives, `http` as `http` as the web app asks, whatever the person's proxy and remote-content settings
/// (maintainer, 2026-12-29), and kept: the list's picture
/// and the card's then come from the store. One the proxy could not get is remembered, so a second fill asks for
/// neither; one at an address that is not on the web is never asked for.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_on_the_web_is_fetched_once_by_the_fill_and_kept() {
    use mail_common::test_utils::init::DEFAULT_MAIL_SETTINGS;
    let mut params = message_body_test_params();
    let mut settings = DEFAULT_MAIL_SETTINGS.clone();
    settings.image_proxy = 0; // The proxy off: the fill asks Proton's proxy all the same, never the site.
    settings.hide_remote_images = true;
    params.mail_settings = Some(settings);
    let card = |n: usize, photo: &str| format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Person {n}\r\n{photo}\r\nEND:VCARD\r\n");
    let cards = vec![
        card(0, "PHOTO;VALUE=uri:http://example.com/a.jpg"),
        card(1, "PHOTO:https://example.com/gone.jpg"),
        card(2, "PHOTO:data:image/jpeg;base64,/9j/4AEA"),
        card(3, "PHOTO:file:///etc/passwd"),
        card(4, "PHOTO;VALUE=uri:http://example.com/a.jpg"),
    ];
    let fake = contacts_with_cards_in(params, cards).await;
    Mock::given(method("GET"))
        .and(path("/api/core/v4/images"))
        .and(wiremock::matchers::query_param("Url", "http://example.com/a.jpg"))
        .respond_with(ResponseTemplate::new(200).insert_header("Content-Type", "image/jpeg").set_body_bytes(b"\xff\xd8\xffjpeg".to_vec()))
        .expect(1)
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path("/api/core/v4/images"))
        .and(wiremock::matchers::query_param("Url", "https://example.com/gone.jpg"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let rows = listed(&account, 5).await;
    let id = |n: usize| rows.iter().find(|row| row.name == format!("Person {n}")).expect("listed").id;

    let filled = account.fill_contact_cards(Duration::ZERO).await.expect("filled");
    assert_eq!((filled.kept, filled.pictures, filled.pictures_asked, filled.pictures_left), (5, 1, 2, 1), "{filled:?}");
    assert_eq!(fake.requests("GET", "/core/v4/images").await.len(), 2, "each address once, two contacts sharing one");
    assert_eq!(account.stored_contact_picture(id(0)).await.as_deref(), Some(&b"\xff\xd8\xffjpeg"[..]));
    assert_eq!(account.stored_contact_picture(id(4)).await.as_deref(), Some(&b"\xff\xd8\xffjpeg"[..]), "the same picture");
    assert_eq!(account.stored_contact_picture(id(1)).await, None, "the proxy could not get it");
    assert_eq!(account.stored_contact_picture(id(2)).await.as_deref(), Some(&[0xFF, 0xD8, 0xFF, 0xE0, 0x01, 0x00][..]));
    assert_eq!(account.stored_contact_picture(id(3)).await, None, "not on the web");
    let read = account.read_contact(id(0)).await.expect("read");
    assert_eq!(read.card.picture, Some(cera_core::contacts::ContactPicture::Remote("http://example.com/a.jpg".to_owned())));
    assert_eq!(read.picture.as_deref(), Some(&b"\xff\xd8\xffjpeg"[..]), "the card draws the kept picture");

    let before = fake.requests("GET", "/core/v4/images").await.len();
    let again = account.fill_contact_cards(Duration::ZERO).await.expect("filled again");
    assert_eq!(again, cera_core::contacts::Filled { pictures_left: 1, ..Default::default() }, "the one not got is told, not asked");
    assert_eq!(fake.requests("GET", "/core/v4/images").await.len(), before, "nothing asked again");
}

/// The contacts as the store lists them, once it lists `count`: the first sync of the list runs as the account opens,
/// and a fill begun before it ends would find fewer contacts than a test made.
pub(crate) async fn listed(account: &cera_core::core::OpenAccount, count: usize) -> Vec<cera_core::contacts::ContactRow> {
    let started = tokio::time::Instant::now();
    loop {
        let rows = account.contacts().await.expect("the contacts");
        if rows.len() >= count {
            return rows;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "the store lists {} contacts of {count}", rows.len());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The maintainer's case (2026-12-29: 438 contacts, every card kept, the fill asking nothing, a photo on the web shown
/// as initials): cards kept before the fill (opened, or an earlier version's fill) still have their pictures on the
/// web fetched, since the fill reads every card the store keeps, not only those it fetched; and a picture an earlier
/// version could not take (asked over `https` at a site with only `http`, or answered with a type that did not say
/// `image/`) is asked once again under the rules of now, then kept, whatever type the site named.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_not_got_under_earlier_rules_is_asked_once_again() {
    let card = |n: usize, photo: &str| format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Person {n}\r\n{photo}\r\nEND:VCARD\r\n");
    let cards = vec![card(0, "PHOTO:http://example.com/old-site.jpg"), card(1, "PHOTO;VALUE=uri:https://example.com/typed.jpg")];
    let fake = contacts_with_cards_in(message_body_test_params(), cards).await;
    let jpeg = b"\xff\xd8\xff\xe0jpeg".to_vec();
    // The site has only `http`: asked over `https`, the proxy gets nothing.
    Mock::given(method("GET"))
        .and(path("/api/core/v4/images"))
        .and(wiremock::matchers::query_param("Url", "https://example.com/old-site.jpg"))
        .respond_with(ResponseTemplate::new(200))
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path("/api/core/v4/images"))
        .and(wiremock::matchers::query_param("Url", "http://example.com/old-site.jpg"))
        .respond_with(ResponseTemplate::new(200).insert_header("Content-Type", "image/jpeg").set_body_bytes(jpeg.clone()))
        .mount(fake.server())
        .await;
    // A site that names no picture type for its picture.
    Mock::given(method("GET"))
        .and(path("/api/core/v4/images"))
        .and(wiremock::matchers::query_param("Url", "https://example.com/typed.jpg"))
        .respond_with(ResponseTemplate::new(200).insert_header("Content-Type", "application/octet-stream").set_body_bytes(jpeg.clone()))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let rows = listed(&account, 2).await;
    // Every card kept before the fill, as the card's opening keeps it.
    for row in &rows {
        account.read_contact(row.id).await.expect("read");
    }
    assert_eq!(account.contacts_without_cards().await.expect("counted"), 0, "every card kept");
    // What an earlier version kept: both tried lately, neither got.
    account.web_pictures_not_got_under_earlier_rules(&["https://example.com/typed.jpg", "http://example.com/old-site.jpg"]).await;

    let images = fake.requests("GET", "/core/v4/images").await.len();
    let filled = account.fill_contact_cards(Duration::ZERO).await.expect("filled");
    assert_eq!((filled.asked, filled.kept, filled.pictures_asked, filled.pictures, filled.pictures_left), (2, 0, 2, 2, 0), "{filled:?}");
    assert_eq!(fake.requests("GET", "/core/v4/images").await.len() - images, 2, "each asked once again");
    for row in &rows {
        assert_eq!(account.stored_contact_picture(row.id).await, Some(jpeg.clone()), "{} has its picture", row.name);
    }

    let images = fake.requests("GET", "/core/v4/images").await.len();
    let again = account.fill_contact_cards(Duration::ZERO).await.expect("filled again");
    assert_eq!(again, cera_core::contacts::Filled::default(), "{again:?}");
    assert_eq!(fake.requests("GET", "/core/v4/images").await.len(), images, "nothing asked again");
}

/// A contact made at Proton (on the web, say) arrives with Proton's next poll of the contacts' events, which rings the
/// watch the Contacts window holds, so it lists the store again: the window asks Proton nothing itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_contact_made_elsewhere_rings_the_watch_within_a_poll() {
    use crate::common::{mock_event, quiet_event};
    let fake = two_contacts().await;
    let (_core, account) = fake.sign_in().await;
    let mut watch = account.watch_contacts().await.expect("a watch");
    assert_eq!(account.contacts().await.expect("the list").len(), 2);

    let carol = json!({
        "ID": "c-carol", "Name": "Carol Danvers", "UID": "proton-web-c-carol", "Size": 100, "CreateTime": 2, "ModifyTime": 2, "LabelIDs": [],
        "Cards": [],
        "ContactEmails": [{
            "ID": "e-carol", "ContactID": "c-carol", "Email": "carol@example.com", "CanonicalEmail": "carol@example.com", "Name": "Carol Danvers",
            "Type": [], "Defaults": 1, "IsProton": 0, "LabelIDs": [], "LastUsedTime": 0, "Order": 1,
        }],
    });
    Mock::given(method("GET"))
        .and(path("/api/contacts/v4/contacts/c-carol"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": carol })))
        .expect(1)
        .mount(fake.server())
        .await;
    let event = json!({ "Code": 1000, "EventID": "1", "More": false, "Refresh": false, "Contacts": [{ "ID": "c-carol", "Action": 1 }] });
    mock_event(fake.server(), "contacts", "0", event).await;
    for product in ["core", "contacts", "mail"] {
        mock_event(fake.server(), product, "1", quiet_event("1")).await;
    }
    account.catch_up(WAIT).await.expect("caught up");
    tokio::time::timeout(WAIT, watch.next()).await.expect("the watch rang");
    let rows = account.contacts().await.expect("the list");
    let carol = rows.iter().find(|row| row.name == "Carol Danvers").expect("Carol is listed");
    assert_eq!(carol.emails, ["carol@example.com"]);
    assert_eq!(account.stored_contact_picture(carol.id).await, None, "no card kept, so no picture, and none asked for");
    assert!(fake.requests("GET", "/contacts/v4/contacts/c-carol").await.len() <= 1);
}

/// What Undo does for an edit: the card written back from what it became to what it was, by the same `update_contact`.
/// A field the edit did not touch is Proton's as it is now, so a change made elsewhere in between is kept.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_is_taken_back_by_writing_the_card_as_it_was() {
    use cera_core::contacts::ContactFields;
    let fake = two_contacts().await;
    let kept = Kept::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("PUT")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(Serve(kept.clone())).mount(fake.server()).await;
    let (_core, account) = fake.sign_in().await;
    let grace = ContactFields {
        name: "Grace Hopper".to_owned(),
        emails: vec!["grace@example.com".to_owned()],
        organizations: vec![cera_core::contacts::Organization::named("US Navy")],
        ..ContactFields::default()
    };
    let id = account.create_contact(&grace).await.expect("made");
    let renamed = ContactFields { name: "Rear Admiral Hopper".to_owned(), phones: vec!["+1 202 555 0100".to_owned()], ..grace.clone() };
    account.update_contact(id, &grace, &renamed).await.expect("changed");
    assert_eq!(account.contact(id).await.expect("card").name, "Rear Admiral Hopper");

    account.update_contact(id, &renamed, &grace).await.expect("taken back");
    let card = account.contact(id).await.expect("card");
    assert_eq!((card.name.as_str(), card.phones.len(), card.organizations.as_slice()), ("Grace Hopper", 0, &[cera_core::contacts::Organization::named("US Navy")][..]));
    assert_eq!(ContactFields::from(card), grace);
}

/// Undo is offered only while the contact is as the change left it: a field the change set, set again elsewhere since,
/// says so, a field it did not set does not, and a contact deleted since is gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_is_taken_back_only_while_the_contact_is_as_it_was_left() {
    use cera_core::contacts::{ContactFields, UndoStanding};
    let fake = two_contacts().await;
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
    let nothing = ContactFields::default();
    let grace = ContactFields { name: "Grace Hopper".to_owned(), emails: vec!["grace@example.com".to_owned()], ..nothing.clone() };
    let id = account.create_contact(&grace).await.expect("made");
    assert_eq!(account.standing(id, &grace, &nothing).await.expect("standing"), UndoStanding::AsLeft, "a contact as it was made");

    let renamed = ContactFields { name: "Rear Admiral Hopper".to_owned(), ..grace.clone() };
    account.update_contact(id, &grace, &renamed).await.expect("renamed");
    assert_eq!(account.standing(id, &renamed, &grace).await.expect("standing"), UndoStanding::AsLeft, "as the edit left it");

    // Another device sets a field the edit did not set: Undo loses nothing of it.
    let with_phone = ContactFields { phones: vec!["+1 202 555 0100".to_owned()], ..renamed.clone() };
    account.update_contact(id, &renamed, &with_phone).await.expect("a number, elsewhere");
    assert_eq!(account.standing(id, &renamed, &grace).await.expect("standing"), UndoStanding::AsLeft, "another field changed");
    assert_eq!(account.standing(id, &grace, &nothing).await.expect("standing"), UndoStanding::Changed, "made as Grace Hopper, since renamed");

    // Another device sets the field the edit set.
    let again = ContactFields { name: "Grace Brewster Hopper".to_owned(), ..with_phone.clone() };
    account.update_contact(id, &with_phone, &again).await.expect("renamed elsewhere");
    assert_eq!(account.standing(id, &renamed, &grace).await.expect("standing"), UndoStanding::Changed, "the name changed since");

    account.delete_contacts(&[id]).await.expect("deleted").done(WAIT).await.expect("Proton has it");
    assert_eq!(account.standing(id, &renamed, &grace).await.expect("standing"), UndoStanding::Gone, "deleted elsewhere");
}

/// An account with `count` contacts, each with one address and a card in the clear (a name, a telephone number and
/// a picture), which Proton serves fifty to a page from its export (`contacts/v4/contacts/export`) and one at a time
/// by ID, as Proton's server does.
pub(crate) async fn many_contacts(count: usize) -> FakeProton {
    let card = |n: usize| {
        format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Person {n}\r\nTEL:+45 1000 {n:04}\r\nPHOTO:data:image/jpeg;base64,/9j/4AAQ\r\nEND:VCARD\r\n")
    };
    contacts_with_cards((0..count).map(card).collect()).await
}

/// An account with a contact for each of `cards` (`c-0000` on, named "Person N", at `personN@example.com`), each
/// card given in the clear, by Proton's export and by the contact's own fetch.
pub(crate) async fn contacts_with_cards(cards: Vec<String>) -> FakeProton {
    contacts_with_cards_in(message_body_test_params(), cards).await
}

/// [`contacts_with_cards`] on an account made from `params` (its mail, its settings).
pub(crate) async fn contacts_with_cards_in(params: mail_common::test_utils::init::Params, cards: Vec<String>) -> FakeProton {
    contacts_with_cards_as(None, params, cards).await
}

/// [`contacts_with_cards_in`] for the account whose user ID is `user_id` (`FakeProton::with_user`), so that two such
/// accounts are two accounts to Cera; none is the one every fake shares.
pub(crate) async fn contacts_with_cards_as(user_id: Option<&str>, mut params: mail_common::test_utils::init::Params, cards: Vec<String>) -> FakeProton {
    let count = cards.len();
    let id = |n: usize| format!("c-{n:04}");
    let contacts: Vec<Value> = (0..count)
        .map(|n| json!({ "ID": id(n), "Name": format!("Person {n}"), "UID": format!("u-{n}"), "Size": 100, "CreateTime": 1, "ModifyTime": 1, "LabelIDs": [] }))
        .collect();
    let emails: Vec<Value> = (0..count)
        .map(|n| {
            // The card's own address when it gives one, else `personN@example.com`.
            let address = cards[n].lines().find_map(|line| line.trim().strip_prefix("EMAIL:")).map_or_else(|| format!("person{n}@example.com"), str::to_owned);
            json!({
                "ID": format!("e-{n:04}"), "ContactID": id(n), "Email": address, "CanonicalEmail": address,
                "Name": format!("Person {n}"), "Type": [], "Defaults": 1, "IsProton": 0, "LabelIDs": [], "LastUsedTime": 0, "Order": 1,
            })
        })
        .collect();
    params.contacts = serde_json::from_value(Value::Array(contacts.clone())).expect("contacts");
    params.emails = serde_json::from_value(Value::Array(emails)).expect("emails");
    let fake = match user_id {
        Some(user_id) => FakeProton::with_user(params, user_id).await,
        None => FakeProton::with(params).await,
    };
    let cards = move |n: usize| json!([{ "Type": 0, "Data": cards[n], "Signature": null }]);
    let full: Vec<Value> = contacts
        .into_iter()
        .enumerate()
        .map(|(n, mut contact)| {
            contact["Cards"] = cards(n);
            contact["ContactEmails"] = json!([]);
            contact
        })
        .collect();
    Mock::given(method("GET"))
        .and(path("/api/contacts/v4/contacts/export"))
        .respond_with(Exported(full.clone()))
        .mount(fake.server())
        .await;
    for (n, contact) in full.into_iter().enumerate() {
        Mock::given(method("GET"))
            .and(path(format!("/api/contacts/v4/contacts/{}", id(n))))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": contact })))
            .mount(fake.server())
            .await;
    }
    fake
}

/// An account with 2,500 contacts and 3,000 addresses, served in pages of 1,000. The unpaged mocks made by
/// `FakeProton::with` are satisfied by the test's one-item probes; the sync itself uses these paged mocks.
pub(crate) async fn large_contacts() -> FakeProton {
    contacts_in_pages(2500, 3000).await
}

/// An account with `count` contacts and `addresses` addresses (each contact's own, the rest a second address of the
/// first contacts), synced in Proton's pages of 1000. Names are varied as a real list's are: first names and surnames
/// drawn from a few dozen, Danish letters and accents among them.
pub(crate) async fn contacts_in_pages(count: usize, addresses: usize) -> FakeProton {
    const FIRST: [&str; 12] = ["Anna", "Bo", "Søren", "Åse", "Éric", "Mette", "Lars", "Ida", "Ægir", "Zoe", "Mads", "Karen"];
    const LAST: [&str; 10] = ["Berg", "Christensen", "Dahl", "Ørsted", "Hansen", "Jensen", "Nielsen", "Pedersen", "Adler", "Møller"];
    let name = |n: usize| format!("{} {} {n}", FIRST[n % FIRST.len()], LAST[(n / FIRST.len()) % LAST.len()]);
    let mut params = message_body_test_params();
    let id = |n: usize| format!("c-{n:05}");
    let contacts: Vec<Value> = (0..count)
        .map(|n| json!({ "ID": id(n), "Name": name(n), "UID": format!("u-{n}"), "Size": 100, "CreateTime": 1, "ModifyTime": 1, "LabelIDs": [] }))
        .collect();
    let emails: Vec<Value> = (0..addresses)
        .map(|n| {
            let address = format!("person{n}@example.com");
            json!({
                "ID": format!("e-{n:05}"), "ContactID": id(n % count), "Email": address, "CanonicalEmail": address,
                "Name": name(n % count), "Type": [], "Defaults": 1, "IsProton": 0, "LabelIDs": [], "LastUsedTime": 0, "Order": 1 + n / count,
            })
        })
        .collect();
    params.contacts = serde_json::from_value(Value::Array(contacts.iter().take(1000).cloned().collect())).expect("contacts");
    params.emails = serde_json::from_value(Value::Array(emails.iter().take(1000).cloned().collect())).expect("emails");
    let fake = FakeProton::with(params).await;

    let paged_contacts = contacts.clone();
    Mock::given(method("GET"))
        .and(path("/api/contacts/v4/contacts"))
        .and(|request: &wiremock::Request| {
            request.url.query_pairs().any(|(name, value)| name == "PageSize" && value == "1000")
        })
        .respond_with(move |request: &wiremock::Request| {
            let page = request
                .url
                .query_pairs()
                .find(|(name, _)| name == "Page")
                .and_then(|(_, value)| value.parse::<usize>().ok())
                .unwrap_or(0);
            let page_contacts: Vec<Value> = paged_contacts.iter().skip(page * 1000).take(1000).cloned().collect();
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contacts": page_contacts, "Total": paged_contacts.len() }))
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
    let paged_emails = emails.clone();
    Mock::given(method("GET"))
        .and(path("/api/contacts/v4/contacts/emails"))
        .and(|request: &wiremock::Request| {
            request.url.query_pairs().any(|(name, value)| name == "PageSize" && value == "1000")
        })
        .respond_with(move |request: &wiremock::Request| {
            let page = request
                .url
                .query_pairs()
                .find(|(name, _)| name == "Page")
                .and_then(|(_, value)| value.parse::<usize>().ok())
                .unwrap_or(0);
            let page_emails: Vec<Value> = paged_emails.iter().skip(page * 1000).take(1000).cloned().collect();
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "ContactEmails": page_emails, "Total": paged_emails.len() }))
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
    fake
}

/// The list is one query of the store (review-contacts-robustness.md, P1), and gives what the SDK's own list gives:
/// every contact not deleted, each with its addresses in their order, a second address after the first.
#[tokio::test(flavor = "multi_thread")]
async fn the_list_query_gives_what_the_sdks_list_gives() {
    let fake = large_contacts().await;
    let (_core, account) = fake.sign_in().await;
    account.reaches("/contacts/v4/contacts", &[("Page", "0"), ("PageSize", "1")]).await.expect("the contacts probe");
    account.reaches("/contacts/v4/contacts/emails", &[("Page", "0"), ("PageSize", "1")]).await.expect("the addresses probe");
    let ours = account.contacts().await.expect("the contacts");
    let sdks = account.contacts_as_the_sdk_lists_them().await.expect("the SDK's list");
    assert_eq!(ours.len(), 2500);
    assert_eq!(ours, sdks);
    let two = ours.iter().find(|row| row.emails.len() == 2).expect("a contact with two addresses");
    let number = |email: &str| -> usize { email.trim_start_matches("person").trim_end_matches("@example.com").parse().expect("a number") };
    assert_eq!(number(&two.emails[1]), number(&two.emails[0]) + 2500, "the first address first: {two:?}");
}

/// Proton's export: the page asked for of every contact, cards and all.
struct Exported(Vec<Value>);

impl wiremock::Respond for Exported {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let asked = |name: &str| {
            request.url.query_pairs().find(|(key, _)| key == name).and_then(|(_, value)| value.parse::<usize>().ok())
        };
        let (page, size) = (asked("Page").unwrap_or(0), asked("PageSize").unwrap_or(50));
        // As Proton answers (`tests/contract/contacts-export.json`): each contact's ID and cards, nothing more.
        let contacts: Vec<Value> =
            self.0.iter().skip(page * size).take(size).map(|contact| json!({ "ID": contact["ID"], "Cards": contact["Cards"] })).collect();
        ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contacts": contacts, "Total": self.0.len() }))
    }
}

/// Every card is fetched once, by pages: each then opens from the store with its fields and picture, and a second
/// fill finds nothing missing.
#[tokio::test(flavor = "multi_thread")]
async fn every_card_is_filled_once_and_opens_from_the_store() {
    let fake = many_contacts(120).await;
    let (_core, account) = fake.sign_in().await;
    assert_eq!(account.contacts_without_cards().await.expect("counted"), 120);

    let filled = account.fill_contact_cards(Duration::ZERO).await.expect("filled");
    assert_eq!((filled.kept, filled.left), (120, 0), "{filled:?}");
    assert_eq!(fake.requests("GET", "/contacts/v4/contacts/export").await.len(), 3, "three pages of fifty");

    let rows = account.contacts().await.expect("the contacts");
    let last = rows.iter().find(|row| row.name == "Person 119").expect("the last one");
    let card = account.contact(last.id).await.expect("its card");
    assert_eq!(card.phones, ["+45 1000 0119"]);
    assert!(account.stored_contact_picture(last.id).await.is_some(), "its picture is kept");
    assert!(fake.requests("GET", "/contacts/v4/contacts/c-0119").await.is_empty(), "opened with no request");

    assert_eq!(account.fill_contact_cards(Duration::ZERO).await.expect("filled again"), cera_core::contacts::Filled::default());
}

/// A card the store gained meanwhile (the person opened it) is not written over by a page.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_kept_already_is_left_as_it_is() {
    let fake = many_contacts(120).await;
    let (_core, account) = fake.sign_in().await;
    let rows = account.contacts().await.expect("the contacts");
    for row in rows.iter().take(2) {
        account.contact(row.id).await.expect("opened");
    }
    let filled = account.fill_contact_cards(Duration::ZERO).await.expect("filled");
    assert_eq!((filled.asked, filled.kept, filled.left), (3, 118, 0), "{filled:?}");
    assert_eq!(account.contact(rows[0].id).await.expect("still opens").phones.len(), 1, "one telephone, not two");
}

/// A few missing among many are fetched each by itself, which asks Proton less than the pages would.
#[tokio::test(flavor = "multi_thread")]
async fn a_few_missing_cards_are_fetched_one_by_one() {
    let fake = many_contacts(60).await;
    let (_core, account) = fake.sign_in().await;
    let rows = account.contacts().await.expect("the contacts");
    for row in rows.iter().take(58) {
        account.contact(row.id).await.expect("opened");
    }
    let filled = account.fill_contact_cards(Duration::ZERO).await.expect("filled");
    assert_eq!((filled.asked, filled.kept, filled.left), (2, 2, 0), "{filled:?}");
    assert!(fake.requests("GET", "/contacts/v4/contacts/export").await.is_empty(), "no page asked");
}

/// The fake's page of cards has the shape Proton's answer was recorded with (`cera-dev contract`).
#[test]
fn the_fakes_page_of_cards_fits_protons() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contract");
    let recorded = cera_core::contract::recorded(&folder, "contacts-export").expect("a recorded shape");
    let page = json!({
        "Code": 1000,
        "Contacts": [{ "ID": "c-0000", "Cards": [{ "Type": 0, "Data": "BEGIN:VCARD", "Signature": null }] }],
        "Total": 1,
    });
    let drift = cera_core::contract::fits(&recorded, &cera_core::contract::shape(&page));
    assert!(drift.is_empty(), "{drift:?}");
    assert_eq!(cera_core::contacts::read_cards_page(&page), None);
}

/// Proton's answer for the contact `c-alice`: the cards `kept` holds (made by Cera for another contact, so they
/// decrypt and verify), `change`d as a test needs them wrong.
pub(crate) struct AliceWith {
    pub(crate) kept: Kept,
    pub(crate) change: fn(&mut Vec<Value>),
}

impl wiremock::Respond for AliceWith {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        let mut cards = self.kept.0.lock().expect("kept").as_array().expect("cards").clone();
        (self.change)(&mut cards);
        ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": {
            "ID": "c-alice", "Name": "alice Liddell", "UID": "proton-web-c-alice", "Size": 100, "CreateTime": 1, "ModifyTime": 1, "LabelIDs": [],
            "ContactEmails": [{
                "ID": "e-alice", "ContactID": "c-alice", "Email": "alice@example.com", "CanonicalEmail": "alice@example.com",
                "Name": "alice Liddell", "Type": [], "Defaults": 1, "IsProton": 0, "LabelIDs": [], "LastUsedTime": 0, "Order": 1,
            }],
            "Cards": cards,
        } }))
    }
}

/// A fake whose contact Alice is answered with Cera-made cards (a signed one, an encrypted and signed one holding
/// Ada's telephone number) as `change` leaves them, and the row of Alice.
async fn alice_with(change: fn(&mut Vec<Value>)) -> (FakeProton, cera_core::core::Core, cera_core::core::OpenAccount, u64) {
    use cera_core::contacts::ContactFields;
    let fake = two_contacts().await;
    let kept = Kept::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(Serve(kept.clone())).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-alice")).respond_with(AliceWith { kept, change }).mount(fake.server()).await;
    let (core, account) = fake.sign_in().await;
    let ada = ContactFields {
        name: "Ada Lovelace".to_owned(),
        emails: vec!["ada@example.com".to_owned()],
        phones: vec!["+44 20 7946 0000".to_owned()],
        ..ContactFields::default()
    };
    account.create_contact(&ada).await.expect("made");
    let alice = account.contacts().await.expect("the contacts").into_iter().find(|row| row.name == "alice Liddell").expect("Alice").id;
    (fake, core, account, alice)
}

/// A card that is whole reads whole, with no problem to say.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_read_whole_has_nothing_to_say() {
    let (_fake, _core, account, alice) = alice_with(|_| {}).await;
    let read = account.read_contact(alice).await.expect("read");
    assert!(read.is_complete() && read.line().is_none(), "{:?}", read.problems);
    assert_eq!(read.card.name, "alice Liddell", "the name the store has");
    assert_eq!(read.card.phones, ["+44 20 7946 0000"]);
    assert_eq!(account.contact(alice).await.expect("whole").phones.len(), 1);
}

/// A card Proton refuses to give is the name and addresses the store has and says it was not fetched, with Proton's
/// words; nothing is kept, so the store's read has no card, and it can be asked for again.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_proton_refuses_says_it_was_not_fetched() {
    use cera_core::contacts::CardProblem;
    use cera_core::problem::Problem;
    let fake = two_contacts().await;
    Mock::given(method("GET"))
        .and(path("/api/contacts/v4/contacts/c-alice"))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "Contact does not exist", "Details": {} })))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let alice = account.contacts().await.expect("the contacts").into_iter().find(|row| row.name == "alice Liddell").expect("Alice").id;
    let read = account.read_contact(alice).await.expect("a read that says what it lacks");
    assert!(!read.is_complete());
    assert!(matches!(read.problems.as_slice(), [CardProblem::NotFetched(Problem::Refused { code: 2501, .. })]), "{:?}", read.problems);
    assert_eq!((read.card.name.as_str(), read.card.emails.as_slice()), ("alice Liddell", &["alice@example.com".to_owned()][..]));
    assert!(read.line().expect("a line").contains("could not be fetched"), "{:?}", read.line());
    assert!(!read.worth_retrying(), "a refusal is not worth asking again as it is");
    assert!(account.contact(alice).await.is_err(), "not a whole card");
    assert!(account.stored_contact(alice).await.expect("the store").is_none(), "nothing kept");
}

/// Offline, the same, and worth asking again; once online the card is whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_read_offline_says_so_and_reads_whole_when_back() {
    use cera_core::contacts::CardProblem;
    use cera_core::problem::Problem;
    let fake = two_contacts().await;
    let kept = Kept::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(Serve(kept.clone())).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-alice")).respond_with(AliceWith { kept, change: |_| {} }).mount(fake.server()).await;
    let line = crate::common::Line::to(fake.server()).await;
    let (_core, account) = fake.sign_in_through(&line).await;
    let ada = cera_core::contacts::ContactFields {
        name: "Ada Lovelace".to_owned(),
        emails: vec!["ada@example.com".to_owned()],
        ..cera_core::contacts::ContactFields::default()
    };
    account.create_contact(&ada).await.expect("made");
    let alice = account.contacts().await.expect("the contacts").into_iter().find(|row| row.name == "alice Liddell").expect("Alice").id;

    line.cut();
    let read = account.read_contact(alice).await.expect("a read that says what it lacks");
    assert_eq!(read.problems, [CardProblem::NotFetched(Problem::Offline)]);
    assert!(read.worth_retrying());
    assert_eq!(read.card.emails, ["alice@example.com"]);
    assert!(account.stored_contact(alice).await.expect("the store").is_none());

    // Back: once the SDK's network monitor knows it (a card is not asked for while the account is known offline).
    line.mend();
    tokio::time::timeout(Duration::from_secs(120), async {
        while account.offline() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the SDK never knew it was back");
    let read = account.read_contact(alice).await.expect("read");
    assert!(read.is_complete(), "{:?}", read.problems);
}

/// A signature that does not verify is a line, and what the card holds is still shown (nothing hidden); the card is
/// not whole, so a window offers no edit of it. The store's read says the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_whose_signature_fails_is_shown_with_a_line() {
    use cera_core::contacts::CardProblem;
    let (_fake, _core, account, alice) = alice_with(|cards| {
        for card in cards.iter_mut().filter(|card| card["Type"] == 2) {
            let text = card["Data"].as_str().expect("text").replace("FN:Ada Lovelace", "FN:Ada Lovelace, changed outside Proton");
            card["Data"] = json!(text);
        }
    })
    .await;
    let read = account.read_contact(alice).await.expect("read");
    assert_eq!(read.problems, [CardProblem::SignatureFailed]);
    assert!(read.line().expect("a line").contains("signature could not be verified"), "{:?}", read.line());
    assert_eq!(read.card.phones, ["+44 20 7946 0000"], "the encrypted card is shown");
    assert_eq!(read.card.emails, ["ada@example.com"], "and the signed card's addresses");
    assert!(account.contact(alice).await.is_err());
    let stored = account.stored_contact(alice).await.expect("the store").expect("kept");
    assert_eq!(stored.problems, [CardProblem::SignatureFailed]);
}

/// A card that does not decrypt is a line too, and the card that does is still shown.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_that_does_not_decrypt_is_shown_without_it_and_says_so() {
    use cera_core::contacts::CardProblem;
    let (_fake, _core, account, alice) = alice_with(|cards| {
        for card in cards.iter_mut().filter(|card| card["Type"] == 3) {
            card["Data"] = json!("-----BEGIN PGP MESSAGE-----\n\nAAAA\n-----END PGP MESSAGE-----");
        }
    })
    .await;
    let read = account.read_contact(alice).await.expect("read");
    assert_eq!(read.problems, [CardProblem::NotDecrypted]);
    assert!(read.line().expect("a line").contains("could not be decrypted"), "{:?}", read.line());
    assert!(read.card.phones.is_empty(), "what did not decrypt is not shown");
    assert_eq!(read.card.emails, ["ada@example.com"], "what did is");
    assert!(!read.is_complete() && account.contact(alice).await.is_err());
}

/// A contact group's label as Proton answers for it.
pub(crate) fn group_label(id: &str, name: &str) -> Value {
    json!({ "ID": id, "Name": name, "Path": name, "Color": "#DB60D6", "Type": 2, "Display": 1, "Order": 2, "Sticky": 0, "Notify": 0 })
}

/// What the fake answers when the SDK fetches the groups an event names (`POST /core/v4/labels/by-ids`).
#[derive(Clone, Default)]
pub(crate) struct Labels(pub(crate) std::sync::Arc<std::sync::Mutex<Value>>);

impl wiremock::Respond for Labels {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Labels": [self.0.lock().expect("labels").clone()] }))
    }
}

/// The contacts event after `from`, and the quiet one after it (the first mounted for a number is the one answered,
/// so a step's events are mounted when its turn comes, with the priority that lets them win).
pub(crate) async fn mount_event(fake: &FakeProton, from: usize, event: Value) {
    let mount = |id: usize, body: Value, priority: u8| {
        Mock::given(method("GET"))
            .and(path(format!("/api/contacts/v6/events/{id}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .with_priority(priority)
            .mount(fake.server())
    };
    mount(from, event, 1).await;
    mount(from + 1, crate::common::quiet_event(&(from + 1).to_string()), 2).await;
}

/// A group made, renamed and deleted on another device (Proton's contacts events carry them as labels) rings the watch
/// the Contacts window holds, as a contact's change does: the window then reads the groups again from the store, so
/// the sidebar is never left with a group that is gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_group_changed_elsewhere_rings_the_watch_within_a_poll() {
    use crate::common::{mock_event, quiet_event};
    let fake = grouped_contacts().await;
    let labels = Labels::default();
    Mock::given(method("POST")).and(path("/api/core/v4/labels/by-ids")).respond_with(labels.clone()).mount(fake.server()).await;
    for product in ["core", "mail"] {
        mock_event(fake.server(), product, "1", quiet_event("1")).await;
    }
    let (_core, account) = fake.sign_in().await;
    let mut watch = account.watch_contacts().await.expect("a watch");
    let names = |groups: Vec<cera_core::contacts::ContactGroupRow>| groups.into_iter().map(|group| group.name).collect::<Vec<_>>();
    assert_eq!(names(account.contact_groups().await.expect("the groups")), ["Friends"]);

    // Made (Action 1), changed (2) and deleted (0), each its own event, mounted when its turn comes (one poll takes
    // every event that is there).
    let steps = [
        (1, Some(group_label("g-work", "Work")), vec!["Friends", "Work"]),
        (2, Some(group_label("g-work", "Close friends")), vec!["Friends", "Close friends"]),
        (0, None, vec!["Friends"]),
    ];
    for (at, (action, label, wanted)) in steps.into_iter().enumerate() {
        if let Some(label) = label {
            *labels.0.lock().expect("labels") = label;
        }
        let event = json!({ "Code": 1000, "EventID": (at + 1).to_string(), "More": false, "Refresh": false, "Labels": [{ "ID": "g-work", "Action": action }] });
        mount_event(&fake, at, event).await;
        account.catch_up(WAIT).await.expect("caught up");
        tokio::time::timeout(WAIT, watch.next()).await.unwrap_or_else(|_| panic!("the watch did not ring for the group event {at}"));
        assert_eq!(names(account.contact_groups().await.expect("the groups")), wanted, "after event {at}");
    }
}

/// A contact deleted on another device is gone from the store when the event arrives, and a window that follows it by
/// Proton's ID learns that from the store alone; a save for it is refused in words before anything is asked or
/// written, and so is one made while the store still has the contact and Proton says it does not exist.
#[tokio::test(flavor = "multi_thread")]
async fn a_contact_deleted_elsewhere_is_gone_and_is_never_written_to() {
    use crate::common::{mock_event, quiet_event};
    use cera_core::contacts::{ContactFields, Standing, is_gone};
    let fake = two_contacts().await;
    for product in ["core", "mail"] {
        mock_event(fake.server(), product, "1", quiet_event("1")).await;
    }
    let (_core, account) = fake.sign_in().await;
    let mut watch = account.watch_contacts().await.expect("a watch");
    let rows = account.contacts().await.expect("the contacts");
    let (alice, bob) = (rows.iter().find(|row| row.name == "alice Liddell").expect("Alice").id, rows.iter().find(|row| row.name == "Bob Builder").expect("Bob").id);
    assert_eq!(account.contact_remote_id(alice).await.as_deref(), Some("c-alice"));
    assert_eq!(account.contact_local_id("c-bob").await, Some(bob));
    assert_eq!(account.contact_standing(alice, "c-alice").await, Standing::Same);

    // Proton says Bob does not exist when the card is asked for, before any event has said so: nothing is written.
    Mock::given(method("GET"))
        .and(path("/api/contacts/v4/contacts/c-bob"))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "Contact does not exist", "Details": {} })))
        .mount(fake.server())
        .await;
    Mock::given(method("PUT")).and(path("/api/contacts/v4/contacts/c-bob")).respond_with(ResponseTemplate::new(200)).expect(0).mount(fake.server()).await;
    let shown = ContactFields { name: "Bob Builder".to_owned(), emails: vec!["bob@example.com".to_owned()], ..ContactFields::default() };
    let typed = ContactFields { name: "Robert Builder".to_owned(), ..shown.clone() };
    let refused = account.update_contact(bob, &shown, &typed).await.expect_err("Bob does not exist at Proton");
    assert!(is_gone(&refused), "{refused:?}");

    // Then the event: Bob leaves the store, the watch rings, and the standing says so.
    let event = json!({ "Code": 1000, "EventID": "1", "More": false, "Refresh": false, "Contacts": [{ "ID": "c-bob", "Action": 0 }] });
    mock_event(fake.server(), "contacts", "0", event).await;
    mock_event(fake.server(), "contacts", "1", quiet_event("1")).await;
    account.catch_up(WAIT).await.expect("caught up");
    tokio::time::timeout(WAIT, watch.next()).await.expect("the watch rang");
    assert_eq!(account.contact_standing(bob, "c-bob").await, Standing::Gone);
    assert_eq!(account.contact_standing(alice, "c-alice").await, Standing::Same, "the other contact stands");
    let before = fake.requests("GET", "/contacts/v4/contacts/c-bob").await.len();
    let refused = account.update_contact(bob, &shown, &typed).await.expect_err("Bob is not in the store");
    assert!(is_gone(&refused), "{refused:?}");
    assert_eq!(fake.requests("GET", "/contacts/v4/contacts/c-bob").await.len(), before, "nothing was asked for a contact the store lacks");
    assert!(fake.requests("PUT", "/contacts/v4/contacts/c-bob").await.is_empty());
}

/// Proton's refresh stores every contact anew under new local IDs: a contact a window shows is found by Proton's ID
/// under its new one, a contact the refresh no longer lists is gone, and the watch rings.
#[tokio::test(flavor = "multi_thread")]
async fn a_refresh_renumbers_the_contacts_and_each_is_found_by_protons_id() {
    use crate::common::{mock_event, quiet_event};
    use cera_core::contacts::Standing;
    let fake = two_contacts().await;
    for product in ["core", "mail"] {
        mock_event(fake.server(), product, "1", quiet_event("1")).await;
    }
    let (_core, account) = fake.sign_in().await;
    let mut watch = account.watch_contacts().await.expect("a watch");
    let rows = account.contacts().await.expect("the contacts");
    let (alice, bob) = (rows.iter().find(|row| row.name == "alice Liddell").expect("Alice").id, rows.iter().find(|row| row.name == "Bob Builder").expect("Bob").id);

    // After the refresh Proton lists Alice only, as the web app may have deleted Bob meanwhile.
    let contact = json!({ "ID": "c-alice", "Name": "alice Liddell", "UID": "proton-web-c-alice", "Size": 100, "CreateTime": 1, "ModifyTime": 2, "LabelIDs": [] });
    let email = json!({
        "ID": "e-alice", "ContactID": "c-alice", "Email": "alice@example.com", "CanonicalEmail": "alice@example.com", "Name": "alice Liddell",
        "Type": [], "Defaults": 1, "IsProton": 0, "LabelIDs": [], "LastUsedTime": 0, "Order": 1,
    });
    Mock::given(method("GET"))
        .and(path("/api/contacts/v4/contacts"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contacts": [contact], "Total": 1 })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path("/api/contacts/v4/contacts/emails"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "ContactEmails": [email], "Total": 1 })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path("/api/core/v4/labels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Labels": [] })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    let event = json!({ "Code": 1000, "EventID": "1", "More": false, "Refresh": true });
    mock_event(fake.server(), "contacts", "0", event).await;
    mock_event(fake.server(), "contacts", "1", quiet_event("1")).await;
    account.catch_up(WAIT).await.expect("caught up");
    tokio::time::timeout(WAIT, watch.next()).await.expect("the watch rang");

    let now = account.contacts().await.expect("the contacts");
    assert_eq!(now.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(), ["alice Liddell"]);
    assert_ne!(now[0].id, alice, "the refresh numbered Alice anew");
    assert_eq!(account.contact_standing(alice, "c-alice").await, Standing::Moved(now[0].id), "found by Proton's ID");
    assert_eq!(account.contact_standing(now[0].id, "c-alice").await, Standing::Same);
    assert_eq!(account.contact_standing(bob, "c-bob").await, Standing::Gone);
}

/// An account with three contacts that are one person (two named Anna Berg, an Annie who shares Anna's address) and
/// Bob, each card served whole (clear cards, as another client may keep them) by `GET contacts/v4/contacts/{id}`.
pub(crate) async fn duplicate_contacts() -> FakeProton {
    let mut params = message_body_test_params();
    let people = [
        ("c-anna1", "Anna Berg", "anna@example.com", "TEL:+45 1111\r\n"),
        ("c-anna2", "Anna Berg", "anna@work.example", "TEL:+45 2222\r\nBDAY:19900101\r\n"),
        ("c-annie", "Annie", "ANNA@example.com", "NOTE:Met at the lab\r\n"),
        ("c-bob", "Bob", "bob@example.com", ""),
    ];
    let contact = |id: &str, name: &str| {
        json!({ "ID": id, "Name": name, "UID": id.trim_start_matches("c-"), "Size": 100, "CreateTime": 1, "ModifyTime": 1, "LabelIDs": [] })
    };
    let email = |id: &str, address: &str, name: &str| {
        json!({
            "ID": format!("e-{id}"), "ContactID": id, "Email": address, "CanonicalEmail": address.to_lowercase(), "Name": name,
            "Type": [], "Defaults": 1, "IsProton": 0, "LabelIDs": [], "LastUsedTime": 0, "Order": 1,
        })
    };
    params.contacts = serde_json::from_value(Value::Array(people.iter().map(|(id, name, ..)| contact(id, name)).collect())).expect("contacts");
    params.emails =
        serde_json::from_value(Value::Array(people.iter().map(|(id, name, address, _)| email(id, address, name)).collect())).expect("emails");
    let fake = FakeProton::with(params).await;
    for (id, name, address, more) in people {
        let text = format!(
            "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:{name}\r\nUID:{}\r\nITEM1.EMAIL;PREF=1:{address}\r\n{more}END:VCARD\r\n",
            id.trim_start_matches("c-")
        );
        let mut full = contact(id, name);
        full["Cards"] = json!([{ "Type": 0, "Data": text, "Signature": null }]);
        full["ContactEmails"] = json!([email(id, address, name)]);
        Mock::given(method("GET"))
            .and(path(format!("/api/contacts/v4/contacts/{id}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": full })))
            .mount(fake.server())
            .await;
    }
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(Batch).mount(fake.server()).await;
    Mock::given(method("PUT"))
        .and(path("/api/contacts/v4/contacts/delete"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "Code": 1001,
            "Responses": [{ "ID": "c-anna2", "Response": { "Code": 1000 } }, { "ID": "c-annie", "Response": { "Code": 1000 } }],
        })))
        .mount(fake.server())
        .await;
    fake
}

/// Three contacts that are one person are found as one set, never with another account's, and merged into the first:
/// its card sent in place of it (`Overwrite`, its UID) with what the others add, the others deleted in one request, and
/// the store holding the merged contact from Proton's answer.
#[tokio::test(flavor = "multi_thread")]
async fn three_duplicates_are_found_and_merged_into_the_first() {
    let fake = duplicate_contacts().await;
    let (_core, account) = fake.sign_in().await;
    let contacts = account.contacts().await.expect("the contacts");
    let id = |name: &str, address: &str| {
        contacts.iter().find(|row| row.name == name && row.emails.iter().any(|email| email == address)).expect("the contact").id
    };
    let (first, second, annie) = (id("Anna Berg", "anna@example.com"), id("Anna Berg", "anna@work.example"), id("Annie", "ANNA@example.com"));
    let sets = account.duplicate_contacts().await.expect("the duplicates");
    assert_eq!(sets.len(), 1, "{sets:?}");
    let mut found = sets[0].clone();
    found.sort_unstable();
    let mut expected = vec![first, second, annie];
    expected.sort_unstable();
    assert_eq!(found, expected, "Bob is no one's duplicate");

    let set = vec![first, second, annie];
    let merged = account.merge_contacts(&[set]).await.expect("merged");
    assert!(merged.failed.is_empty(), "{:?}", merged.failed);
    assert_eq!((merged.kept.as_slice(), merged.removed), (&[first][..], 2));
    for pending in merged.deleting {
        pending.done(WAIT).await.expect("Proton has the deletion");
    }

    let sent = &fake.requests("POST", "/contacts/v4/contacts").await[0];
    let body: Value = sent.body_json().expect("JSON");
    assert_eq!((body["Overwrite"].clone(), body["Labels"].clone()), (json!(1), json!(0)));
    let signed = body["Contacts"][0]["Cards"].as_array().expect("cards").iter().find(|card| card["Type"] == 2).expect("signed")["Data"]
        .as_str()
        .expect("text")
        .to_owned();
    assert!(signed.contains("FN:Anna Berg\r\n") && signed.contains("UID:anna1\r\n"), "the first's name and UID: {signed}");
    assert!(signed.contains("ITEM1.EMAIL;PREF=1:anna@example.com") && signed.contains("ITEM2.EMAIL;PREF=2:anna@work.example"), "{signed}");
    assert!(!signed.to_lowercase().contains("email;pref=3"), "Annie's address is Anna's, whatever its case: {signed}");
    let deleted = &fake.requests("PUT", "/contacts/v4/contacts/delete").await[0];
    let mut ids: Vec<String> =
        serde_json::from_value(deleted.body_json::<Value>().expect("JSON")["IDs"].clone()).expect("IDs");
    ids.sort();
    assert_eq!(ids, ["c-anna2", "c-annie"]);

    let left: Vec<(String, Vec<String>)> = account.contacts().await.expect("the list").into_iter().map(|row| (row.name, row.emails)).collect();
    assert_eq!(left.len(), 2, "{left:?}");
    let card = account.contact(first).await.expect("the merged card");
    assert_eq!(card.emails, ["anna@example.com", "anna@work.example"]);
    assert_eq!(card.phones.len(), 2, "{:?}", card.phones);
    assert_eq!(card.notes, ["Met at the lab"]);
    assert!(card.birthday.is_some());
}

/// A key pinned for an address is written in its group of the signed card, as the web app writes one, read back with
/// its fingerprint and with encryption and signing on; removed, it goes with the encryption it gave. A card made by
/// Cera is signed, and says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_is_pinned_for_an_address_and_removed() {
    use cera_core::contacts::{ContactFields, EncryptionChange, Scheme};
    use mail_crypto_inbox::proton_crypto::crypto::{AccessKeyInfo as _, DataEncoding, KeyGenerator as _, KeyGeneratorSync as _, PGPProviderSync as _};
    let fake = two_contacts().await;
    let kept = Kept::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("PUT")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(Serve(kept.clone())).mount(fake.server()).await;
    let (_core, account) = fake.sign_in().await;
    let ada = ContactFields { name: "Ada".to_owned(), emails: vec!["ada@example.com".to_owned()], ..ContactFields::default() };
    let id = account.create_contact(&ada).await.expect("made");
    let read = account.contact_encryption(id).await.expect("read").expect("whole");
    assert!(read.signed, "a card Cera made is signed");
    assert!(read.addresses[0].keys.is_empty() && !read.addresses[0].proton);

    let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
    let key = pgp.new_key_generator().with_user_id("Ada", "ada@example.com").generate().expect("a key");
    let public = pgp.private_key_to_public_key(&key).expect("its public key");
    let armored = pgp.public_key_export(&public, DataEncoding::Armor).expect("exported").as_ref().to_vec();
    let fingerprint = public.key_fingerprint().to_string().to_ascii_uppercase();

    assert!(account.change_encryption(id, "ada@example.com", &EncryptionChange::PinKey(b"junk".to_vec())).await.is_err());
    account.change_encryption(id, "ada@example.com", &EncryptionChange::PinKey(armored.clone())).await.expect("pinned");
    let sent = kept.0.lock().expect("kept").clone();
    let signed = sent.as_array().expect("cards").iter().find(|card| card["Type"] == 2).expect("signed")["Data"].as_str().expect("text").to_owned();
    assert!(signed.contains("ITEM1.KEY;PREF=1:data:application/pgp-keys;base64,"), "{signed}");
    assert!(signed.contains("ITEM1.X-PM-ENCRYPT:true") && signed.contains("ITEM1.X-PM-SIGN:true"), "{signed}");
    let read = account.contact_encryption(id).await.expect("read").expect("whole");
    let address = &read.addresses[0];
    assert_eq!(address.keys.len(), 1);
    assert_eq!(address.keys[0].fingerprint.replace(' ', ""), fingerprint);
    assert!(address.keys[0].can_encrypt);
    assert_eq!((address.encrypt, address.sign), (Some(true), Some(true)));
    assert_eq!(address.summary(), "Encrypted with a key you trust");
    assert!(account.change_encryption(id, "ada@example.com", &EncryptionChange::PinKey(armored)).await.is_err(), "pinned already");

    account.change_encryption(id, "ada@example.com", &EncryptionChange::Scheme(Scheme::Inline)).await.expect("inline");
    let read = account.contact_encryption(id).await.expect("read").expect("whole");
    assert_eq!(read.addresses[0].scheme, Some(Scheme::Inline));
    let fingerprint = read.addresses[0].keys[0].fingerprint.clone();
    account.change_encryption(id, "ada@example.com", &EncryptionChange::RemoveKey(fingerprint)).await.expect("removed");
    let read = account.contact_encryption(id).await.expect("read").expect("whole");
    assert!(read.addresses[0].keys.is_empty() && read.addresses[0].encrypt.is_none());
    assert_eq!(account.contact(id).await.expect("the card").emails, ["ada@example.com"], "the rest of the card stays");
}

/// Every form a card's PHOTO is met in reads as the picture it is: vCard 4's data URI (as Proton's web app writes it,
/// with or without its parameters), vCard 3's inline base64 (`ENCODING=b`, as iCloud and older phones export), a web
/// address (as Google exports), a folded line, a PNG and a group's photo (`item1.PHOTO`).
#[tokio::test(flavor = "multi_thread")]
async fn every_form_of_photo_is_read() {
    use cera_core::contacts::ContactPicture;
    const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0x01, 0x00];
    const PNG: &[u8] = &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    let data = |mime: &str, bytes: &[u8]| ContactPicture::Data { mime: mime.to_owned(), data: bytes.to_vec() };
    let forms: Vec<(&str, &str, ContactPicture)> = vec![
        ("vCard 4", "PHOTO:data:image/jpeg;base64,/9j/4AEA", data("image/jpeg", JPEG)),
        ("the web app's", "PHOTO;PREF=1:data:image/jpeg;base64,/9j/4AEA", data("image/jpeg", JPEG)),
        ("a media type", "PHOTO;MEDIATYPE=image/png:data:image/png;base64,iVBORw0KGgo=", data("image/png", PNG)),
        ("VALUE=uri", "PHOTO;VALUE=uri:data:image/png;base64,iVBORw0KGgo=", data("image/png", PNG)),
        ("vCard 3", "PHOTO;ENCODING=b;TYPE=JPEG:/9j/4AEA", data("image/jpeg", JPEG)),
        ("vCard 3, PNG", "PHOTO;ENCODING=b;TYPE=PNG:iVBORw0KGgo=", data("image/png", PNG)),
        ("vCard 2.1", "PHOTO;TYPE=JPEG;ENCODING=BASE64:/9j/4AEA", data("image/jpeg", JPEG)),
        ("vCard 3, lower case", "photo;encoding=b;type=image/jpeg:/9j/4AEA", data("image/jpeg", JPEG)),
        ("folded", "PHOTO:data:image/png;base64,iVBO\r\n Rw0KGgo=", data("image/png", PNG)),
        ("a group's", "item1.PHOTO:data:image/jpeg;base64,/9j/4AEA", data("image/jpeg", JPEG)),
        ("on the web", "PHOTO;VALUE=uri:https://example.com/a.jpg", ContactPicture::Remote("https://example.com/a.jpg".to_owned())),
        ("on the web, bare", "PHOTO:https://example.com/a.jpg", ContactPicture::Remote("https://example.com/a.jpg".to_owned())),
        ("vCard 3 on the web", "PHOTO;VALUE=URL;TYPE=JPEG:https://example.com/a.jpg", ContactPicture::Remote("https://example.com/a.jpg".to_owned())),
    ];
    let cards = forms
        .iter()
        .enumerate()
        .map(|(n, (_, photo, _))| format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Person {n}\r\n{photo}\r\nEND:VCARD\r\n"))
        .collect();
    let fake = contacts_with_cards(cards).await;
    let (_core, account) = fake.sign_in().await;
    account.fill_contact_cards(Duration::ZERO).await.expect("filled");
    let rows = account.contacts().await.expect("the contacts");
    let mut wrong = Vec::new();
    for (n, (form, _, want)) in forms.iter().enumerate() {
        let row = rows.iter().find(|row| row.name == format!("Person {n}")).expect("listed");
        let read = account.read_contact(row.id).await.expect("read");
        if read.card.picture.as_ref() != Some(want) || !read.problems.is_empty() {
            wrong.push(format!("{form}: {:?} {:?}", read.card.picture, read.problems));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The person's own picture is their own contact's, the one at one of the account's addresses, read from the store:
/// none before the contacts' fill kept its card, initials when it has none, and never a request.
#[tokio::test(flavor = "multi_thread")]
async fn the_persons_own_picture_is_their_own_contacts() {
    let cards = vec![
        "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Person 0\r\nPHOTO:data:image/png;base64,iVBORw0KGgo=\r\nEND:VCARD\r\n".to_owned(),
        "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Person 1\r\nEMAIL:Rust_Test@proton.ch\r\nPHOTO;ENCODING=b;TYPE=JPEG:/9j/4AEA\r\nEND:VCARD\r\n".to_owned(),
    ];
    let fake = contacts_with_cards(cards).await;
    let (_core, account) = fake.sign_in().await;
    // The fill fills the contacts listed: it waits for the list's first sync, as the app's fill begins 30 s after.
    listed(&account, 2).await;
    assert_eq!(account.own_picture().await, None, "no card kept yet, and none fetched for it");
    account.fill_contact_cards(Duration::ZERO).await.expect("filled");
    let before = fake.server().received_requests().await.expect("recorded").len();
    assert_eq!(account.own_picture().await.as_deref(), Some(&[0xFF, 0xD8, 0xFF, 0xE0, 0x01, 0x00][..]), "the account's own contact's, its case aside");
    assert_eq!(fake.server().received_requests().await.expect("recorded").len(), before, "read from the store");
}

/// A contact whose own `IsProton` is 0 (Proton's autosaved contacts often are) but whose address has written to the
/// account between Proton's users is a Proton address in the card's Encryption section: never "No key: messages to
/// this address are not end-to-end encrypted", which would be wrong of an address Proton holds the keys of. Asks
/// Proton nothing more: the mail is the store's.
#[tokio::test(flavor = "multi_thread")]
async fn a_contact_whose_address_wrote_between_proton_users_is_not_said_to_have_no_key() {
    use cera_core::contacts::ContactFields;
    use mail_api::services::proton::response_data::MessageFlags;
    let mut message = mail_common::test_utils::message_body::message_body_test_message_simple();
    message.metadata.sender.address = "carla@proton.example".into();
    message.metadata.flags = MessageFlags::RECEIVED | MessageFlags::DMARC_PASS | MessageFlags::INTERNAL;
    let fake = crate::mail::one_in_the_inbox(&message).await;
    let kept = Kept::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(Serve(kept.clone())).mount(fake.server()).await;
    let (_core, account) = fake.sign_in().await;
    account.inbox(10, WAIT).await.expect("the inbox");
    let fields = |name: &str, address: &str| ContactFields { name: name.to_owned(), emails: vec![address.to_owned()], ..ContactFields::default() };
    let carla = account.create_contact(&fields("Carla", "carla@proton.example")).await.expect("made");
    let read = account.contact_encryption(carla).await.expect("read").expect("whole");
    assert!(read.addresses[0].proton, "the mail says Proton's");
    assert_eq!(read.addresses[0].summary(), "Uses Proton's keys");
}

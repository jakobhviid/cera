//! The local CalDAV and CardDAV server end to end (`cera_core::dav`; ARCHITECTURE.md, "The local CalDAV and CardDAV
//! server"): a client speaking raw HTTP over the loopback interface, as Thunderbird, Evolution and DAVx5 speak it,
//! discovers, lists, syncs, reads, makes, changes and deletes an account's events and contacts, against the fake
//! Proton. The budgets are in `guard.rs`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use cera_core::core::OpenAccount;
use cera_core::dav::{AccountDav, Credentials, DavServer, Principal, Registry};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, Respond, ResponseTemplate};

use crate::calendar::{CALENDAR, calendar, kept_event};
use crate::common::FakeProton;
use crate::system_calendar::with_an_event;

/// An answer as a client reads it.
#[derive(Debug)]
pub(crate) struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(each, _)| each.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    /// The hrefs of its `<d:response>`s, each with what it says.
    pub fn responses(&self) -> BTreeMap<String, String> {
        self.body
            .split("<d:response>")
            .skip(1)
            .filter_map(|part| Some((part.split("<d:href>").nth(1)?.split("</d:href>").next()?.to_owned(), part.to_owned())))
            .collect()
    }

    pub fn sync_token(&self) -> String {
        self.body.split("<d:sync-token>").nth(1).and_then(|rest| rest.split("</d:sync-token>").next()).unwrap_or_default().to_owned()
    }
}

/// A DAV client: raw HTTP/1.1 over the loopback interface, one connection per request, signed in with an
/// account's credentials.
pub(crate) struct Client {
    pub port: u16,
    pub username: String,
    pub password: String,
}

impl Client {
    pub async fn send(&self, verb: &str, at: &str, headers: &[(&str, &str)], body: &str) -> Answer {
        let auth = base64::prelude::BASE64_STANDARD.encode(format!("{}:{}", self.username, self.password));
        let mut request = format!("{verb} {at} HTTP/1.1\r\nHost: localhost:{}\r\nAuthorization: Basic {auth}\r\nUser-Agent: cera-test\r\n", self.port);
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str(&format!("Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()));
        raw(self.port, &request).await
    }

    pub async fn propfind(&self, at: &str, depth: &str, body: &str) -> Answer {
        self.send("PROPFIND", at, &[("Depth", depth), ("Content-Type", "application/xml; charset=utf-8")], body).await
    }

    pub async fn report(&self, at: &str, depth: &str, body: &str) -> Answer {
        self.send("REPORT", at, &[("Depth", depth), ("Content-Type", "application/xml; charset=utf-8")], body).await
    }

    pub async fn sync(&self, at: &str, token: &str) -> Answer {
        let body = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><d:sync-collection xmlns:d="DAV:"><d:sync-token>{token}</d:sync-token><d:sync-level>1</d:sync-level><d:prop><d:getetag/></d:prop></d:sync-collection>"#
        );
        self.report(at, "0", &body).await
    }
}

/// `request` sent as it is, and the answer read to its end.
pub(crate) async fn raw(port: u16, request: &str) -> Answer {
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.expect("connected");
    // A server may answer and close before the whole request is sent (a body refused by its declared size): what it
    // answered is read all the same.
    let _ = stream.write_all(request.as_bytes()).await;
    let mut bytes = Vec::new();
    let _ = stream.read_to_end(&mut bytes).await;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let mut lines = head.lines();
    let status = lines.next().and_then(|line| line.split(' ').nth(1)).and_then(|code| code.parse().ok()).unwrap_or(0);
    let headers = lines.filter_map(|line| line.split_once(':')).map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned())).collect();
    Answer { status, headers, body: body.to_owned() }
}

/// The server serving `account`, and a client signed in as it.
pub(crate) async fn serving(account: &Arc<OpenAccount>) -> (DavServer, Arc<Registry>, Client, String) {
    let registry = Registry::new();
    let credentials = Credentials::generate();
    let backend = AccountDav::new(account.clone(), Principal { name: "Jane Doe".to_owned(), addresses: vec!["jane@example.com".to_owned()] });
    registry.serve(&account.user_id, &credentials, Arc::new(backend));
    let server = DavServer::start_on(registry.clone(), &[0]).await.expect("listening");
    let client = Client { port: server.port(), username: credentials.username.clone(), password: cera_core::keyring::ExposeSecret::expose_secret(&credentials.password).to_owned() };
    let principal = format!("/dav/{}/", cera_core::dav::server::account_tag(&account.user_id));
    (server, registry, client, principal)
}

/// What the fake Proton keeps of the test calendar's events: each change synced is kept as Proton keeps it and
/// answered whole, as Proton answers, so Cera keeps it at once.
#[derive(Clone, Default)]
pub(crate) struct Events {
    pub kept: Arc<Mutex<BTreeMap<String, Value>>>,
    packets: Arc<Mutex<BTreeMap<String, Value>>>,
    made: Arc<AtomicUsize>,
}

impl Respond for Events {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let body: Value = request.body_json().expect("JSON");
        let mut responses = Vec::new();
        for (index, item) in body["Events"].as_array().cloned().unwrap_or_default().iter().enumerate() {
            let Some(event) = item.get("Event") else {
                let id = item["ID"].as_str().unwrap_or_default();
                self.kept.lock().expect("kept").remove(id);
                responses.push(json!({ "Index": index, "Response": { "Code": 1000 } }));
                continue;
            };
            let id = item["ID"].as_str().map_or_else(|| format!("dav{}", self.made.fetch_add(1, Ordering::Relaxed) + 1), str::to_owned);
            let packet = match event.get("SharedKeyPacket") {
                Some(packet) if !packet.is_null() => {
                    self.packets.lock().expect("packets").insert(id.clone(), packet.clone());
                    packet.clone()
                }
                _ => self.packets.lock().expect("packets").get(&id).cloned().unwrap_or(Value::Null),
            };
            let mut kept = kept_event(event, &packet);
            kept["ID"] = json!(id);
            kept["SharedEventID"] = json!(format!("shared-{id}"));
            self.kept.lock().expect("kept").insert(id, kept.clone());
            responses.push(json!({ "Index": index, "Response": { "Code": 1000, "Event": kept } }));
        }
        ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
    }
}

/// The calendar's changes answered by [`Events`], which also keeps `first`, the event already there.
pub(crate) async fn events_kept(fake: &FakeProton, first: &Value) -> Events {
    let events = Events::default();
    events.packets.lock().expect("packets").insert("ev1".to_owned(), first["SharedKeyPacket"].clone());
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(events.clone())
        .with_priority(1)
        .mount(fake.server())
        .await;
    events
}

/// What the fake Proton keeps of contacts made, changed and deleted: each one's cards, its UID read from them as
/// Proton reads it, and its time.
#[derive(Clone, Default)]
pub(crate) struct Contacts {
    kept: Arc<Mutex<BTreeMap<String, (Value, i64)>>>,
    made: Arc<AtomicUsize>,
}

fn contact_json(id: &str, cards: &Value, modified: i64, with_cards: bool) -> Value {
    let signed = cards.as_array().into_iter().flatten().find(|card| card["Type"] == 2).and_then(|card| card["Data"].as_str()).unwrap_or_default().to_owned();
    let line = |name: &str| signed.lines().find_map(|line| line.strip_prefix(name)).unwrap_or_default().trim().to_owned();
    let name = line("FN:");
    let emails: Vec<Value> = signed
        .lines()
        .filter(|line| line.contains("EMAIL"))
        .map(|line| line.rsplit(':').next().unwrap_or_default().trim().to_owned())
        .enumerate()
        .map(|(n, address)| json!({
            "ID": format!("{id}-e{n}"), "ContactID": id, "Email": address, "CanonicalEmail": address, "Name": name,
            "Type": [], "Defaults": 1, "IsProton": 0, "LabelIDs": [], "LastUsedTime": 0, "Order": n + 1,
        }))
        .collect();
    let mut contact = json!({
        "ID": id, "Name": name, "UID": line("UID:"), "Size": signed.len(), "CreateTime": 1, "ModifyTime": modified,
        "LabelIDs": [], "ContactEmails": emails,
    });
    if with_cards {
        contact["Cards"] = cards.clone();
    }
    contact
}

impl Respond for Contacts {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let at = request.url.path().trim_start_matches("/api/contacts/v4/contacts").trim_start_matches('/').to_owned();
        let mut kept = self.kept.lock().expect("kept");
        match (request.method.as_str(), at.as_str()) {
            ("POST", "") => {
                let body: Value = request.body_json().expect("JSON");
                let id = format!("c-dav{}", self.made.fetch_add(1, Ordering::Relaxed) + 1);
                let cards = body["Contacts"][0]["Cards"].clone();
                kept.insert(id.clone(), (cards.clone(), 10));
                let contact = contact_json(&id, &cards, 10, false);
                ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": [{ "Index": 0, "Response": { "Code": 1000, "Contact": contact } }] }))
            }
            ("PUT", "delete") => {
                let body: Value = request.body_json().expect("JSON");
                let ids: Vec<String> = body["IDs"].as_array().into_iter().flatten().filter_map(|id| id.as_str().map(str::to_owned)).collect();
                for id in &ids {
                    kept.remove(id);
                }
                let responses: Vec<Value> = ids.iter().map(|id| json!({ "ID": id, "Response": { "Code": 1000 } })).collect();
                ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
            }
            ("PUT", id) => {
                let body: Value = request.body_json().expect("JSON");
                let modified = kept.get(id).map_or(10, |(_, modified)| modified + 1);
                kept.insert(id.to_owned(), (body["Cards"].clone(), modified));
                ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": contact_json(id, &body["Cards"], modified, false) }))
            }
            ("GET", id) => match kept.get(id) {
                Some((cards, modified)) => ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": contact_json(id, cards, *modified, true) })),
                None => ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "Contact does not exist" })),
            },
            _ => ResponseTemplate::new(404),
        }
    }
}

impl Contacts {
    pub fn is_empty(&self) -> bool {
        self.kept.lock().expect("kept").is_empty()
    }
}

pub(crate) async fn contacts_kept(fake: &FakeProton) -> Contacts {
    let contacts = Contacts::default();
    // Mounted once the account is open: its own reads as it opens (the list, the addresses) are the fake's.
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(contacts.clone()).with_priority(1).mount(fake.server()).await;
    Mock::given(path_regex(r"^/api/contacts/v4/contacts/(c-dav[0-9]+|delete)$")).respond_with(contacts.clone()).with_priority(1).mount(fake.server()).await;
    contacts
}

/// The test calendar's path for the account at `principal`.
pub(crate) fn calendar_at(principal: &str) -> String {
    format!("{principal}calendars/{}/", calendar_tag())
}

fn calendar_tag() -> String {
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(format!("cera-dav-calendar:{CALENDAR}").as_bytes());
    hex::encode(&digest[..8])
}

pub(crate) const FIND: &str = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:current-user-principal/></d:prop></d:propfind>"#;
pub(crate) const HOMES: &str = r#"<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:card="urn:ietf:params:xml:ns:carddav"><d:prop><c:calendar-home-set/><card:addressbook-home-set/></d:prop></d:propfind>"#;
pub(crate) const COLLECTIONS: &str = r#"<d:propfind xmlns:d="DAV:" xmlns:cs="http://calendarserver.org/ns/" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:ical="http://apple.com/ns/ical/"><d:prop><d:resourcetype/><d:displayname/><cs:getctag/><d:sync-token/><ical:calendar-color/><c:supported-calendar-component-set/><d:current-user-privilege-set/></d:prop></d:propfind>"#;
pub(crate) const WEEKS: &str = r#"<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop><c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"><c:time-range start="20261221T000000Z" end="20270111T000000Z"/></c:comp-filter></c:comp-filter></c:filter></c:calendar-query>"#;

/// As Thunderbird makes an event: its own time zone and properties, a reminder, `If-None-Match: *`.
pub(crate) fn thunderbird_event(uid: &str, title: &str, hour: u8) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nPRODID:-//Mozilla.org/NONSGML Mozilla Calendar V1.1//EN\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:Europe/Copenhagen\r\n\
         BEGIN:STANDARD\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nTZNAME:CET\r\nDTSTART:19701025T030000\r\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\n\
         END:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nCREATED:20261228T090000Z\r\nLAST-MODIFIED:20261228T090000Z\r\nDTSTAMP:20261228T090000Z\r\n\
         UID:{uid}\r\nSUMMARY:{title}\r\nDTSTART;TZID=Europe/Copenhagen:20261230T{hour:02}0000\r\nDTEND;TZID=Europe/Copenhagen:20261230T{end:02}0000\r\n\
         TRANSP:OPAQUE\r\nX-MOZ-GENERATION:1\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER;VALUE=DURATION:-PT15M\r\nDESCRIPTION:Default Mozilla Description\r\n\
         END:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        end = hour + 1
    )
}

/// As DAVx5 makes a card: vCard 3.0, its own UID, `If-None-Match: *`.
pub(crate) fn davx5_card(uid: &str, name: &str, email: &str) -> String {
    format!(
        "BEGIN:VCARD\r\nVERSION:3.0\r\nPRODID:DAVx5/4.4.3-ose ez-vcard/0.12.1\r\nUID:{uid}\r\nFN:{name}\r\nN:;{name};;;\r\n\
         EMAIL;TYPE=INTERNET,HOME:{email}\r\nREV:20261228T090000Z\r\nEND:VCARD\r\n"
    )
}

/// Discovery from the well-known name, the calendar listed and read, an event made, changed and deleted, each as a
/// client does it; what Proton is sent each time, and the sync after each.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_finds_reads_and_changes_the_calendar() {
    let fake = calendar().await;
    let (_core, account, first) = with_an_event(&fake).await;
    let events = events_kept(&fake, &first).await;
    let (server, _registry, client, principal) = serving(&account).await;
    assert!(server.addresses().iter().all(|address| address.ip().is_loopback()), "{:?}", server.addresses());

    // Discovery, as Thunderbird and DAVx5 begin from the server's name alone.
    let well_known = client.send("PROPFIND", "/.well-known/caldav", &[("Depth", "0")], FIND).await;
    assert_eq!((well_known.status, well_known.header("Location")), (301, Some("/dav/")));
    let root = client.propfind("/dav/", "0", FIND).await;
    assert!(root.body.contains(&format!("<d:current-user-principal><d:href>{principal}</d:href>")), "{}", root.body);
    let homes = client.propfind(&principal, "0", HOMES).await;
    let home = format!("{principal}calendars/");
    assert!(homes.body.contains(&format!("<c:calendar-home-set><d:href>{home}</d:href>")), "{}", homes.body);
    // macOS's client takes the path it is given as the principal and asks it for the homes.
    let at_root = client.propfind("/dav/", "0", HOMES).await;
    assert!(at_root.body.contains(&format!("<c:calendar-home-set><d:href>{home}</d:href>")), "{}", at_root.body);
    assert!(at_root.body.contains(&format!("<card:addressbook-home-set><d:href>{principal}contacts/</d:href>")), "{}", at_root.body);
    let listed = client.propfind(&home, "1", COLLECTIONS).await;
    let at = calendar_at(&principal);
    let found = listed.responses();
    let mine = found.get(&at).unwrap_or_else(|| panic!("the calendar listed: {}", listed.body));
    assert!(mine.contains("<d:displayname>My calendar</d:displayname>") && mine.contains("<ical:calendar-color>#273EB2</ical:calendar-color>"), "{mine}");
    assert!(mine.contains("<d:write/>"), "the person's own calendar is writable");

    // The weeks around today, with each event's text: the event already there.
    let weeks = client.report(&at, "1", WEEKS).await;
    let items = weeks.responses();
    assert_eq!(items.len(), 1, "{}", weeks.body);
    let (href, item) = items.iter().next().expect("one");
    assert!(item.contains("SUMMARY:Lab review") && item.contains("BEGIN:VCALENDAR"), "{item}");
    let got = client.send("GET", href, &[], "").await;
    assert_eq!(got.status, 200);
    let etag = got.header("ETag").expect("an ETag").to_owned();
    assert!(got.body.contains("SUMMARY:Lab review") && got.body.contains("LOCATION:The lab"), "{}", got.body);

    // A sync from nothing, and again with nothing changed.
    let synced = client.sync(&at, "").await;
    assert_eq!(synced.responses().len(), 1);
    let token = synced.sync_token();
    assert!(token.starts_with("urn:cera:sync:"), "{}", synced.body);
    let again = client.sync(&at, &token).await;
    assert!(again.responses().is_empty() && again.sync_token() == token, "{}", again.body);

    // Made, as Thunderbird makes one.
    let new = format!("{at}b1c2-thunderbird.ics");
    let made = client
        .send("PUT", &new, &[("Content-Type", "text/calendar; charset=utf-8"), ("If-None-Match", "*")], &thunderbird_event("b1c2-thunderbird", "Planning", 14))
        .await;
    assert_eq!(made.status, 201, "{}", made.body);
    let proton = events.kept.lock().expect("kept").get("dav1").cloned().expect("Proton has it");
    assert_eq!(proton["UID"], "b1c2-thunderbird", "the client's UID kept");
    assert_eq!(proton["Notifications"], json!([{ "Type": 1, "Trigger": "-PT15M" }]), "its reminder kept");
    let after = client.sync(&at, &token).await;
    let changed = after.responses();
    assert_eq!(changed.keys().collect::<Vec<_>>(), [&new], "{}", after.body);
    let read = client.send("GET", &new, &[], "").await;
    assert!(read.body.contains("SUMMARY:Planning") && read.body.contains("TRIGGER:-PT15M"), "{}", read.body);
    assert!(read.body.contains("DTSTART;TZID=Europe/Copenhagen:20261230T140000"), "{}", read.body);

    // Changed with a stale ETag: refused from the store, nothing asked; with its own: Proton has the change.
    let renamed = thunderbird_event("b1c2-thunderbird", "Planning, moved", 15);
    let asked = fake.settled_count().await;
    let stale = client.send("PUT", &new, &[("Content-Type", "text/calendar"), ("If-Match", &etag)], &renamed).await;
    assert_eq!(stale.status, 412);
    assert_eq!(fake.settled_count().await, asked, "a stale If-Match asked Proton");
    let current = read.header("ETag").expect("an ETag").to_owned();
    let changed = client.send("PUT", &new, &[("Content-Type", "text/calendar"), ("If-Match", &current)], &renamed).await;
    assert_eq!(changed.status, 204, "{}", changed.body);
    let token = after.sync_token();
    let after = client.sync(&at, &token).await;
    assert_eq!(after.responses().len(), 1, "{}", after.body);
    let read = client.send("GET", &new, &[], "").await;
    assert!(read.body.contains("SUMMARY:Planning\\, moved") && read.body.contains("T150000"), "{}", read.body);
    assert!(read.body.contains("END:VEVENT\r\nEND:VCALENDAR\r\n"), "lines end as iCalendar's do");

    // A UID that is another item's, and what Proton cannot keep: refused, nothing sent.
    let syncs = fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await.len();
    let clash = client.send("PUT", &format!("{at}other.ics"), &[("Content-Type", "text/calendar")], &thunderbird_event("b1c2-thunderbird", "Twin", 9)).await;
    assert_eq!(clash.status, 409, "{}", clash.body);
    assert!(clash.body.contains("no-uid-conflict") && clash.body.contains("b1c2-thunderbird.ics"), "{}", clash.body);
    let guests = thunderbird_event("g1", "Guests", 9).replace("TRANSP:OPAQUE\r\n", "TRANSP:OPAQUE\r\nATTENDEE;CN=Anna:mailto:anna@example.com\r\n");
    let refused = client.send("PUT", &format!("{at}g1.ics"), &[("Content-Type", "text/calendar")], &guests).await;
    assert_eq!(refused.status, 403);
    assert!(refused.body.contains("valid-calendar-object-resource") && refused.body.contains("Guests"), "{}", refused.body);
    assert_eq!(fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await.len(), syncs, "nothing sent");

    // Deleted, and gone from the next sync.
    let current = read.header("ETag").expect("an ETag").to_owned();
    let deleted = client.send("DELETE", &new, &[("If-Match", &current)], "").await;
    assert_eq!(deleted.status, 204, "{}", deleted.body);
    assert!(!events.kept.lock().expect("kept").contains_key("dav1"), "Proton deleted it");
    let token = after.sync_token();
    let after = client.sync(&at, &token).await;
    assert!(after.responses().get(&new).is_some_and(|gone| gone.contains("404")), "{}", after.body);
    assert_eq!(client.send("GET", &new, &[], "").await.status, 404);
}

/// The address book: discovered, a card made as DAVx5 makes one, listed under its name, changed, and deleted.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_makes_changes_and_deletes_a_card() {
    let fake = crate::contacts::two_contacts().await;
    let (_core, account) = fake.sign_in().await;
    let kept = contacts_kept(&fake).await;
    let account = Arc::new(account);
    let (_server, _registry, client, principal) = serving(&account).await;

    let well_known = client.send("PROPFIND", "/.well-known/carddav", &[("Depth", "0")], FIND).await;
    assert_eq!(well_known.status, 301);
    let homes = client.propfind(&principal, "0", HOMES).await;
    let home = format!("{principal}contacts/");
    assert!(homes.body.contains(&format!("<card:addressbook-home-set><d:href>{home}</d:href>")), "{}", homes.body);
    let listed = client.propfind(&home, "1", "").await;
    let book = format!("{home}default/");
    assert!(listed.responses().get(&book).is_some_and(|it| it.contains("<card:addressbook/>")), "{}", listed.body);
    let synced = client.sync(&book, "").await;
    let token = synced.sync_token();

    let at = format!("{book}5c8d9e-davx5.vcf");
    let made = client.send("PUT", &at, &[("Content-Type", "text/vcard; charset=utf-8"), ("If-None-Match", "*")], &davx5_card("5c8d9e-davx5", "Anna Berg", "anna@example.com")).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let sent = kept.kept.lock().expect("kept").get("c-dav1").cloned().expect("Proton has it").0;
    let signed = sent.as_array().expect("cards").iter().find(|card| card["Type"] == 2).expect("signed")["Data"].as_str().expect("text").to_owned();
    assert!(signed.contains("UID:5c8d9e-davx5") && signed.contains("FN:Anna Berg"), "{signed}");
    let after = client.sync(&book, &token).await;
    assert_eq!(after.responses().keys().collect::<Vec<_>>(), [&at], "{}", after.body);
    let read = client.send("GET", &at, &[], "").await;
    assert_eq!(read.status, 200, "{}", read.body);
    assert!(read.body.contains("VERSION:4.0") && read.body.contains("FN:Anna Berg") && read.body.contains("anna@example.com"), "{}", read.body);
    assert!(!read.body.contains("X-PM-"), "Proton's own settings are not the client's");

    // An addressbook-query, as Evolution looks for an address.
    let query = r#"<card:addressbook-query xmlns:d="DAV:" xmlns:card="urn:ietf:params:xml:ns:carddav"><d:prop><d:getetag/></d:prop><card:filter><card:prop-filter name="EMAIL"><card:text-match match-type="contains">anna@</card:text-match></card:prop-filter></card:filter></card:addressbook-query>"#;
    let looked = client.report(&book, "1", query).await;
    assert_eq!(looked.responses().keys().collect::<Vec<_>>(), [&at], "{}", looked.body);

    let etag = read.header("ETag").expect("an ETag").to_owned();
    let grouped = davx5_card("5c8d9e-davx5", "Anna Berg", "anna@example.com").replace("REV:", "CATEGORIES:Friends\r\nREV:");
    let refused = client.send("PUT", &at, &[("Content-Type", "text/vcard"), ("If-Match", &etag)], &grouped).await;
    assert_eq!(refused.status, 403, "a group is set in Cera");
    let renamed = davx5_card("5c8d9e-davx5", "Anna Lund", "anna@example.com");
    let changed = client.send("PUT", &at, &[("Content-Type", "text/vcard"), ("If-Match", &etag)], &renamed).await;
    assert_eq!(changed.status, 204, "{}", changed.body);
    let read = client.send("GET", &at, &[], "").await;
    assert!(read.body.contains("FN:Anna Lund"), "{}", read.body);

    let etag = read.header("ETag").expect("an ETag").to_owned();
    let deleted = client.send("DELETE", &at, &[("If-Match", &etag)], "").await;
    assert_eq!(deleted.status, 204, "{}", deleted.body);
    assert!(!kept.kept.lock().expect("kept").contains_key("c-dav1"), "Proton deleted it");
    let token = after.sync_token();
    let gone = client.sync(&book, &token).await;
    assert!(gone.responses().get(&at).is_some_and(|it| it.contains("404")), "{}", gone.body);
}

/// The server's guards over the wire: wrong credentials, a browser's page, a name that is not this computer's,
/// another account's path, a body too large, and wrong passwords.
#[tokio::test(flavor = "multi_thread")]
async fn the_server_lets_in_only_its_clients() {
    let fake = calendar().await;
    let (_core, account, _) = with_an_event(&fake).await;
    let (server, registry, client, principal) = serving(&account).await;
    let port = server.port();

    let unsigned = raw(port, &format!("PROPFIND /dav/ HTTP/1.1\r\nHost: localhost:{port}\r\nDepth: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")).await;
    assert_eq!(unsigned.status, 401);
    // Digest first, for macOS's own client, which sends no password by Basic over http; Basic after it.
    let challenges: Vec<&str> =
        unsigned.headers.iter().filter(|(name, _)| name.eq_ignore_ascii_case("WWW-Authenticate")).map(|(_, value)| value.as_str()).collect();
    assert!(challenges.len() == 2 && challenges[0].starts_with("Digest") && challenges[1].starts_with("Basic"), "{challenges:?}");
    let nonce = cera_core::dav::digest::nonce_of(challenges[0]).expect("a nonce");
    let by_digest = |password: &str, nonce: &str, uri: &str| {
        let authorization = cera_core::dav::digest::respond(&client.username, password, "PROPFIND", uri, nonce, "0a4f113b");
        format!("PROPFIND /dav/ HTTP/1.1\r\nHost: localhost:{port}\r\nAuthorization: {authorization}\r\nDepth: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
    };
    assert_eq!(raw(port, &by_digest(&client.password, &nonce, "/dav/")).await.status, 207, "signed in by Digest");
    assert_eq!(raw(port, &by_digest("wrong", &nonce, "/dav/")).await.status, 401, "a wrong password by Digest");
    assert_eq!(raw(port, &by_digest(&client.password, &nonce, "/dav/elsewhere/")).await.status, 401, "a response for another path");
    let forged = format!("{}{}", &nonce[..16], "0".repeat(32));
    assert_eq!(raw(port, &by_digest(&client.password, &forged, "/dav/")).await.status, 401, "a nonce not the server's");
    let options = raw(port, &format!("OPTIONS /dav/ HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n")).await;
    assert!(options.status == 200 && options.header("DAV").is_some_and(|it| it.contains("calendar-access")), "{options:?}");

    let page = client.send("PROPFIND", &principal, &[("Depth", "0"), ("Origin", "https://evil.example")], FIND).await;
    assert_eq!(page.status, 403, "a web page's script");
    let rebound = raw(port, &format!("PROPFIND /dav/ HTTP/1.1\r\nHost: evil.example:{port}\r\nDepth: 0\r\nConnection: close\r\n\r\n")).await;
    assert_eq!(rebound.status, 421, "DNS rebinding");
    let elsewhere = client.propfind("/dav/0123456789abcdef/", "0", FIND).await;
    assert_eq!(elsewhere.status, 404, "another account's path");
    let auth = base64::prelude::BASE64_STANDARD.encode(format!("{}:{}", client.username, client.password));
    let declared = format!(
        "PROPFIND {principal} HTTP/1.1\r\nHost: localhost:{port}\r\nAuthorization: Basic {auth}\r\nDepth: 0\r\nContent-Length: {}\r\nConnection: close\r\n\r\n<d:propfind",
        2 << 20
    );
    assert_eq!(raw(port, &declared).await.status, 413, "a body larger than the server takes, refused by its size");

    // Wrong passwords: each one waits before its 401, a few at once, while the right ones are served at once.
    let wrong = Client { port, username: client.username.clone(), password: "wrong".to_owned() };
    let began = std::time::Instant::now();
    let tries = (0..cera_core::dav::server::WRONG_AT_ONCE + 2).map(|_| wrong.propfind("/dav/", "0", FIND));
    let (answers, right) = tokio::join!(futures::future::join_all(tries), async {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let asked = std::time::Instant::now();
        (client.propfind("/dav/", "0", FIND).await, asked.elapsed())
    });
    assert!(answers.iter().all(|answer| answer.status == 401), "{answers:?}");
    assert!(began.elapsed() >= cera_core::dav::server::WRONG_WAIT * 2, "more wrong ones than may wait at once wait their turn");
    assert_eq!(right.0.status, 207, "the right password is served while wrong ones wait");
    assert!(right.1 < cera_core::dav::server::WRONG_WAIT, "served at once: {:?}", right.1);

    // Turned off: the account's credentials no longer sign in, and stopped, the server ends a connection still open.
    registry.stop_serving(&account.user_id);
    assert!(registry.is_empty());
    let mut open = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.expect("connected");
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    drop(server);
    let mut byte = [0u8; 1];
    let ended = tokio::time::timeout(std::time::Duration::from_secs(5), open.read(&mut byte)).await;
    assert!(matches!(ended, Ok(Ok(0) | Err(_))), "the connection ended with the server: {ended:?}");
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err(), "nothing listens");
}

/// An event with guests (or an invitation): listed read only, and a change or a deletion refused before anything is
/// sent, since either would mail its guests from Cera.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_with_guests_is_read_only_to_clients() {
    use crate::calendar::{at, fields, kept, listing, sent};
    use jiff::ToSpan as _;
    let fake = calendar().await;
    crate::system_calendar::listed(&fake).await;
    let (_core, account) = fake.sign_in().await;
    account.create_event(CALENDAR, &fields("Lab review", 10, 11)).await.expect("made");
    let created = sent(&fake, 0).await;
    let mut event = kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"]);
    event["Attendees"] = json!([{ "ID": "att0", "Token": "t0", "Status": 0 }]);
    listing(&fake, &event, 4).await;
    let calendars = account.calendars().await.expect("listed");
    account.period(&calendars, &at(0), &at(0).checked_add(7.days()).expect("a week")).await.expect("the week");
    let account = Arc::new(account);
    let (_server, _registry, client, principal) = serving(&account).await;
    let at = calendar_at(&principal);

    let listed = client.propfind(&at, "1", r#"<d:propfind xmlns:d="DAV:"><d:prop><d:getetag/><d:current-user-privilege-set/></d:prop></d:propfind>"#).await;
    let items = listed.responses();
    let (href, item) = items.iter().find(|(href, _)| href.ends_with(".ics")).unwrap_or_else(|| panic!("the event listed: {}", listed.body));
    assert!(item.contains("<d:read/>") && !item.contains("<d:write/>"), "{item}");
    let etag = client.send("GET", href, &[], "").await.header("ETag").expect("an ETag").to_owned();

    let asked = fake.settled_count().await;
    let deleted = client.send("DELETE", href, &[("If-Match", &etag)], "").await;
    assert_eq!(deleted.status, 403, "{}", deleted.body);
    assert!(deleted.body.contains("need-privileges"), "{}", deleted.body);
    let uid = event["UID"].as_str().expect("a UID");
    let changed = client.send("PUT", href, &[("Content-Type", "text/calendar"), ("If-Match", &etag)], &thunderbird_event(uid, "Lab review, moved", 12)).await;
    assert_eq!(changed.status, 403, "{}", changed.body);
    assert!(changed.body.contains("need-privileges"), "{}", changed.body);
    assert_eq!(fake.settled_count().await, asked, "nothing sent to Proton, no mail to the guests");
}

/// A port remembered is the only one tried: held by another program, the server does not start elsewhere.
#[tokio::test(flavor = "multi_thread")]
async fn a_remembered_port_held_elsewhere_is_not_left() {
    let held = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a port");
    let port = held.local_addr().expect("its address").port();
    let started = DavServer::start(Registry::new(), Some(port)).await;
    assert!(matches!(&started, Err(error) if error.kind() == std::io::ErrorKind::AddrInUse), "{:?}", started.as_ref().map(DavServer::port));
}

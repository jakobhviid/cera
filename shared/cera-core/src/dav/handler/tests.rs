//! The handler against a fake backend: each method and report as Thunderbird, Evolution and DAVx5 send them, and
//! what they are answered. The backend over a real account is tested end to end in `tests/core/dav.rs`.

use std::collections::BTreeMap;
use std::sync::Mutex;

use super::*;
use crate::dav::{Changes, Listing, Principal};

const ACCOUNT: &str = "a1b2c3";
const WORK: &str = "work";
const HOLIDAYS: &str = "holidays";

#[derive(Clone)]
struct Item {
    etag: String,
    span: Option<(i64, i64)>,
    data: String,
    seq: u64,
}

#[derive(Default)]
struct Fake {
    items: Mutex<BTreeMap<(String, String), Item>>,
    gone: Mutex<Vec<(String, String, u64)>>,
    seq: Mutex<u64>,
}

fn event(uid: &str, start: &str, summary: &str) -> String {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nDTSTART:{start}\r\nSUMMARY:{summary}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n")
}

fn card(uid: &str, name: &str, email: &str) -> String {
    format!("BEGIN:VCARD\r\nVERSION:4.0\r\nUID:{uid}\r\nFN:{name}\r\nEMAIL:{email}\r\nEND:VCARD\r\n")
}

impl Fake {
    fn new() -> Self {
        let fake = Fake::default();
        // 2026-12-28 09:00 to 10:00 UTC, and 2027-01-11.
        fake.put(WORK, "standup.ics", Some((1_798_448_400, 1_798_452_000)), &event("standup", "20261228T090000Z", "Standup"));
        fake.put(WORK, "review.ics", Some((1_799_658_000, 1_799_661_600)), &event("review", "20270111T090000Z", "Review"));
        fake.put(HOLIDAYS, "new-year.ics", Some((1_798_761_600, 1_798_848_000)), &event("new-year", "20270101", "New Year"));
        fake.put("default", "anna.vcf", None, &card("anna", "Anna Berg", "anna@example.com"));
        fake.put("default", "bo.vcf", None, &card("bo", "Bo Holm", "bo@example.org"));
        fake
    }

    fn put(&self, collection: &str, name: &str, span: Option<(i64, i64)>, data: &str) {
        let mut seq = self.seq.lock().unwrap();
        *seq += 1;
        let item = Item { etag: format!("\"e{}\"", *seq), span, data: data.to_owned(), seq: *seq };
        self.items.lock().unwrap().insert((collection.to_owned(), name.to_owned()), item);
    }

    fn token(&self) -> String {
        format!("urn:test:{}", *self.seq.lock().unwrap())
    }

    fn entries(&self, collection: &str, since: u64) -> Vec<Entry> {
        self.items
            .lock()
            .unwrap()
            .iter()
            .filter(|((each, _), item)| each == collection && item.seq > since)
            .map(|((_, name), item)| Entry {
                name: name.clone(),
                etag: item.etag.clone(),
                key: name.trim_end_matches(".ics").trim_end_matches(".vcf").to_owned(),
                span: item.span,
                read_only: false,
            })
            .collect()
    }
}

#[async_trait::async_trait]
impl Backend for Fake {
    fn principal(&self) -> Principal {
        Principal { name: "Jane Doe".to_owned(), addresses: vec!["jane@example.com".to_owned()] }
    }

    async fn collections(&self) -> Result<Vec<Collection>, DavError> {
        let calendar = |id: &str, name: &str, writable: bool| Collection {
            id: id.to_owned(),
            kind: Kind::Calendar,
            name: name.to_owned(),
            color: Some("#5252cc".to_owned()),
            description: String::new(),
            writable,
        };
        Ok(vec![
            calendar(WORK, "Work & Play", true),
            calendar(HOLIDAYS, "Holidays", false),
            Collection { id: "default".to_owned(), kind: Kind::AddressBook, name: "Contacts".to_owned(), color: None, description: String::new(), writable: true },
        ])
    }

    async fn listing(&self, collection: &str) -> Result<Listing, DavError> {
        Ok(Listing { token: self.token(), entries: self.entries(collection, 0) })
    }

    async fn changes(&self, collection: &str, token: &str) -> Result<Changes, DavError> {
        let since = if token.is_empty() {
            0
        } else {
            token.strip_prefix("urn:test:").and_then(|seq| seq.parse().ok()).ok_or(DavError::InvalidSyncToken)?
        };
        let gone = self.gone.lock().unwrap().iter().filter(|(each, _, seq)| each == collection && *seq > since).map(|(_, name, _)| name.clone()).collect();
        Ok(Changes { token: self.token(), changed: self.entries(collection, since), gone })
    }

    async fn read(&self, collection: &str, names: &[String]) -> Result<Vec<(String, Result<Body, DavError>)>, DavError> {
        let items = self.items.lock().unwrap();
        let content_type = if collection == "default" { "text/vcard; charset=utf-8" } else { "text/calendar; charset=utf-8" };
        Ok(names
            .iter()
            .map(|name| {
                let body = items
                    .get(&(collection.to_owned(), name.clone()))
                    .map(|item| Body { etag: item.etag.clone(), content_type, data: item.data.clone() })
                    .ok_or(DavError::NotFound);
                (name.clone(), body)
            })
            .collect())
    }

    async fn write(&self, collection: &str, name: &str, body: &str, condition: &Condition) -> Result<Written, DavError> {
        let now = self.items.lock().unwrap().get(&(collection.to_owned(), name.to_owned())).map(|item| item.etag.clone());
        if !condition.holds(now.as_deref()) {
            return Err(DavError::PreconditionFailed);
        }
        if body.contains("VTODO") {
            return Err(DavError::refused(CALDAV, "supported-calendar-component", "events only"));
        }
        self.put(collection, name, Some((1_798_448_400, 1_798_452_000)), body);
        Ok(if now.is_some() { Written::Replaced } else { Written::Created })
    }

    async fn remove(&self, collection: &str, name: &str, condition: &Condition) -> Result<(), DavError> {
        let mut items = self.items.lock().unwrap();
        let key = (collection.to_owned(), name.to_owned());
        let item = items.get(&key).ok_or(DavError::NotFound)?;
        if !condition.holds(Some(&item.etag)) {
            return Err(DavError::PreconditionFailed);
        }
        items.remove(&key);
        let mut seq = self.seq.lock().unwrap();
        *seq += 1;
        self.gone.lock().unwrap().push((collection.to_owned(), name.to_owned(), *seq));
        Ok(())
    }
}

fn request(method: &str, path: &str, depth: Option<&str>, body: &str) -> Request {
    Request { method: method.to_owned(), path: path.to_owned(), depth: depth.map(str::to_owned), body: body.as_bytes().to_vec(), ..Request::default() }
}

async fn send(fake: &Fake, request: Request) -> Response {
    Handler { backend: fake, account: ACCOUNT }.handle(request).await
}

fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response.headers.iter().find(|(each, _)| each.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

/// The `<d:response>`s of a multistatus, by href.
fn responses(body: &str) -> BTreeMap<String, String> {
    body.split("<d:response>")
        .skip(1)
        .filter_map(|part| {
            let href = part.split("<d:href>").nth(1)?.split("</d:href>").next()?;
            Some((href.to_owned(), part.to_owned()))
        })
        .collect()
}

const PRINCIPAL: &str = "/dav/a1b2c3/";

#[tokio::test]
async fn discovery_leads_from_the_root_to_every_collection() {
    let fake = Fake::new();
    // Thunderbird, Evolution and DAVx5 each ask the URL they were given for the principal first.
    let asked = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:current-user-principal/><d:resourcetype/></d:prop></d:propfind>"#;
    let root = send(&fake, request("PROPFIND", "/dav/", Some("0"), asked)).await;
    assert_eq!(root.status, 207);
    assert!(root.body.contains(&format!("<d:current-user-principal><d:href>{PRINCIPAL}</d:href></d:current-user-principal>")), "{}", root.body);

    let homes = r#"<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:card="urn:ietf:params:xml:ns:carddav">
        <d:prop><c:calendar-home-set/><card:addressbook-home-set/><c:calendar-user-address-set/><d:displayname/></d:prop></d:propfind>"#;
    let principal = send(&fake, request("PROPFIND", PRINCIPAL, Some("0"), homes)).await;
    assert!(principal.body.contains("<c:calendar-home-set><d:href>/dav/a1b2c3/calendars/</d:href></c:calendar-home-set>"), "{}", principal.body);
    assert!(principal.body.contains("<card:addressbook-home-set><d:href>/dav/a1b2c3/contacts/</d:href></card:addressbook-home-set>"));
    assert!(principal.body.contains("<d:href>mailto:jane@example.com</d:href>") && principal.body.contains("<d:displayname>Jane Doe</d:displayname>"));

    // Thunderbird lists the calendar home with what it shows of each calendar.
    let listed = r#"<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/" xmlns:ical="http://apple.com/ns/ical/">
        <d:prop><d:resourcetype/><d:displayname/><ical:calendar-color/><cs:getctag/><d:sync-token/><c:supported-calendar-component-set/>
        <d:current-user-privilege-set/><x:unknown xmlns:x="urn:example"/></d:prop></d:propfind>"#;
    let home = send(&fake, request("PROPFIND", "/dav/a1b2c3/calendars/", Some("1"), listed)).await;
    let found = responses(&home.body);
    assert_eq!(found.keys().collect::<Vec<_>>(), ["/dav/a1b2c3/calendars/", "/dav/a1b2c3/calendars/holidays/", "/dav/a1b2c3/calendars/work/"]);
    let work = &found["/dav/a1b2c3/calendars/work/"];
    assert!(work.contains("<d:resourcetype><d:collection/><c:calendar/></d:resourcetype>"), "{work}");
    assert!(work.contains("<d:displayname>Work &amp; Play</d:displayname>") && work.contains("<ical:calendar-color>#5252cc</ical:calendar-color>"));
    assert!(work.contains("<c:comp name=\"VEVENT\"/>") && work.contains("<cs:getctag>urn:test:5</cs:getctag>"));
    assert!(work.contains("<d:write/>") && !found["/dav/a1b2c3/calendars/holidays/"].contains("<d:write/>"), "a holiday calendar is read-only");
    assert!(work.contains("<x:unknown xmlns:x=\"urn:example\"/>") && work.contains("404 Not Found"), "an unknown property is not found");

    let book = send(&fake, request("PROPFIND", "/dav/a1b2c3/contacts/", Some("1"), "")).await;
    assert!(book.body.contains("<card:addressbook/>"), "an empty body asks every property: {}", book.body);
}

#[tokio::test]
async fn what_is_not_this_accounts_or_unbounded_is_refused() {
    let fake = Fake::new();
    let elsewhere = send(&fake, request("PROPFIND", "/dav/someone-else/", Some("0"), "")).await;
    assert_eq!(elsewhere.status, 404, "another account's principal is not found");
    // Infinity, or no Depth, is taken as 1, as SabreDAV takes it.
    let infinite = send(&fake, request("PROPFIND", "/dav/a1b2c3/calendars/", Some("infinity"), "")).await;
    assert_eq!(infinite.status, 207);
    assert_eq!(responses(&infinite.body).len(), 3, "the home and its two calendars: {}", infinite.body);
    let unbounded = send(&fake, request("PROPFIND", PRINCIPAL, None, "")).await;
    assert_eq!(unbounded.status, 207);
    // Many properties named, the same again and again: each answered once; past the most, refused.
    let named = |count: usize, each: &dyn Fn(usize) -> String| {
        format!(r#"<d:propfind xmlns:d="DAV:" xmlns:x="urn:x"><d:prop>{}</d:prop></d:propfind>"#, (0..count).map(each).collect::<String>())
    };
    let repeated = send(&fake, request("PROPFIND", PRINCIPAL, Some("0"), &named(5000, &|_| "<d:displayname/>".to_owned()))).await;
    assert_eq!(repeated.status, 207);
    assert_eq!(repeated.body.matches("<d:displayname>").count(), 1, "named once: {}", repeated.body);
    let many = send(&fake, request("PROPFIND", PRINCIPAL, Some("0"), &named(201, &|n| format!("<x:p{n}/>")))).await;
    assert_eq!(many.status, 400, "more than the most properties");
    let entity = r#"<?xml version="1.0"?><!DOCTYPE d [<!ENTITY x "y">]><d:propfind xmlns:d="DAV:"><d:prop>&x;</d:prop></d:propfind>"#;
    assert_eq!(send(&fake, request("PROPFIND", PRINCIPAL, Some("0"), entity)).await.status, 400);
    assert_eq!(send(&fake, request("PROPFIND", "/dav/a1b2c3/calendars/../contacts/", Some("0"), "")).await.status, 404);
    assert_eq!(send(&fake, request("MKCALENDAR", "/dav/a1b2c3/calendars/new/", None, "")).await.status, 403);
    assert_eq!(send(&fake, request("LOCK", "/dav/a1b2c3/calendars/work/standup.ics", None, "")).await.status, 405);
    let changed = r#"<d:propertyupdate xmlns:d="DAV:"><d:set><d:prop><d:displayname>Mine</d:displayname></d:prop></d:set></d:propertyupdate>"#;
    let patched = send(&fake, request("PROPPATCH", "/dav/a1b2c3/calendars/work/", None, changed)).await;
    assert_eq!(patched.status, 207);
    assert!(patched.body.contains("403 Forbidden"), "a calendar is renamed in Cera: {}", patched.body);
    // A card is not under the calendars.
    assert_eq!(send(&fake, request("GET", "/dav/a1b2c3/calendars/default/anna.vcf", None, "")).await.status, 404);
}

#[tokio::test]
async fn a_calendar_query_gives_the_events_in_its_time_range() {
    let fake = Fake::new();
    // As Thunderbird asks for the weeks around today, with each event's text.
    let query = r#"<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop>
        <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"><c:time-range start="20261228T000000Z" end="20270104T000000Z"/>
        </c:comp-filter></c:comp-filter></c:filter></c:calendar-query>"#;
    let answer = send(&fake, request("REPORT", "/dav/a1b2c3/calendars/work/", Some("1"), query)).await;
    assert_eq!(answer.status, 207);
    let found = responses(&answer.body);
    assert_eq!(found.keys().collect::<Vec<_>>(), ["/dav/a1b2c3/calendars/work/standup.ics"]);
    assert!(found["/dav/a1b2c3/calendars/work/standup.ics"].contains("SUMMARY:Standup"));
    assert!(found["/dav/a1b2c3/calendars/work/standup.ics"].contains("<d:getetag>&quot;e1&quot;</d:getetag>"));
    // Evolution asks for every event's ETag alone.
    let all = r#"<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/></d:prop>
        <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"/></c:comp-filter></c:filter></c:calendar-query>"#;
    let every = send(&fake, request("REPORT", "/dav/a1b2c3/calendars/work/", Some("1"), all)).await;
    assert_eq!(responses(&every.body).len(), 2);
    assert!(!every.body.contains("SUMMARY"), "no data unless asked");
    let todos = all.replace("name=\"VEVENT\"", "name=\"VTODO\"");
    assert!(responses(&send(&fake, request("REPORT", "/dav/a1b2c3/calendars/work/", Some("1"), &todos)).await.body).is_empty());
}

#[tokio::test]
async fn a_multiget_gives_each_asked_and_says_which_are_not_there() {
    let fake = Fake::new();
    let multiget = r#"<c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop>
        <d:href>/dav/a1b2c3/calendars/work/review.ics</d:href><d:href>http://localhost:8232/dav/a1b2c3/calendars/work/standup.ics</d:href>
        <d:href>/dav/a1b2c3/calendars/work/gone.ics</d:href></c:calendar-multiget>"#;
    let answer = send(&fake, request("REPORT", "/dav/a1b2c3/calendars/work/", Some("1"), multiget)).await;
    let found = responses(&answer.body);
    assert!(found["/dav/a1b2c3/calendars/work/review.ics"].contains("SUMMARY:Review"));
    assert!(found["/dav/a1b2c3/calendars/work/standup.ics"].contains("SUMMARY:Standup"), "a whole URL is answered by the path it names");
    assert!(found["/dav/a1b2c3/calendars/work/gone.ics"].contains("404 Not Found"));
    let cards = r#"<card:addressbook-multiget xmlns:d="DAV:" xmlns:card="urn:ietf:params:xml:ns:carddav"><d:prop><d:getetag/><card:address-data/></d:prop>
        <d:href>/dav/a1b2c3/contacts/default/bo.vcf</d:href></card:addressbook-multiget>"#;
    let book = send(&fake, request("REPORT", "/dav/a1b2c3/contacts/default/", Some("1"), cards)).await;
    assert!(book.body.contains("FN:Bo Holm"), "{}", book.body);
}

#[tokio::test]
async fn an_addressbook_query_matches_a_name_or_an_address() {
    let fake = Fake::new();
    let query = |property: &str, text: &str| {
        format!(
            r#"<card:addressbook-query xmlns:d="DAV:" xmlns:card="urn:ietf:params:xml:ns:carddav"><d:prop><d:getetag/></d:prop>
            <card:filter><card:prop-filter name="{property}"><card:text-match collation="i;unicode-casemap" match-type="contains">{text}</card:text-match>
            </card:prop-filter></card:filter></card:addressbook-query>"#
        )
    };
    let by_name = send(&fake, request("REPORT", "/dav/a1b2c3/contacts/default/", Some("1"), &query("FN", "anna"))).await;
    assert_eq!(responses(&by_name.body).keys().collect::<Vec<_>>(), ["/dav/a1b2c3/contacts/default/anna.vcf"]);
    let by_address = send(&fake, request("REPORT", "/dav/a1b2c3/contacts/default/", Some("1"), &query("EMAIL", "example.org"))).await;
    assert_eq!(responses(&by_address.body).keys().collect::<Vec<_>>(), ["/dav/a1b2c3/contacts/default/bo.vcf"]);
}

#[tokio::test]
async fn a_sync_gives_what_changed_and_what_went_since_its_token() {
    let fake = Fake::new();
    let sync = |token: &str| {
        format!(
            r#"<d:sync-collection xmlns:d="DAV:"><d:sync-token>{token}</d:sync-token><d:sync-level>1</d:sync-level><d:prop><d:getetag/></d:prop></d:sync-collection>"#
        )
    };
    // DAVx5 syncs from nothing first.
    let first = send(&fake, request("REPORT", "/dav/a1b2c3/calendars/work/", Some("0"), &sync(""))).await;
    assert_eq!(first.status, 207);
    assert_eq!(responses(&first.body).len(), 2);
    assert!(first.body.contains("<d:sync-token>urn:test:5</d:sync-token>"), "{}", first.body);
    // Nothing changed: nothing listed.
    let again = send(&fake, request("REPORT", "/dav/a1b2c3/calendars/work/", Some("0"), &sync("urn:test:5"))).await;
    assert!(responses(&again.body).is_empty());

    let mut put = request("PUT", "/dav/a1b2c3/calendars/work/standup.ics", None, &event("standup", "20261228T090000Z", "Standup, moved"));
    put.if_match = Some("\"e1\"".to_owned());
    put.content_type = Some("text/calendar; charset=utf-8".to_owned());
    assert_eq!(send(&fake, put).await.status, 204);
    let mut delete = request("DELETE", "/dav/a1b2c3/calendars/work/review.ics", None, "");
    delete.if_match = Some("\"e2\"".to_owned());
    assert_eq!(send(&fake, delete).await.status, 204);

    let after = send(&fake, request("REPORT", "/dav/a1b2c3/calendars/work/", Some("0"), &sync("urn:test:5"))).await;
    let found = responses(&after.body);
    assert!(found["/dav/a1b2c3/calendars/work/standup.ics"].contains("<d:getetag>&quot;e6&quot;</d:getetag>"), "{}", after.body);
    assert!(found["/dav/a1b2c3/calendars/work/review.ics"].contains("<d:status>HTTP/1.1 404 Not Found</d:status>"));
    assert!(after.body.contains("<d:sync-token>urn:test:7</d:sync-token>"));

    let stale = send(&fake, request("REPORT", "/dav/a1b2c3/calendars/work/", Some("0"), &sync("urn:other:1"))).await;
    assert_eq!(stale.status, 403);
    assert!(stale.body.contains("<d:valid-sync-token/>"), "{}", stale.body);
}

#[tokio::test]
async fn get_put_and_delete_keep_to_their_etags() {
    let fake = Fake::new();
    let got = send(&fake, request("GET", "/dav/a1b2c3/calendars/work/standup.ics", None, "")).await;
    assert_eq!(got.status, 200);
    assert_eq!(header(&got, "ETag"), Some("\"e1\""));
    assert_eq!(header(&got, "Content-Type"), Some("text/calendar; charset=utf-8"));
    assert!(got.body.contains("SUMMARY:Standup"));
    let head = send(&fake, request("HEAD", "/dav/a1b2c3/calendars/work/standup.ics", None, "")).await;
    assert!(head.status == 200 && head.body.is_empty());
    assert_eq!(send(&fake, request("GET", "/dav/a1b2c3/calendars/work/none.ics", None, "")).await.status, 404);

    // A new event, as every client makes one: If-None-Match: *.
    let mut create = request("PUT", "/dav/a1b2c3/calendars/work/new.ics", None, &event("new", "20261229T120000Z", "Lunch"));
    create.if_none_match = Some("*".to_owned());
    create.content_type = Some("text/calendar".to_owned());
    let created = send(&fake, create.clone()).await;
    assert_eq!(created.status, 201);
    assert_eq!(header(&created, "ETag"), None, "the client reads back what Cera keeps");
    assert_eq!(send(&fake, create).await.status, 412, "made once only");

    let mut stale = request("PUT", "/dav/a1b2c3/calendars/work/standup.ics", None, &event("standup", "20261228T090000Z", "Mine"));
    stale.if_match = Some("\"e0\"".to_owned());
    assert_eq!(send(&fake, stale).await.status, 412, "changed elsewhere since the client read it");

    let mut wrong = request("PUT", "/dav/a1b2c3/calendars/work/x.ics", None, "BEGIN:VCARD\r\nEND:VCARD\r\n");
    wrong.content_type = Some("text/vcard".to_owned());
    assert_eq!(send(&fake, wrong).await.status, 415);
    let held = send(&fake, request("PUT", "/dav/a1b2c3/calendars/holidays/x.ics", None, &event("x", "20270101", "Mine"))).await;
    assert_eq!(held.status, 403, "a read-only calendar");
    assert!(held.body.contains("<d:need-privileges/>"), "{}", held.body);
    let todo = send(&fake, request("PUT", "/dav/a1b2c3/calendars/work/t.ics", None, "BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nEND:VTODO\r\nEND:VCALENDAR\r\n")).await;
    assert_eq!(todo.status, 403);
    assert!(todo.body.contains("<c:supported-calendar-component/>") && todo.body.contains("events only"), "{}", todo.body);
    let latin = Request { body: vec![0xff, 0xfe], ..request("PUT", "/dav/a1b2c3/contacts/default/z.vcf", None, "") };
    assert_eq!(send(&fake, latin).await.status, 403);

    let mut delete = request("DELETE", "/dav/a1b2c3/contacts/default/anna.vcf", None, "");
    delete.if_match = Some("\"e0\"".to_owned());
    assert_eq!(send(&fake, delete.clone()).await.status, 412);
    delete.if_match = Some("\"e4\"".to_owned());
    assert_eq!(send(&fake, delete.clone()).await.status, 204);
    assert_eq!(send(&fake, delete).await.status, 404);
    assert_eq!(send(&fake, request("DELETE", "/dav/a1b2c3/calendars/holidays/new-year.ics", None, "")).await.status, 403);
}

#[test]
fn options_say_what_is_spoken() {
    let answer = options();
    assert_eq!(answer.status, 200);
    assert_eq!(header(&answer, "DAV"), Some(DAV_CLASSES));
    assert!(header(&answer, "Allow").is_some_and(|allow| allow.contains("REPORT")));
}

#[test]
fn paths_are_read_segment_by_segment() {
    assert_eq!(place("/dav/a1b2c3/calendars/work/a%20b.ics", ACCOUNT), Ok(Place::Item(Kind::Calendar, "work".into(), "a b.ics".into())));
    assert_eq!(place("/", ACCOUNT), Ok(Place::Root));
    assert_eq!(place("/dav/a1b2c3", ACCOUNT), Ok(Place::Principal));
    assert_eq!(place("/dav/a1b2c3/contacts/", ACCOUNT), Ok(Place::Home(Kind::AddressBook)));
    assert_eq!(place("/dav/a1b2c3//contacts/", ACCOUNT), Err(DavError::NotFound));
    assert_eq!(place("/dav/a1b2c3/calendars/work/%2F.ics", ACCOUNT), Err(DavError::NotFound), "an encoded slash names nothing");
    assert_eq!(place("/dav/a1b2c3/files/", ACCOUNT), Err(DavError::NotFound));
    assert_eq!(item_href(ACCOUNT, Kind::Calendar, "work", "a b@c.ics"), "/dav/a1b2c3/calendars/work/a%20b@c.ics");
}

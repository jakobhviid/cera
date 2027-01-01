//! Each DAV method answered over one account's [`Backend`], with no HTTP of its own: the server gives a [`Request`]
//! whose credentials it has checked, and sends back the [`Response`].
//!
//! The places, under `/dav/` (RFC 6764's `.well-known` names lead there):
//! - `/dav/` the root, and `/dav/<account>/` the principal, whose `calendar-home-set` and `addressbook-home-set` (the
//!   root's too, for a client that takes the root as the principal) are
//! - `/dav/<account>/calendars/`, each calendar `/dav/<account>/calendars/<calendar>/` and its events `<name>.ics`;
//! - `/dav/<account>/contacts/`, the address book `/dav/<account>/contacts/default/` and its cards `<name>.vcf`.
//!
//! `<account>` and `<calendar>` are tags that name nothing; another account's path is not found.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

use super::write::{Multistatus, Value, uid_conflict};
use super::xml::{self, APPLE, CALDAV, CALENDARSERVER, CARDDAV, DAV, Name, Props, Report};
use super::{Backend, Body, Collection, Condition, DavError, Entry, Kind, Written};

/// The methods Cera answers, for `Allow`.
pub const ALLOW: &str = "OPTIONS, GET, HEAD, PUT, DELETE, PROPFIND, PROPPATCH, REPORT";
/// The classes Cera speaks, for `DAV`.
pub const DAV_CLASSES: &str = "1, 3, calendar-access, addressbook";
/// The largest item a client may write: what Proton takes of a card with its photo, with room.
pub const MAX_ITEM: usize = 4 << 20;

/// What may stand in a path segment unencoded: RFC 3986's unreserved characters and `@`, which UIDs often have.
const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~').remove(b'@');

/// A request, its credentials checked.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub method: String,
    /// The path, without its query.
    pub path: String,
    pub depth: Option<String>,
    pub if_match: Option<String>,
    pub if_none_match: Option<String>,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

/// An answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

impl Response {
    fn new(status: u16) -> Self {
        Self { status, headers: Vec::new(), body: String::new() }
    }

    fn xml(status: u16, body: String) -> Self {
        Self { status, headers: vec![("Content-Type", "application/xml; charset=utf-8".to_owned())], body }
    }

    fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    /// The answer to `error`, its body naming the precondition and why.
    pub fn from_error(error: &DavError, account: &str) -> Self {
        match error {
            DavError::NotFound => Self::new(404),
            DavError::BadRequest(why) => Self::xml(400, super::write::error(None, why)),
            DavError::Forbidden { condition, why } => Self::xml(403, super::write::error(*condition, why)),
            DavError::UidConflict { namespace, existing } => {
                let kind = if *namespace == CALDAV { Kind::Calendar } else { Kind::AddressBook };
                let (collection, name) = existing.split_once('/').unwrap_or(("", existing));
                Self::xml(409, uid_conflict(namespace, &item_href(account, kind, collection, name)))
            }
            DavError::PreconditionFailed => Self::new(412),
            DavError::InvalidSyncToken => Self::xml(403, super::write::error(Some((DAV, "valid-sync-token")), "")),
            DavError::TooLarge => Self::xml(413, super::write::error(Some((CALDAV, "max-resource-size")), "")),
            DavError::UnsupportedMediaType => Self::new(415),
            DavError::Unavailable(why) => Self::xml(503, super::write::error(None, why)).header("Retry-After", "60"),
            DavError::Paced(after) => {
                Self::xml(503, super::write::error(None, "Too many changes from other apps at once; Cera takes them again shortly"))
                    .header("Retry-After", after.to_string())
            }
            DavError::Internal(_) => Self::new(500),
        }
    }
}

/// Where a path leads.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    Root,
    Principal,
    Home(Kind),
    Collection(Kind, String),
    Item(Kind, String, String),
}

fn kind_segment(kind: Kind) -> &'static str {
    match kind {
        Kind::Calendar => "calendars",
        Kind::AddressBook => "contacts",
    }
}

pub fn principal_href(account: &str) -> String {
    format!("/dav/{account}/")
}

fn home_href(account: &str, kind: Kind) -> String {
    format!("/dav/{account}/{}/", kind_segment(kind))
}

fn collection_href(account: &str, kind: Kind, collection: &str) -> String {
    format!("{}{}/", home_href(account, kind), utf8_percent_encode(collection, SEGMENT))
}

fn item_href(account: &str, kind: Kind, collection: &str, name: &str) -> String {
    format!("{}{}", collection_href(account, kind, collection), utf8_percent_encode(name, SEGMENT))
}

/// Whether `name` may name an item: not empty, no slash or control character, not `.` or `..`, not too long.
fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 255 && name != "." && name != ".." && !name.chars().any(|c| c == '/' || c.is_control())
}

/// Where `path` leads for the account `account`; another account's path is not found.
fn place(path: &str, account: &str) -> Result<Place, DavError> {
    let mut segments = Vec::new();
    let raw: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    for (at, segment) in raw.iter().enumerate() {
        if segment.is_empty() {
            // Only a trailing slash may leave a segment empty.
            if at + 1 == raw.len() {
                continue;
            }
            return Err(DavError::NotFound);
        }
        let decoded = percent_decode_str(segment).decode_utf8().map_err(|_| DavError::NotFound)?;
        if !valid_name(&decoded) {
            return Err(DavError::NotFound);
        }
        segments.push(decoded.into_owned());
    }
    let segments: Vec<&str> = segments.iter().map(String::as_str).collect();
    let kind = |segment: &str| match segment {
        "calendars" => Ok(Kind::Calendar),
        "contacts" => Ok(Kind::AddressBook),
        _ => Err(DavError::NotFound),
    };
    match segments.as_slice() {
        [] | ["dav"] => Ok(Place::Root),
        ["dav", who, rest @ ..] => {
            if *who != account {
                return Err(DavError::NotFound);
            }
            match rest {
                [] => Ok(Place::Principal),
                [home] => Ok(Place::Home(kind(home)?)),
                [home, collection] => Ok(Place::Collection(kind(home)?, (*collection).to_owned())),
                [home, collection, name] => Ok(Place::Item(kind(home)?, (*collection).to_owned(), (*name).to_owned())),
                _ => Err(DavError::NotFound),
            }
        }
        _ => Err(DavError::NotFound),
    }
}

/// The path of an `href` a client gave, which may be a whole URL.
fn href_path(href: &str) -> &str {
    let href = href.trim();
    match href.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("/", |at| &rest[at..]),
        None => href,
    }
}

/// A `Depth` header's levels: 0, else 1. Infinity, or none (which means infinity), is taken as 1, as SabreDAV takes
/// it: the tree is never deeper than a collection's items, so 1 is all of it below a collection.
fn depth(request: &Request) -> u8 {
    match request.depth.as_deref().map(str::trim) {
        Some("0") => 0,
        _ => 1,
    }
}

/// The ETags of an `If-Match` or `If-None-Match` header.
fn tags(header: &str) -> Vec<String> {
    header.split(',').map(|tag| tag.trim().trim_start_matches("W/").to_owned()).filter(|tag| !tag.is_empty()).collect()
}

fn condition(request: &Request) -> Condition {
    Condition {
        if_match: request.if_match.as_deref().map(tags),
        if_none_match_any: request.if_none_match.as_deref().is_some_and(|header| tags(header).iter().any(|tag| tag == "*")),
    }
}

fn bad_xml(error: xml::XmlError) -> DavError {
    DavError::BadRequest(error.to_string())
}

fn content_type(kind: Kind) -> &'static str {
    match kind {
        Kind::Calendar => "text/calendar; charset=utf-8",
        Kind::AddressBook => "text/vcard; charset=utf-8",
    }
}

fn privileges(writable: bool) -> String {
    let mut all = vec!["read", "read-current-user-privilege-set"];
    if writable {
        all.extend(["write", "write-content", "bind", "unbind"]);
    }
    all.iter().map(|privilege| format!("<d:privilege><d:{privilege}/></d:privilege>")).collect()
}

fn reports(kind: Kind) -> String {
    let own = match kind {
        Kind::Calendar => ["c:calendar-query", "c:calendar-multiget"],
        Kind::AddressBook => ["card:addressbook-query", "card:addressbook-multiget"],
    };
    own.iter()
        .chain(&["d:sync-collection"])
        .map(|report| format!("<d:supported-report><d:report><{report}/></d:report></d:supported-report>"))
        .collect()
}

/// The properties a resource has, in the order a `propname` lists them.
fn names_of(place: &Place) -> Vec<Name> {
    let names: &[(&str, &str)] = match place {
        // The signed-in account's homes at the root too: macOS's client takes the path it is given as the principal,
        // and asks it for them, never following `current-user-principal` (measured, docs/design/system-calendars.md).
        Place::Root => &[
            (DAV, "resourcetype"),
            (DAV, "displayname"),
            (DAV, "current-user-principal"),
            (DAV, "principal-collection-set"),
            (CALDAV, "calendar-home-set"),
            (CALDAV, "calendar-user-address-set"),
            (CARDDAV, "addressbook-home-set"),
        ],
        Place::Principal => &[
            (DAV, "resourcetype"),
            (DAV, "displayname"),
            (DAV, "current-user-principal"),
            (DAV, "principal-URL"),
            (DAV, "owner"),
            (CALDAV, "calendar-home-set"),
            (CALDAV, "calendar-user-address-set"),
            (CARDDAV, "addressbook-home-set"),
        ],
        Place::Home(_) => &[(DAV, "resourcetype"), (DAV, "displayname"), (DAV, "current-user-principal"), (DAV, "owner")],
        Place::Collection(Kind::Calendar, _) => &[
            (DAV, "resourcetype"),
            (DAV, "displayname"),
            (DAV, "current-user-principal"),
            (DAV, "owner"),
            (DAV, "sync-token"),
            (DAV, "supported-report-set"),
            (DAV, "current-user-privilege-set"),
            (CALENDARSERVER, "getctag"),
            (APPLE, "calendar-color"),
            (CALDAV, "calendar-description"),
            (CALDAV, "supported-calendar-component-set"),
            (CALDAV, "supported-calendar-data"),
            (CALDAV, "max-resource-size"),
        ],
        Place::Collection(Kind::AddressBook, _) => &[
            (DAV, "resourcetype"),
            (DAV, "displayname"),
            (DAV, "current-user-principal"),
            (DAV, "owner"),
            (DAV, "sync-token"),
            (DAV, "supported-report-set"),
            (DAV, "current-user-privilege-set"),
            (CALENDARSERVER, "getctag"),
            (CARDDAV, "addressbook-description"),
            (CARDDAV, "supported-address-data"),
            (CARDDAV, "max-resource-size"),
        ],
        Place::Item(Kind::Calendar, ..) => {
            &[(DAV, "resourcetype"), (DAV, "getetag"), (DAV, "getcontenttype"), (DAV, "current-user-privilege-set"), (CALDAV, "calendar-data")]
        }
        Place::Item(Kind::AddressBook, ..) => {
            &[(DAV, "resourcetype"), (DAV, "getetag"), (DAV, "getcontenttype"), (DAV, "current-user-privilege-set"), (CARDDAV, "address-data")]
        }
    };
    names.iter().map(|(ns, local)| Name::new(ns, local)).collect()
}

/// The properties `allprop` gives: the RFCs' live properties, not a calendar's or card's data.
fn all_of(place: &Place) -> Vec<Name> {
    names_of(place).into_iter().filter(|name| !name.is(CALDAV, "calendar-data") && !name.is(CARDDAV, "address-data")).collect()
}

/// What a resource's properties say.
struct Context<'a> {
    account: &'a str,
    principal: &'a super::Principal,
    collection: Option<&'a Collection>,
    token: Option<&'a str>,
    entry: Option<&'a Entry>,
    body: Option<&'a Body>,
}

fn value_of(place: &Place, name: &Name, context: &Context<'_>) -> Option<Value> {
    let account = context.account;
    let ns = name.ns.as_str();
    let local = name.local.as_str();
    if !names_of(place).contains(name) {
        return None;
    }
    Some(match (ns, local) {
        (DAV, "resourcetype") => Value::Xml(match place {
            Place::Root | Place::Home(_) => "<d:collection/>".to_owned(),
            Place::Principal => "<d:principal/>".to_owned(),
            Place::Collection(Kind::Calendar, _) => "<d:collection/><c:calendar/>".to_owned(),
            Place::Collection(Kind::AddressBook, _) => "<d:collection/><card:addressbook/>".to_owned(),
            Place::Item(..) => String::new(),
        }),
        (DAV, "displayname") => Value::Text(match place {
            Place::Root => "Cera".to_owned(),
            Place::Principal => context.principal.name.clone(),
            Place::Home(Kind::Calendar) => "Calendars".to_owned(),
            Place::Home(Kind::AddressBook) => "Contacts".to_owned(),
            Place::Collection(..) => context.collection?.name.clone(),
            Place::Item(..) => return None,
        }),
        (DAV, "current-user-principal") | (DAV, "principal-URL") | (DAV, "owner") => Value::Href(principal_href(account)),
        (DAV, "principal-collection-set") => Value::Href("/dav/".to_owned()),
        (CALDAV, "calendar-home-set") => Value::Href(home_href(account, Kind::Calendar)),
        (CARDDAV, "addressbook-home-set") => Value::Href(home_href(account, Kind::AddressBook)),
        (CALDAV, "calendar-user-address-set") => {
            Value::Hrefs(context.principal.addresses.iter().map(|address| format!("mailto:{address}")).collect())
        }
        (DAV, "sync-token") | (CALENDARSERVER, "getctag") => Value::Text(context.token?.to_owned()),
        (DAV, "supported-report-set") => match place {
            Place::Collection(kind, _) => Value::Xml(reports(*kind)),
            _ => return None,
        },
        // An item with guests is read-only in a writable calendar (`Entry::read_only`).
        (DAV, "current-user-privilege-set") => Value::Xml(privileges(context.collection?.writable && !context.entry.is_some_and(|entry| entry.read_only))),
        (APPLE, "calendar-color") => Value::Text(context.collection?.color.clone()?),
        (CALDAV, "calendar-description") | (CARDDAV, "addressbook-description") => Value::Text(context.collection?.description.clone()),
        (CALDAV, "supported-calendar-component-set") => Value::Xml("<c:comp name=\"VEVENT\"/>".to_owned()),
        (CALDAV, "supported-calendar-data") => Value::Xml("<c:calendar-data content-type=\"text/calendar\" version=\"2.0\"/>".to_owned()),
        (CARDDAV, "supported-address-data") => Value::Xml(
            "<card:address-data-type content-type=\"text/vcard\" version=\"4.0\"/><card:address-data-type content-type=\"text/vcard\" version=\"3.0\"/>"
                .to_owned(),
        ),
        (CALDAV, "max-resource-size") | (CARDDAV, "max-resource-size") => Value::Text(MAX_ITEM.to_string()),
        (DAV, "getetag") => Value::Text(context.entry.map(|entry| entry.etag.clone()).or_else(|| context.body.map(|body| body.etag.clone()))?),
        (DAV, "getcontenttype") => match place {
            Place::Item(kind, ..) => Value::Text(content_type(*kind).to_owned()),
            _ => return None,
        },
        (CALDAV, "calendar-data") | (CARDDAV, "address-data") => Value::Text(context.body?.data.clone()),
        _ => return None,
    })
}

/// One resource's response in a multistatus: its properties as `props` asks.
fn respond(answer: &mut Multistatus, href: &str, place: &Place, props: &Props, context: &Context<'_>) {
    let asked = match props {
        Props::All => all_of(place),
        Props::Names => {
            let found: Vec<(Name, Value)> = names_of(place).into_iter().map(|name| (name, Value::Empty)).collect();
            answer.response(href, &found, &[], &[]);
            return;
        }
        Props::Named(names) => names.clone(),
    };
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for name in asked {
        match value_of(place, &name, context) {
            Some(value) => found.push((name, value)),
            None => missing.push(name),
        }
    }
    answer.response(href, &found, &missing, &[]);
}

/// Whether `props` asks for the items' data.
fn asks_data(props: &Props) -> bool {
    match props {
        Props::Named(names) => names.iter().any(|name| name.is(CALDAV, "calendar-data") || name.is(CARDDAV, "address-data")),
        Props::All | Props::Names => false,
    }
}

/// One account's DAV, over its backend.
pub struct Handler<'a> {
    pub backend: &'a dyn Backend,
    /// The account's tag, its principal's path segment.
    pub account: &'a str,
}

impl Handler<'_> {
    pub async fn handle(&self, request: Request) -> Response {
        match self.answer(&request).await {
            Ok(response) => response,
            Err(error) => {
                // Its kind alone: the words of an inner error may quote what a client sent.
                if matches!(error, DavError::Internal(_)) {
                    tracing::warn!(method = %request.method, "a DAV request failed inside Cera");
                }
                Response::from_error(&error, self.account)
            }
        }
    }

    async fn answer(&self, request: &Request) -> Result<Response, DavError> {
        let place = place(&request.path, self.account)?;
        match request.method.as_str() {
            "OPTIONS" => Ok(options()),
            "PROPFIND" => self.propfind(request, &place).await,
            "PROPPATCH" => self.proppatch(request, &place),
            "REPORT" => self.report(request, &place).await,
            "GET" | "HEAD" => self.get(request, &place).await,
            "PUT" => self.put(request, &place).await,
            "DELETE" => self.delete(request, &place).await,
            "MKCOL" | "MKCALENDAR" => Err(DavError::refused(DAV, "resource-must-be-null", "Calendars are made in Cera or in Proton's own apps")),
            _ => Ok(Response::new(405).header("Allow", ALLOW)),
        }
    }

    async fn collection(&self, kind: Kind, id: &str) -> Result<Collection, DavError> {
        self.backend.collections().await?.into_iter().find(|collection| collection.kind == kind && collection.id == id).ok_or(DavError::NotFound)
    }

    async fn propfind(&self, request: &Request, place: &Place) -> Result<Response, DavError> {
        let depth = depth(request);
        let props = xml::propfind(&request.body).map_err(bad_xml)?;
        let principal = self.backend.principal();
        let account = self.account;
        let mut answer = Multistatus::new();
        fn plain<'a>(account: &'a str, principal: &'a super::Principal, collection: Option<&'a Collection>, token: Option<&'a str>) -> Context<'a> {
            Context { account, principal, collection, token, entry: None, body: None }
        }
        match place {
            Place::Root => {
                respond(&mut answer, "/dav/", place, &props, &plain(account, &principal, None, None));
                if depth == 1 {
                    respond(&mut answer, &principal_href(account), &Place::Principal, &props, &plain(account, &principal, None, None));
                }
            }
            Place::Principal => {
                respond(&mut answer, &principal_href(account), place, &props, &plain(account, &principal, None, None));
                if depth == 1 {
                    for kind in [Kind::Calendar, Kind::AddressBook] {
                        respond(&mut answer, &home_href(account, kind), &Place::Home(kind), &props, &plain(account, &principal, None, None));
                    }
                }
            }
            Place::Home(kind) => {
                respond(&mut answer, &home_href(account, *kind), place, &props, &plain(account, &principal, None, None));
                if depth == 1 {
                    for collection in self.backend.collections().await?.iter().filter(|collection| collection.kind == *kind) {
                        let token = self.backend.listing(&collection.id).await?.token;
                        let child = Place::Collection(*kind, collection.id.clone());
                        respond(&mut answer, &collection_href(account, *kind, &collection.id), &child, &props, &plain(account, &principal, Some(collection), Some(&token)));
                    }
                }
            }
            Place::Collection(kind, id) => {
                let collection = self.collection(*kind, id).await?;
                let listing = self.backend.listing(id).await?;
                respond(&mut answer, &collection_href(account, *kind, id), place, &props, &plain(account, &principal, Some(&collection), Some(&listing.token)));
                if depth == 1 {
                    let bodies = if asks_data(&props) { self.bodies(id, &listing.entries).await? } else { Vec::new() };
                    for entry in &listing.entries {
                        let body = bodies.iter().find(|(name, _)| *name == entry.name).and_then(|(_, body)| body.as_ref());
                        let child = Place::Item(*kind, id.clone(), entry.name.clone());
                        let context = Context { account, principal: &principal, collection: Some(&collection), token: None, entry: Some(entry), body };
                        respond(&mut answer, &item_href(account, *kind, id, &entry.name), &child, &props, &context);
                    }
                }
            }
            Place::Item(kind, id, name) => {
                let collection = self.collection(*kind, id).await?;
                let listing = self.backend.listing(id).await?;
                let entry = listing.entries.iter().find(|entry| entry.name == *name).ok_or(DavError::NotFound)?;
                let bodies = if asks_data(&props) { self.bodies(id, std::slice::from_ref(entry)).await? } else { Vec::new() };
                let body = bodies.first().and_then(|(_, body)| body.as_ref());
                let context = Context { account, principal: &principal, collection: Some(&collection), token: None, entry: Some(entry), body };
                respond(&mut answer, &item_href(account, *kind, id, name), place, &props, &context);
            }
        }
        Ok(Response::xml(207, answer.finish()))
    }

    /// The items `entries`' text, each `None` where it could not be read now.
    async fn bodies(&self, collection: &str, entries: &[Entry]) -> Result<Vec<(String, Option<Body>)>, DavError> {
        let names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
        Ok(self.backend.read(collection, &names).await?.into_iter().map(|(name, body)| (name, body.ok())).collect())
    }

    fn proppatch(&self, request: &Request, place: &Place) -> Result<Response, DavError> {
        let names = xml::proppatch(&request.body).map_err(bad_xml)?;
        let href = match place {
            Place::Root => "/dav/".to_owned(),
            Place::Principal => principal_href(self.account),
            Place::Home(kind) => home_href(self.account, *kind),
            Place::Collection(kind, id) => collection_href(self.account, *kind, id),
            Place::Item(kind, id, name) => item_href(self.account, *kind, id, name),
        };
        // A calendar's name and colour are changed in Cera or Proton's own apps, where every device sees them.
        let refused: Vec<(Name, u16)> = names.into_iter().map(|name| (name, 403)).collect();
        let mut answer = Multistatus::new();
        answer.response(&href, &[], &[], &refused);
        Ok(Response::xml(207, answer.finish()))
    }

    async fn report(&self, request: &Request, place: &Place) -> Result<Response, DavError> {
        let report = xml::report(&request.body).map_err(bad_xml)?;
        let Place::Collection(kind, id) = place else {
            return Err(DavError::refused(DAV, "supported-report", "Reports are asked of a calendar or the address book"));
        };
        let (kind, id) = (*kind, id.as_str());
        let collection = self.collection(kind, id).await?;
        let principal = self.backend.principal();
        let account = self.account;
        let mut answer = Multistatus::new();
        let item = |answer: &mut Multistatus, props: &Props, entry: &Entry, body: Option<&Body>| {
            let child = Place::Item(kind, id.to_owned(), entry.name.clone());
            let context = Context { account, principal: &principal, collection: Some(&collection), token: None, entry: Some(entry), body };
            respond(answer, &item_href(account, kind, id, &entry.name), &child, props, &context);
        };
        match (report, kind) {
            (Report::CalendarQuery { props, filter }, Kind::Calendar) => {
                let listing = self.backend.listing(id).await?;
                let events = filter.component.as_deref().is_none_or(|component| component == "VEVENT");
                let chosen: Vec<&Entry> = listing
                    .entries
                    .iter()
                    .filter(|_| events)
                    .filter(|entry| filter.uid.as_ref().is_none_or(|uid| *uid == entry.key))
                    .filter(|entry| match (filter.range, entry.span) {
                        (Some((from, to)), Some((start, end))) => from.is_none_or(|from| end > from || start >= from) && to.is_none_or(|to| start < to),
                        _ => true,
                    })
                    .collect();
                let owned: Vec<Entry> = chosen.iter().map(|entry| (*entry).clone()).collect();
                let bodies = if asks_data(&props) { self.bodies(id, &owned).await? } else { Vec::new() };
                for entry in &owned {
                    let body = bodies.iter().find(|(name, _)| *name == entry.name).and_then(|(_, body)| body.as_ref());
                    item(&mut answer, &props, entry, body);
                }
            }
            (Report::CalendarMultiget { props, hrefs }, Kind::Calendar) | (Report::AddressbookMultiget { props, hrefs }, Kind::AddressBook) => {
                let listing = self.backend.listing(id).await?;
                let mut asked = Vec::new();
                for href in hrefs {
                    match place_of_href(&href, account) {
                        Some(Place::Item(each, collection, name)) if each == kind && collection == id => asked.push((href, Some(name))),
                        _ => asked.push((href, None)),
                    }
                }
                let entries: Vec<Entry> = asked
                    .iter()
                    .filter_map(|(_, name)| name.as_ref())
                    .filter_map(|name| listing.entries.iter().find(|entry| entry.name == *name).cloned())
                    .collect();
                let bodies = if asks_data(&props) { self.bodies(id, &entries).await? } else { Vec::new() };
                for (href, name) in &asked {
                    let entry = name.as_ref().and_then(|name| entries.iter().find(|entry| entry.name == *name));
                    match entry {
                        Some(entry) => {
                            let body = bodies.iter().find(|(name, _)| *name == entry.name).and_then(|(_, body)| body.as_ref());
                            if asks_data(&props) && body.is_none() {
                                answer.status(href, 404);
                            } else {
                                item(&mut answer, &props, entry, body);
                            }
                        }
                        None => answer.status(href, 404),
                    }
                }
            }
            (Report::AddressbookQuery { props, filter, limit }, Kind::AddressBook) => {
                let listing = self.backend.listing(id).await?;
                let bodies = self.bodies(id, &listing.entries).await?;
                let mut shown = 0;
                for entry in &listing.entries {
                    let Some(body) = bodies.iter().find(|(name, _)| *name == entry.name).and_then(|(_, body)| body.as_ref()) else { continue };
                    if !card_matches(&body.data, &filter) {
                        continue;
                    }
                    if limit.is_some_and(|limit| shown >= limit) {
                        break;
                    }
                    shown += 1;
                    item(&mut answer, &props, entry, asks_data(&props).then_some(body));
                }
            }
            (Report::SyncCollection { token, props, .. }, _) => {
                let changes = self.backend.changes(id, &token).await?;
                let bodies = if asks_data(&props) { self.bodies(id, &changes.changed).await? } else { Vec::new() };
                for entry in &changes.changed {
                    let body = bodies.iter().find(|(name, _)| *name == entry.name).and_then(|(_, body)| body.as_ref());
                    item(&mut answer, &props, entry, body);
                }
                for name in &changes.gone {
                    answer.status(&item_href(account, kind, id, name), 404);
                }
                answer.sync_token(&changes.token);
            }
            _ => return Err(DavError::refused(DAV, "supported-report", "This report is not one Cera answers here")),
        }
        Ok(Response::xml(207, answer.finish()))
    }

    async fn get(&self, request: &Request, place: &Place) -> Result<Response, DavError> {
        let Place::Item(kind, id, name) = place else {
            return Ok(Response::new(405).header("Allow", "OPTIONS, PROPFIND, REPORT"));
        };
        self.collection(*kind, id).await?;
        let body = self.backend.read(id, std::slice::from_ref(name)).await?.into_iter().next().ok_or(DavError::NotFound)?.1?;
        let mut response = Response::new(200).header("Content-Type", body.content_type).header("ETag", body.etag.clone());
        if request.method != "HEAD" {
            response.body = body.data;
        }
        Ok(response)
    }

    async fn put(&self, request: &Request, place: &Place) -> Result<Response, DavError> {
        let Place::Item(kind, id, name) = place else {
            return Err(DavError::forbidden("Only an event or a card can be written"));
        };
        if request.body.len() > MAX_ITEM {
            return Err(DavError::TooLarge);
        }
        let expected = match kind {
            Kind::Calendar => "text/calendar",
            Kind::AddressBook => "text/vcard",
        };
        if let Some(given) = &request.content_type {
            let given = given.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
            let accepted = given == expected || (*kind == Kind::AddressBook && given == "text/x-vcard");
            if !accepted {
                return Err(DavError::UnsupportedMediaType);
            }
        }
        let collection = self.collection(*kind, id).await?;
        if !collection.writable {
            return Err(DavError::refused(DAV, "need-privileges", "This calendar is read-only"));
        }
        let text = std::str::from_utf8(&request.body).map_err(|_| match kind {
            Kind::Calendar => DavError::refused(CALDAV, "valid-calendar-data", "The event is not UTF-8"),
            Kind::AddressBook => DavError::refused(CARDDAV, "valid-address-data", "The card is not UTF-8"),
        })?;
        // No ETag: what Cera keeps is not the client's text byte for byte, so the client reads it back (RFC 4791, 5.3.4).
        match self.backend.write(id, name, text, &condition(request)).await? {
            Written::Created => Ok(Response::new(201)),
            Written::Replaced => Ok(Response::new(204)),
        }
    }

    async fn delete(&self, request: &Request, place: &Place) -> Result<Response, DavError> {
        let Place::Item(kind, id, name) = place else {
            return Err(DavError::forbidden("Calendars and the address book are deleted in Cera or Proton's own apps"));
        };
        let collection = self.collection(*kind, id).await?;
        if !collection.writable {
            return Err(DavError::refused(DAV, "need-privileges", "This calendar is read-only"));
        }
        self.backend.remove(id, name, &condition(request)).await?;
        Ok(Response::new(204))
    }
}

/// The answer to `OPTIONS`, which a client may ask before it signs in.
pub fn options() -> Response {
    Response::new(200).header("DAV", DAV_CLASSES).header("Allow", ALLOW)
}

fn place_of_href(href: &str, account: &str) -> Option<Place> {
    let path = href_path(href);
    let path = path.split('?').next().unwrap_or(path);
    place(path, account).ok()
}

/// A vCard's properties, unfolded, as (name in capitals, value unescaped) pairs.
fn card_properties(card: &str) -> Vec<(String, String)> {
    let mut lines: Vec<String> = Vec::new();
    for line in card.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        match (line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => lines.push(line.to_owned()),
        }
    }
    lines
        .iter()
        .filter_map(|line| {
            let (head, value) = line.split_once(':')?;
            let name = head.split(';').next()?;
            let name = name.rsplit('.').next()?.to_ascii_uppercase();
            let value = value.replace("\\n", "\n").replace("\\N", "\n").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\");
            Some((name, value))
        })
        .collect()
}

/// Whether `card` matches an `addressbook-query`'s filter, compared as `i;unicode-casemap` (the default collation).
fn card_matches(card: &str, filter: &xml::CardFilter) -> bool {
    if filter.props.is_empty() {
        return true;
    }
    let properties = card_properties(card);
    let one = |prop: &xml::PropFilter| -> bool {
        let values: Vec<String> = properties.iter().filter(|(name, _)| *name == prop.name).map(|(_, value)| value.to_lowercase()).collect();
        if prop.is_not_defined {
            return values.is_empty();
        }
        if prop.matches.is_empty() {
            return !values.is_empty();
        }
        let test = |text: &xml::TextMatch| -> bool {
            let needle = text.text.to_lowercase();
            let found = values.iter().any(|value| match text.matching {
                xml::Matching::Equals => *value == needle,
                xml::Matching::Contains => value.contains(&needle),
                xml::Matching::StartsWith => value.starts_with(&needle),
                xml::Matching::EndsWith => value.ends_with(&needle),
            });
            found != text.negate
        };
        if prop.all_of { prop.matches.iter().all(test) } else { prop.matches.iter().any(test) }
    };
    if filter.all_of { filter.props.iter().all(one) } else { filter.props.iter().any(one) }
}

#[cfg(test)]
mod tests;

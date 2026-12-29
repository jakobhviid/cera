//! A DAV request's XML body, read safely: no DTD at all (a `<!DOCTYPE` refuses the body, so no external entity and no
//! entity expansion can happen), no entity but XML's five and character references, at most [`MAX_DEPTH`] levels and
//! [`MAX_ELEMENTS`] elements; a body's size is held by the server before it gets here. Then each method's request is
//! read from the tree: PROPFIND's properties, and the REPORTs Cera answers.

use quick_xml::events::{BytesStart, Event};
use quick_xml::name::ResolveResult;
use quick_xml::reader::NsReader;

pub const DAV: &str = "DAV:";
pub const CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
pub const CARDDAV: &str = "urn:ietf:params:xml:ns:carddav";
pub const CALENDARSERVER: &str = "http://calendarserver.org/ns/";
pub const APPLE: &str = "http://apple.com/ns/ical/";
/// Cera's own, for the words of a refusal.
pub const CERA: &str = "urn:cera:dav";

/// The deepest an element may be: the deepest request the RFCs give is a filter seven levels down.
pub const MAX_DEPTH: usize = 32;
/// The most elements a body may have: a multiget of a few thousand items.
pub const MAX_ELEMENTS: usize = 20_000;
/// The most properties a request names, each named once: every answer gives each for every item it lists.
pub const MAX_PROPS: usize = 200;

/// An element's name: its namespace and local name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Name {
    pub ns: String,
    pub local: String,
}

impl Name {
    pub fn new(ns: &str, local: &str) -> Self {
        Self { ns: ns.to_owned(), local: local.to_owned() }
    }

    pub fn is(&self, ns: &str, local: &str) -> bool {
        self.ns == ns && self.local == local
    }
}

/// One element of a body: its name, its attributes by local name, its children and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub name: Name,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Element>,
    pub text: String,
}

impl Element {
    pub fn is(&self, ns: &str, local: &str) -> bool {
        self.name.is(ns, local)
    }

    pub fn child(&self, ns: &str, local: &str) -> Option<&Element> {
        self.children.iter().find(|child| child.is(ns, local))
    }

    pub fn children_named<'a>(&'a self, ns: &'a str, local: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |child| child.is(ns, local))
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }
}

/// Why a body could not be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum XmlError {
    #[error("a body with a DTD is refused")]
    Doctype,
    #[error("the body is nested deeper than {MAX_DEPTH} levels")]
    TooDeep,
    #[error("the body has more than {MAX_ELEMENTS} elements")]
    TooMany,
    #[error("the body names more than {MAX_PROPS} properties")]
    TooManyProps,
    #[error("the entity &{0}; is not XML's own")]
    Entity(String),
    #[error("the body is not XML: {0}")]
    Malformed(String),
    #[error("the body has no element")]
    Empty,
    #[error("the body is not a {0}")]
    Unexpected(&'static str),
}

fn malformed(error: impl std::fmt::Display) -> XmlError {
    XmlError::Malformed(error.to_string())
}

fn name_of(resolved: &ResolveResult<'_>, start: &BytesStart<'_>) -> Result<Name, XmlError> {
    let ns = match resolved {
        ResolveResult::Bound(ns) => String::from_utf8_lossy(ns.as_ref()).into_owned(),
        ResolveResult::Unbound => String::new(),
        ResolveResult::Unknown(prefix) => return Err(XmlError::Malformed(format!("the prefix {} is not declared", String::from_utf8_lossy(prefix)))),
    };
    let local = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
    Ok(Name { ns, local })
}

fn element_of(resolved: &ResolveResult<'_>, start: &BytesStart<'_>) -> Result<Element, XmlError> {
    let name = name_of(resolved, start)?;
    let mut attrs = Vec::new();
    for attr in start.attributes() {
        let attr = attr.map_err(malformed)?;
        let key = attr.key;
        // Namespace declarations are the reader's; a prefixed attribute is none of the RFCs'.
        if key.as_ref().starts_with(b"xmlns") || key.prefix().is_some() {
            continue;
        }
        let value = attr.unescape_value().map_err(|error| match error {
            quick_xml::Error::Escape(quick_xml::escape::EscapeError::UnrecognizedEntity(_, entity)) => XmlError::Entity(entity),
            other => malformed(other),
        })?;
        attrs.push((String::from_utf8_lossy(key.local_name().as_ref()).into_owned(), value.into_owned()));
    }
    Ok(Element { name, attrs, children: Vec::new(), text: String::new() })
}

/// The tree of `body`, read under the limits above.
pub fn parse(body: &[u8]) -> Result<Element, XmlError> {
    let text = std::str::from_utf8(body).map_err(|_| XmlError::Malformed("the body is not UTF-8".to_owned()))?;
    let mut reader = NsReader::from_str(text);
    reader.config_mut().trim_text(false);
    let mut stack: Vec<Element> = Vec::new();
    let mut root: Option<Element> = None;
    let mut count = 0usize;
    loop {
        let (resolved, event) = reader.read_resolved_event().map_err(malformed)?;
        match event {
            Event::DocType(_) => return Err(XmlError::Doctype),
            Event::Start(start) | Event::Empty(start) if root.is_some() => {
                let _ = start;
                return Err(XmlError::Malformed("more than one root element".to_owned()));
            }
            Event::Start(start) => {
                count += 1;
                if count > MAX_ELEMENTS {
                    return Err(XmlError::TooMany);
                }
                if stack.len() >= MAX_DEPTH {
                    return Err(XmlError::TooDeep);
                }
                stack.push(element_of(&resolved, &start)?);
            }
            Event::Empty(start) => {
                count += 1;
                if count > MAX_ELEMENTS {
                    return Err(XmlError::TooMany);
                }
                if stack.len() >= MAX_DEPTH {
                    return Err(XmlError::TooDeep);
                }
                let element = element_of(&resolved, &start)?;
                match stack.last_mut() {
                    Some(parent) => parent.children.push(element),
                    None => root = Some(element),
                }
            }
            Event::End(_) => {
                let element = stack.pop().ok_or_else(|| XmlError::Malformed("an end tag with no start".to_owned()))?;
                match stack.last_mut() {
                    Some(parent) => parent.children.push(element),
                    None => root = Some(element),
                }
            }
            Event::Text(text) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&text.decode().map_err(malformed)?);
                }
            }
            Event::CData(data) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&data.decode().map_err(malformed)?);
                }
            }
            Event::GeneralRef(reference) => {
                let character = if reference.is_char_ref() {
                    reference.resolve_char_ref().map_err(malformed)?.ok_or_else(|| XmlError::Malformed("a character reference to nothing".to_owned()))?
                } else {
                    let name = reference.decode().map_err(malformed)?;
                    match name.as_ref() {
                        "amp" => '&',
                        "lt" => '<',
                        "gt" => '>',
                        "quot" => '"',
                        "apos" => '\'',
                        other => return Err(XmlError::Entity(other.to_owned())),
                    }
                };
                if let Some(top) = stack.last_mut() {
                    top.text.push(character);
                }
            }
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) => {}
            Event::Eof => break,
        }
    }
    if !stack.is_empty() {
        return Err(XmlError::Malformed("the body ends inside an element".to_owned()));
    }
    root.ok_or(XmlError::Empty)
}

/// Which properties a PROPFIND or a REPORT asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Props {
    /// Every property the server gives without being asked by name (an empty PROPFIND, `allprop`).
    All,
    /// The properties' names alone.
    Names,
    Named(Vec<Name>),
}

fn props_in(element: &Element) -> Result<Props, XmlError> {
    if element.child(DAV, "allprop").is_some() {
        return Ok(Props::All);
    }
    if element.child(DAV, "propname").is_some() {
        return Ok(Props::Names);
    }
    let Some(prop) = element.child(DAV, "prop") else { return Ok(Props::All) };
    let mut names: Vec<Name> = Vec::new();
    for name in prop.children.iter().map(|child| &child.name) {
        if !names.contains(name) {
            if names.len() == MAX_PROPS {
                return Err(XmlError::TooManyProps);
            }
            names.push(name.clone());
        }
    }
    Ok(Props::Named(names))
}

/// A PROPFIND's body: an empty one asks for every property.
pub fn propfind(body: &[u8]) -> Result<Props, XmlError> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Props::All);
    }
    let root = parse(body)?;
    if !root.is(DAV, "propfind") {
        return Err(XmlError::Unexpected("propfind"));
    }
    props_in(&root)
}

/// A PROPPATCH's body: the names of the properties it would set or remove (Cera refuses each).
pub fn proppatch(body: &[u8]) -> Result<Vec<Name>, XmlError> {
    let root = parse(body)?;
    if !root.is(DAV, "propertyupdate") {
        return Err(XmlError::Unexpected("propertyupdate"));
    }
    Ok(root
        .children
        .iter()
        .filter(|child| child.is(DAV, "set") || child.is(DAV, "remove"))
        .filter_map(|change| change.child(DAV, "prop"))
        .flat_map(|prop| prop.children.iter().map(|child| child.name.clone()))
        .collect())
}

/// A `calendar-query`'s filter, as far as Cera reads it: the component asked for, a time range on it, and a UID
/// asked for by a `prop-filter`. Anything else in the filter is not applied, so the answer holds all that matches and
/// perhaps more (RustiCal does the same), which a client filters again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarFilter {
    /// `VEVENT`, `VTODO`, ...; none for every component of the calendar.
    pub component: Option<String>,
    /// From and to, in seconds; either may be open.
    pub range: Option<(Option<i64>, Option<i64>)>,
    /// `prop-filter name="UID"` with a `text-match`: the UID asked for.
    pub uid: Option<String>,
}

/// How a `text-match` matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matching {
    Equals,
    Contains,
    StartsWith,
    EndsWith,
}

/// One `text-match` of an `addressbook-query`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextMatch {
    pub text: String,
    pub matching: Matching,
    pub negate: bool,
}

/// One `prop-filter` of an `addressbook-query`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropFilter {
    /// The vCard property's name, in capitals.
    pub name: String,
    pub is_not_defined: bool,
    /// Whether every text-match must hold (`test="allof"`) or one (the default).
    pub all_of: bool,
    pub matches: Vec<TextMatch>,
}

/// An `addressbook-query`'s filter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardFilter {
    /// Whether every prop-filter must hold (`test="allof"`) or one (the default, `anyof`).
    pub all_of: bool,
    pub props: Vec<PropFilter>,
}

/// The REPORTs Cera answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    CalendarQuery { props: Props, filter: CalendarFilter },
    CalendarMultiget { props: Props, hrefs: Vec<String> },
    AddressbookQuery { props: Props, filter: CardFilter, limit: Option<usize> },
    AddressbookMultiget { props: Props, hrefs: Vec<String> },
    SyncCollection { token: String, props: Props, limit: Option<usize> },
    /// Another report, by its name: refused with `supported-report`.
    Other(Name),
}

fn timestamp(text: &str) -> Result<i64, XmlError> {
    let bad = || XmlError::Malformed(format!("{text} is not a UTC time"));
    let text = text.trim();
    let local = text.strip_suffix('Z').ok_or_else(bad)?;
    let at = jiff::civil::DateTime::strptime("%Y%m%dT%H%M%S", local).map_err(|_| bad())?;
    Ok(at.to_zoned(jiff::tz::TimeZone::UTC).map_err(|_| bad())?.timestamp().as_second())
}

fn hrefs_in(root: &Element) -> Vec<String> {
    root.children_named(DAV, "href").map(|href| href.text.trim().to_owned()).collect()
}

fn limit_in(root: &Element) -> Option<usize> {
    root.child(DAV, "limit")?.child(DAV, "nresults")?.text.trim().parse().ok()
}

fn calendar_filter(root: &Element) -> Result<CalendarFilter, XmlError> {
    let mut filter = CalendarFilter::default();
    let Some(outer) = root.child(CALDAV, "filter").and_then(|filter| filter.child(CALDAV, "comp-filter")) else {
        return Ok(filter);
    };
    let Some(inner) = outer.child(CALDAV, "comp-filter") else { return Ok(filter) };
    filter.component = inner.attr("name").map(str::to_ascii_uppercase);
    if let Some(range) = inner.child(CALDAV, "time-range") {
        let start = range.attr("start").map(timestamp).transpose()?;
        let end = range.attr("end").map(timestamp).transpose()?;
        filter.range = Some((start, end));
    }
    for prop in inner.children_named(CALDAV, "prop-filter") {
        if prop.attr("name").is_some_and(|name| name.eq_ignore_ascii_case("UID"))
            && let Some(text) = prop.child(CALDAV, "text-match")
        {
            filter.uid = Some(text.text.trim().to_owned());
        }
    }
    Ok(filter)
}

fn matching(text: &Element) -> TextMatch {
    let matching = match text.attr("match-type").unwrap_or("contains") {
        "equals" => Matching::Equals,
        "starts-with" => Matching::StartsWith,
        "ends-with" => Matching::EndsWith,
        _ => Matching::Contains,
    };
    TextMatch { text: text.text.trim().to_owned(), matching, negate: text.attr("negate-condition") == Some("yes") }
}

fn card_filter(root: &Element) -> CardFilter {
    let Some(filter) = root.child(CARDDAV, "filter") else { return CardFilter::default() };
    let props = filter
        .children_named(CARDDAV, "prop-filter")
        .filter_map(|prop| {
            Some(PropFilter {
                name: prop.attr("name")?.to_ascii_uppercase(),
                is_not_defined: prop.child(CARDDAV, "is-not-defined").is_some(),
                all_of: prop.attr("test") == Some("allof"),
                matches: prop.children_named(CARDDAV, "text-match").map(matching).collect(),
            })
        })
        .collect();
    CardFilter { all_of: filter.attr("test") == Some("allof"), props }
}

/// A REPORT's body.
pub fn report(body: &[u8]) -> Result<Report, XmlError> {
    let root = parse(body)?;
    let props = props_in(&root)?;
    Ok(if root.is(CALDAV, "calendar-query") {
        Report::CalendarQuery { filter: calendar_filter(&root)?, props }
    } else if root.is(CALDAV, "calendar-multiget") {
        Report::CalendarMultiget { hrefs: hrefs_in(&root), props }
    } else if root.is(CARDDAV, "addressbook-query") {
        Report::AddressbookQuery { filter: card_filter(&root), limit: limit_in(&root), props }
    } else if root.is(CARDDAV, "addressbook-multiget") {
        Report::AddressbookMultiget { hrefs: hrefs_in(&root), props }
    } else if root.is(DAV, "sync-collection") {
        let token = root.child(DAV, "sync-token").map(|token| token.text.trim().to_owned()).unwrap_or_default();
        Report::SyncCollection { token, limit: limit_in(&root), props }
    } else {
        Report::Other(root.name.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_propfind_reads_its_properties_in_their_namespaces() {
        let body = br#"<?xml version="1.0" encoding="utf-8"?>
            <d:propfind xmlns:d="DAV:" xmlns:cs="http://calendarserver.org/ns/" xmlns:c="urn:ietf:params:xml:ns:caldav">
              <d:prop><d:resourcetype/><d:displayname/><cs:getctag/><c:supported-calendar-component-set/></d:prop>
            </d:propfind>"#;
        let Props::Named(names) = propfind(body).expect("read") else { panic!("named") };
        assert_eq!(
            names,
            [Name::new(DAV, "resourcetype"), Name::new(DAV, "displayname"), Name::new(CALENDARSERVER, "getctag"), Name::new(CALDAV, "supported-calendar-component-set")]
        );
        assert_eq!(propfind(b"").expect("empty"), Props::All);
        assert_eq!(propfind(br#"<propfind xmlns="DAV:"><allprop/></propfind>"#).expect("allprop"), Props::All);
        assert_eq!(propfind(br#"<propfind xmlns="DAV:"><propname/></propfind>"#).expect("propname"), Props::Names);
        assert_eq!(propfind(br#"<x:other xmlns:x="DAV:"/>"#), Err(XmlError::Unexpected("propfind")));
    }

    #[test]
    fn a_dtd_or_an_entity_of_its_own_is_refused() {
        let external = br#"<?xml version="1.0"?><!DOCTYPE d [<!ENTITY x SYSTEM "file:///etc/passwd">]><d:propfind xmlns:d="DAV:"><d:prop>&x;</d:prop></d:propfind>"#;
        assert_eq!(parse(external), Err(XmlError::Doctype));
        let billion = br#"<?xml version="1.0"?><!DOCTYPE lolz [<!ENTITY lol "lol"><!ENTITY lol2 "&lol;&lol;">]><a>&lol2;</a>"#;
        assert_eq!(parse(billion), Err(XmlError::Doctype));
        assert_eq!(parse(br#"<a xmlns="DAV:">&nbsp;</a>"#), Err(XmlError::Entity("nbsp".to_owned())));
        assert_eq!(parse(br#"<a xmlns="DAV:" b="&nbsp;"/>"#), Err(XmlError::Entity("nbsp".to_owned())));
        let own = parse(br#"<a xmlns="DAV:">&lt;&amp;&#65;&#x42;&quot;</a>"#).expect("XML's own");
        assert_eq!(own.text, "<&AB\"");
    }

    #[test]
    fn depth_and_count_are_held() {
        let deep = format!("{}{}", "<a xmlns=\"DAV:\">".repeat(MAX_DEPTH + 1), "</a>".repeat(MAX_DEPTH + 1));
        assert_eq!(parse(deep.as_bytes()), Err(XmlError::TooDeep));
        let wide = format!("<a xmlns=\"DAV:\">{}</a>", "<b/>".repeat(MAX_ELEMENTS + 1));
        assert_eq!(parse(wide.as_bytes()), Err(XmlError::TooMany));
        assert!(matches!(parse(b"<a><b></a>"), Err(XmlError::Malformed(_))));
        assert!(matches!(parse(b"<x:a/>"), Err(XmlError::Malformed(_))), "an undeclared prefix");
        assert!(matches!(parse(b"<a/><b/>"), Err(XmlError::Malformed(_))), "two roots");
        assert!(matches!(parse(&[0xff, 0xfe]), Err(XmlError::Malformed(_))));
    }

    /// As Thunderbird asks for a week of events.
    #[test]
    fn a_calendar_query_reads_its_component_and_time_range() {
        let body = br#"<?xml version="1.0" encoding="UTF-8"?>
            <C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
              <D:prop><D:getetag/></D:prop>
              <C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT">
                <C:time-range start="20261228T000000Z" end="20270104T000000Z"/>
              </C:comp-filter></C:comp-filter></C:filter>
            </C:calendar-query>"#;
        let Report::CalendarQuery { props, filter } = report(body).expect("read") else { panic!("a calendar-query") };
        assert_eq!(props, Props::Named(vec![Name::new(DAV, "getetag")]));
        assert_eq!(filter.component.as_deref(), Some("VEVENT"));
        assert_eq!(filter.range, Some((Some(1_798_416_000), Some(1_799_020_800))));
        let open = br#"<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"><C:time-range start="20261228T000000Z"/></C:comp-filter></C:comp-filter></C:filter></C:calendar-query>"#;
        let Report::CalendarQuery { filter, .. } = report(open).expect("read") else { panic!() };
        assert_eq!(filter.range, Some((Some(1_798_416_000), None)));
        let by_uid = br#"<C:calendar-query xmlns:C="urn:ietf:params:xml:ns:caldav"><C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"><C:prop-filter name="UID"><C:text-match collation="i;octet">abc@x</C:text-match></C:prop-filter></C:comp-filter></C:comp-filter></C:filter></C:calendar-query>"#;
        let Report::CalendarQuery { filter, .. } = report(by_uid).expect("read") else { panic!() };
        assert_eq!(filter.uid.as_deref(), Some("abc@x"));
        let bad = br#"<C:calendar-query xmlns:C="urn:ietf:params:xml:ns:caldav"><C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"><C:time-range start="tomorrow"/></C:comp-filter></C:comp-filter></C:filter></C:calendar-query>"#;
        assert!(matches!(report(bad), Err(XmlError::Malformed(_))));
    }

    /// As DAVx5 and Evolution ask.
    #[test]
    fn multigets_sync_and_queries_are_read() {
        let multiget = br#"<C:calendar-multiget xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><D:getetag/><C:calendar-data/></D:prop><D:href>/dav/a/calendars/b/1.ics</D:href><D:href> /dav/a/calendars/b/2.ics </D:href></C:calendar-multiget>"#;
        let Report::CalendarMultiget { hrefs, props } = report(multiget).expect("read") else { panic!() };
        assert_eq!(hrefs, ["/dav/a/calendars/b/1.ics", "/dav/a/calendars/b/2.ics"]);
        assert_eq!(props, Props::Named(vec![Name::new(DAV, "getetag"), Name::new(CALDAV, "calendar-data")]));

        let sync = br#"<sync-collection xmlns="DAV:"><sync-token>urn:cera:sync:x:4</sync-token><sync-level>1</sync-level><prop><getetag/></prop></sync-collection>"#;
        let Report::SyncCollection { token, .. } = report(sync).expect("read") else { panic!() };
        assert_eq!(token, "urn:cera:sync:x:4");
        let first = br#"<sync-collection xmlns="DAV:"><sync-token/><sync-level>1</sync-level><prop><getetag/></prop><limit><nresults>100</nresults></limit></sync-collection>"#;
        let Report::SyncCollection { token, limit, .. } = report(first).expect("read") else { panic!() };
        assert_eq!((token.as_str(), limit), ("", Some(100)));

        let query = br#"<C:addressbook-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:carddav"><D:prop><D:getetag/></D:prop><C:filter test="anyof"><C:prop-filter name="EMAIL"><C:text-match collation="i;unicode-casemap" match-type="contains">anna</C:text-match></C:prop-filter><C:prop-filter name="fn"><C:text-match match-type="starts-with" negate-condition="yes">Bo</C:text-match></C:prop-filter></C:filter><C:limit><C:nresults>5</C:nresults></C:limit></C:addressbook-query>"#;
        let Report::AddressbookQuery { filter, .. } = report(query).expect("read") else { panic!() };
        assert!(!filter.all_of);
        assert_eq!(filter.props.len(), 2);
        assert_eq!(filter.props[0].matches[0], TextMatch { text: "anna".into(), matching: Matching::Contains, negate: false });
        assert_eq!(filter.props[1].name, "FN");
        assert_eq!(filter.props[1].matches[0], TextMatch { text: "Bo".into(), matching: Matching::StartsWith, negate: true });

        let other = br#"<D:principal-property-search xmlns:D="DAV:"/>"#;
        assert_eq!(report(other).expect("read"), Report::Other(Name::new(DAV, "principal-property-search")));
    }

    #[test]
    fn a_proppatch_names_what_it_would_change() {
        let body = br#"<d:propertyupdate xmlns:d="DAV:" xmlns:a="http://apple.com/ns/ical/"><d:set><d:prop><d:displayname>Work</d:displayname><a:calendar-color>#ff0000</a:calendar-color></d:prop></d:set></d:propertyupdate>"#;
        assert_eq!(proppatch(body).expect("read"), [Name::new(DAV, "displayname"), Name::new(APPLE, "calendar-color")]);
    }
}

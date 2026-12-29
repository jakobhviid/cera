//! Writing a DAV answer's XML: a multistatus, each response's properties by status, and the error body of a refusal.
//! Text is escaped once, here; a value written as XML is one Cera made.

use super::xml::{APPLE, CALDAV, CALENDARSERVER, CARDDAV, CERA, DAV, Name};

/// The prefixes every answer declares at its root.
const PREFIXES: [(&str, &str); 6] = [("d", DAV), ("c", CALDAV), ("card", CARDDAV), ("cs", CALENDARSERVER), ("ical", APPLE), ("cera", CERA)];

/// `text` with XML's special characters escaped, and the characters XML cannot hold left out.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(character),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// A property's value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// An empty element: a property named alone (`propname`), or one with no value.
    Empty,
    Text(String),
    /// One `<d:href>`.
    Href(String),
    Hrefs(Vec<String>),
    /// XML Cera made (a `resourcetype`, a set of privileges), written as it is.
    Xml(String),
}

/// The tag of `name`: a known prefix, or a namespace declared on the element itself.
fn tag(name: &Name) -> (String, String) {
    match PREFIXES.iter().find(|(_, ns)| *ns == name.ns) {
        Some((prefix, _)) => (format!("{prefix}:{}", name.local), String::new()),
        None if name.ns.is_empty() => (name.local.clone(), String::new()),
        None => (format!("x:{}", name.local), format!(" xmlns:x=\"{}\"", escape(&name.ns))),
    }
}

fn element(out: &mut String, name: &Name, value: &Value) {
    let (tag, declared) = tag(name);
    match value {
        Value::Empty => out.push_str(&format!("<{tag}{declared}/>")),
        Value::Text(text) => out.push_str(&format!("<{tag}{declared}>{}</{tag}>", escape(text))),
        Value::Href(href) => out.push_str(&format!("<{tag}{declared}><d:href>{}</d:href></{tag}>", escape(href))),
        Value::Hrefs(hrefs) => {
            out.push_str(&format!("<{tag}{declared}>"));
            for href in hrefs {
                out.push_str(&format!("<d:href>{}</d:href>", escape(href)));
            }
            out.push_str(&format!("</{tag}>"));
        }
        Value::Xml(xml) => out.push_str(&format!("<{tag}{declared}>{xml}</{tag}>")),
    }
}

fn status_line(status: u16) -> String {
    let reason = match status {
        200 => "OK",
        403 => "Forbidden",
        404 => "Not Found",
        424 => "Failed Dependency",
        507 => "Insufficient Storage",
        _ => "",
    };
    format!("HTTP/1.1 {status} {reason}")
}

fn root(name: &str) -> String {
    let mut out = format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<d:{name}");
    for (prefix, ns) in PREFIXES {
        out.push_str(&format!(" xmlns:{prefix}=\"{ns}\""));
    }
    out.push('>');
    out
}

/// A multistatus being written.
pub struct Multistatus {
    out: String,
}

impl Default for Multistatus {
    fn default() -> Self {
        Self::new()
    }
}

impl Multistatus {
    pub fn new() -> Self {
        Self { out: root("multistatus") }
    }

    /// One resource's properties: those found (200) and those not (404), and any refused with their own status.
    pub fn response(&mut self, href: &str, found: &[(Name, Value)], missing: &[Name], refused: &[(Name, u16)]) {
        self.out.push_str(&format!("<d:response><d:href>{}</d:href>", escape(href)));
        if !found.is_empty() || (missing.is_empty() && refused.is_empty()) {
            self.out.push_str("<d:propstat><d:prop>");
            for (name, value) in found {
                element(&mut self.out, name, value);
            }
            self.out.push_str(&format!("</d:prop><d:status>{}</d:status></d:propstat>", status_line(200)));
        }
        if !missing.is_empty() {
            self.out.push_str("<d:propstat><d:prop>");
            for name in missing {
                element(&mut self.out, name, &Value::Empty);
            }
            self.out.push_str(&format!("</d:prop><d:status>{}</d:status></d:propstat>", status_line(404)));
        }
        let mut statuses: Vec<u16> = refused.iter().map(|(_, status)| *status).collect();
        statuses.sort_unstable();
        statuses.dedup();
        for status in statuses {
            self.out.push_str("<d:propstat><d:prop>");
            for (name, _) in refused.iter().filter(|(_, each)| *each == status) {
                element(&mut self.out, name, &Value::Empty);
            }
            self.out.push_str(&format!("</d:prop><d:status>{}</d:status></d:propstat>", status_line(status)));
        }
        self.out.push_str("</d:response>");
    }

    /// One resource by its status alone: an item gone (`sync-collection`) or not found (a multiget).
    pub fn status(&mut self, href: &str, status: u16) {
        self.out.push_str(&format!("<d:response><d:href>{}</d:href><d:status>{}</d:status></d:response>", escape(href), status_line(status)));
    }

    /// The token at the end of a `sync-collection`.
    pub fn sync_token(&mut self, token: &str) {
        self.out.push_str(&format!("<d:sync-token>{}</d:sync-token>", escape(token)));
    }

    pub fn finish(mut self) -> String {
        self.out.push_str("</d:multistatus>");
        self.out
    }
}

/// A refusal's body (RFC 4918, 16): the precondition it failed, if one, and why in words.
pub fn error(condition: Option<(&str, &str)>, why: &str) -> String {
    let mut out = root("error");
    if let Some((ns, local)) = condition {
        element(&mut out, &Name::new(ns, local), &Value::Empty);
    }
    if !why.is_empty() {
        element(&mut out, &Name::new(CERA, "reason"), &Value::Text(why.to_owned()));
    }
    out.push_str("</d:error>");
    out
}

/// A `no-uid-conflict` refusal, naming the item that has the UID.
pub fn uid_conflict(namespace: &str, href: &str) -> String {
    let mut out = root("error");
    element(&mut out, &Name::new(namespace, "no-uid-conflict"), &Value::Xml(format!("<d:href>{}</d:href>", escape(href))));
    out.push_str("</d:error>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_multistatus_holds_each_property_by_status() {
        let mut answer = Multistatus::new();
        answer.response(
            "/dav/a/calendars/b/",
            &[(Name::new(DAV, "displayname"), Value::Text("Work & <Home>".into())), (Name::new(CALENDARSERVER, "getctag"), Value::Text("t1".into()))],
            &[Name::new("http://example.com/ns/", "odd")],
            &[],
        );
        answer.status("/dav/a/calendars/b/gone.ics", 404);
        answer.sync_token("urn:cera:sync:g:2");
        let text = answer.finish();
        assert!(text.starts_with("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<d:multistatus xmlns:d=\"DAV:\""), "{text}");
        assert!(text.contains("<d:displayname>Work &amp; &lt;Home&gt;</d:displayname><cs:getctag>t1</cs:getctag>"), "{text}");
        assert!(text.contains("<d:status>HTTP/1.1 200 OK</d:status>"));
        assert!(text.contains("<x:odd xmlns:x=\"http://example.com/ns/\"/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status>"), "{text}");
        assert!(text.contains("<d:response><d:href>/dav/a/calendars/b/gone.ics</d:href><d:status>HTTP/1.1 404 Not Found</d:status></d:response>"));
        assert!(text.ends_with("<d:sync-token>urn:cera:sync:g:2</d:sync-token></d:multistatus>"));
        let parsed = super::super::xml::parse(text.as_bytes()).expect("well-formed");
        assert!(parsed.is(DAV, "multistatus"));
    }

    #[test]
    fn text_xml_cannot_hold_is_left_out() {
        assert_eq!(escape("a\u{0}b\u{1b}c\td"), "abc\td");
    }

    #[test]
    fn an_error_names_its_precondition_and_why() {
        let text = error(Some((CALDAV, "supported-calendar-component")), "Cera keeps events only");
        assert!(text.contains("<c:supported-calendar-component/><cera:reason>Cera keeps events only</cera:reason></d:error>"), "{text}");
        let conflict = uid_conflict(CARDDAV, "/dav/a/contacts/default/x.vcf");
        assert!(conflict.contains("<card:no-uid-conflict><d:href>/dav/a/contacts/default/x.vcf</d:href></card:no-uid-conflict>"), "{conflict}");
    }
}

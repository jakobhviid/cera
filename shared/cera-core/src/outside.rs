//! What comes to Cera from outside: a `mailto:` link, a `webcal:` link, a file opened with it. All of it is untrusted
//! input (a web page, a message in another app, a file someone sent), so it is read strictly here, once, for both
//! platforms, and acts on nothing: the app shows the result (a composer, Subscribe to Calendar…, the import's count)
//! and the person decides (ARCHITECTURE.md, "Opening from outside").
//!
//! No GTK and no AppKit: a link or a path as text in, a plain description out.

use crate::recipients;

/// The longest link read (`mailto:` or `webcal:`), in bytes. A longer one is not a link anyone wrote by hand, and a
/// body of this size is already more than a link is for.
pub const LONGEST: usize = 32 * 1024;

/// The title of Cera Mail's Services item, "New Message with Selection" (the Mac's `NSServices`, whose Info.plist
/// mac/check.py compares with this).
pub const SERVICE_TITLE: &str = "New Message with Selection";

/// The longest subject taken from a link, in characters.
const SUBJECT_LONGEST: usize = 255;

/// Why a link or an argument is not opened, in words for a notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Longer than [`LONGEST`].
    TooLong,
    /// A `%` not followed by two hexadecimal digits.
    BadEscape,
    /// Percent-encoded bytes that are not UTF-8.
    NotText,
    /// Not the scheme the reader reads.
    NotThisKind,
    /// A `webcal:` link without a host.
    NoHost,
    /// A `webcal:` link carrying a user name or a password.
    Credentials,
    /// A `webcal:` link with a space or a control character in it, or a port or host that is not one.
    Malformed,
    /// A file that is neither an `.ics` nor a `.vcf`.
    NotOpened,
    /// A share with nothing in it to write.
    NothingShared,
}

impl Refused {
    /// What to tell the person.
    pub fn words(self) -> &'static str {
        match self {
            Self::TooLong => "The link is too long to open",
            Self::BadEscape | Self::NotText | Self::Malformed => "The link is not a valid link, so it was not opened",
            Self::NotThisKind => "Cera does not open this kind of link",
            Self::NoHost => "The calendar link has no address in it",
            Self::Credentials => "A calendar link with a user name or password is not opened from outside Cera; enter it in Subscribe to Calendar… yourself",
            Self::NotOpened => "Cera opens .ics and .vcf files only",
            Self::NothingShared => "There was nothing in what was shared to write in a message",
        }
    }
}

/// A new message as a `mailto:` link describes it (RFC 6068): the people, the subject and the text. Nothing else a
/// link may carry is read: `from`, `attach`, `in-reply-to` and the other headers are ignored, so a link never chooses
/// the sender, attaches a file or makes the message a reply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mailto {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    /// Plain text, lines ended by `\n`.
    pub body: String,
    /// How many addresses the link named that are not addresses, left out.
    pub left_out: usize,
}

impl Mailto {
    /// Whether the link says nothing but "write a message" (`mailto:`): the composer opens as New Message's does.
    pub fn is_empty(&self) -> bool {
        self.to.is_empty() && self.cc.is_empty() && self.bcc.is_empty() && self.subject.is_empty() && self.body.is_empty()
    }
}

/// Reads `uri` as a `mailto:` link. The scheme is matched without regard to case; the part after `#` is dropped; the
/// addresses before `?` and the `to`, `cc` and `bcc` fields after it are gathered (each address once), the first
/// `subject` and the first `body` taken. A `%` that is not an escape, or bytes that are not UTF-8 once decoded, make the
/// whole link refused; a `+` is a plus, as RFC 6068 has it (not a space). Control characters never reach the
/// message: the subject's become spaces, the body's are dropped but for line ends and tabs.
pub fn mailto(uri: &str) -> Result<Mailto, Refused> {
    let uri = uri.trim();
    if uri.len() > LONGEST {
        return Err(Refused::TooLong);
    }
    let rest = scheme_rest(uri, "mailto").ok_or(Refused::NotThisKind)?;
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').map_or((rest, ""), |(path, query)| (path, query));
    let mut link = Mailto::default();
    let (mut subject, mut body) = (None, None);
    add_people(&mut link, Field::To, &decode(path)?);
    for field in query.split('&').filter(|field| !field.is_empty()) {
        let Some((name, value)) = field.split_once('=') else { continue };
        let value = decode(value)?;
        match decode(name)?.to_ascii_lowercase().as_str() {
            "to" => add_people(&mut link, Field::To, &value),
            "cc" => add_people(&mut link, Field::Cc, &value),
            "bcc" => add_people(&mut link, Field::Bcc, &value),
            "subject" => {
                subject.get_or_insert(value);
            }
            "body" => {
                body.get_or_insert(value);
            }
            _ => {}
        }
    }
    link.subject = one_line(&subject.unwrap_or_default());
    link.body = text(&body.unwrap_or_default());
    Ok(link)
}

/// The longest a line of a share's text is taken for a subject when the share has no title, in characters.
const SUBJECT_FROM_TEXT: usize = 78;

/// A new message as another app's Share menu, or Services' "New Message with Selection", describes it (ARCHITECTURE.md,
/// "Opening from outside"): a `title` (a page's, as Safari shares it), the `text` selected or shared, and a `link` (a web
/// page's address). Read as strictly as a `mailto:` link, once, here, for both platforms: what is shared is another
/// app's, so it acts on nothing. It makes a message to no one, from no chosen sender, with no attachment: the subject is
/// the title (else the text's first line, when that is short), the text is the body, and the link follows it on a line of
/// its own unless the text holds it already; a link that is not a web address (`http:` or `https:`, no spaces) is left out
/// and counted. Nothing is sent and nothing asked of Proton until the person sends it.
pub fn share(title: &str, text_shared: &str, link: &str) -> Result<Mailto, Refused> {
    if title.len() + text_shared.len() + link.len() > LONGEST {
        return Err(Refused::TooLong);
    }
    let mut shared = Mailto::default();
    let link = link.trim();
    let web = scheme_rest(link, "https").or_else(|| scheme_rest(link, "http")).is_some_and(|rest| rest.starts_with("//") && rest.len() > 2)
        && !link.chars().any(|character| character.is_control() || character.is_whitespace());
    let link = if web {
        link
    } else {
        shared.left_out += usize::from(!link.is_empty());
        ""
    };
    let body = text(text_shared);
    let body = body.trim_matches(|character: char| character == '\n' || character.is_whitespace());
    shared.subject = one_line(title);
    // A title that is the address itself (what a page with no title of its own is named by) is no subject.
    if !link.is_empty() && shared.subject.trim_end_matches('/') == link.trim_end_matches('/') {
        shared.subject.clear();
    }
    if shared.subject.is_empty() {
        // No title: the first line of the text is the subject when it is short enough to be one.
        let first = body.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
        if first.chars().count() <= SUBJECT_FROM_TEXT {
            shared.subject = one_line(first);
        }
    }
    shared.body = match (body.is_empty(), link.is_empty() || body.contains(link)) {
        (true, _) => link.to_owned(),
        (false, true) => body.to_owned(),
        (false, false) => format!("{body}\n{link}"),
    };
    if shared.subject.is_empty() && shared.body.is_empty() {
        return Err(Refused::NothingShared);
    }
    Ok(shared)
}

#[derive(Clone, Copy)]
enum Field {
    To,
    Cc,
    Bcc,
}

/// Adds the addresses in `text` to `field`, each once (without regard to case), counting what is no address.
fn add_people(link: &mut Mailto, field: Field, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    let (found, others) = recipients::addresses(text);
    link.left_out += others.iter().filter(|other| !other.trim().is_empty()).count();
    let list = match field {
        Field::To => &mut link.to,
        Field::Cc => &mut link.cc,
        Field::Bcc => &mut link.bcc,
    };
    for address in found {
        if !list.iter().any(|have| have.eq_ignore_ascii_case(&address.email)) {
            list.push(address.email);
        }
    }
}

/// What follows `scheme:` in `text`, the scheme matched without regard to case.
fn scheme_rest<'t>(text: &'t str, scheme: &str) -> Option<&'t str> {
    let (head, rest) = text.split_at_checked(scheme.len())?;
    (head.eq_ignore_ascii_case(scheme) && rest.starts_with(':')).then(|| &rest[1..])
}

/// Percent-decodes `text`, strictly: an escape must be two hexadecimal digits and the bytes must be UTF-8.
fn decode(text: &str) -> Result<String, Refused> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let digits = bytes.get(at + 1..at + 3).ok_or(Refused::BadEscape)?;
            let value = std::str::from_utf8(digits).ok().and_then(|digits| u8::from_str_radix(digits, 16).ok());
            out.push(value.filter(|_| digits.iter().all(u8::is_ascii_hexdigit)).ok_or(Refused::BadEscape)?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).map_err(|_| Refused::NotText)
}

/// A subject: one line, each run of control characters (a line end in a link is an attempt, not a wish) one space.
fn one_line(text: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for character in text.chars() {
        if character.is_control() {
            gap = true;
        } else {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(character);
        }
    }
    out.trim().chars().take(SUBJECT_LONGEST).collect::<String>().trim_end().to_owned()
}

/// A body: lines ended by `\n` (a link's `%0D%0A` is two characters, a lone `%0D` a line end too), tabs kept, the other
/// control characters dropped.
fn text(text: &str) -> String {
    let mut out = String::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\r' => {
                if characters.peek() == Some(&'\n') {
                    characters.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(character),
            other if other.is_control() => {}
            other => out.push(other),
        }
    }
    out
}

/// The address Proton fetches for a calendar linked as `webcal:` or `webcals:` (`webcal://host/calendar.ics`): the same
/// address over `https:`, which is how the web calendar takes it. A port stays; a fragment goes. Refused: no host,
/// a user name or a password in it (a link from outside never puts one in a request Proton makes for the person), a
/// space or control character, an address too long.
pub fn webcal(uri: &str) -> Result<String, Refused> {
    let uri = uri.trim();
    if uri.len() > 2048 {
        return Err(Refused::TooLong);
    }
    let rest = scheme_rest(uri, "webcal").or_else(|| scheme_rest(uri, "webcals")).ok_or(Refused::NotThisKind)?;
    let rest = rest.strip_prefix("//").ok_or(Refused::NoHost)?;
    if rest.chars().any(|character| character.is_control() || character.is_whitespace() || character == '\\') {
        return Err(Refused::Malformed);
    }
    // `https:///a` would read "a" as the host: the address must begin with one.
    if rest.starts_with(['/', '?', '#']) || rest.is_empty() {
        return Err(Refused::NoHost);
    }
    let url = url::Url::parse(&format!("https://{rest}")).map_err(|_| Refused::NoHost)?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Refused::Credentials);
    }
    if url.host().is_none() {
        return Err(Refused::NoHost);
    }
    let mut url = url;
    url.set_fragment(None);
    Ok(url.into())
}

/// An address typed or pasted into Subscribe to Calendar…, as Proton is asked for it: `webcal://` and `webcals://` as
/// `https://` (Proton fetches it so), anything else as typed. Not checked: it is the person's own, and Proton
/// validates it first.
pub fn typed_calendar_address(text: &str) -> String {
    let text = text.trim();
    for scheme in ["webcals", "webcal"] {
        if let Some(rest) = scheme_rest(text, scheme).and_then(|rest| rest.strip_prefix("//")) {
            return format!("https://{rest}");
        }
    }
    text.to_owned()
}

/// The kind of file Cera opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// An `.ics`: Calendar's Import….
    Calendar,
    /// A `.vcf`: Contacts' import.
    Contacts,
}

/// What a file is to Cera, by its name's end.
pub fn file_kind(name: &str) -> Option<FileKind> {
    let (_, extension) = name.rsplit_once('.')?;
    match extension.to_ascii_lowercase().as_str() {
        "ics" => Some(FileKind::Calendar),
        "vcf" => Some(FileKind::Contacts),
        _ => None,
    }
}

/// What a launch asks of Cera (`cera mailto:… file.ics`, as the desktop starts it with `%U`): at most one of each
/// thing that opens a window or a dialog, so a page that hands Cera fifty links opens one composer, not fifty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    /// The first `mailto:` link.
    pub message: Option<Mailto>,
    /// The first `webcal:` or `webcals:` link, as the `https:` address.
    pub subscribe: Option<String>,
    /// The first `.ics`, as the desktop gave it (a path or a `file:` URI).
    pub calendar: Option<String>,
    /// Every `.vcf`.
    pub contacts: Vec<String>,
    /// The first `proton-meet:` link (Meet's "Join from Proton Meet app", which GNOME's Meet launcher is registered for),
    /// for the core's route (`crate::meet::route`).
    pub meeting: Option<String>,
    /// What to tell the person: what was refused, and what was left for being one more than the app takes.
    pub notes: Vec<String>,
}

impl Launch {
    /// Whether the launch asks for nothing a window shows (no arguments).
    pub fn is_none(&self) -> bool {
        self.message.is_none()
            && self.subscribe.is_none()
            && self.calendar.is_none()
            && self.contacts.is_empty()
            && self.meeting.is_none()
            && self.notes.is_empty()
    }
}

/// Reads a launch's arguments (not the program's name): links and files, in order. An argument that begins with `-` is
/// an option, not read here. A `file:` URI or a path is a file; one that is neither an `.ics` nor a `.vcf` is refused.
pub fn launch<'a>(arguments: impl IntoIterator<Item = &'a str>) -> Launch {
    let mut launch = Launch::default();
    let (mut more_messages, mut more_subscriptions, mut more_calendars) = (false, false, false);
    for argument in arguments {
        let argument = argument.trim();
        if argument.is_empty() || argument.starts_with('-') {
            continue;
        }
        let lower = argument.get(..8).unwrap_or(argument).to_ascii_lowercase();
        if lower.starts_with("mailto:") {
            match mailto(argument) {
                Ok(message) if launch.message.is_none() => launch.message = Some(message),
                Ok(_) => more_messages = true,
                Err(refused) => launch.notes.push(refused.words().to_owned()),
            }
        } else if lower.starts_with("webcal:") || lower.starts_with("webcals:") {
            match webcal(argument) {
                Ok(address) if launch.subscribe.is_none() => launch.subscribe = Some(address),
                Ok(_) => more_subscriptions = true,
                Err(refused) => launch.notes.push(refused.words().to_owned()),
            }
        } else if scheme_of(argument).is_some_and(|scheme| scheme.eq_ignore_ascii_case(crate::meet::SCHEME)) {
            match crate::meet::Link::read(argument) {
                Some(_) if launch.meeting.is_none() => launch.meeting = Some(argument.to_owned()),
                Some(_) => {}
                None => launch.notes.push(crate::meeting::words::NOT_A_MEETING.to_owned()),
            }
        } else if scheme_of(argument).is_some_and(|scheme| !scheme.eq_ignore_ascii_case("file")) {
            launch.notes.push(Refused::NotThisKind.words().to_owned());
        } else {
            match file_kind(argument.split(['?', '#']).next().unwrap_or(argument)) {
                Some(FileKind::Calendar) if launch.calendar.is_none() => launch.calendar = Some(argument.to_owned()),
                Some(FileKind::Calendar) => more_calendars = true,
                Some(FileKind::Contacts) => launch.contacts.push(argument.to_owned()),
                None => launch.notes.push(Refused::NotOpened.words().to_owned()),
            }
        }
    }
    for (more, words) in [
        (more_messages, "Only the first mail link was opened"),
        (more_subscriptions, "Only the first calendar link was opened"),
        (more_calendars, "Only the first .ics file was opened: Import… takes one at a time"),
    ] {
        if more {
            launch.notes.push(words.to_owned());
        }
    }
    launch.notes.dedup();
    launch
}

/// The scheme of a URI (`https` of `https://…`), when `text` begins with one; a path (`/tmp/a.ics`, `a:b.ics` is read
/// as a scheme `a`, as the desktop's own URI parsing reads it) has none.
fn scheme_of(text: &str) -> Option<&str> {
    let (scheme, _) = text.split_once(':')?;
    let mut characters = scheme.chars();
    (characters.next()?.is_ascii_alphabetic() && characters.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
        .then_some(scheme)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_share_makes_a_message_to_no_one_from_its_title_its_text_and_its_link() {
        let page = share("Cera: Proton on the Mac", "", "https://example.org/cera?a=1").expect("a page");
        assert_eq!((page.subject.as_str(), page.body.as_str()), ("Cera: Proton on the Mac", "https://example.org/cera?a=1"));
        assert!(page.to.is_empty() && page.cc.is_empty() && page.bcc.is_empty(), "a share chooses no recipient");
        let selection = share("", "Lunch on Friday?\nI booked at noon.", "").expect("a selection");
        assert_eq!((selection.subject.as_str(), selection.body.as_str()), ("Lunch on Friday?", "Lunch on Friday?\nI booked at noon."));
        let both = share("A page", "Read this", "https://example.org/").expect("both");
        assert_eq!(both.body, "Read this\nhttps://example.org/", "the link follows the text on a line of its own");
        let held = share("A page", "See https://example.org/ now", "https://example.org/").expect("held");
        assert_eq!(held.body, "See https://example.org/ now", "a link the text holds is not said twice");
        let untitled = share("https://example.org/cera/", "", "https://example.org/cera").expect("an untitled page");
        assert_eq!((untitled.subject.as_str(), untitled.body.as_str()), ("", "https://example.org/cera"), "a title that is the address is no subject");
    }

    #[test]
    fn a_share_is_read_strictly() {
        let not_web = share("t", "text", "file:///etc/passwd").expect("the text still goes");
        assert_eq!((not_web.body.as_str(), not_web.left_out), ("text", 1), "a link that is not a web address is left out, and counted");
        for bad in ["javascript:alert(1)", "https://exa mple.org", "https://", "https://a\nb", "ftp://example.org/"] {
            assert_eq!(share("t", "x", bad).expect("text").left_out, 1, "{bad}");
        }
        assert_eq!(share("", "", ""), Err(Refused::NothingShared));
        assert_eq!(share("  ", " \n ", "mailto:a@b.c"), Err(Refused::NothingShared), "a link of another kind alone is nothing");
        assert_eq!(share(&"x".repeat(LONGEST), "y", ""), Err(Refused::TooLong));
        let long_first = share("", &"word ".repeat(40), "").expect("text");
        assert_eq!(long_first.subject, "", "a long first line is no subject");
        let tricky = share("Re:\r\nBcc: x@y.z", "a\u{7}b\tc", "").expect("controls");
        assert_eq!((tricky.subject.as_str(), tricky.body.as_str()), ("Re: Bcc: x@y.z", "ab\tc"), "a title is one line, a text holds no control characters");
    }

    use super::*;

    fn link(uri: &str) -> Mailto {
        mailto(uri).unwrap_or_else(|refused| panic!("{uri}: {refused:?}"))
    }

    #[test]
    fn a_mailto_gives_its_people_subject_and_text() {
        let m = link("mailto:anna@example.com?cc=bo@example.com&bcc=cy@example.com&subject=Hello%20there&body=Hi%20Anna");
        assert_eq!(m.to, ["anna@example.com"]);
        assert_eq!(m.cc, ["bo@example.com"]);
        assert_eq!(m.bcc, ["cy@example.com"]);
        assert_eq!(m.subject, "Hello there");
        assert_eq!(m.body, "Hi Anna");
        assert_eq!(m.left_out, 0);
    }

    #[test]
    fn several_to_in_the_path_and_the_field_are_gathered_once() {
        let m = link("MAILTO:anna@example.com,bo@example.com?to=Bo@Example.com,cy@example.com&to=dee@example.com");
        assert_eq!(m.to, ["anna@example.com", "bo@example.com", "cy@example.com", "dee@example.com"]);
        let m = link("mailto:a%40example.com,b%40example.com");
        assert_eq!(m.to, ["a@example.com", "b@example.com"], "an escaped @ is read");
    }

    #[test]
    fn a_body_keeps_its_lines_and_plus_and_unicode() {
        let m = link("mailto:a@example.com?body=Line%20one%0D%0ALine%20two%0A%0ALine+four%20%E2%80%94%20%C3%A6");
        assert_eq!(m.body, "Line one\nLine two\n\nLine+four \u{2014} \u{e6}");
        assert_eq!(link("mailto:?body=a%0Db").body, "a\nb", "a lone carriage return is a line end");
        assert_eq!(link("mailto:?body=a%00b%07c%09d").body, "abc\td", "control characters but tab and line end go");
    }

    #[test]
    fn a_link_with_no_address_still_opens_a_message() {
        let m = link("mailto:");
        assert!(m.is_empty());
        let m = link("mailto:?subject=Only%20a%20subject");
        assert!(m.to.is_empty());
        assert_eq!(m.subject, "Only a subject");
        assert!(!m.is_empty());
        assert!(link("mailto:?").is_empty());
        assert!(link("mailto:#top").is_empty(), "a fragment is dropped");
    }

    #[test]
    fn a_subject_is_one_line_and_not_too_long() {
        assert_eq!(link("mailto:?subject=Hi%0D%0ABcc:%20evil@example.com").subject, "Hi Bcc: evil@example.com");
        assert_eq!(link("mailto:?subject=%0A%0Ahello%0A").subject, "hello");
        let long = format!("mailto:?subject={}", "x".repeat(400));
        assert_eq!(link(&long).subject.chars().count(), 255);
    }

    #[test]
    fn the_first_subject_and_body_are_taken_and_other_headers_are_ignored() {
        let m = link("mailto:a@example.com?subject=One&subject=Two&body=First&body=Second&from=me@example.com&attach=/etc/passwd&in-reply-to=%3Cx%40y%3E&X-Other=1");
        assert_eq!((m.subject.as_str(), m.body.as_str()), ("One", "First"));
        assert_eq!(m.to, ["a@example.com"]);
        assert!(m.cc.is_empty() && m.bcc.is_empty());
        let m = link("mailto:a@example.com?SUBJECT=Upper&Body=Mixed&CC=c@example.com");
        assert_eq!((m.subject.as_str(), m.body.as_str(), m.cc.len()), ("Upper", "Mixed", 1), "field names are matched without regard to case");
    }

    #[test]
    fn what_is_no_address_is_left_out_and_counted() {
        let m = link("mailto:anna@example.com,not-an-address,bo@example.com?cc=nobody");
        assert_eq!(m.to, ["anna@example.com", "bo@example.com"]);
        assert!(m.cc.is_empty());
        assert_eq!(m.left_out, 2);
        let m = link("mailto:%22Berg%2C%20Anna%22%20%3Canna@example.com%3E");
        assert_eq!(m.to, ["anna@example.com"], "a name with a comma in quotes is one address");
    }

    #[test]
    fn a_broken_escape_or_bad_bytes_refuse_the_whole_link() {
        assert_eq!(mailto("mailto:a@example.com?subject=50%"), Err(Refused::BadEscape));
        assert_eq!(mailto("mailto:a@example.com?subject=50%2"), Err(Refused::BadEscape));
        assert_eq!(mailto("mailto:a@example.com?body=%zz"), Err(Refused::BadEscape));
        assert_eq!(mailto("mailto:a@example.com?body=%+1"), Err(Refused::BadEscape), "a sign is no digit");
        assert_eq!(mailto("mailto:a@example.com?body=%FF%FE"), Err(Refused::NotText));
        assert_eq!(mailto("mailto%3Aa@example.com"), Err(Refused::NotThisKind));
        assert_eq!(mailto("https://example.com"), Err(Refused::NotThisKind));
        assert_eq!(mailto(&format!("mailto:?body={}", "a".repeat(LONGEST))), Err(Refused::TooLong));
    }

    #[test]
    fn a_webcal_becomes_the_https_address() {
        assert_eq!(webcal("webcal://example.com/cal.ics").as_deref(), Ok("https://example.com/cal.ics"));
        assert_eq!(webcal("WEBCALS://Example.com/a/b.ics?token=1#top").as_deref(), Ok("https://example.com/a/b.ics?token=1"));
        assert_eq!(webcal("webcal://example.com:8443/cal.ics").as_deref(), Ok("https://example.com:8443/cal.ics"), "a port stays");
        assert_eq!(webcal("webcal://example.com").as_deref(), Ok("https://example.com/"));
        assert_eq!(webcal("webcal://[2001:db8::1]/c.ics").as_deref(), Ok("https://[2001:db8::1]/c.ics"));
    }

    #[test]
    fn a_webcal_with_credentials_or_no_host_is_refused() {
        assert_eq!(webcal("webcal://user:secret@example.com/cal.ics"), Err(Refused::Credentials));
        assert_eq!(webcal("webcal://user@example.com/cal.ics"), Err(Refused::Credentials));
        assert_eq!(webcal("webcal:///cal.ics"), Err(Refused::NoHost));
        assert_eq!(webcal("webcal:"), Err(Refused::NoHost));
        assert_eq!(webcal("webcal:example.com/cal.ics"), Err(Refused::NoHost), "no slashes, no address");
        assert_eq!(webcal("webcal://example.com:notaport/c.ics"), Err(Refused::NoHost));
        assert_eq!(webcal("webcal://exa mple.com/c.ics"), Err(Refused::Malformed));
        assert_eq!(webcal("webcal://example.com\\@evil.example/c.ics"), Err(Refused::Malformed), "a backslash reads as a slash in a web address");
        assert_eq!(webcal("webcal://"), Err(Refused::NoHost));
        assert_eq!(webcal("webcal://?x=1"), Err(Refused::NoHost));
        assert_eq!(webcal("webcal://example.com/c.ics\n"), Ok("https://example.com/c.ics".to_owned()), "a line end after it is trimmed");
        assert_eq!(webcal("webcal://example.com/a\nb"), Err(Refused::Malformed));
        assert_eq!(webcal("http://example.com/c.ics"), Err(Refused::NotThisKind));
        assert_eq!(webcal(&format!("webcal://example.com/{}", "a".repeat(2100))), Err(Refused::TooLong));
    }

    #[test]
    fn a_typed_address_takes_webcal_as_https() {
        assert_eq!(typed_calendar_address("  webcal://example.com/c.ics "), "https://example.com/c.ics");
        assert_eq!(typed_calendar_address("webcals://example.com/c.ics"), "https://example.com/c.ics");
        assert_eq!(typed_calendar_address("WEBCAL://example.com/c.ics"), "https://example.com/c.ics");
        assert_eq!(typed_calendar_address("https://example.com/c.ics"), "https://example.com/c.ics");
        assert_eq!(typed_calendar_address("example.com/c.ics"), "example.com/c.ics");
    }

    #[test]
    fn files_are_known_by_their_names() {
        assert_eq!(file_kind("/tmp/Plan.ics"), Some(FileKind::Calendar));
        assert_eq!(file_kind("PLAN.ICS"), Some(FileKind::Calendar));
        assert_eq!(file_kind("anna.vcf"), Some(FileKind::Contacts));
        assert_eq!(file_kind("anna.vcard"), None);
        assert_eq!(file_kind("ics"), None);
        assert_eq!(file_kind("a.png"), None);
    }

    #[test]
    fn a_launch_takes_one_of_each_window_and_every_card_file() {
        let launch = launch([
            "mailto:a@example.com?subject=Hi",
            "mailto:b@example.com",
            "webcal://example.com/a.ics",
            "webcal://example.com/b.ics",
            "file:///tmp/one.ics",
            "/tmp/two.ics",
            "file:///tmp/a.vcf",
            "/tmp/b.VCF",
        ]);
        assert_eq!(launch.message.as_ref().map(|m| m.to.clone()), Some(vec!["a@example.com".to_owned()]));
        assert_eq!(launch.subscribe.as_deref(), Some("https://example.com/a.ics"));
        assert_eq!(launch.calendar.as_deref(), Some("file:///tmp/one.ics"));
        assert_eq!(launch.contacts, ["file:///tmp/a.vcf", "/tmp/b.VCF"]);
        assert_eq!(launch.notes.len(), 3, "{:?}", launch.notes);
    }

    #[test]
    fn a_launch_takes_the_first_proton_meet_link_for_the_route() {
        let launch = launch(["proton-meet://meet.proton.me/join/id-A#pwd-b", "proton-meet://meet.proton.me/join/id-C#pwd-d", "proton-meet://elsewhere.example/x"]);
        assert_eq!(launch.meeting.as_deref(), Some("proton-meet://meet.proton.me/join/id-A#pwd-b"));
        assert_eq!(launch.notes, ["This is not a Proton Meet link"]);
        assert!(!launch.is_none());
    }

    #[test]
    fn a_launch_refuses_what_it_does_not_open_and_skips_options() {
        let launch = launch(["--calendar", "", "https://example.com/x.ics", "/tmp/photo.png", "webcal://u:p@example.com/c.ics", "mailto:a@example.com?body=%"]);
        assert!(launch.message.is_none() && launch.subscribe.is_none() && launch.calendar.is_none() && launch.contacts.is_empty());
        assert_eq!(launch.notes.len(), 4, "{:?}", launch.notes);
        assert!(super::launch([]).is_none());
        assert!(super::launch(["--background"]).is_none());
        // A file whose name has a colon is a path, not a scheme, when it is written as one.
        assert_eq!(super::launch(["./a:b.ics"]).calendar.as_deref(), Some("./a:b.ics"));
        // A `file:` URI with a query is read by its path.
        assert_eq!(super::launch(["file:///tmp/a.ics?x=1"]).calendar.as_deref(), Some("file:///tmp/a.ics?x=1"));
    }
}

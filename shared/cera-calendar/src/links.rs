//! An event's meeting link, for Join (DESIGN.md, "Making and changing events", "Join Meeting"): Proton's own conference
//! property (`X-PM-CONFERENCE-URL`, which Proton Meet and Zoom links made in Proton's web calendar carry), else the first
//! link of a video service Cera knows in the place, then in the notes, else a place that is only a link.
//!
//! The first five services are ported from Proton's web calendar (WebClients, GPL-3.0,
//! `packages/calendar-video-conferencing/videoConferencing/`: `modelHelpers.ts`, `hasValidVideoConferenceInData.ts`, and
//! each service's helper), so Cera offers Join where Proton's apps do: Proton Meet, Zoom, Google Meet, Slack huddles and
//! Teams. The rest (Webex, Jitsi, Whereby, GoTo Meeting, Skype, Zoho Meeting, BlueJeans, Amazon Chime, RingCentral) are
//! Cera's own, by each service's published meeting-link forms (the maintainer, 2026-12-31: every meeting link stays
//! reachable). A link to a service Cera does not know, given as the event's conference or as a place that is only a
//! link, is still a meeting: named by its host ("Meeting on whereby.com"), never by the whole link, which may hold a
//! password. Only `https` links are given, a link written without a scheme taken as `https`, as `getSafeConferenceUrl`
//! takes them.

/// The meeting link of an event: `conference` is its `X-PM-CONFERENCE-URL` when it has one.
pub fn meeting_link(conference: Option<&str>, location: Option<&str>, description: Option<&str>) -> Option<String> {
    if let Some(link) = conference.and_then(safe) {
        return Some(link);
    }
    known_link(location, description).or_else(|| location.and_then(bare_link))
}

/// The first link of a service Cera knows in the place, then in the notes: what decides that Proton adds a Proton Meet
/// link of its own to an event given its first people (`conference::adds_meet_link`), which an unknown service's link
/// alone does not.
pub fn known_link(location: Option<&str>, description: Option<&str>) -> Option<String> {
    [location, description].into_iter().flatten().find_map(|text| words(text).find_map(service_link))
}

/// A place that is only a link of some other service, written with its scheme (a bare `example.com` is a place's name
/// as likely as a link), and not a map's.
fn bare_link(place: &str) -> Option<String> {
    let place = place.trim();
    let (scheme, _) = place.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")) {
        return None;
    }
    let link = safe(place)?;
    let rest = &link["https://".len()..];
    let (host, path) = rest.split_once('/').map_or((rest, ""), |(host, path)| (host, path));
    let host = plain_host(host);
    let map = host.starts_with("maps.")
        || host.contains("openstreetmap.")
        || host == "goo.gl" && path.starts_with("maps")
        || host == "google.com" && path.starts_with("maps")
        || host == "bing.com" && path.starts_with("maps");
    (!map).then_some(link)
}

/// The value of `X-PM-CONFERENCE-URL` in an event's iCalendar text, which the SDK's parser drops: its line unfolded
/// (RFC 5545, 3.1), its parameters left out.
pub fn conference_url(ics: &str) -> Option<String> {
    crate::conference::unfold(ics).into_iter().find_map(|line| {
        let (name, value) = split_property(&line)?;
        name.eq_ignore_ascii_case("X-PM-CONFERENCE-URL").then(|| value.trim().to_owned()).filter(|value| !value.is_empty())
    })
}

/// A content line's name (without its parameters) and value: the first colon outside a quoted parameter.
fn split_property(line: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    for (at, character) in line.char_indices() {
        match character {
            '"' => quoted = !quoted,
            ':' if !quoted => {
                let head = &line[..at];
                return Some((head.split(';').next().unwrap_or(head), &line[at + 1..]));
            }
            _ => {}
        }
    }
    None
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|character: char| character.is_whitespace() || matches!(character, '<' | '>' | '"' | ',' | '(' | ')'))
        .filter(|word| !word.is_empty())
}

/// An `https` link of `text`, taking one with no scheme as `https`; none for another scheme, or for text that is more
/// than a link (a space in it).
fn safe(text: &str) -> Option<String> {
    let text = text.trim();
    if text.contains(char::is_whitespace) {
        return None;
    }
    let rest = match text.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http") => rest,
        Some(_) => return None,
        None => text,
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    (!host.is_empty() && host.contains('.') && !host.contains('@')).then(|| format!("https://{rest}"))
}

/// A link's host as it is named: lower case, without its port and a leading `www.`.
fn plain_host(host: &str) -> String {
    let host = host.to_ascii_lowercase();
    let host = host.split(':').next().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

/// The link split into its host (as [`plain_host`] gives it) and what follows the first `/`, query and all.
fn parts(link: &str) -> (String, &str) {
    let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
    let (host, path) = rest.split_once('/').map_or((rest, ""), |(host, path)| (host, path));
    (plain_host(host.split(['?', '#']).next().unwrap_or_default()), path)
}

/// The meeting services Cera knows by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    ProtonMeet,
    Zoom,
    GoogleMeet,
    Teams,
    Slack,
    Webex,
    Jitsi,
    Whereby,
    GoTo,
    Skype,
    Zoho,
    BlueJeans,
    Chime,
    RingCentral,
}

impl Kind {
    /// What the service is called: what the card names it and what Join says.
    fn name(self) -> &'static str {
        match self {
            Kind::ProtonMeet => "Proton Meet",
            Kind::Zoom => "Zoom Meeting",
            Kind::GoogleMeet => "Google Meet",
            Kind::Teams => "Microsoft Teams",
            Kind::Slack => "Slack Huddle",
            Kind::Webex => "Webex",
            Kind::Jitsi => "Jitsi Meet",
            Kind::Whereby => "Whereby",
            Kind::GoTo => "GoTo Meeting",
            Kind::Skype => "Skype",
            Kind::Zoho => "Zoho Meeting",
            Kind::BlueJeans => "BlueJeans",
            Kind::Chime => "Amazon Chime",
            Kind::RingCentral => "RingCentral",
        }
    }

    /// The name of the service's small mark (a monogram in Cera's own style, `linux/packaging/icons/draw_meetings.py`),
    /// as an icon name of the apps' own.
    fn mark(self) -> &'static str {
        match self {
            Kind::ProtonMeet => "cera-meeting-proton-meet-symbolic",
            Kind::Zoom => "cera-meeting-zoom-symbolic",
            Kind::GoogleMeet => "cera-meeting-google-meet-symbolic",
            Kind::Teams => "cera-meeting-teams-symbolic",
            Kind::Slack => "cera-meeting-slack-symbolic",
            Kind::Webex => "cera-meeting-webex-symbolic",
            Kind::Jitsi => "cera-meeting-jitsi-symbolic",
            Kind::Whereby => "cera-meeting-whereby-symbolic",
            Kind::GoTo => "cera-meeting-goto-symbolic",
            Kind::Skype => "cera-meeting-skype-symbolic",
            Kind::Zoho => "cera-meeting-zoho-symbolic",
            Kind::BlueJeans => "cera-meeting-bluejeans-symbolic",
            Kind::Chime => "cera-meeting-chime-symbolic",
            Kind::RingCentral => "cera-meeting-ringcentral-symbolic",
        }
    }
}

/// The mark of a service Cera does not know, and the meeting line of an event that is only a link.
pub const GENERIC_MARK: &str = "cera-meeting-video-symbolic";

/// Every mark the apps draw (`linux/cera/icons/`), the generic one last.
pub const MARKS: [&str; 15] = [
    "cera-meeting-proton-meet-symbolic",
    "cera-meeting-zoom-symbolic",
    "cera-meeting-google-meet-symbolic",
    "cera-meeting-teams-symbolic",
    "cera-meeting-slack-symbolic",
    "cera-meeting-webex-symbolic",
    "cera-meeting-jitsi-symbolic",
    "cera-meeting-whereby-symbolic",
    "cera-meeting-goto-symbolic",
    "cera-meeting-skype-symbolic",
    "cera-meeting-zoho-symbolic",
    "cera-meeting-bluejeans-symbolic",
    "cera-meeting-chime-symbolic",
    "cera-meeting-ringcentral-symbolic",
    GENERIC_MARK,
];

/// Whether `host` is `domain` or one of its subdomains.
fn under(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|before| before.ends_with('.'))
}

/// The service a link's host (and its start of a path) names, however the rest reads: how the card names a link it was
/// given as the event's conference.
fn kind_of(host: &str, path: &str) -> Option<Kind> {
    Some(if host == "meet.proton.me" || (host.starts_with("meet.") && path.starts_with("join/id-")) {
        Kind::ProtonMeet
    } else if under(host, "zoom.us") || under(host, "zoomgov.com") {
        Kind::Zoom
    } else if host == "meet.google.com" {
        Kind::GoogleMeet
    } else if host == "teams.live.com" || host == "teams.microsoft.com" {
        Kind::Teams
    } else if host == "app.slack.com" {
        Kind::Slack
    } else if under(host, "webex.com") {
        Kind::Webex
    } else if host == "meet.jit.si" || host == "8x8.vc" {
        Kind::Jitsi
    } else if under(host, "whereby.com") {
        Kind::Whereby
    } else if under(host, "gotomeet.me") || under(host, "gotomeeting.com") || host == "meet.goto.com" || (host == "app.goto.com" && path.starts_with("meeting")) {
        Kind::GoTo
    } else if host == "join.skype.com" || host == "meet.lync.com" {
        Kind::Skype
    } else if host.starts_with("meeting.zoho.") {
        Kind::Zoho
    } else if under(host, "bluejeans.com") {
        Kind::BlueJeans
    } else if under(host, "chime.aws") {
        Kind::Chime
    } else if host == "meetings.ringcentral.com" || (host == "v.ringcentral.com" && path.starts_with("join")) {
        Kind::RingCentral
    } else {
        return None;
    })
}

/// The link if `word` is a meeting of a service Cera knows: the service's own form of a meeting link, so that a link to
/// its home page or a help article in the notes is not taken for one.
fn service_link(word: &str) -> Option<String> {
    let link = safe(word.trim_end_matches(['.', ';']))?;
    let (host, path) = parts(&link);
    let head = path.split(['?', '#']).next().unwrap_or_default();
    let first_segments: Vec<&str> = head.split('/').take(3).collect();
    let some = !head.trim_matches('/').is_empty();
    let known = match kind_of(&host, path)? {
        Kind::ProtonMeet => path.starts_with("join/id-") && path.contains("#pwd-"),
        Kind::Zoom => path.starts_with("j/") || path.starts_with("my/") || path.starts_with("wc/join/"),
        Kind::GoogleMeet => google_meeting(path) || path.starts_with("lookup/"),
        Kind::Teams => (host == "teams.live.com" && path.starts_with("meet/")) || (host == "teams.microsoft.com" && (path.starts_with("l/meetup-join/") || path.starts_with("meet/"))),
        Kind::Slack => path.starts_with("huddle/"),
        Kind::Webex => first_segments.iter().any(|segment| matches!(*segment, "meet" | "join" | "j.php" | "m.php" | "g.php" | "wbxmjs" | "webappng" | "onstage")),
        Kind::Jitsi | Kind::Whereby | Kind::Skype | Kind::BlueJeans | Kind::Chime | Kind::GoTo | Kind::Zoho => some,
        Kind::RingCentral => host == "v.ringcentral.com" || path.starts_with("j/"),
    };
    known.then_some(link)
}

/// A service as a card shows it: its name, what Join says, its mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    /// "Proton Meet", "Zoom Meeting"; for a service Cera does not know "Meeting on whereby.com", its host and never
    /// the link.
    pub name: String,
    /// The button's words: "Join Zoom Meeting"; "Join Meeting" for a service Cera does not know.
    pub join: String,
    /// The small mark drawn beside the name ([`MARKS`]); a video camera for a service Cera does not know.
    pub mark: &'static str,
    /// Cera knows the service: only then is its Join ever the card's one prominent button.
    pub known: bool,
}

/// The service of a meeting link.
pub fn service(link: &str) -> Service {
    let (host, path) = parts(link);
    match kind_of(&host, path) {
        Some(kind) => Service { name: kind.name().to_owned(), join: format!("Join {}", kind.name()), mark: kind.mark(), known: true },
        None => Service { name: format!("Meeting on {host}"), join: "Join Meeting".to_owned(), mark: GENERIC_MARK, known: false },
    }
}

/// What a meeting link is called, as the event's card names it in place of the link (which may carry the meeting's
/// password): "Proton Meet", "Zoom Meeting", "Google Meet", "Microsoft Teams", "Slack Huddle", "Webex", and for a
/// service Cera does not know "Meeting on whereby.com".
pub fn service_name(link: &str) -> String {
    service(link).name
}

/// How long before a meeting starts its Join becomes the card's one prominent button, in minutes (as the tray and the
/// notification offer it from then).
pub const JOIN_STRONG_BEFORE_MINUTES: i64 = 10;

/// The meeting's line of an event's card and pane (the second review's R7, the maintainer's "Join on every event with
/// a meeting link", 2026-12-30): the meeting named by its service, never its link; **Join** always, a plain button,
/// and from ten minutes before until the end the card's one prominent button, with when it starts beside it. **A
/// service Cera does not know** is a meeting too, named by its host ("Meeting on whereby.com") with a plain "Join
/// Meeting" that is never the prominent one: Proton's web calendar, Outlook and Google Calendar give only the services
/// they know a Join of their own and leave any other link as the place's text, so Cera offers what they would leave,
/// as a quiet button, and keeps the prominent one for a meeting it can name (decided by the agent, 2027-01-01).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeetingLine {
    /// "Proton Meet", "Zoom Meeting"; "Meeting on whereby.com" ([`service_name`]).
    pub service: String,
    /// The button's words: "Join Proton Meet"; "Join Meeting" for a service Cera does not know.
    pub join: String,
    /// The service's small mark ([`Service::mark`]).
    pub mark: &'static str,
    /// The button is the card's one prominent button now.
    pub prominent: bool,
    /// Beside a prominent Join: "starts in 6 min", "on now".
    pub when: Option<String>,
}

/// The meeting line of an event with the meeting link `link`, timed from `start` to `end` (none for one all day), at
/// `now`. A cancelled event has no meeting line: its caller leaves it out.
pub fn meeting_line(link: &str, times: Option<(&jiff::Zoned, &jiff::Zoned)>, now: &jiff::Zoned) -> MeetingLine {
    let service = service(link);
    let soon = times.filter(|(start, end)| now.timestamp().as_second() + JOIN_STRONG_BEFORE_MINUTES * 60 >= start.timestamp().as_second() && now.timestamp() < end.timestamp());
    let when = soon.map(|(start, _)| {
        let minutes = (start.timestamp().as_second() - now.timestamp().as_second()).div_euclid(60);
        if minutes > 0 { format!("starts in {minutes} min") } else if start.timestamp() > now.timestamp() { "starts now".to_owned() } else { "on now".to_owned() }
    });
    MeetingLine { prominent: soon.is_some() && service.known, when: when.filter(|_| service.known), join: service.join, mark: service.mark, service: service.name }
}

/// An event's place as a card shows it beside its meeting line: none where the place is only the meeting's link,
/// which carries the meeting's password and is named by its service instead (whether it is written with its scheme or
/// without).
pub fn place_shown<'a>(place: &'a str, link: Option<&str>) -> Option<&'a str> {
    let place = place.trim();
    (!place.is_empty() && link.is_none_or(|link| place != link.trim() && safe(place).as_deref() != Some(link.trim()))).then_some(place)
}

/// Google Meet's meeting code, `abc-defg-hij`.
fn google_meeting(path: &str) -> bool {
    let code: String = path.chars().take_while(|character| character.is_ascii_lowercase() || *character == '-').collect();
    let parts: Vec<usize> = code.split('-').map(str::len).collect();
    parts == [3, 4, 3]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protons_own_link_comes_first() {
        let ics = "BEGIN:VEVENT\r\nUID:u1\r\nX-PM-CONFERENCE-ID;X-PM-PROVIDER=2:abc\r\nX-PM-CONFERENCE-URL;X-PM-PASSWORD=\"x:y\":https://meet.proton\r\n .me/join/id-abc#pwd-123\r\nEND:VEVENT\r\n";
        let conference = conference_url(ics);
        assert_eq!(conference.as_deref(), Some("https://meet.proton.me/join/id-abc#pwd-123"));
        assert_eq!(
            meeting_link(conference.as_deref(), Some("https://zoom.us/j/1"), None).as_deref(),
            Some("https://meet.proton.me/join/id-abc#pwd-123")
        );
        assert_eq!(conference_url("BEGIN:VEVENT\r\nUID:u1\r\nEND:VEVENT\r\n"), None);
    }

    #[test]
    fn a_known_service_is_found_in_the_place_then_the_notes() {
        assert_eq!(meeting_link(None, Some("zoom.us/j/123456?pwd=abc"), None).as_deref(), Some("https://zoom.us/j/123456?pwd=abc"));
        assert_eq!(
            meeting_link(None, Some("Room 4"), Some("Join: <https://meet.google.com/abc-defg-hij> or call")).as_deref(),
            Some("https://meet.google.com/abc-defg-hij")
        );
        assert_eq!(
            meeting_link(None, None, Some("https://us02web.zoom.us/j/8? and https://teams.live.com/meet/9?p=x")).as_deref(),
            Some("https://us02web.zoom.us/j/8?")
        );
        assert_eq!(meeting_link(None, Some("Room 4.2"), Some("https://example.com/meeting meet.google.com/nope")), None, "not a meeting: the notes' links stay plain links");
        assert_eq!(meeting_link(Some("javascript:alert(1)"), None, None), None, "only https");
        assert_eq!(meeting_link(Some("http://meet.proton.me/join/id-a#pwd-b"), None, None).as_deref(), Some("https://meet.proton.me/join/id-a#pwd-b"));
    }

    /// Each form a service's meeting link has, found in the place (the notes use the same words).
    #[test]
    fn every_known_services_link_forms_are_found() {
        let forms = [
            ("https://meet.proton.me/join/id-abc#pwd-123", "Proton Meet"),
            ("https://us02web.zoom.us/j/81234567890?pwd=abc", "Zoom Meeting"),
            ("https://zoom.us/my/jane.doe", "Zoom Meeting"),
            ("https://company.zoomgov.com/j/1600000000", "Zoom Meeting"),
            ("https://meet.google.com/abc-defg-hij", "Google Meet"),
            ("https://teams.microsoft.com/l/meetup-join/19%3ameeting_abc%40thread.v2/0?context=x", "Microsoft Teams"),
            ("https://teams.microsoft.com/meet/123456789?p=abc", "Microsoft Teams"),
            ("https://teams.live.com/meet/9123?p=x", "Microsoft Teams"),
            ("https://app.slack.com/huddle/T1/C1", "Slack Huddle"),
            ("https://acme.webex.com/acme/j.php?MTID=m1234", "Webex"),
            ("https://acme.webex.com/meet/jane.doe", "Webex"),
            ("https://acme.webex.com/join/jane.doe", "Webex"),
            ("https://acme.webex.com/wbxmjs/joinservice/sites/acme/meeting/download/abc", "Webex"),
            ("https://meet.jit.si/StandupTeam", "Jitsi Meet"),
            ("https://8x8.vc/acme/standup", "Jitsi Meet"),
            ("https://whereby.com/jane-doe", "Whereby"),
            ("https://acme.whereby.com/standup", "Whereby"),
            ("https://global.gotomeeting.com/join/123456789", "GoTo Meeting"),
            ("https://gotomeet.me/janedoe", "GoTo Meeting"),
            ("https://app.goto.com/meeting/123456789", "GoTo Meeting"),
            ("https://meet.goto.com/123456789", "GoTo Meeting"),
            ("https://join.skype.com/AbCdEfGhIjKl", "Skype"),
            ("https://meet.lync.com/acme/jane/ABCD1234", "Skype"),
            ("https://meeting.zoho.com/join?key=123456", "Zoho Meeting"),
            ("https://meeting.zoho.eu/join?key=123456", "Zoho Meeting"),
            ("https://bluejeans.com/123456789", "BlueJeans"),
            ("https://acme.bluejeans.com/123456789", "BlueJeans"),
            ("https://chime.aws/1234567890", "Amazon Chime"),
            ("https://meetings.ringcentral.com/j/1234567890", "RingCentral"),
            ("https://v.ringcentral.com/join/123456789", "RingCentral"),
        ];
        for (link, name) in forms {
            for place in [link.to_owned(), format!("Join at {link} now")] {
                assert_eq!(meeting_link(None, Some(&place), None).as_deref(), Some(link), "{place}");
                assert_eq!(meeting_link(None, None, Some(&place)).as_deref(), Some(link), "{place} in the notes");
            }
            let service = service(link);
            assert_eq!((service.name.as_str(), service.known), (name, true), "{link}");
            assert!(MARKS.contains(&service.mark) && service.mark != GENERIC_MARK, "{link}");
        }
        // A link with no scheme, as a person types it.
        assert_eq!(meeting_link(None, Some("whereby.com/jane-doe"), None).as_deref(), Some("https://whereby.com/jane-doe"));
        // The service's own pages are not meetings.
        for page in ["https://www.webex.com/downloads.html", "https://whereby.com", "https://zoom.us/download", "https://help.webex.com/en-us/article/abc", "https://meet.jit.si"] {
            assert_eq!(known_link(Some(page), Some(page)), None, "{page}");
        }
    }

    /// A link to a service Cera does not know is a meeting when the event says so (its conference) or the place is only
    /// the link: named by its host, never the link, which may hold the meeting's password.
    #[test]
    fn a_service_cera_does_not_know_is_named_by_its_host() {
        let link = "https://talk.acme.example:8443/call/abc123?password=secret";
        assert_eq!(meeting_link(Some(link), None, None).as_deref(), Some(link));
        assert_eq!(meeting_link(None, Some(link), None).as_deref(), Some(link), "a place that is only a link");
        assert_eq!(meeting_link(None, Some(&format!("  {link}  ")), Some("notes")).as_deref(), Some(link));
        assert_eq!(meeting_link(None, Some("http://www.whereby-clone.example/r1"), None).as_deref(), Some("https://www.whereby-clone.example/r1"), "http is given as https");
        let service = service(link);
        assert_eq!((service.name.as_str(), service.join.as_str(), service.mark, service.known), ("Meeting on talk.acme.example", "Join Meeting", GENERIC_MARK, false));
        assert_eq!(service_name("https://www.Whereby-Clone.example/r1"), "Meeting on whereby-clone.example");
        assert!(!service_name(link).contains("secret") && !service.join.contains("abc123"), "never the whole link");
        // Not meetings: a place's name that looks like an address, a link among words, a map, another scheme; the
        // notes' unknown links stay plain links.
        assert_eq!(meeting_link(None, Some("example.com"), None), None);
        assert_eq!(meeting_link(None, Some("Room B1.02"), None), None);
        assert_eq!(meeting_link(None, Some("Call on https://talk.acme.example/call/1"), None), None);
        assert_eq!(meeting_link(None, None, Some("https://talk.acme.example/call/1")), None);
        assert_eq!(meeting_link(None, Some("https://maps.google.com/?q=Aarhus"), None), None);
        assert_eq!(meeting_link(None, Some("https://www.google.com/maps/place/Aarhus"), None), None);
        assert_eq!(meeting_link(None, Some("https://www.openstreetmap.org/#map=10/56/10"), None), None);
        assert_eq!(meeting_link(None, Some("ftp://files.example/room"), None), None);
        // Proton's rule for adding its own Meet link is unchanged: only a service it knows counts as having one.
        assert_eq!(known_link(Some(link), None), None);
    }

    /// Join is on every event with a link; from ten minutes before until the end it is the prominent one.
    #[test]
    fn a_place_that_is_only_the_link_is_not_shown() {
        let link = "https://zoom.us/j/123456789?pwd=secret";
        assert_eq!(place_shown(link, Some(link)), None);
        assert_eq!(place_shown("zoom.us/j/123456789?pwd=secret", Some(link)), None, "written without its scheme");
        assert_eq!(place_shown("http://zoom.us/j/123456789?pwd=secret", Some(link)), None);
        assert_eq!(place_shown(" Room 4 ", Some(link)), Some("Room 4"));
        assert_eq!(place_shown("", None), None);
    }

    #[test]
    fn join_is_always_there_and_stronger_near_the_start() {
        let zone = jiff::tz::TimeZone::get("Europe/Copenhagen").expect("a zone");
        let at = |hour: i8, minute: i8| jiff::civil::date(2026, 12, 30).at(hour, minute, 0, 0).to_zoned(zone.clone()).expect("a time");
        let (start, end) = (at(10, 0), at(11, 0));
        let link = "https://meet.proton.me/join/id-abc#pwd-123";
        let early = meeting_line(link, Some((&start, &end)), &at(9, 0));
        assert_eq!((early.join.as_str(), early.prominent, early.when), ("Join Proton Meet", false, None));
        let soon = meeting_line(link, Some((&start, &end)), &at(9, 54));
        assert_eq!((soon.prominent, soon.when.as_deref()), (true, Some("starts in 6 min")));
        assert_eq!(meeting_line(link, Some((&start, &end)), &at(10, 30)).when.as_deref(), Some("on now"));
        let over = meeting_line(link, Some((&start, &end)), &at(11, 0));
        assert!(!over.prominent && over.when.is_none(), "a plain Join once it is over");
        let zoom = meeting_line("https://zoom.us/j/1", None, &at(9, 0));
        assert_eq!((zoom.join.as_str(), zoom.prominent), ("Join Zoom Meeting", false), "all day: never prominent");
        // A service Cera does not know: a plain Join, never the prominent one, even while it is on.
        let other = meeting_line("https://talk.acme.example/call/1", Some((&start, &end)), &at(10, 5));
        assert_eq!((other.service.as_str(), other.join.as_str(), other.prominent, other.when), ("Meeting on talk.acme.example", "Join Meeting", false, None));
    }

    /// The card names a link by its service, never by the link, which may carry the meeting's password.
    #[test]
    fn a_link_is_named_by_its_service() {
        assert_eq!(service_name("https://meet.proton.me/join/id-abc#pwd-123"), "Proton Meet");
        assert_eq!(service_name("https://us02web.zoom.us/j/8?pwd=x"), "Zoom Meeting");
        assert_eq!(service_name("https://meet.google.com/abc-defg-hij"), "Google Meet");
        assert_eq!(service_name("https://teams.microsoft.com/l/meetup-join/1"), "Microsoft Teams");
        assert_eq!(service_name("https://app.slack.com/huddle/T1/C1"), "Slack Huddle");
        assert_eq!(service_name("https://acme.webex.com/meet/jane"), "Webex");
        assert_eq!(service_name("https://example.com/call"), "Meeting on example.com");
    }
}

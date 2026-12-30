//! An event's meeting link, for Join (DESIGN.md, "Making and changing events"): Proton's own conference property
//! (`X-PM-CONFERENCE-URL`, which Proton Meet and Zoom links made in Proton's web calendar carry), else the first link
//! of a video service the web calendar recognises in the place, then in the notes.
//!
//! Ported from Proton's web calendar (WebClients, GPL-3.0, `packages/calendar-video-conferencing/videoConferencing/`:
//! `modelHelpers.ts`, `hasValidVideoConferenceInData.ts`, and each service's helper), so Cera offers Join where
//! Proton's apps do: Proton Meet, Zoom, Google Meet, Slack huddles and Teams. Only `https` links are given, a link
//! written without a scheme taken as `https`, as `getSafeConferenceUrl` takes them.

/// The meeting link of an event: `conference` is its `X-PM-CONFERENCE-URL` when it has one.
pub fn meeting_link(conference: Option<&str>, location: Option<&str>, description: Option<&str>) -> Option<String> {
    if let Some(link) = conference.and_then(safe) {
        return Some(link);
    }
    [location, description].into_iter().flatten().find_map(|text| words(text).find_map(service_link))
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

/// An `https` link of `text`, taking one with no scheme as `https`; none for another scheme.
fn safe(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = match text.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http") => rest,
        Some(_) => return None,
        None => text,
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    (!host.is_empty() && host.contains('.') && !host.contains('@')).then(|| format!("https://{rest}"))
}

/// The link if `word` is a meeting of a service the web calendar recognises.
fn service_link(word: &str) -> Option<String> {
    let link = safe(word.trim_end_matches(['.', ';']))?;
    let rest = &link["https://".len()..];
    let (host, path) = rest.split_once('/').map_or((rest, ""), |(host, path)| (host, path));
    let host = host.to_ascii_lowercase();
    let known = (host.starts_with("meet.") && path.starts_with("join/id-") && path.contains("#pwd-"))
        || ((host == "zoom.us" || host.ends_with(".zoom.us")) && (path.starts_with("j/") || path.starts_with("my/")))
        || (host == "meet.google.com" && google_meeting(path))
        || (host == "teams.live.com" && path.starts_with("meet/"))
        || (host == "teams.microsoft.com" && path.starts_with("l/meetup-join/"))
        || (host == "app.slack.com" && path.starts_with("huddle/"));
    known.then_some(link)
}

/// What a meeting link is called, as the event's card names it in place of the link (which may carry the meeting's
/// password): "Proton Meet", "Zoom Meeting", "Google Meet", "Microsoft Teams", "Slack Huddle", else "Video Meeting".
pub fn service_name(link: &str) -> &'static str {
    let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.to_ascii_lowercase();
    if host == "meet.proton.me" || (host.starts_with("meet.") && path.starts_with("join/id-")) {
        "Proton Meet"
    } else if host == "zoom.us" || host.ends_with(".zoom.us") {
        "Zoom Meeting"
    } else if host == "meet.google.com" {
        "Google Meet"
    } else if host == "teams.live.com" || host == "teams.microsoft.com" {
        "Microsoft Teams"
    } else if host == "app.slack.com" {
        "Slack Huddle"
    } else {
        "Video Meeting"
    }
}

/// How long before a meeting starts its Join becomes the card's one prominent button, in minutes (as the tray and the
/// notification offer it from then).
pub const JOIN_STRONG_BEFORE_MINUTES: i64 = 10;

/// The meeting's line of an event's card and pane (the second review's R7, the maintainer's "Join on every event with
/// a meeting link", 2026-12-30): the meeting named by its service, never its link; **Join** always, a plain button,
/// and from ten minutes before until the end the card's one prominent button, with when it starts beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeetingLine {
    /// "Proton Meet", "Zoom Meeting" ([`service_name`]).
    pub service: &'static str,
    /// The button's words: "Join Proton Meet".
    pub join: String,
    /// The button is the card's one prominent button now.
    pub prominent: bool,
    /// Beside a prominent Join: "starts in 6 min", "on now".
    pub when: Option<String>,
}

/// The meeting line of an event with the meeting link `link`, timed from `start` to `end` (none for one all day), at
/// `now`. A cancelled event has no meeting line: its caller leaves it out.
pub fn meeting_line(link: &str, times: Option<(&jiff::Zoned, &jiff::Zoned)>, now: &jiff::Zoned) -> MeetingLine {
    let service = service_name(link);
    let soon = times.filter(|(start, end)| now.timestamp().as_second() + JOIN_STRONG_BEFORE_MINUTES * 60 >= start.timestamp().as_second() && now.timestamp() < end.timestamp());
    let when = soon.map(|(start, _)| {
        let minutes = (start.timestamp().as_second() - now.timestamp().as_second()).div_euclid(60);
        if minutes > 0 { format!("starts in {minutes} min") } else if start.timestamp() > now.timestamp() { "starts now".to_owned() } else { "on now".to_owned() }
    });
    MeetingLine { service, join: format!("Join {service}"), prominent: soon.is_some(), when }
}

/// An event's place as a card shows it beside its meeting line: none where the place is only the meeting's link,
/// which carries the meeting's password and is named by its service instead.
pub fn place_shown<'a>(place: &'a str, link: Option<&str>) -> Option<&'a str> {
    let place = place.trim();
    (!place.is_empty() && link.is_none_or(|link| place != link.trim())).then_some(place)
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
        assert_eq!(meeting_link(None, Some("https://example.com/meeting"), Some("meet.google.com/nope")), None, "not a meeting");
        assert_eq!(meeting_link(Some("javascript:alert(1)"), None, None), None, "only https");
        assert_eq!(meeting_link(Some("http://meet.proton.me/join/id-a#pwd-b"), None, None).as_deref(), Some("https://meet.proton.me/join/id-a#pwd-b"));
    }

    /// Join is on every event with a link; from ten minutes before until the end it is the prominent one.
    #[test]
    fn a_place_that_is_only_the_link_is_not_shown() {
        let link = "https://zoom.us/j/123456789?pwd=secret";
        assert_eq!(place_shown(link, Some(link)), None);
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
    }

    /// The card names a link by its service, never by the link, which may carry the meeting's password.
    #[test]
    fn a_link_is_named_by_its_service() {
        assert_eq!(service_name("https://meet.proton.me/join/id-abc#pwd-123"), "Proton Meet");
        assert_eq!(service_name("https://us02web.zoom.us/j/8?pwd=x"), "Zoom Meeting");
        assert_eq!(service_name("https://meet.google.com/abc-defg-hij"), "Google Meet");
        assert_eq!(service_name("https://teams.microsoft.com/l/meetup-join/1"), "Microsoft Teams");
        assert_eq!(service_name("https://app.slack.com/huddle/T1/C1"), "Slack Huddle");
        assert_eq!(service_name("https://example.com/call"), "Video Meeting");
    }
}

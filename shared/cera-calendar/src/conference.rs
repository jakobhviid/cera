//! An event's video conference as Proton's web calendar keeps it (DESIGN.md, "Making and changing events"): two
//! properties the SDK's iCal parser drops, `X-PM-CONFERENCE-ID` (in the signed part, with the provider as
//! `X-PM-PROVIDER`) and `X-PM-CONFERENCE-URL` (in the encrypted part, with the host as `X-PM-HOST`), and the link again
//! in the notes between two separator lines, so that other calendars show it. The notes are shown and edited without
//! that block; it is written again from the conference each time the event is.
//!
//! Ported from Proton's web calendar (WebClients, GPL-3.0): `applications/calendar/.../eventForm/modelToProperties.ts`
//! (`modelToVideoConferenceProperties`, `modelToDescriptionProperties`), `propertiesToModel.ts`, `eventForm/utils.ts`
//! (`hasVideoConf`), and `packages/calendar-video-conferencing/`: `videoConferencing/videoConfHelpers.ts`
//! (`addVideoConfInfoToDescription`, `removeVideoConfInfoFromDescription`), `modelHelpers.ts`
//! (`getVideoConferencingData`), `protonMeet/protonMeetHelpers.ts` and `protonMeetIntegration/shouldAutoAddMeetingLink.ts`.

use std::fmt;

/// The web calendar's `VIDEO_CONFERENCE_PROVIDER`.
pub const ZOOM: u8 = 1;
pub const PROTON_MEET: u8 = 2;

/// The line around the conference's block in the notes (`SEPARATOR_PROTON_EVENTS`).
pub const SEPARATOR: &str = "~-~-~-~-~-~-~%~!~%~!~%~!~%~!~%~!~%~!~%~!~%~!~%~!~%~!~%~!~%~!~%~!~-~-~-~-~-~-~";

/// Where Proton Meet's links point (`getAppHref(link, APPS.PROTONMEET)`).
pub const MEET_ADDRESS: &str = "https://meet.proton.me";

/// An event's conference. Its link holds the meeting's password (after `#pwd-`), so it is never written down whole:
/// `Debug` leaves it out, and [`Conference::shown`] is the link to show where the password is not wanted.
#[derive(Clone, PartialEq, Eq)]
pub struct Conference {
    /// `X-PM-CONFERENCE-ID`: for Proton Meet the meeting's link name (`MeetingLinkName`).
    pub id: String,
    /// `X-PM-CONFERENCE-URL`: the link to join by.
    pub url: String,
    /// `X-PM-PROVIDER`: [`ZOOM`] or [`PROTON_MEET`].
    pub provider: Option<u8>,
    /// `X-PM-HOST`: the address that made the meeting.
    pub host: Option<String>,
    /// `X-PM-PASSWORD`: a Zoom meeting's passcode. Proton Meet's password is in its link.
    pub password: Option<String>,
}

impl fmt::Debug for Conference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Conference")
            .field("id", &self.id)
            .field("url", &without_password(&self.url))
            .field("provider", &self.provider)
            .field("host", &self.host)
            .field("password", &self.password.as_ref().map(|_| "(hidden)"))
            .finish()
    }
}

impl Conference {
    /// A Proton Meet meeting's conference, as the web calendar writes one it made (`setupMeetingConference`).
    pub fn proton_meet(link_name: &str, password: &str, host: &str) -> Self {
        Self {
            id: link_name.to_owned(),
            url: format!("{MEET_ADDRESS}/join/id-{link_name}#pwd-{password}"),
            provider: Some(PROTON_MEET),
            host: Some(host.to_owned()).filter(|host| !host.is_empty()),
            password: None,
        }
    }

    pub fn is_proton_meet(&self) -> bool {
        self.provider == Some(PROTON_MEET)
    }

    /// What the conference is called: "Proton Meet", "Zoom Meeting", else "Video Meeting".
    pub fn service(&self) -> &'static str {
        match self.provider {
            Some(PROTON_MEET) => "Proton Meet",
            Some(ZOOM) => "Zoom Meeting",
            _ if self.url.contains("zoom.us") => "Zoom Meeting",
            _ => "Video Meeting",
        }
    }

    /// The link without its password or any sign of one, to show where the whole link is not needed
    /// (`meet.proton.me/join/id-…`): Copy Link and Join Meeting give it whole.
    pub fn shown(&self) -> String {
        let link = self.url.split_once("#pwd-").map_or(self.url.as_str(), |(before, _)| before);
        link.strip_prefix("https://").unwrap_or(link).to_owned()
    }

    /// The Proton Meet password in the link (after `#pwd-`), for opening the meeting's key.
    pub fn meet_password(&self) -> Option<&str> {
        self.url.split_once("#pwd-").map(|(_, password)| password).filter(|password| !password.is_empty())
    }

    /// The content line of `X-PM-CONFERENCE-ID`, for the event's signed part.
    pub fn id_line(&self) -> String {
        let provider = self.provider.map(|provider| format!(";X-PM-PROVIDER={provider}")).unwrap_or_default();
        format!("X-PM-CONFERENCE-ID{provider}:{}", self.id)
    }

    /// The content line of `X-PM-CONFERENCE-URL`, for the event's encrypted part.
    pub fn url_line(&self) -> String {
        let mut parameters = String::new();
        if let Some(password) = self.password.as_deref().filter(|password| !password.is_empty()) {
            parameters.push_str(&format!(";X-PM-PASSWORD={}", parameter(password)));
        }
        if let Some(host) = self.host.as_deref().filter(|host| !host.is_empty()) {
            parameters.push_str(&format!(";X-PM-HOST={}", parameter(host)));
        }
        format!("X-PM-CONFERENCE-URL{parameters}:{}", self.url)
    }

    /// Whether the web calendar writes it into the event (`hasVideoConf`): a link and an ID, of Zoom or Proton Meet.
    fn kept(&self) -> bool {
        !self.url.is_empty()
            && !self.id.is_empty()
            && (self.provider == Some(ZOOM) || self.url.contains("zoom.us") || self.provider == Some(PROTON_MEET))
    }

    /// The block the notes end with (`addVideoConfInfoToDescription`), none for a provider the web calendar has none
    /// for.
    fn details(&self) -> Option<String> {
        match self.provider {
            Some(PROTON_MEET) => Some(format!("\n{SEPARATOR}\nJoin Proton Meet: {}\n{SEPARATOR}", self.url)),
            Some(ZOOM) => {
                let passcode = self.password.as_deref().map(|password| format!(", passcode: {password}")).unwrap_or_default();
                let host = self.host.as_deref().map(|host| format!("Meeting host: {host}")).unwrap_or_default();
                Some(format!("\n{SEPARATOR}\nJoin Zoom Meeting: {} (ID: {}{passcode})\n\n{host}\n{SEPARATOR}", self.url, self.id))
            }
            _ => None,
        }
    }
}

/// A parameter's value, quoted where it holds what would end it.
fn parameter(value: &str) -> String {
    let value = value.replace('"', "");
    if value.contains([',', ';', ':']) { format!("\"{value}\"") } else { value }
}

/// `link` with the Proton Meet password after `#pwd-` left out.
pub fn without_password(link: &str) -> String {
    match link.split_once("#pwd-") {
        Some((before, _)) => format!("{before}#pwd-…"),
        None => link.to_owned(),
    }
}

/// The event's conference from its parts' iCalendar text (`getVideoConferencingData`), else a Proton Meet link in its
/// notes (`propertiesToModel`, the fallback for events that carry the link only there). Both an ID and a link are
/// needed: the web calendar keeps neither without the other.
pub fn read(texts: &[impl AsRef<str>], description: Option<&str>) -> Option<Conference> {
    let lines: Vec<Line> = texts.iter().flat_map(|text| unfold(text.as_ref())).filter_map(|line| Line::parse(&line)).collect();
    let find = |name: &str| lines.iter().find(|line| line.name.eq_ignore_ascii_case(name));
    if let Some(url) = find("X-PM-CONFERENCE-URL").filter(|url| !url.value.trim().is_empty()) {
        let id = find("X-PM-CONFERENCE-ID")?;
        return Some(Conference {
            id: id.value.trim().to_owned(),
            url: url.value.trim().to_owned(),
            provider: id.parameter("X-PM-PROVIDER").and_then(|provider| provider.trim().parse().ok()),
            host: url.parameter("X-PM-HOST").or_else(|| url.parameter("HOST")).map(str::to_owned),
            password: url.parameter("X-PM-PASSWORD").or_else(|| url.parameter("PASSWORD")).map(str::to_owned),
        })
        .filter(|conference| !conference.id.is_empty());
    }
    let (url, id) = description.and_then(meet_link_in)?;
    Some(Conference { id, url, provider: Some(PROTON_MEET), host: None, password: None })
}

/// The first Proton Meet link in `text` and its meeting's link name (`getProtonMeetData`).
fn meet_link_in(text: &str) -> Option<(String, String)> {
    text.split_whitespace().find_map(|word| {
        let rest = word.strip_prefix("https://").unwrap_or(word);
        let (host, path) = rest.split_once('/')?;
        let id = path.strip_prefix("join/id-")?;
        let (id, password) = id.split_once("#pwd-")?;
        let host_ok = host.to_ascii_lowercase().starts_with("meet.") && host.contains('.');
        let id_ok = !id.is_empty() && id.chars().all(|character| character.is_alphanumeric() || character == '_');
        let password = password.split('#').next().unwrap_or_default();
        (host_ok && id_ok && !password.is_empty()).then(|| (format!("https://{host}/join/id-{id}#pwd-{password}"), id.to_owned()))
    })
}

/// The notes as the event keeps them: `notes` with the conference's block at the end, where the web calendar writes
/// one (`modelToDescriptionProperties`); an older block is taken out first.
pub fn with_details(notes: &str, conference: Option<&Conference>) -> String {
    match conference.filter(|conference| conference.kept()) {
        None => notes.to_owned(),
        Some(conference) => {
            let notes = without_details(notes);
            match conference.details() {
                Some(details) => format!("{notes}{details}"),
                None => notes,
            }
        }
    }
}

/// The notes without the conference's block (`removeVideoConfInfoFromDescription`): each block between two separator
/// lines taken out, with the line end before it.
pub fn without_details(notes: &str) -> String {
    let mut out = String::with_capacity(notes.len());
    let mut rest = notes;
    while let Some(start) = rest.find(SEPARATOR) {
        let after = &rest[start + SEPARATOR.len()..];
        let Some(end) = after.find(SEPARATOR) else { break };
        let before = &rest[..start];
        out.push_str(before.strip_suffix('\n').unwrap_or(before));
        rest = &after[end + SEPARATOR.len()..];
    }
    out.push_str(rest);
    out
}

/// Whether a Proton Meet link is added on its own when Proton's setting asks for one (`shouldAutoAddMeetingLink`):
/// the event is given its first invitees (`invitees_before` none, `invitees` some, the person's own address not
/// counted), and has no conference and no video link of any service the web calendar knows in its place or notes.
pub fn adds_meet_link(conference: Option<&Conference>, location: &str, notes: &str, invitees_before: usize, invitees: usize) -> bool {
    let has_video = crate::links::meeting_link(None, Some(location), Some(notes)).is_some();
    !has_video && conference.is_none() && invitees > 0 && invitees_before == 0
}

/// Content lines unfolded (RFC 5545, 3.1).
pub(crate) fn unfold(ics: &str) -> Vec<String> {
    let mut unfolded: Vec<String> = Vec::new();
    for line in ics.split('\n').map(|line| line.trim_end_matches('\r')) {
        match (line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')), unfolded.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => unfolded.push(line.to_owned()),
        }
    }
    unfolded
}

/// One content line: its name, parameters and value.
struct Line {
    name: String,
    parameters: Vec<(String, String)>,
    value: String,
}

impl Line {
    /// The name, the parameters (each value unquoted) and the value: the value starts at the first colon outside
    /// quotes.
    fn parse(line: &str) -> Option<Self> {
        let mut quoted = false;
        let mut parts: Vec<String> = vec![String::new()];
        for (at, character) in line.char_indices() {
            match character {
                '"' => quoted = !quoted,
                ';' if !quoted => parts.push(String::new()),
                ':' if !quoted => {
                    let name = parts.remove(0);
                    let parameters = parts
                        .into_iter()
                        .filter_map(|part| part.split_once('=').map(|(key, value)| (key.to_owned(), value.to_owned())))
                        .collect();
                    return Some(Self { name, parameters, value: line[at + 1..].to_owned() });
                }
                _ => {
                    if let Some(last) = parts.last_mut() {
                        last.push(character);
                    }
                }
            }
        }
        None
    }

    fn parameter(&self, name: &str) -> Option<&str> {
        self.parameters.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str()).filter(|value| !value.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meet() -> Conference {
        Conference::proton_meet("ABCDEFGHIJ", "aB3dE5gH9jK1", "jane@proton.me")
    }

    #[test]
    fn a_meeting_is_written_as_the_web_calendar_writes_it() {
        let conference = meet();
        assert_eq!(conference.url, "https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1");
        assert_eq!(conference.id_line(), "X-PM-CONFERENCE-ID;X-PM-PROVIDER=2:ABCDEFGHIJ");
        assert_eq!(
            conference.url_line(),
            "X-PM-CONFERENCE-URL;X-PM-HOST=jane@proton.me:https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1"
        );
        assert_eq!(
            with_details("Agenda", Some(&conference)),
            format!("Agenda\n{SEPARATOR}\nJoin Proton Meet: {}\n{SEPARATOR}", conference.url)
        );
        assert_eq!(with_details("", Some(&conference)), format!("\n{SEPARATOR}\nJoin Proton Meet: {}\n{SEPARATOR}", conference.url));
        assert_eq!(with_details("Agenda", None), "Agenda");
    }

    #[test]
    fn the_password_is_never_in_what_is_written_down() {
        let conference = meet();
        let debug = format!("{conference:?}");
        assert!(!debug.contains("aB3dE5gH9jK1"), "{debug}");
        assert_eq!(conference.shown(), "meet.proton.me/join/id-ABCDEFGHIJ", "no password and no #pwd- marker either");
        assert_eq!(conference.meet_password(), Some("aB3dE5gH9jK1"));
        let zoom = Conference { password: Some("secret".into()), ..conference };
        assert!(!format!("{zoom:?}").contains("secret"));
    }

    #[test]
    fn a_conference_is_read_back_from_the_parts_and_the_notes_lose_its_block() {
        let conference = meet();
        let signed = format!("BEGIN:VEVENT\r\nUID:u1\r\n{}\r\nEND:VEVENT\r\n", conference.id_line());
        // Folded, as a writer folds a long line.
        let line = conference.url_line();
        let encrypted = format!("BEGIN:VEVENT\r\nUID:u1\r\n{}\r\n {}\r\nEND:VEVENT\r\n", &line[..70], &line[70..]);
        let notes = with_details("Agenda", Some(&conference));
        assert_eq!(read(&[signed, encrypted], Some(&notes)), Some(conference));
        assert_eq!(without_details(&notes), "Agenda");
        assert_eq!(without_details(&with_details("", Some(&meet()))), "");
        assert_eq!(without_details("No block"), "No block");
    }

    #[test]
    fn a_zoom_meeting_made_in_the_web_calendar_is_kept_as_it_was() {
        let signed = "X-PM-CONFERENCE-ID;X-PM-PROVIDER=1:123456\r\n";
        let encrypted = "X-PM-CONFERENCE-URL;X-PM-PASSWORD=\"a;b\";X-PM-HOST=host@example.org:https://zoom.us/j/123456\r\n";
        let read = read(&[signed, encrypted], None).expect("read");
        assert_eq!(read.provider, Some(ZOOM));
        assert_eq!(read.password.as_deref(), Some("a;b"));
        assert_eq!(read.url_line(), "X-PM-CONFERENCE-URL;X-PM-PASSWORD=\"a;b\";X-PM-HOST=host@example.org:https://zoom.us/j/123456");
        assert_eq!(
            with_details("", Some(&read)),
            format!("\n{SEPARATOR}\nJoin Zoom Meeting: https://zoom.us/j/123456 (ID: 123456, passcode: a;b)\n\nMeeting host: host@example.org\n{SEPARATOR}")
        );
    }

    #[test]
    fn a_meet_link_only_in_the_notes_is_the_events_conference() {
        let notes = "Call: https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1 at ten";
        let read = read(&[""], Some(notes)).expect("read");
        assert_eq!((read.id.as_str(), read.provider), ("ABCDEFGHIJ", Some(PROTON_MEET)));
        assert_eq!(read.url, "https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1");
        assert_eq!(super::read(&[""], Some("https://meet.google.com/abc-defg-hij")), None);
        assert_eq!(super::read(&["X-PM-CONFERENCE-URL:https://meet.proton.me/join/id-A#pwd-b\r\n"], None), None, "no ID");
    }

    #[test]
    fn a_link_is_added_when_the_first_invitee_is() {
        assert!(adds_meet_link(None, "", "", 0, 1));
        assert!(!adds_meet_link(None, "", "", 1, 2), "it had invitees already");
        assert!(!adds_meet_link(None, "", "", 0, 0), "nobody invited");
        assert!(!adds_meet_link(Some(&meet()), "", "", 0, 1), "it has one");
        assert!(!adds_meet_link(None, "https://zoom.us/j/1", "", 0, 1), "a video link in the place");
        assert!(!adds_meet_link(None, "", "Join https://meet.google.com/abc-defg-hij", 0, 1), "one in the notes");
    }

    #[test]
    fn a_twelve_character_password_is_parsed_from_the_built_link() {
        let conference = meet();
        let parsed = read(&[""], Some(&conference.url)).expect("read");
        assert_eq!(parsed.id, conference.id);
        assert_eq!(parsed.url, conference.url);
        assert_eq!(parsed.provider, Some(PROTON_MEET));
        assert_eq!(parsed.meet_password(), Some("aB3dE5gH9jK1"));
        assert!(!format!("{parsed:?}").contains("aB3dE5gH9jK1"));
    }

    #[test]
    fn join_blocks_are_added_once_and_removed_without_changing_the_notes() {
        let conference = meet();
        for notes in ["", "Agenda", "Agenda\n"] {
            let written = with_details(notes, Some(&conference));
            assert_eq!(
                written,
                format!("{notes}\n{SEPARATOR}\nJoin Proton Meet: {}\n{SEPARATOR}", conference.url)
            );
            assert_eq!(without_details(&written), notes, "notes: {notes:?}");
            assert_eq!(with_details(&written, Some(&conference)), written);
            assert_eq!(written.matches("Join Proton Meet:").count(), 1);
        }
    }

    #[test]
    fn text_after_a_join_block_is_kept_when_the_block_is_removed() {
        let conference = meet();
        let notes = format!(
            "Agenda\n{SEPARATOR}\nJoin Proton Meet: {}\n{SEPARATOR}\nAdditional notes",
            conference.url
        );
        assert_eq!(without_details(&notes), "Agenda\nAdditional notes");
        let rewritten = with_details(&notes, Some(&conference));
        assert_eq!(without_details(&rewritten), "Agenda\nAdditional notes");
    }

    #[test]
    fn conference_properties_need_an_id_and_a_url() {
        let conference = meet();
        let id = conference.id_line();
        let url = conference.url_line();
        assert_eq!(read(&[url.as_str()], None), None, "URL without ID");
        assert_eq!(read(&[id.as_str()], None), None, "ID without URL");
    }

    #[test]
    fn a_zoom_or_teams_conference_is_not_proton_meet() {
        let zoom = read(
            &[
                "X-PM-CONFERENCE-ID;X-PM-PROVIDER=1:123456",
                "X-PM-CONFERENCE-URL:https://zoom.us/j/123456",
            ],
            None,
        )
        .expect("Zoom");
        assert_eq!(zoom.provider, Some(ZOOM));
        assert!(!zoom.is_proton_meet());

        let teams = read(
            &[
                "X-PM-CONFERENCE-ID;X-PM-PROVIDER=3:teams-id",
                "X-PM-CONFERENCE-URL:https://teams.microsoft.com/l/meetup-join/abc",
            ],
            None,
        )
        .expect("Teams");
        assert_eq!(teams.provider, Some(3));
        assert!(!teams.is_proton_meet());
    }

    #[test]
    fn property_names_and_parameters_are_case_insensitive() {
        let signed = "x-pm-conference-id;x-pm-provider=2:ABCDEFGHIJ\r\n";
        let encrypted = "x-pm-conference-url;x-pm-host=jane@proton.me:https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1\r\n";
        assert_eq!(read(&[signed, encrypted], None), Some(meet()));
    }

    #[test]
    fn conference_parameters_can_appear_in_another_order() {
        let original = meet();
        let signed = original.id_line();
        let encrypted = format!(
            "X-PM-CONFERENCE-URL;X-PM-HOST=jane@proton.me;X-PM-PASSWORD=secret:{}",
            original.url
        );
        let conference = read(&[signed.as_str(), encrypted.as_str()], None).expect("read");
        assert_eq!(conference.id, original.id);
        assert_eq!(conference.url, original.url);
        assert_eq!(conference.host.as_deref(), Some("jane@proton.me"));
        assert_eq!(conference.password.as_deref(), Some("secret"));
    }

}

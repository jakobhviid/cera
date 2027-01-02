//! The Invitations list's words (DESIGN.md, "Invitations"): the invitations waiting for the person's answer, from every
//! account, each a row with its title, its day and time, who sent it and to which calendar, what an update changed
//! since the person last answered, its three answers and Show Invitation in Mail. GNOME's Invitations popover
//! (`linux/cera/src/calendar/invitations.rs`) and the Mac's toolbar popover (`remote::calendar`) say the same.
//! Making a row asks nothing: the occurrence as the store holds it.

use cera_calendar::recurrence::When;
use cera_calendar::view::DateNames;
use cera_wire::calendar::{InvitationRow, NoteField, PaneAct};
use jiff::civil::Time;
use jiff::tz::TimeZone;

use crate::calendar::found;
use crate::calendar_window::Item;

/// The list's heading, and its toolbar button's words.
pub const TITLE: &str = "Invitations";
/// Said where none wait.
pub const NONE_WAITING: &str = "No invitations waiting";
/// A row's button that opens its mail.
pub const SHOW_IN_MAIL: &str = "Show Invitation in Mail";
/// A row's tooltip: what choosing it does.
pub const ROW_TIP: &str = "Show in the calendar (Return)";
/// What a screen reader calls the list.
pub const LIST_SAID: &str = "Invitations";

/// The toolbar's Invitations with `count` waiting: "Invitations, 2 waiting".
pub fn button_said(count: usize) -> String {
    match count {
        0 => TITLE.to_owned(),
        1 => format!("{TITLE}, 1 waiting"),
        count => format!("{TITLE}, {count} waiting"),
    }
}

/// A row's day and time: "Thu 7 Jan, 14:00 to 15:00", the day said once.
pub fn when_line(when: &When, zone: &TimeZone, clock: &dyn Fn(Time) -> String, names: &DateNames) -> String {
    let said = found::when_text(when, zone, clock, names);
    let day = found::short_day(found::first_day(when, zone), names);
    if said.contains(&day) { said } else { format!("{day}, {said}") }
}

/// A row's second line: who sent it (`organiser`, as the event's lines name them) and the calendar it goes to, with
/// its account's label where several are open: "From Jane Doe · Work".
pub fn from_line(organiser: Option<&str>, calendar: &str, whose: Option<&str>) -> String {
    let calendar = match whose {
        Some(whose) => format!("{calendar} · {whose}"),
        None => calendar.to_owned(),
    };
    match organiser {
        Some(organiser) => format!("From {organiser} · {calendar}"),
        None => calendar,
    }
}

/// What an update changed, as the row's caption says it: "Changed: Moved to 13:00 (was 10:00)".
pub fn changed_line(words: &str) -> String {
    format!("{}: {words}", cera_calendar::invitee::CHANGED)
}

/// Why Show Invitation in Mail found nothing, as GNOME's window says it.
pub const INVITATION_NOT_HERE: &str = "The invitation’s message is not in this account’s mail";
pub fn invitation_unfound(problem: &dyn std::fmt::Display) -> String {
    format!("The invitation’s message could not be found: {problem}")
}
/// Why Show Message found nothing.
pub const MESSAGE_NOT_HERE: &str = "The message is not in this account’s mail on this computer";
pub fn message_unfound(problem: &dyn std::fmt::Display) -> String {
    format!("The message could not be found: {problem}")
}
/// Why Email Attendees… has no one to write to.
pub const NO_ONE_ELSE: &str = "This event invites no one else";
pub fn attendees_unread(problem: &dyn std::fmt::Display) -> String {
    format!("The attendees could not be read: {problem}")
}

/// What a screen reader says of a row: its title and its lines.
pub fn spoken(title: &str, when: &str, from: &str) -> String {
    format!("{title}, {when}, {from}")
}

/// Reply with a Note's field, with the note given so far.
pub fn note_field(given: Option<&str>) -> NoteField {
    use cera_calendar::invitee;
    NoteField {
        title: invitee::REPLY_WITH_NOTE.into(),
        placeholder: invitee::NOTE_PLACEHOLDER.into(),
        limit: u32::try_from(invitee::NOTE_LONGEST).unwrap_or(128),
        send: invitee::SEND_NOTE.into(),
        given: given.unwrap_or_default().to_owned(),
    }
}

/// What a row says of the events it overlaps, "Overlaps “Standup” and “Lunch”", from the titles
/// (`OpenAccount::clashes_of`); none where there are none.
pub fn overlaps_line(titles: &[String]) -> Option<String> {
    crate::invitation_card::overlap_words(titles)
}

/// One invitation's row: `organiser` as its lines name them, `changed` what an update changed since the person last
/// answered (in words) and `overlaps` what it overlaps ([`overlaps_line`]), `key` the occurrence's key the answers
/// name, its time in the person's `zone`, `clock` and date `names`.
pub fn row(item: &Item, key: String, organiser: Option<&str>, (changed, overlaps): (Option<String>, Option<String>), zone: &TimeZone, clock: &dyn Fn(Time) -> String, names: &DateNames) -> InvitationRow {
    let occurrence = &item.occurrence;
    let title = if occurrence.summary.trim().is_empty() { crate::calendar::UNNAMED.to_owned() } else { occurrence.summary.trim().to_owned() };
    let when = when_line(&occurrence.occurrence.when, zone, clock, names);
    let from = from_line(organiser, &item.calendar.name, item.whose.as_deref());
    let given = occurrence.invited.and_then(|invited| invited.answer);
    let answers = crate::calendar_pane::ANSWERS
        .iter()
        .map(|(answer, act, words)| PaneAct { act: (*act).into(), title: (*words).into(), on: given == Some(*answer), served: true, ..PaneAct::default() })
        .collect();
    InvitationRow {
        spoken: spoken(&title, &when, &from),
        key,
        title,
        when,
        from,
        changed: changed.map(|words| changed_line(&words)),
        overlaps,
        date: found::first_day(&occurrence.occurrence.when, zone).to_string(),
        answers,
        acts: vec![PaneAct { act: "show-invitation".into(), title: SHOW_IN_MAIL.into(), served: true, ..PaneAct::default() }],
        tip: ROW_TIP.into(),
        note: None,
        initials: organiser.map(crate::initials::initials).unwrap_or_default(),
        picture: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rows_lines_name_who_sent_it_and_where_it_goes() {
        assert_eq!(from_line(Some("Jane Doe"), "Work", None), "From Jane Doe · Work");
        assert_eq!(from_line(None, "Work", Some("Lab")), "Work · Lab");
        assert_eq!(changed_line("Moved to 13:00 (was 10:00)"), "Changed: Moved to 13:00 (was 10:00)");
        assert_eq!(button_said(2), "Invitations, 2 waiting");
    }
}

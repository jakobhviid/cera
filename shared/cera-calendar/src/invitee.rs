//! The invitee's copy of an event (DESIGN.md, "The event's card", an invitation's lines; the events plan's EV3c, the
//! maintainer's "the invitee owns their copy", 2026-12-30): every word and rule the card, the pane, the grid and Mail's
//! invitation card say of an invitation, so GNOME and the Mac (10E) say the same. Who invited the person ([`invited_by`])
//! and who called it off ([`cancelled_by`]); "(you)" for the person themself ([`you`]); what the invitation overlaps
//! among their own events, never their own copy of it in another account ([`overlap_line`]); what an update changed,
//! from the copy the store held before it ([`changed_words`]); the mark Maybe leaves on the grid ([`MAYBE_MARK`],
//! [`maybe_time`]); a note sent with an answer ([`NOTE_LONGEST`], [`can_send_note`], [`with_note`]); and the one button of a cancelled
//! copy ([`REMOVE_CANCELLED`], [`removed_words`]).
//!
//! Nothing here asks Proton anything: what it says is read from the store (`tests/core/guard.rs`).

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use crate::pane::Answer;
use crate::quick::{Held, overlaps, without_own_copies};
use crate::recurrence::When;

/// "Jane Doe invited you", under an invitation's title (the second review's R6): whose event it is, said once, so the
/// people line need not say it again.
pub fn invited_by(organiser: Option<&str>) -> String {
    match organiser.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => format!("{name} invited you"),
        None => "You were invited".to_owned(),
    }
}

/// "Cancelled by Jane Doe", in its place once the organiser has called the event off.
pub fn cancelled_by(organiser: Option<&str>) -> String {
    match organiser.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => format!("Cancelled by {name}"),
        None => "Cancelled by the organiser".to_owned(),
    }
}

/// A cancelled copy's one button: it takes the copy off the person's calendar at once, with no question, since
/// nothing is lost and no one is told (the first review's step 7).
pub const REMOVE_CANCELLED: &str = "Remove from Calendar";
/// What the button tells a screen reader it does.
pub const REMOVE_CANCELLED_SAYS: &str = "Takes the cancelled event out of your calendar; no one is told";

/// The toast once a cancelled copy is gone.
pub fn removed_words(title: &str) -> String {
    format!("Removed “{title}” from your calendar")
}

/// A person as the event's lines name them: "John Smith (you)" for the person themself.
pub fn you(name: &str, is_you: bool) -> String {
    if is_you { format!("{name} (you)") } else { name.to_owned() }
}

/// Under an invitation's calendar, where the person may move their copy to another of their calendars.
pub const YOURS_TO_MOVE: &str = "Yours to move";
/// Under an invitation's reminders: they are the person's own, whatever the organiser set.
pub const YOURS_TO_SET: &str = "Yours to set";

/// The reminders' line's words under them for an invitation: "From the calendar · Yours to set", or [`YOURS_TO_SET`]
/// alone.
pub fn with_yours_to_set(under: &str) -> String {
    if under.is_empty() { YOURS_TO_SET.to_owned() } else { format!("{under} · {YOURS_TO_SET}") }
}

/// Said under When where nothing else of the person's is on then.
pub const NOTHING_ELSE: &str = "Nothing else then";

/// What an invitation over `when` overlaps among the person's own events `others`, in the card's words ("Overlaps
/// “Standup” 13:15 to 14:00", "… and 2 more"), or [`NOTHING_ELSE`]; none for an all-day invitation, which overlaps
/// nothing by the card's rule. `others` holds the person's events over the time, the invitation itself left out; each
/// event they keep in two of their accounts counts once (the second review's D9), and the invitation's own copy in
/// another of their accounts (`this`: its title, and whether people are on it) is not an overlap at all, as the same
/// meeting is not in the way of itself.
pub fn overlap_line(when: &When, this: (&str, &str), others: Vec<Held>, zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> Option<String> {
    let When::Timed { .. } = when else { return None };
    let (account, title) = this;
    let others: Vec<Held> = others.into_iter().filter(|other| !(other.account != account && other.title == title && other.when == *when && other.with_people)).collect();
    let own = without_own_copies(others);
    let named: Vec<(&str, &When)> = own.iter().map(|event| (event.title.as_str(), &event.when)).collect();
    Some(overlaps(when, &named, zone, clock).unwrap_or_else(|| NOTHING_ELSE.to_owned()))
}

/// The words of an invitation as one copy of it said them, for what an update changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Copy {
    pub title: String,
    pub when: When,
    pub place: Option<String>,
    pub notes: Option<String>,
    /// The person's answer in this copy; none while not given.
    pub answer: Option<Answer>,
}

/// What an update changed, in a line: "Moved to Friday 1 January, 13:00 (was 10:00)", "Now at Room 4 (was Room 2)",
/// "Renamed from “Planning”", "The notes changed", each said once and in that order, then "You had said Maybe; Proton
/// asks again" where the update took back the answer the person had given. None where nothing they would see changed
/// (an update that only touched someone else's answer). `today` leaves this year out of the days; `clock` writes a
/// time as the desktop's clock does.
pub fn changed_words(was: &Copy, now: &Copy, zone: &TimeZone, today: Date, clock: &dyn Fn(Time) -> String, names: &crate::view::DateNames) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if was.when != now.when {
        parts.push(moved(&was.when, &now.when, zone, today, clock, names));
    }
    let place = |place: &Option<String>| place.as_deref().map(str::trim).filter(|place| !place.is_empty()).map(str::to_owned);
    match (place(&was.place), place(&now.place)) {
        (Some(before), Some(after)) if before != after => parts.push(format!("Now at {after} (was {before})")),
        (None, Some(after)) => parts.push(format!("Now at {after}")),
        (Some(before), None) => parts.push(format!("No longer at {before}")),
        _ => {}
    }
    if was.title.trim() != now.title.trim() && !was.title.trim().is_empty() {
        parts.push(format!("Renamed from “{}”", was.title.trim()));
    }
    let notes = |notes: &Option<String>| notes.as_deref().map(str::trim).unwrap_or_default().to_owned();
    if notes(&was.notes) != notes(&now.notes) {
        parts.push("The notes changed".to_owned());
    }
    if parts.is_empty() {
        return None;
    }
    let mut said = parts.join(". ");
    if let (Some(had), None) = (was.answer, now.answer) {
        said.push_str(&format!(". You had said {}; Proton asks again", answer_word(had)));
    }
    Some(said)
}

/// An answer as "You had said …" says it.
fn answer_word(answer: Answer) -> &'static str {
    match answer {
        Answer::Going => "Yes",
        Answer::Maybe => "Maybe",
        Answer::NotGoing => "No",
    }
}

/// "Moved to 13:00 (was 10:00)" on the same day; "Moved to Fri 1 Jan, 13:00 (was Thu 31 Dec, 10:00)" to another;
/// "Now ends at 15:00 (was 14:00)" where only the end moved; all day, the days alone.
fn moved(was: &When, now: &When, zone: &TimeZone, today: Date, clock: &dyn Fn(Time) -> String, names: &crate::view::DateNames) -> String {
    let day = |date: Date| crate::card::short_day(date, today, names).0;
    match (was, now) {
        (When::Timed { start: was_start, end: was_end }, When::Timed { start, end }) => {
            let (was_start, was_end) = (was_start.with_time_zone(zone.clone()), was_end.with_time_zone(zone.clone()));
            let (start, end) = (start.with_time_zone(zone.clone()), end.with_time_zone(zone.clone()));
            if was_start == start {
                return format!("Now ends at {} (was {})", clock(end.time()), clock(was_end.time()));
            }
            if was_start.date() == start.date() {
                format!("Moved to {} (was {})", clock(start.time()), clock(was_start.time()))
            } else {
                format!("Moved to {}, {} (was {}, {})", day(start.date()), clock(start.time()), day(was_start.date()), clock(was_start.time()))
            }
        }
        (When::AllDay { first: was_first, .. }, When::AllDay { first, last }) if was_first == first => {
            format!("Now ends on {}", day(*last))
        }
        (When::AllDay { first: was_first, .. }, When::AllDay { first, .. }) => format!("Moved to {} (was {})", day(*first), day(*was_first)),
        (When::AllDay { first, .. }, When::Timed { start, .. }) => {
            let start = start.with_time_zone(zone.clone());
            format!("Moved to {}, {} (was all day on {})", day(start.date()), clock(start.time()), day(*first))
        }
        (When::Timed { start, .. }, When::AllDay { first, .. }) => {
            let start = start.with_time_zone(zone.clone());
            format!("Moved to all day on {} (was {}, {})", day(*first), day(start.date()), clock(start.time()))
        }
    }
}

/// What an invitation's row in the Invitations list says first where an update changed it since the person answered.
pub const CHANGED: &str = "Changed";

/// Maybe's mark on the grid (Cera's own: Proton's web calendar draws Maybe as Yes): the tile's fill at half its
/// strength, and this before its time, so it is never told by colour alone.
pub const MAYBE_MARK: &str = "?";
/// How strong a Maybe tile's fill is, of a Yes tile's.
pub const MAYBE_FILL: f64 = 0.5;

/// A tile's time with Maybe's mark before it: "? 10:00".
pub fn maybe_time(time: &str) -> String {
    format!("{MAYBE_MARK} {time}")
}

/// What a screen reader hears of a Maybe tile, after its title and time.
pub const MAYBE_SAID: &str = "you said maybe";

/// The line under an invitation's answers that opens the note's field (Proton's web calendar's "Reply with a note").
pub const REPLY_WITH_NOTE: &str = "Reply with a Note";
/// The note's field, empty.
pub const NOTE_PLACEHOLDER: &str = "Leave a note for all participants";
/// The longest note, as Proton's web calendar counts it.
pub const NOTE_LONGEST: usize = 128;
/// The note field's button that sends the answer chosen with the note.
pub const SEND_NOTE: &str = "Send";
/// A note given, as the card shows it under the answers.
pub fn note_said(note: &str) -> String {
    format!("Note: {}", note.trim())
}

/// What the note's field says of its length: "12/128".
pub fn note_count(note: &str) -> String {
    format!("{}/{NOTE_LONGEST}", note.chars().count())
}

/// An answer's words with its note: "Accepted “Lunch” with a note", the toast's first part.
pub fn with_note(answered: &str) -> String {
    format!("{answered} with a note")
}

/// Whether the note's Send may go: an answer is chosen, the note has words and is no longer than Proton keeps, and
/// the answer or the note differs from what Proton holds (as the web calendar's Send is enabled).
pub fn can_send_note(note: &str, chosen: Option<Answer>, given: Option<Answer>, given_note: Option<&str>) -> bool {
    let note = note.trim();
    let changed = chosen != given || Some(note) != given_note.map(str::trim);
    chosen.is_some() && !note.is_empty() && note.chars().count() <= NOTE_LONGEST && changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn clock(time: Time) -> String {
        time.strftime("%H:%M").to_string()
    }

    fn zone() -> TimeZone {
        TimeZone::get("Europe/Copenhagen").expect("a zone")
    }

    fn at(day: Date, hour: i8, minute: i8) -> jiff::Zoned {
        day.at(hour, minute, 0, 0).to_zoned(zone()).expect("a time")
    }

    fn timed(day: Date, from: (i8, i8), to: (i8, i8)) -> When {
        When::Timed { start: at(day, from.0, from.1), end: at(day, to.0, to.1) }
    }

    fn held(account: &str, title: &str, when: When, with_people: bool) -> Held {
        Held { account: account.into(), title: title.into(), when, with_people }
    }

    #[test]
    fn the_organiser_is_named_once() {
        assert_eq!(invited_by(Some("Jane Doe")), "Jane Doe invited you");
        assert_eq!(invited_by(Some(" ")), "You were invited");
        assert_eq!(cancelled_by(Some("Jane Doe")), "Cancelled by Jane Doe");
        assert_eq!(cancelled_by(None), "Cancelled by the organiser");
        assert_eq!(you("John Smith", true), "John Smith (you)");
        assert_eq!(you("Jane Doe", false), "Jane Doe");
        assert_eq!(removed_words("Lunch"), "Removed “Lunch” from your calendar");
    }

    /// The invitation's own copy in the person's other account is not in the way of itself (the second review's D9);
    /// another event is, and with none it says so.
    #[test]
    fn an_invitation_overlaps_the_persons_other_events_never_its_own_copy() {
        let day = date(2026, 12, 31);
        let when = timed(day, (13, 0), (14, 0));
        let own_copy = held("a", "Design review", when.clone(), true);
        let standup = held("b", "Standup", timed(day, (13, 15), (13, 30)), false);
        let said = overlap_line(&when, ("b", "Design review"), vec![own_copy.clone(), standup.clone()], &zone(), &clock);
        assert_eq!(said.as_deref(), Some("Overlaps “Standup” 13:15 to 13:30"));
        assert_eq!(overlap_line(&when, ("b", "Design review"), vec![own_copy], &zone(), &clock).as_deref(), Some(NOTHING_ELSE));
        let all_day = When::AllDay { first: day, last: day };
        assert_eq!(overlap_line(&all_day, ("b", "x"), vec![standup], &zone(), &clock), None);
    }

    /// An update says what moved, what else changed, and that the answer given was taken back.
    #[test]
    fn an_update_says_what_changed() {
        let today = date(2026, 12, 30);
        let thursday = date(2026, 12, 31);
        let was = Copy { title: "Planning".into(), when: timed(thursday, (10, 0), (11, 0)), place: Some("Room 2".into()), notes: None, answer: Some(Answer::Maybe) };
        let moved = Copy { when: timed(thursday, (13, 0), (14, 0)), answer: None, ..was.clone() };
        assert_eq!(changed_words(&was, &moved, &zone(), today, &clock, &crate::view::DateNames::default()).as_deref(), Some("Moved to 13:00 (was 10:00). You had said Maybe; Proton asks again"));
        let elsewhere = Copy { when: timed(date(2027, 1, 1), (13, 0), (14, 0)), place: Some("Room 4".into()), title: "Planning 2".into(), notes: Some("Bring the plan".into()), answer: Some(Answer::Maybe) };
        assert_eq!(
            changed_words(&was, &elsewhere, &zone(), today, &clock, &crate::view::DateNames::default()).as_deref(),
            Some("Moved to Fri 1 Jan 2027, 13:00 (was Thu 31 Dec, 10:00). Now at Room 4 (was Room 2). Renamed from “Planning”. The notes changed")
        );
        let longer = Copy { when: timed(thursday, (10, 0), (12, 0)), ..was.clone() };
        assert_eq!(changed_words(&was, &longer, &zone(), today, &clock, &crate::view::DateNames::default()).as_deref(), Some("Now ends at 12:00 (was 11:00)"));
        let gone = Copy { place: None, ..was.clone() };
        assert_eq!(changed_words(&was, &gone, &zone(), today, &clock, &crate::view::DateNames::default()).as_deref(), Some("No longer at Room 2"));
        let answered_elsewhere = Copy { answer: Some(Answer::Going), ..was.clone() };
        assert_eq!(changed_words(&was, &answered_elsewhere, &zone(), today, &clock, &crate::view::DateNames::default()), None, "nothing the person sees changed");
    }

    #[test]
    fn maybe_is_marked_by_more_than_colour() {
        assert_eq!(maybe_time("10:00"), "? 10:00");
        const { assert!(MAYBE_FILL < 1.0) };
    }

    /// The note's Send goes only with an answer chosen, words in it within Proton's length, and something new.
    #[test]
    fn a_note_is_sent_with_an_answer_and_something_new() {
        assert!(can_send_note("See you there", Some(Answer::Going), None, None));
        assert!(!can_send_note("  ", Some(Answer::Going), None, None), "a note has words");
        assert!(!can_send_note("See you", None, None, None), "an answer is chosen");
        assert!(!can_send_note("See you", Some(Answer::Going), Some(Answer::Going), Some("See you")), "nothing new");
        assert!(can_send_note("Running late", Some(Answer::Going), Some(Answer::Going), Some("See you")), "a new note");
        assert!(can_send_note("See you", Some(Answer::Maybe), Some(Answer::Going), Some("See you")), "a new answer");
        assert!(!can_send_note(&"x".repeat(NOTE_LONGEST + 1), Some(Answer::Going), None, None), "too long");
        assert_eq!(note_count("abc"), "3/128");
        assert_eq!(note_said(" Late "), "Note: Late");
    }
}

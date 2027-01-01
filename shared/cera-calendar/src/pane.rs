//! The event's pane (DESIGN.md, "The event's pane"; the events plan's EV3a, the maintainer's "the side pane replaces the
//! form and Details… entirely", 2026-12-30): the event's card grown, beside the grid, in place of the full form that was
//! a dialog over it. Every word, order and rule it says is here, so GNOME's pane and the Mac's inspector (10E) say the
//! same: its groups in order ([`Group`], [`ORDER`]), Repeat's line for one event of a series changed alone
//! ([`repeat_line`]), the people as rows with their answers ([`PersonRow`]), the line that says what waits to be sent
//! and who it tells ([`held_words`], [`held_under`]), the delete button of the card's header, the pane's too ([`delete_button`]), when the pane shows
//! by itself ([`shown_by_default`]) and what it shows with no event chosen ([`up_next`]).
//!
//! The pane asks Proton nothing to open: what it says is the store's, as the card's is (`tests/core/guard.rs`).

use crate::layout::Minutes;
use crate::view::View;

/// The pane's groups, in the order it shows them (the first review's wireframe 1, which is the card's order with the
/// groups the card leaves out): what the event is and when, then where and in which calendar, then who, then the
/// reminders and the notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// The title, which edits in place.
    Title,
    /// For an invitation: Accept, Maybe and Decline, first.
    Answer,
    /// When, edited in place, with the event's own zone under it.
    When,
    /// The zones: Time Zone, and End Time Zone where the event ends in another (a flight).
    Zone,
    /// Repeat: a menu in place with the named choices, Custom… a page of its own.
    Repeat,
    /// The meeting (Proton Meet), with Join.
    Meeting,
    Place,
    Calendar,
    /// The people, a row each with their answer, and Add People.
    People,
    /// The reminders, each in words.
    Reminders,
    /// The notes, whole.
    Notes,
}

/// The pane's groups in order. Delete is no group: it is the header's icon, as on the card ([`delete_button`]).
pub const ORDER: [Group; 11] = [
    Group::Title,
    Group::Answer,
    Group::When,
    Group::Zone,
    Group::Repeat,
    Group::Meeting,
    Group::Place,
    Group::Calendar,
    Group::People,
    Group::Reminders,
    Group::Notes,
];

/// The window's button that shows and hides the pane, and the pane's name to a screen reader.
pub const DETAILS: &str = "Details";
/// The People group's heading.
pub const PEOPLE: &str = "People";
/// An empty place's line, where it can be given.
pub const ADD_PLACE: &str = "Add Place";
/// Empty notes' line, where they can be written.
pub const ADD_NOTES: &str = "Add Notes";
/// The Reminders group's heading.
pub const REMINDERS: &str = "Reminders";
/// Under the reminders while they are the calendar's own.
pub const FROM_CALENDAR: &str = "From the calendar";
/// Adds a reminder.
pub const ADD_REMINDER: &str = "Add Reminder";
/// Puts the calendar's own reminders back, where the event has its own.
pub const USE_CALENDARS: &str = "Use the Calendar's";
/// Said where an event has no reminders.
pub const NO_REMINDERS: &str = "No reminders";
/// Said where the event's reminders are the calendar's and Cera does not hold those yet (a store kept before it kept
/// them): what they are is not guessed.
pub const FROM_CALENDAR_UNKNOWN: &str = "Reminders from the calendar";
/// The zone lines.
pub const TIME_ZONE: &str = "Time Zone";
pub const START_TIME_ZONE: &str = "Start Time Zone";
pub const END_TIME_ZONE: &str = "End Time Zone";
/// Asks for an end in another zone than the start's (a flight).
pub const SET_END_TIME_ZONE: &str = "Set End Time Zone";
/// The heading over the event the pane shows when nothing is chosen in Day.
pub const UP_NEXT: &str = "Up next today";
/// Said in its place when nothing is left of the day.
pub const NOTHING_MORE_TODAY: &str = "Nothing more today";
/// Said when the pane has no event to show and it is not Day's.
pub const CHOOSE_AN_EVENT: &str = "Choose an event to see it here";

/// Where the pane goes as the window narrows, in sp (libadwaita's breakpoints): from this width down the sidebar
/// folds while the pane shows, so the grid keeps its room (the first review's wireframe 1, 1000 to 1360sp).
pub const FOLDS_SIDEBAR_BELOW: f64 = 1360.0;
/// From this width down the pane lies over the grid's end instead of beside it.
pub const OVERLAYS_BELOW: f64 = 1000.0;
/// Under this width the pane is a bottom sheet, as the card is.
pub const SHEET_BELOW: f64 = 600.0;
/// The pane's width, the card's (the event line's `WIDTH`).
pub const WIDTH: f64 = 360.0;

/// Whether the pane shows by itself in `view`, until the person hides it there (the calendar review's finding 8: Day is
/// chosen to plan a day, and the details of its events are what is wanted beside it; Calendar.app's Day shows them).
pub fn shown_by_default(view: View) -> bool {
    view == View::Day
}

/// Of today's timed events, by their start and end in minutes, the one the pane shows when nothing is chosen in Day:
/// the one going on now, else the next to start; none when the day has nothing left. `events` in any order.
pub fn up_next(events: &[(Minutes, Minutes)], now: Minutes) -> Option<usize> {
    events.iter().enumerate().filter(|(_, (_, end))| *end > now).min_by_key(|(at, (start, _))| (*start, *at)).map(|(at, _)| at)
}

/// What Repeat says for `rule_words` (the series' rule in words, once read): the rule itself, else "Does Not Repeat";
/// for one occurrence of a series changed on its own (`alone`), which has no rule of its own, "One event of every
/// weekday, 5 times", never "Does Not Repeat", which would say the series ended (the first review's finding 6).
pub fn repeat_line(rule_words: Option<&str>, alone: bool) -> String {
    let words = rule_words.map(str::trim).filter(|words| !words.is_empty());
    match (alone, words) {
        (true, Some(words)) => format!("One event of {}", crate::card::repeat_tail(Some(words))),
        (true, None) => "One event of a repeating event".to_owned(),
        (false, Some(words)) => words.to_owned(),
        (false, None) => crate::custom::DOES_NOT_REPEAT.to_owned(),
    }
}

/// An attendee's answer, as the pane's rows say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Going,
    Maybe,
    NotGoing,
}

/// Someone on an event's people, as their row in the pane says them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonRow {
    /// Their name as the person's contacts or the event give it; empty where only the address is known.
    pub name: String,
    pub email: String,
    /// None while they have not answered.
    pub answer: Option<Answer>,
    /// Optional rather than required.
    pub optional: bool,
    /// They organise the event.
    pub organiser: bool,
    /// They are the person using Cera (the account's own address).
    pub you: bool,
}

impl PersonRow {
    /// The row's two lines: the name ("Jane Doe (you)" for the person themself, the address where there is no name),
    /// then "Organiser", or the answer in words ("Going", "Maybe", "Not going", "Not answered yet"), "Optional" first
    /// where so. A note sent with an answer is EV3c's (the SDK's answering keeps none yet).
    pub fn words(&self) -> (String, String) {
        let shown = if self.name.trim().is_empty() { self.email.clone() } else { self.name.clone() };
        let name = crate::invitee::you(&shown, self.you);
        if self.organiser {
            return (name, "Organiser".to_owned());
        }
        let answer = match self.answer {
            Some(Answer::Going) => "Going",
            Some(Answer::Maybe) => "Maybe",
            Some(Answer::NotGoing) => "Not going",
            None => "Not answered yet",
        };
        let second = if self.optional { format!("Optional · {answer}") } else { answer.to_owned() };
        (name, second)
    }
}

impl PersonRow {
    /// Their answer alone, for their sub-page: "Organiser", or "Going", "Maybe", "Not going", "Not answered yet".
    pub fn answer_words(&self) -> &'static str {
        if self.organiser {
            return "Organiser";
        }
        match self.answer {
            Some(Answer::Going) => "Going",
            Some(Answer::Maybe) => "Maybe",
            Some(Answer::NotGoing) => "Not going",
            None => "Not answered yet",
        }
    }
}

/// A person's sub-page (DESIGN.md, "The event's pane", People; E4a's drawing): pressing their row pushes it, with the
/// person's card and actions (the person popover's, "Moving between the windows", 1) under what they are in this
/// event: their answer and note, Optional (the organiser's to change), their busy times where shown, and Remove from
/// Event.
pub const IN_THIS_EVENT: &str = "In This Event";
pub const OPTIONAL: &str = "Optional";
pub const OPTIONAL_UNDER: &str = "Invited, but not needed for the event to go ahead";
pub const REMOVE_FROM_EVENT: &str = "Remove from Event";

/// The people in the order the pane lists them: the organiser first, then the attendees as the event has them.
pub fn people_order(rows: &mut [PersonRow]) {
    rows.sort_by_key(|row| !row.organiser);
}

/// What the line at the pane's foot (and the card's) says while it keeps changes of an event that repeats or has
/// invitees until they are sent: "Not sent yet: the time and the place" where people are told, "Not saved yet: the
/// title" where the series alone changes. `changed` names each thing changed, in the order changed; each is said once.
pub fn held_words(changed: &[&str], invites: bool) -> String {
    let mut named: Vec<&str> = Vec::new();
    for what in changed {
        if !named.contains(what) {
            named.push(what);
        }
    }
    let list = match named.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    let state = if invites { "Not sent yet" } else { "Not saved yet" };
    format!("{state}: {list}")
}

/// What [`held_words`] names for a change of the people ("the people"), which tells only those added and taken off.
pub const PEOPLE_CHANGED: &str = "the people";
/// What [`held_words`] names for a change of the reminders, the person's own, which tells no one.
pub const REMINDERS_CHANGED: &str = "the reminders";

/// Names in words, as a toast or the held line says who is told: "John Smith", "Jane Doe and John Smith", "Jane Doe,
/// John Smith and Bo", "Jane Doe and 3 others" from four on. None for none.
pub fn people_named(names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(one.clone()),
        [first, rest @ ..] if rest.len() > 2 => Some(format!("{first} and {} others", rest.len())),
        [rest @ .., last] => Some(format!("{} and {last}", rest.join(", "))),
    }
}

/// The addresses a held change tells as it goes, for the held line to name beforehand: `changed` as [`held_words`]
/// has it; `before` the event's people; `after` its people once changed, where they were. The update goes to everyone
/// still invited when anything but the people and the reminders changed, the invitation to those added and the
/// cancellation to those taken off (`cera_core::calendar::told` says the same of the change made, by Proton's rules).
pub fn held_told(changed: &[&str], before: &[String], after: Option<&[String]>) -> Vec<String> {
    let after = after.unwrap_or(before);
    let held = |list: &[String], email: &str| list.iter().any(|other| other.eq_ignore_ascii_case(email));
    let updates = changed.iter().any(|what| *what != PEOPLE_CHANGED && *what != REMINDERS_CHANGED);
    let mut told: Vec<String> = after.iter().filter(|email| updates || !held(before, email)).cloned().collect();
    told.extend(before.iter().filter(|email| !held(after, email)).cloned());
    told
}

/// Under [`held_words`], in the pane (`pane`) or the card: who is told and when, so the person reads it before
/// anything goes ("John Smith is told when you leave this event"; "…, with a Proton Meet link added, …" where one is
/// made with it, `meet`), or, telling no one, when it is saved.
pub fn held_under(told: &[String], meet: bool, pane: bool) -> String {
    let when = if pane { "when you leave this event" } else { "when the card closes" };
    match people_named(told) {
        Some(names) => {
            let verb = if told.len() == 1 { "is" } else { "are" };
            let meet = if meet { ", with a Proton Meet link added," } else { "" };
            format!("{names} {verb} told{meet} {when}")
        }
        None => format!("Saved {when}"),
    }
}

/// The held line's button that lets the change go.
pub const DISCARD: &str = "Discard";

/// The held line's button that sends what waits now, rather than on leaving: "Send Now" where people are told, "Save
/// Now" where no one is.
pub fn held_button(tells: bool) -> &'static str {
    if tells { "Send Now" } else { "Save Now" }
}

/// What deleting an event from its card or pane does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deleting {
    /// Deleted at once: a one-off with Undo, a meeting with its cancellations waiting for Undo (DESIGN.md, "Telling
    /// people, with Undo"), a series with people whole, as Proton deletes it.
    Delete,
    /// A series with no one invited: which occurrences is asked first, in a popover on the event.
    DeleteAsking,
    /// An invitation the person did not organise, taken off their calendar at once, its organiser's word waiting for
    /// Undo where they are told.
    Remove,
    /// A cancelled invitation's copy, taken off their calendar at once: no one is told and nothing is lost.
    RemoveCancelled,
}

/// The delete button of an event's card header, the pane's too (the maintainer, 2026-12-30: "I need delete often.
/// The others stay in the menu").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeleteButton {
    pub act: Deleting,
    /// Its words: the icon's tooltip, with the key after them ("Delete (Delete)"), and its name to a screen reader.
    pub words: &'static str,
    /// The command whose key it shares (`cera_core::calendar_commands`).
    pub command: &'static str,
}

/// What an event's delete button is: `can_change`, the person may change it; `removable`, it is an invitation they
/// did not organise, in a calendar they can write to; `repeats`, it repeats (or is one occurrence of a series);
/// `invites`, people are invited to it, who are told. None for an event that cannot be changed or removed.
pub fn delete_button(can_change: bool, removable: bool, repeats: bool, invites: bool) -> Option<DeleteButton> {
    delete_button_of(can_change, removable, false, repeats, invites)
}

/// [`delete_button`] for an event `cancelled` by its organiser: a cancelled invitation's copy is removed with no one to
/// tell (`crate::invitee::REMOVE_CANCELLED`).
pub fn delete_button_of(can_change: bool, removable: bool, cancelled: bool, repeats: bool, invites: bool) -> Option<DeleteButton> {
    let (act, words) = if removable && cancelled {
        (Deleting::RemoveCancelled, crate::invitee::REMOVE_CANCELLED)
    } else if removable {
        (Deleting::Remove, "Remove from Calendar")
    } else if !can_change {
        return None;
    } else if repeats && !invites {
        (Deleting::DeleteAsking, "Delete…")
    } else {
        (Deleting::Delete, "Delete")
    };
    Some(DeleteButton { act, words, command: "delete-event" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pane_shows_by_itself_in_day_alone() {
        assert!(shown_by_default(View::Day));
        for view in [View::Week, View::Month, View::Year, View::Agenda] {
            assert!(!shown_by_default(view), "{view:?}");
        }
    }

    /// With nothing chosen, Day's pane shows the event going on, else the next; nothing once the day is over.
    #[test]
    fn up_next_is_the_event_going_on_else_the_next() {
        let events = [(14 * 60, 15 * 60), (9 * 60, 10 * 60), (10 * 60 + 30, 12 * 60)];
        assert_eq!(up_next(&events, 8 * 60), Some(1), "the first of the day");
        assert_eq!(up_next(&events, 11 * 60), Some(2), "the one going on");
        assert_eq!(up_next(&events, 12 * 60), Some(0), "one that just ended is not next");
        assert_eq!(up_next(&events, 15 * 60), None);
        assert_eq!(up_next(&[], 0), None);
    }

    /// One event of a series changed alone says so, never "Does Not Repeat".
    #[test]
    fn repeat_says_one_event_of_a_series_never_does_not_repeat() {
        assert_eq!(repeat_line(Some("Every weekday, 5 times"), true), "One event of every weekday, 5 times");
        assert_eq!(repeat_line(None, true), "One event of a repeating event");
        assert_eq!(repeat_line(Some("Every Week on Wednesday"), false), "Every Week on Wednesday");
        assert_eq!(repeat_line(None, false), "Does Not Repeat");
        assert_eq!(repeat_line(Some(" "), false), "Does Not Repeat");
    }

    /// People are rows: the organiser first and said so, "(you)" for the person, an answer in words, optional said.
    #[test]
    fn people_are_rows_with_their_answers() {
        let person = |name: &str, answer, optional, organiser, you| PersonRow { name: name.into(), email: format!("{}@example.com", name.to_lowercase()), answer, optional, organiser, you };
        let mut rows = vec![
            person("Anna", Some(Answer::Maybe), false, false, false),
            person("Bo", None, true, false, true),
            person("Jane", None, false, true, false),
        ];
        people_order(&mut rows);
        let said: Vec<(String, String)> = rows.iter().map(PersonRow::words).collect();
        assert_eq!(
            said,
            [
                ("Jane".to_owned(), "Organiser".to_owned()),
                ("Anna".to_owned(), "Maybe".to_owned()),
                ("Bo (you)".to_owned(), "Optional · Not answered yet".to_owned())
            ]
        );
        let unnamed = PersonRow { name: String::new(), email: "x@example.com".into(), answer: Some(Answer::NotGoing), optional: false, organiser: false, you: false };
        assert_eq!(unnamed.words(), ("x@example.com".to_owned(), "Not going".to_owned()));
    }

    #[test]
    fn what_waits_is_said_once_each() {
        assert_eq!(held_words(&["the time", "the place", "the time"], true), "Not sent yet: the time and the place");
        assert_eq!(held_words(&["the title"], false), "Not saved yet: the title");
        assert_eq!(held_words(&["the title", "the place", "the notes"], false), "Not saved yet: the title, the place and the notes");
        assert_eq!(held_button(true), "Send Now");
        assert_eq!(held_button(false), "Save Now");
    }

    /// The held line names who is told before anything goes (the flow's review A, B: "John Smith is told when you
    /// leave this event"), by the change: everyone for new words or times, the added and the removed for people alone,
    /// no one for reminders.
    #[test]
    fn the_held_line_names_who_is_told_and_when() {
        let list = |all: &[&str]| all.iter().map(|one| (*one).to_owned()).collect::<Vec<_>>();
        let (before, after) = (list(&["anna@x.org", "bo@x.org"]), list(&["anna@x.org", "cy@x.org"]));
        assert_eq!(held_told(&["the time"], &before, None), before);
        assert_eq!(held_told(&[PEOPLE_CHANGED], &before, Some(&after)), list(&["cy@x.org", "bo@x.org"]), "only the added and the removed");
        assert_eq!(held_told(&["the place", PEOPLE_CHANGED], &before, Some(&after)), list(&["anna@x.org", "cy@x.org", "bo@x.org"]));
        assert!(held_told(&[REMINDERS_CHANGED], &before, None).is_empty(), "a reminder is the person's own");
        assert_eq!(held_under(&list(&["John Smith"]), false, true), "John Smith is told when you leave this event");
        assert_eq!(held_under(&list(&["Jane Doe", "John Smith"]), true, false), "Jane Doe and John Smith are told, with a Proton Meet link added, when the card closes");
        assert_eq!(held_under(&[], false, true), "Saved when you leave this event");
        assert_eq!(people_named(&list(&["A", "B", "C"])).as_deref(), Some("A, B and C"));
        assert_eq!(people_named(&list(&["A", "B", "C", "D"])).as_deref(), Some("A and 3 others"));
        assert_eq!(people_named(&[]), None);
    }

    /// The delete button follows the event: at once for a one-off and a meeting (whose cancellations wait for Undo),
    /// asking which occurrences only for a series with no one invited, Remove from Calendar for an invitation, none for
    /// one that cannot be changed.
    #[test]
    fn the_delete_button_follows_the_event() {
        let act = |can, removable, repeats, invites| delete_button(can, removable, repeats, invites).map(|button| (button.act, button.words));
        assert_eq!(act(true, false, false, false), Some((Deleting::Delete, "Delete")));
        assert_eq!(act(true, false, true, false), Some((Deleting::DeleteAsking, "Delete…")));
        assert_eq!(act(true, false, false, true), Some((Deleting::Delete, "Delete")), "a meeting's cancellations wait for Undo");
        assert_eq!(act(true, false, true, true), Some((Deleting::Delete, "Delete")), "Proton deletes a series with people whole");
        assert_eq!(act(false, true, false, false), Some((Deleting::Remove, "Remove from Calendar")));
        assert_eq!(act(false, false, false, false), None);
        let cancelled = delete_button_of(false, true, true, true, true).map(|button| (button.act, button.words));
        assert_eq!(cancelled, Some((Deleting::RemoveCancelled, "Remove from Calendar")), "at once, no question");
        assert_eq!(delete_button(true, false, false, false).map(|button| button.command), Some("delete-event"));
    }

    #[test]
    fn the_groups_go_in_one_order() {
        let at = |group| ORDER.iter().position(|each| *each == group).expect("in the order");
        assert!(at(Group::Title) < at(Group::When) && at(Group::When) < at(Group::Repeat));
        assert!(at(Group::Calendar) < at(Group::People) && at(Group::People) < at(Group::Reminders));
        assert_eq!(ORDER.last(), Some(&Group::Notes));
    }
}

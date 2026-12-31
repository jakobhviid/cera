//! The Calendar window's changes to events, their rules and their words (DESIGN.md, "Making and changing events",
//! "Telling people, with Undo"): who may change an event or take it off their calendar and why not, which changes the
//! card and the pane keep until they leave the event, what a change made, refused or undone says, and what Undo keeps
//! (the last [`UNDO_KEPT`] changes, each for [`crate::actions::UNDO_FOR`], as Mail's; the orchestrator, 2026-12-30).
//! GNOME's window (`linux/cera/src/calendar/edit.rs`) and the Mac's (`remote::calendar_edit`) say the same.

use std::collections::VecDeque;
use std::fmt::Display;
use std::time::Instant;

use cera_calendar::recurrence::When;
use jiff::civil::Time;
use jiff::tz::TimeZone;

use crate::calendar::{CalendarInfo, CalendarKind, EventFields, EventOccurrence, HeldTimes, Shown, Target, Undo};

/// How many changes Undo keeps, as Mail's (`triage::KEPT`).
pub const UNDO_KEPT: usize = crate::triage::KEPT;

/// Said where Undo has nothing to take back.
pub const NOTHING_TO_UNDO: &str = "Nothing to undo";
/// Said where Undo comes while the change it would take back is on its way to Proton.
pub const ON_ITS_WAY: &str = "On its way already: undo it again in a moment";
/// Said where no calendar shown takes a new event.
pub const NO_CALENDAR: &str = "No calendar shown can take new events";
/// Said where Paste has nothing copied.
pub const COPY_FIRST: &str = "Copy an event first";

/// Whether the person may change the event `occurrence` of `calendar`, else why not, in the words a tooltip or a toast
/// says.
pub fn editable(calendar: &CalendarInfo, occurrence: &EventOccurrence) -> Result<(), &'static str> {
    if occurrence.invited.is_some() {
        return Err("Only the organiser can change this event");
    }
    if !calendar.writable {
        return Err(match calendar.kind {
            CalendarKind::Subscribed => "A subscribed calendar is read-only",
            CalendarKind::Holidays => "A holiday calendar is read-only",
            _ => "This calendar is shared with you to see only",
        });
    }
    Ok(())
}

/// Whether the person may take `occurrence` off their calendar: an invitation they did not organise, in a calendar they
/// can write to (the web calendar lets an invitee delete their own copy), else why not.
pub fn removable(calendar: &CalendarInfo, occurrence: &EventOccurrence) -> Result<(), &'static str> {
    if occurrence.invited.is_none() {
        return Err("You organise this event");
    }
    if !calendar.writable {
        return Err("This calendar is shared with you to see only");
    }
    Ok(())
}

/// Whether `occurrence` is the person's own copy of an invitation still standing, in a calendar they can write to: its
/// calendar and reminders are theirs to change (DESIGN.md, "An invitation is yours"), the rest the organiser's.
pub fn owns_copy(calendar: &CalendarInfo, occurrence: &EventOccurrence) -> bool {
    occurrence.invited.is_some() && !occurrence.cancelled && calendar.writable
}

/// The event `occurrence` shows, as the core's changes name it: one that repeats (or one of a series' changed
/// occurrences) by the occurrence too.
pub fn target(occurrence: &EventOccurrence) -> Target {
    Target {
        calendar_id: occurrence.calendar_id.clone(),
        event_id: occurrence.event_id.clone(),
        moment: (occurrence.recurring || occurrence.changed_occurrence).then_some(occurrence.occurrence.moment),
    }
}

/// Whether the card and the pane keep a change of `occurrence` until they leave it, to send as one: one that repeats or
/// has invitees, whose change asks which events or tells people (DESIGN.md, "The event's card").
pub fn holds_changes(occurrence: &EventOccurrence) -> bool {
    occurrence.recurring || occurrence.changed_occurrence || !occurrence.attendees.is_empty()
}

/// A series with no one invited: the pane asks first which of its events its changes are for ([`SCOPES`]).
pub fn asks_scope(occurrence: &EventOccurrence) -> bool {
    (occurrence.recurring || occurrence.changed_occurrence) && occurrence.attendees.is_empty()
}

/// The pane's first control for a series with no one invited (decided 2026-12-30): which of its events the changes are
/// for, This Event first, as the occurrence shown is what was opened; and what a screen reader calls it.
pub const SCOPES: [(&str, &str); 2] = [("this", "This Event"), ("all", "All Events")];
pub const SCOPES_SAID: &str = "Changes apply to";

/// An event's title in quotes, as a toast names it.
pub fn quoted(title: &str) -> String {
    format!("“{title}”")
}

/// When an occurrence is, as a toast says it: "Friday 5 February, 14:15", or "Friday 5 February" for all day, in `zone`
/// and the person's `clock`.
pub fn day_and_time(when: &When, zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> String {
    match when {
        When::AllDay { first, .. } => first.strftime("%A %-d %B").to_string(),
        When::Timed { start, .. } => {
            let here = start.with_time_zone(zone.clone());
            format!("{}, {}", here.strftime("%A %-d %B"), clock(here.time()))
        }
    }
}

/// "Added “Lunch”, Friday 5 February, 14:15".
pub fn made_said(title: &str, when: &When, zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> String {
    format!("Added {}, {}", quoted(title), day_and_time(when, zone, clock))
}

/// "Moved “Lunch”, Friday 5 February, 14:15", or "Copied …" for a copy.
pub fn moved_said(copy: bool, title: &str, when: &When, zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> String {
    format!("{} {}, {}", if copy { "Copied" } else { "Moved" }, quoted(title), day_and_time(when, zone, clock))
}

/// "Copied “Lunch”": an event put aside for Paste.
pub fn copied_said(title: &str) -> String {
    format!("Copied {}", quoted(title))
}

/// "Pasted “Lunch”, Friday 5 February, 14:15".
pub fn pasted_said(title: &str, when: &When, zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> String {
    format!("Pasted {}, {}", quoted(title), day_and_time(when, zone, clock))
}

/// Where Paste puts an event copied with the times `times`: at the empty time chosen (`slot`, its length kept) where it
/// is in `period`, in Month on the day chosen at its own time of day; else at its own time on the day shown (Day), or on
/// its own day where the period shows it, else on the period's day.
pub fn paste_when(times: &When, slot: Option<cera_calendar::layout::Minutes>, period: &cera_calendar::view::Period, zone: &TimeZone) -> Option<When> {
    use cera_calendar::editing;
    use cera_calendar::view::View;
    let first = crate::calendar::found::first_day(times, zone);
    let moved = match slot.filter(|start| period.contains(editing::civil(*start).date())) {
        Some(start) if period.view == View::Month => editing::by_days(times, (editing::civil(start).date() - first).get_days().into(), zone),
        Some(start) => editing::starting_at(times, start, zone),
        None => {
            let day = if period.view == View::Day || !period.contains(first) { period.anchor } else { first };
            editing::by_days(times, (day - first).get_days().into(), zone)
        }
    };
    moved.ok()
}

/// How long the move keys (⌃⌥ or Alt+Shift with the arrows) may rest before their moves go to Proton as one change.
pub const NUDGE_REST: std::time::Duration = std::time::Duration::from_millis(700);

/// What a move key's command moves the event by: (days, minutes).
pub fn nudge_of(command: &str) -> Option<(i64, i64)> {
    match command {
        "event-earlier" => Some((0, -15)),
        "event-later" => Some((0, 15)),
        "event-day-earlier" => Some((-1, 0)),
        "event-day-later" => Some((1, 0)),
        _ => None,
    }
}

/// Where a move key puts an event at `when`: 15 minutes or a day on, its length kept.
pub fn nudged(when: &When, (days, minutes): (i64, i64), zone: &TimeZone) -> Option<When> {
    use cera_calendar::editing;
    if days != 0 { editing::by_days(when, days, zone).ok() } else { editing::by_minutes(when, minutes, zone).ok() }
}

/// "Changed “Lunch”": what the card's changes say as it leaves the event.
pub fn changed_said(title: &str) -> String {
    format!("Changed {}", quoted(title))
}

/// What a field of the card changed says, and how the held line names it (`cera_calendar::pane::held_words`): the
/// title ("Renamed to “Lunch”"), the time ("Moved “Lunch”"), the place and the notes.
pub fn renamed_said(now: &str) -> String {
    format!("Renamed to {}", quoted(now))
}

pub fn retimed_said(title: &str) -> String {
    format!("Moved {}", quoted(title))
}

pub fn place_said(title: &str) -> String {
    format!("Changed the place of {}", quoted(title))
}

pub fn notes_said(title: &str) -> String {
    format!("Changed the notes of {}", quoted(title))
}

/// What the held line names for each field (`cera_calendar::pane::held_words`).
pub const TITLE_CHANGED: &str = "the title";
pub const TIME_CHANGED: &str = "the time";
pub const PLACE_CHANGED: &str = "the place";
pub const NOTES_CHANGED: &str = "the notes";

/// "Deleted “Lunch”".
pub fn deleted_said(title: &str) -> String {
    format!("Deleted {}", quoted(title))
}

/// "Removed “Lunch” from your calendar": an invitation taken off.
pub fn removed_said(title: &str) -> String {
    format!("Removed {} from your calendar", quoted(title))
}

/// "Duplicated “Lunch”".
pub fn duplicated_said(title: &str) -> String {
    format!("Duplicated {}", quoted(title))
}

/// "Moved “Lunch” to Work": an event moved to another calendar.
pub fn moved_to_said(title: &str, calendar: &str) -> String {
    format!("Moved {} to {calendar}", quoted(title))
}

/// "Changed your reminders for “Lunch”": an invitation's own reminders.
pub fn reminders_said(title: &str) -> String {
    format!("Changed your reminders for {}", quoted(title))
}

/// "“Lunch” is as it was: the change was let go": what the card kept, discarded.
pub fn let_go(title: &str) -> String {
    format!("{} is as it was: the change was let go", quoted(title))
}

/// What a change made says where nothing could put it back.
pub fn cannot_be_undone(said: &str) -> String {
    format!("{said}. This change cannot be undone")
}

/// "Undid Move", Undo's word once it is done.
pub fn undid(what: &str) -> String {
    format!("Undid {what}")
}

/// What Undo says where Proton did not take it.
pub fn undo_refused(problem: &impl Display) -> String {
    format!("Proton did not take the undo: {problem}")
}

/// What a change says where the event could not be read first.
pub fn read_failed(problem: &impl Display) -> String {
    format!("The event could not be read: {problem}")
}

/// What a toast says when Proton refuses a change (`what`, "Move") to the event `named` (its title in quotes): the
/// change is undone in the store, so the event is back as Proton keeps it, or a new one is not made.
pub fn refusal_words(what: &str, named: &str, problem: &impl Display) -> String {
    match what {
        "New Event" | "Copy" | "Paste" => format!("{named} was not made: Proton refused it ({problem})"),
        "Delete" | "Remove from Calendar" => format!("{named} is back: Proton did not take its removal ({problem})"),
        _ => format!("{named} is back as it was: Proton did not take the change ({problem})"),
    }
}

/// The refusal's button, which makes the change once more.
pub const TRY_AGAIN: &str = "Try Again";

/// The people a new event's sentence can invite, from the account's contacts as the composer completes them
/// (`OpenAccount::recipient_suggestions`): each named person's address, `(name, address)`, never a group or an address
/// alone.
pub fn contacts_of(suggestions: Vec<crate::recipients::Suggestion>) -> Vec<(String, String)> {
    suggestions
        .into_iter()
        .filter_map(|suggestion| match suggestion.kind {
            crate::recipients::SuggestionKind::Person { email, .. } if !suggestion.name.contains('@') && suggestion.name != email => Some((suggestion.name, email)),
            _ => None,
        })
        .collect()
}

/// What putting back `undo` shows while it waits, who it tells (each by `name_of` their address), and the event it
/// names (its calendar, and its ID where it has one).
pub fn undo_told(undo: &Undo, name_of: impl Fn(&str) -> String) -> (Shown, Vec<String>, (String, String)) {
    let named = |fields: &EventFields| {
        fields
            .attendees
            .iter()
            .map(|invitee| {
                let name = name_of(&invitee.email);
                if name.trim().is_empty() { invitee.email.clone() } else { name }
            })
            .collect::<Vec<_>>()
    };
    match undo {
        Undo::Rewrite { calendar_id, event_id, fields } => {
            let times = if fields.repeat.is_some() { HeldTimes::Kept } else { HeldTimes::Own };
            (Shown::Changed { calendar_id: calendar_id.clone(), event_id: event_id.clone(), fields: fields.clone(), times }, named(fields), (calendar_id.clone(), event_id.clone()))
        }
        Undo::Remake { calendar_id, fields } => (Shown::Made { calendar_id: calendar_id.clone(), fields: fields.clone() }, named(fields), (calendar_id.clone(), String::new())),
        Undo::Restore { calendar_id, edit, .. } => (Shown::Nothing, edit.as_ref().map(&named).unwrap_or_default(), (calendar_id.clone(), String::new())),
        Undo::Delete { calendar_id, event_id } | Undo::MoveBack { calendar_id, event_id, .. } | Undo::OwnReminders { calendar_id, event_id, .. } => {
            (Shown::Nothing, Vec::new(), (calendar_id.clone(), event_id.clone()))
        }
        Undo::Rejoin { calendar_id, .. } => (Shown::Nothing, Vec::new(), (calendar_id.clone(), String::new())),
    }
}

/// The Calendar's one Undo: its last [`UNDO_KEPT`] changes, each offered for [`crate::actions::UNDO_FOR`] after it was
/// made, the last first. `T` is what the window keeps of each (its account, its name, how it is put back).
pub struct UndoStack<T> {
    entries: VecDeque<(T, Instant)>,
}

impl<T> Default for UndoStack<T> {
    fn default() -> Self {
        Self { entries: VecDeque::new() }
    }
}

impl<T> UndoStack<T> {
    pub fn push(&mut self, entry: T) {
        self.push_at(entry, Instant::now());
    }

    pub fn push_at(&mut self, entry: T, made: Instant) {
        self.entries.push_back((entry, made));
        while self.entries.len() > UNDO_KEPT {
            self.entries.pop_front();
        }
    }

    /// Drops the changes too old to offer.
    fn expire(&mut self, now: Instant) {
        self.entries.retain(|(_, made)| !crate::actions::undo_expired(now.saturating_duration_since(*made)));
    }

    /// The last change that can still be taken back, out of the stack.
    pub fn pop(&mut self) -> Option<T> {
        self.pop_at(Instant::now())
    }

    pub fn pop_at(&mut self, now: Instant) -> Option<T> {
        self.expire(now);
        self.entries.pop_back().map(|(entry, _)| entry)
    }

    /// Puts back what [`Self::pop`] took, as it was made (a change still on its way, to undo again in a moment).
    pub fn put_back(&mut self, entry: T) {
        self.push(entry);
    }

    /// The last change that can still be taken back.
    pub fn last(&mut self) -> Option<&T> {
        self.expire(Instant::now());
        self.entries.back().map(|(entry, _)| entry)
    }

    /// Keeps only what `keep` says.
    pub fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        self.entries.retain(|(entry, _)| keep(entry));
    }

    /// The change `which` finds, to change in place (a held change once sent), or none.
    pub fn find_mut(&mut self, which: impl Fn(&T) -> bool) -> Option<&mut T> {
        self.entries.iter_mut().find(|(entry, _)| which(entry)).map(|(entry, _)| entry)
    }

    /// Takes out the change `which` finds.
    pub fn remove(&mut self, which: impl Fn(&T) -> bool) -> Option<T> {
        let at = self.entries.iter().position(|(entry, _)| which(entry))?;
        self.entries.remove(at).map(|(entry, _)| entry)
    }

    /// Whether any change is still kept for Undo.
    pub fn holds_any(&mut self) -> bool {
        self.expire(Instant::now());
        !self.entries.is_empty()
    }

    /// How many changes are kept, expired or not.
    pub fn kept(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::calendar::Invited;
    use cera_calendar::recurrence::{Moment, Occurrence};

    fn calendar(kind: CalendarKind, writable: bool) -> CalendarInfo {
        CalendarInfo {
            id: "c".into(),
            name: "Work".into(),
            color: "#273EB2".into(),
            kind,
            email: String::new(),
            owner: String::new(),
            shown_at_proton: true,
            member_id: String::new(),
            description: String::new(),
            writable,
            disabled: false,
        }
    }

    fn occurrence(invited: bool) -> EventOccurrence {
        let start = jiff::civil::date(2027, 2, 5).at(14, 15, 0, 0).to_zoned(TimeZone::UTC).expect("a time");
        let end = start.checked_add(jiff::SignedDuration::from_hours(1)).expect("an end");
        EventOccurrence {
            calendar_id: "c".into(),
            event_id: "e".into(),
            summary: "Lunch".into(),
            location: None,
            description: None,
            recurring: false,
            changed_occurrence: false,
            cancelled: false,
            occurrence: Occurrence { moment: Moment::At(start.timestamp()), when: When::Timed { start, end } },
            organizer: None,
            attendees: Vec::new(),
            invited: invited.then_some(Invited { answer: None }),
            link: None,
            conference: false,
            waiting: false,
            sending: false,
            created: 0,
            refused: None,
            booked: None,
        }
    }

    /// Who may change an event and who may only take it off their calendar, in the words a toast says.
    #[test]
    fn who_may_change_an_event_and_why_not() {
        let own = calendar(CalendarKind::Mine, true);
        assert_eq!(editable(&own, &occurrence(false)), Ok(()));
        assert_eq!(editable(&own, &occurrence(true)), Err("Only the organiser can change this event"));
        assert_eq!(editable(&calendar(CalendarKind::Subscribed, false), &occurrence(false)), Err("A subscribed calendar is read-only"));
        assert_eq!(editable(&calendar(CalendarKind::Holidays, false), &occurrence(false)), Err("A holiday calendar is read-only"));
        assert_eq!(removable(&own, &occurrence(true)), Ok(()));
        assert_eq!(removable(&own, &occurrence(false)), Err("You organise this event"));
        assert!(owns_copy(&own, &occurrence(true)) && !owns_copy(&own, &occurrence(false)));
    }

    /// The toasts name the event and when it is, in the person's clock.
    #[test]
    fn a_change_says_the_event_and_when() {
        let when = occurrence(false).occurrence.when;
        let clock = |time: Time| time.strftime("%H:%M").to_string();
        assert_eq!(made_said("Lunch", &when, &TimeZone::UTC, &clock), "Added “Lunch”, Friday 5 February, 14:15");
        assert_eq!(moved_said(true, "Lunch", &when, &TimeZone::UTC, &clock), "Copied “Lunch”, Friday 5 February, 14:15");
        assert_eq!(refusal_words("Move", "“Lunch”", &"busy"), "“Lunch” is back as it was: Proton did not take the change (busy)");
        assert_eq!(refusal_words("Delete", "“Lunch”", &"busy"), "“Lunch” is back: Proton did not take its removal (busy)");
        assert_eq!(refusal_words("New Event", "“Lunch”", &"busy"), "“Lunch” was not made: Proton refused it (busy)");
    }

    /// Undo keeps thirty changes, each for ten minutes, the last first.
    #[test]
    fn undo_keeps_thirty_for_ten_minutes() {
        let mut stack = UndoStack::default();
        let start = Instant::now();
        for at in 0..40 {
            stack.push_at(at, start);
        }
        assert_eq!(stack.kept(), UNDO_KEPT);
        assert_eq!(stack.pop_at(start), Some(39));
        assert_eq!(stack.pop_at(start + crate::actions::UNDO_FOR + std::time::Duration::from_secs(1)), None, "too old");
    }
}

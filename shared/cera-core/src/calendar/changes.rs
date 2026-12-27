//! A window's changes to events, each with what puts it back (DESIGN.md, "Making and changing events": each change
//! goes through the core at once and is undone with Ctrl+Z and the toast's Undo), and the question a change asks
//! first: which occurrences of a repeating event, and whether to mail those invited ("both questions in one alert").
//!
//! The window names an event as a view shows it ([`Target`]), reads what it says ([`OpenAccount::read_target`]),
//! and gives back the fields as the person changed them; the core makes the change and answers with the [`Undo`]
//! that puts it back, where one can: a change to following occurrences, or a series deleted from one of them on,
//! has none, as its single edits are gone with it.

use cera_calendar::recurrence::Moment;

use super::edit::{EventFields, Occurrences, When};
use crate::core::OpenAccount;
use crate::mail::MailError;

/// An event as a view shows it: its calendar, its ID, and for one that repeats (or one of a series' changed
/// occurrences) the moment of the occurrence shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub calendar_id: String,
    pub event_id: String,
    pub moment: Option<Moment>,
}

/// What puts a change back.
#[derive(Clone, Debug, PartialEq)]
pub enum Undo {
    /// Delete the event the change made.
    Delete { calendar_id: String, event_id: String },
    /// Write the event back as it was.
    Rewrite { calendar_id: String, event_id: String, fields: EventFields },
    /// Make the deleted event again (under a new ID).
    Remake { calendar_id: String, fields: EventFields },
    /// Put back an occurrence deleted alone, and the single edit it had.
    Restore { calendar_id: String, uid: String, moment: Moment, edit: Option<EventFields> },
    /// Move the event back to the calendar it came from.
    MoveBack { calendar_id: String, event_id: String, to: String },
}

impl Undo {
    /// How many it mails: undoing a change to an event with invitees sends them the change again, which the window
    /// asks about first.
    pub fn invitees(&self) -> usize {
        match self {
            Undo::Rewrite { fields, .. } | Undo::Remake { fields, .. } => fields.attendees.len(),
            Undo::Restore { edit, .. } => edit.as_ref().map_or(0, |edit| edit.attendees.len()),
            Undo::Delete { .. } | Undo::MoveBack { .. } => 0,
        }
    }
}

/// A change made: the event that now says it, and what puts it back.
#[derive(Clone, Debug, PartialEq)]
pub struct Done {
    pub calendar_id: String,
    pub event_id: String,
    pub undo: Option<Undo>,
}

impl OpenAccount {
    /// What the event a view shows says, for a window to change: an occurrence's own times for one that repeats.
    pub async fn read_target(&self, target: &Target) -> Result<EventFields, MailError> {
        match target.moment {
            Some(moment) => self.occurrence(&target.calendar_id, &target.event_id, moment).await,
            None => self.event(&target.calendar_id, &target.event_id).await,
        }
    }

    /// What a change to the event `target` names asks first ([`question`]): whether it repeats and the occurrence is
    /// its first, and how many are invited. `new_rule` says the change gives it another rule. Read from the store.
    pub async fn asking(&self, target: &Target, doing: Doing, new_rule: bool) -> Result<(Asking, EventFields), MailError> {
        let fields = self.read_target(target).await?;
        let first = match target.moment {
            Some(moment) => self.occurrence_named(&target.calendar_id, &target.event_id, moment).await?.3,
            None => false,
        };
        let asking = Asking { doing, repeats: target.moment.is_some(), first, new_rule, invitees: fields.attendees.len() };
        Ok((asking, fields))
    }

    /// Makes an event in `calendar_id`; undone by deleting it.
    pub async fn make(&self, calendar_id: &str, fields: &EventFields) -> Result<Done, MailError> {
        let event_id = self.create_event(calendar_id, fields).await?;
        let undo = Undo::Delete { calendar_id: calendar_id.to_owned(), event_id: event_id.clone() };
        Ok(Done { calendar_id: calendar_id.to_owned(), event_id, undo: Some(undo) })
    }

    /// Changes the event `target` names to say `fields`: for one that repeats, the occurrences `which` says, as the
    /// web calendar changes them. Undone by writing back what it said, or deleting the single edit the change made.
    pub async fn change(&self, target: &Target, which: Occurrences, fields: &EventFields) -> Result<Done, MailError> {
        let Target { calendar_id, event_id, moment } = target;
        let Some(moment) = *moment else {
            let before = self.event(calendar_id, event_id).await?;
            self.update_event(calendar_id, event_id, fields).await?;
            let undo = Undo::Rewrite { calendar_id: calendar_id.clone(), event_id: event_id.clone(), fields: before };
            return Ok(Done { calendar_id: calendar_id.clone(), event_id: event_id.clone(), undo: Some(undo) });
        };
        let (_, _, single_edit, _) = self.occurrence_named(calendar_id, event_id, moment).await?;
        if which == Occurrences::All && !single_edit {
            let shown = self.occurrence(calendar_id, event_id, moment).await?;
            if !shown.attendees.is_empty() {
                // Proton changes a series with attendees as a whole, mailing them: the series' own fields, its start
                // moved as far as the occurrence's was.
                let series = self.event(calendar_id, event_id).await?;
                let whole = EventFields { when: shifted(&series.when, &shown.when, &fields.when).map_err(crate::mail::sdk)?, ..fields.clone() };
                self.update_event(calendar_id, event_id, &whole).await?;
                let undo = Undo::Rewrite { calendar_id: calendar_id.clone(), event_id: event_id.clone(), fields: series };
                return Ok(Done { calendar_id: calendar_id.clone(), event_id: event_id.clone(), undo: Some(undo) });
            }
        }
        let before = match (which, single_edit) {
            (Occurrences::This, true) => Some(self.occurrence(calendar_id, event_id, moment).await?),
            (Occurrences::All, false) => Some(self.event(calendar_id, event_id).await?),
            _ => None,
        };
        let now = self.update_occurrences(calendar_id, event_id, moment, which, fields).await?;
        let undo = match (which, single_edit, before) {
            (Occurrences::This, false, _) => Some(Undo::Delete { calendar_id: calendar_id.clone(), event_id: now.clone() }),
            (Occurrences::This, true, Some(before)) | (Occurrences::All, false, Some(before)) => {
                Some(Undo::Rewrite { calendar_id: calendar_id.clone(), event_id: now.clone(), fields: before })
            }
            _ => None,
        };
        Ok(Done { calendar_id: calendar_id.clone(), event_id: now, undo })
    }

    /// Moves the event `target` names (every occurrence of one that repeats) to the calendar `to` of the same
    /// account; undone by moving it back.
    pub async fn move_to(&self, target: &Target, to: &str) -> Result<Done, MailError> {
        let moved = self.move_event(&target.calendar_id, &target.event_id, to).await?;
        let undo = Undo::MoveBack { calendar_id: to.to_owned(), event_id: moved.clone(), to: target.calendar_id.clone() };
        Ok(Done { calendar_id: to.to_owned(), event_id: moved, undo: Some(undo) })
    }

    /// Deletes the event `target` names: for one that repeats, the occurrences `which` says. Undone by making it
    /// again (one with no invitees), or putting the occurrence back; a series deleted from an occurrence on, or whole,
    /// is not put back.
    pub async fn remove(&self, target: &Target, which: Occurrences) -> Result<Done, MailError> {
        let Target { calendar_id, event_id, moment } = target;
        let done = |undo| Done { calendar_id: calendar_id.clone(), event_id: event_id.clone(), undo };
        let Some(moment) = *moment else {
            let before = self.event(calendar_id, event_id).await?;
            self.delete_event(calendar_id, event_id).await?;
            let undo = before.attendees.is_empty().then(|| Undo::Remake { calendar_id: calendar_id.clone(), fields: before });
            return Ok(done(undo));
        };
        if which != Occurrences::This {
            let shown = self.occurrence(calendar_id, event_id, moment).await?;
            if shown.attendees.is_empty() {
                self.delete_occurrences(calendar_id, event_id, moment, which).await?;
            } else {
                // A series with attendees goes whole, cancelled for them first.
                self.delete_event(calendar_id, event_id).await?;
            }
            return Ok(done(None));
        }
        let (uid, own, single_edit, _) = self.occurrence_named(calendar_id, event_id, moment).await?;
        let edit = if single_edit { Some(self.occurrence(calendar_id, event_id, moment).await?) } else { None };
        self.delete_occurrences(calendar_id, event_id, moment, which).await?;
        Ok(done(Some(Undo::Restore { calendar_id: calendar_id.clone(), uid, moment: own, edit })))
    }

    /// Puts a change back as `undo` says.
    pub async fn undo(&self, undo: &Undo) -> Result<(), MailError> {
        match undo {
            Undo::Delete { calendar_id, event_id } => self.delete_event(calendar_id, event_id).await,
            Undo::Rewrite { calendar_id, event_id, fields } => self.update_event(calendar_id, event_id, fields).await,
            Undo::Remake { calendar_id, fields } => self.create_event(calendar_id, fields).await.map(drop),
            Undo::Restore { calendar_id, uid, moment, edit } => self.restore_occurrence(calendar_id, uid, *moment, edit.as_ref()).await,
            Undo::MoveBack { calendar_id, event_id, to } => self.move_event(calendar_id, event_id, to).await.map(drop),
        }
    }
}

/// A series' own times `series`, moved as far as one of its occurrences was moved from `was` to `now`, as the web
/// calendar's `updateAllRecurrence` moves them: its first day by as many days, at the occurrence's new time of day,
/// as long as the occurrence now is.
fn shifted(series: &When, was: &When, now: &When) -> Result<When, jiff::Error> {
    let day_of = |when: &When| match when {
        When::AllDay { first, .. } => *first,
        When::Timed { start, .. } => start.date(),
    };
    let moved = day_of(series).checked_add(day_of(now) - day_of(was))?;
    match now {
        When::AllDay { first, last } => Ok(When::AllDay { first: moved, last: moved.checked_add(*last - *first)? }),
        When::Timed { start, end } => {
            let new_start = moved.to_datetime(start.time()).to_zoned(start.time_zone().clone())?;
            let length = end.timestamp().duration_since(start.timestamp());
            Ok(When::Timed { end: new_start.timestamp().checked_add(length)?.to_zoned(end.time_zone().clone()), start: new_start })
        }
    }
}

/// A copy of an event's `fields`, for a copy-drag, Duplicate or Paste: the same words, times and reminders, as a
/// single event (a copy of an occurrence does not repeat) with no one invited, so making it mails no one.
pub fn copied(fields: &EventFields) -> EventFields {
    EventFields { repeat: None, attendees: Vec::new(), ..fields.clone() }
}

/// What a change does, for its question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    Change,
    Delete,
}

/// What the event to change is, for its question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asking {
    pub doing: Doing,
    /// It repeats (or is one of a series' changed occurrences).
    pub repeats: bool,
    /// The occurrence is the series' first, where "All Future Events" is all of them.
    pub first: bool,
    /// The change gives it another rule, which only the series, or the series from here on, can take.
    pub new_rule: bool,
    /// How many are invited, the person organizing it: each is mailed the change.
    pub invitees: usize,
}

/// The question a change asks before it is made (DESIGN.md, "Repeating events", "Invitees told first"), both in one
/// alert, the occurrences offered as the web calendar offers them (WebClients, `getRecurringSaveType.ts`,
/// `getRecurringDeleteType.ts`: "All Future Events" not from the first, a new rule not for one occurrence): its heading, its words, and the answers besides Cancel, each with the occurrences it changes. None where
/// nothing needs asking (a one-off event with no invitees, which Undo puts back).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub heading: String,
    pub body: String,
    pub answers: Vec<(Occurrences, String)>,
}

fn invitees_words(count: usize) -> String {
    if count == 1 { "1 Invitee".to_owned() } else { format!("{count} Invitees") }
}

/// The question for `asking` an event titled `title`. A repeating event with invitees changes as a whole, as Proton
/// changes such a series (the core refuses one occurrence of it), so its one answer says so and that it mails.
pub fn question(asking: Asking, title: &str) -> Option<Question> {
    let named = if title.trim().is_empty() { "The event".to_owned() } else { format!("“{}”", title.trim()) };
    let Asking { doing, repeats, first, new_rule, invitees } = asking;
    match (repeats, invitees, doing) {
        (false, 0, _) => None,
        (false, count, Doing::Change) => Some(Question {
            heading: format!("Send Update to {}?", invitees_words(count)),
            body: format!("{named} changes for those invited, and each is sent the update by mail."),
            answers: vec![(Occurrences::All, "Send".to_owned())],
        }),
        (false, count, Doing::Delete) => Some(Question {
            heading: format!("Delete and Notify {}?", invitees_words(count)),
            body: format!("{named} is cancelled for those invited, and each is told by mail."),
            answers: vec![(Occurrences::All, "Delete and Notify".to_owned())],
        }),
        (true, 0, doing) => {
            let mut answers = Vec::new();
            if !new_rule || doing == Doing::Delete {
                answers.push((Occurrences::This, "Only This Event".to_owned()));
            }
            if !first {
                answers.push((Occurrences::ThisAndFollowing, "All Future Events".to_owned()));
            }
            answers.push((Occurrences::All, "All Events".to_owned()));
            let (heading, verb) = match doing {
                Doing::Change => ("Change a Repeating Event?", "change"),
                Doing::Delete => ("Delete a Repeating Event?", "delete"),
            };
            Some(Question { heading: heading.to_owned(), body: format!("{named} repeats. Which of its events do you want to {verb}?"), answers })
        }
        (true, count, Doing::Change) => Some(Question {
            heading: format!("Change All Events and Send Update to {}?", invitees_words(count)),
            body: format!("{named} repeats and has invitees, so Proton changes all its events together, and each invitee is sent the update by mail."),
            answers: vec![(Occurrences::All, "Change All and Send".to_owned())],
        }),
        (true, count, Doing::Delete) => Some(Question {
            heading: format!("Delete All Events and Notify {}?", invitees_words(count)),
            body: format!("{named} repeats and has invitees, so Proton deletes all its events together, and each invitee is told by mail."),
            answers: vec![(Occurrences::All, "Delete All and Notify".to_owned())],
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asking(doing: Doing, repeats: bool, first: bool, invitees: usize) -> Asking {
        Asking { doing, repeats, first, new_rule: false, invitees }
    }

    fn answers(question: &Option<Question>) -> Vec<Occurrences> {
        question.as_ref().map(|question| question.answers.iter().map(|(which, _)| *which).collect()).unwrap_or_default()
    }

    #[test]
    fn a_change_asks_what_it_must_in_one_alert() {
        assert_eq!(question(asking(Doing::Change, false, false, 0), "Lunch"), None, "a one-off is undone, not asked");
        assert_eq!(question(asking(Doing::Delete, false, false, 0), "Lunch"), None);

        let told = question(asking(Doing::Change, false, false, 3), "Lunch").expect("asked");
        assert_eq!(told.heading, "Send Update to 3 Invitees?");
        assert_eq!(told.answers, [(Occurrences::All, "Send".to_owned())]);
        assert_eq!(question(asking(Doing::Delete, false, false, 1), "Lunch").expect("asked").heading, "Delete and Notify 1 Invitee?");

        let later = question(asking(Doing::Change, true, false, 0), "Standup");
        assert_eq!(answers(&later), [Occurrences::This, Occurrences::ThisAndFollowing, Occurrences::All]);
        assert!(later.as_ref().is_some_and(|question| question.body.starts_with("“Standup” repeats")));
        assert_eq!(answers(&question(asking(Doing::Delete, true, true, 0), "")), [Occurrences::This, Occurrences::All], "from the first, all future is all");
        let new_rule = Asking { new_rule: true, ..asking(Doing::Change, true, false, 0) };
        assert_eq!(answers(&question(new_rule, "Standup")), [Occurrences::ThisAndFollowing, Occurrences::All], "one occurrence takes no rule");

        let both = question(asking(Doing::Change, true, false, 2), "Standup").expect("asked");
        assert_eq!(both.heading, "Change All Events and Send Update to 2 Invitees?");
        assert_eq!(answers(&Some(both)), [Occurrences::All], "a series with invitees changes as a whole");
    }

    #[test]
    fn a_copy_repeats_not_and_invites_no_one() {
        let fields = EventFields {
            title: "Standup".into(),
            location: "Room 4".into(),
            description: String::new(),
            when: When::AllDay { first: jiff::civil::date(2027, 2, 1), last: jiff::civil::date(2027, 2, 1) },
            repeat: Some("FREQ=WEEKLY".into()),
            reminders: None,
            attendees: vec![super::super::Invitee::new("anna@example.org")],
        };
        let copy = copied(&fields);
        assert_eq!((copy.repeat, copy.attendees.len(), copy.title.as_str()), (None, 0, "Standup"));
    }
}

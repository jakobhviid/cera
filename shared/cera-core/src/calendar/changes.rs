//! A window's changes to events, each with what puts it back (DESIGN.md, "Making and changing events": each change
//! goes through the core at once and is undone with Ctrl+Z and the toast's Undo), and the one question a change may
//! ask first: which occurrences of a repeating event ([`series_question`]). Who a change tells is said before it, never
//! asked: the change waits for Undo instead (`telling`).
//!
//! The window names an event as a view shows it ([`Target`]), reads what it says ([`OpenAccount::read_target`]),
//! and gives back the fields as the person changed them; the core makes the change and answers with the [`Undo`]
//! that puts it back, where one can: a change to following occurrences, or a series deleted from one of them on, is
//! joined back (the series' rule as it was, the new series deleted, the single edits from there made again); a
//! series with invitees deleted, or one deleted whole, has none.

use cera_calendar::recurrence::Moment;

use super::edit::{EventFields, Occurrences, Reminder, Split, When, same_address};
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
    /// Join a series split from one occurrence on back as it was: `made`, the series the change started there, is
    /// deleted (none for a deletion from there on), the series given its rule again and its single edits made again.
    Rejoin { calendar_id: String, split: Split, made: Option<String> },
    /// Give an invitation's copy the reminders it had (none: the calendar's).
    OwnReminders { calendar_id: String, event_id: String, reminders: Option<Vec<Reminder>> },
}

impl Undo {
    /// How many it mails: undoing a change to an event with invitees sends them the change again, which waits for Undo
    /// as the change did (`telling`).
    pub fn invitees(&self) -> usize {
        match self {
            Undo::Rewrite { fields, .. } | Undo::Remake { fields, .. } => fields.attendees.len(),
            Undo::Restore { edit, .. } => edit.as_ref().map_or(0, |edit| edit.attendees.len()),
            // Only a series with no one invited is split; one with invitees changes as a whole.
            // An invitation's own reminders are the person's alone.
            Undo::Delete { .. } | Undo::MoveBack { .. } | Undo::Rejoin { .. } | Undo::OwnReminders { .. } => 0,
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
    /// What the event a view shows says, for a window to show or copy: an occurrence's own times for one that repeats,
    /// with a change of it still waiting to tell its people laid over it (`telling`), as the views show it. Reading
    /// sends nothing: a card or pane open on the event reads it again as the change waits, and must leave its Undo be.
    pub async fn read_target(&self, target: &Target) -> Result<EventFields, MailError> {
        let mut fields = match target.moment {
            Some(moment) => self.occurrence(&target.calendar_id, &target.event_id, moment).await,
            None => self.event(&target.calendar_id, &target.event_id).await,
        }?;
        self.holds().fields_over(&target.calendar_id, &target.event_id, &mut fields);
        Ok(fields)
    }

    /// What a change to the event `target` names asks first ([`series_question`]): whether it repeats and the occurrence is
    /// its first, and how many are invited. `new_rule` says the change gives it another rule. Read from the store, once
    /// a change of the event still waiting to tell its people has gone (`telling`), so the new change is made on what
    /// Proton has.
    pub async fn asking(&self, target: &Target, doing: Doing, new_rule: bool) -> Result<(Asking, EventFields), MailError> {
        self.settle_held(&target.calendar_id, &target.event_id).await;
        let fields = self.read_target(target).await?;
        let first = match target.moment {
            Some(moment) => self.occurrence_named(&target.calendar_id, &target.event_id, moment).await?.3,
            None => false,
        };
        let asking = Asking { doing, repeats: target.moment.is_some(), first, new_rule, invitees: fields.attendees.len(), mailing: None };
        Ok((asking, fields))
    }

    /// Makes an event in `calendar_id`; undone by deleting it.
    pub async fn make(&self, calendar_id: &str, fields: &EventFields) -> Result<Done, MailError> {
        let event_id = self.create_event(calendar_id, fields).await?;
        let undo = Undo::Delete { calendar_id: calendar_id.to_owned(), event_id: event_id.clone() };
        Ok(Done { calendar_id: calendar_id.to_owned(), event_id, undo: Some(undo) })
    }

    /// Changes the event `target` names to say `fields`: for one that repeats, the occurrences `which` says, as the
    /// web calendar changes them. Undone by writing back what it said, deleting the single edit the change made, or
    /// joining back a series split from the occurrence on.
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
        let (now, split) = self.update_occurrences_split(calendar_id, event_id, moment, which, fields).await?;
        let undo = match (which, single_edit, before, split) {
            (Occurrences::ThisAndFollowing, _, _, Some(split)) => {
                Some(Undo::Rejoin { calendar_id: calendar_id.clone(), split, made: Some(now.clone()) })
            }
            (Occurrences::This, false, _, _) => Some(Undo::Delete { calendar_id: calendar_id.clone(), event_id: now.clone() }),
            (Occurrences::This, true, Some(before), _) | (Occurrences::All, false, Some(before), _) => {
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
    /// again (one with no invitees), putting the occurrence back, or giving a series ended at the occurrence its rule
    /// again; a series deleted whole, or one with invitees, is not put back.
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
                let split = self.delete_occurrences_split(calendar_id, event_id, moment, which).await?;
                let undo = split.filter(|_| which == Occurrences::ThisAndFollowing).map(|split| Undo::Rejoin { calendar_id: calendar_id.clone(), split, made: None });
                return Ok(done(undo));
            }
            // A series with attendees goes whole, cancelled for them first.
            self.delete_event(calendar_id, event_id).await?;
            return Ok(done(None));
        }
        let (uid, own, single_edit, _) = self.occurrence_named(calendar_id, event_id, moment).await?;
        let edit = if single_edit { Some(self.occurrence(calendar_id, event_id, moment).await?) } else { None };
        self.delete_occurrences(calendar_id, event_id, moment, which).await?;
        Ok(done(Some(Undo::Restore { calendar_id: calendar_id.clone(), uid, moment: own, edit })))
    }

    /// Takes the invitation `target` names off the person's calendar, the whole series where it repeats (an invitee
    /// cannot remove one occurrence from the organiser's series, as the web calendar offers them no choice): declined
    /// first where they had said yes or maybe, then deleted (`OpenAccount::remove_invitation`). Nothing to undo: the
    /// organiser may have been told.
    pub async fn remove_from_calendar(&self, target: &Target) -> Result<Done, MailError> {
        self.remove_invitation(&target.calendar_id, &target.event_id).await?;
        Ok(Done { calendar_id: target.calendar_id.clone(), event_id: target.event_id.clone(), undo: None })
    }

    /// Sets the person's own reminders on the invitation `target` names (none: the calendar's), every occurrence of
    /// one that repeats, as the web calendar sets an attendee's: undone by giving it the ones it had.
    pub async fn set_copy_reminders(&self, target: &Target, reminders: Option<Vec<Reminder>>) -> Result<Done, MailError> {
        let Target { calendar_id, event_id, .. } = target;
        let before = self.set_own_reminders(calendar_id, event_id, reminders).await?;
        let undo = Undo::OwnReminders { calendar_id: calendar_id.clone(), event_id: event_id.clone(), reminders: before };
        Ok(Done { calendar_id: calendar_id.clone(), event_id: event_id.clone(), undo: Some(undo) })
    }

    /// Takes the cancelled invitation `target` names off the person's calendar, no one told and nothing to undo
    /// (`remove_cancelled`).
    pub async fn remove_cancelled_copy(&self, target: &Target) -> Result<Done, MailError> {
        self.remove_cancelled(&target.calendar_id, &target.event_id).await?;
        Ok(Done { calendar_id: target.calendar_id.clone(), event_id: target.event_id.clone(), undo: None })
    }

    /// Puts a change back as `undo` says.
    pub async fn undo(&self, undo: &Undo) -> Result<(), MailError> {
        match undo {
            Undo::Delete { calendar_id, event_id } => self.delete_event(calendar_id, event_id).await,
            Undo::Rewrite { calendar_id, event_id, fields } => self.update_event(calendar_id, event_id, fields).await,
            Undo::Remake { calendar_id, fields } => self.create_event(calendar_id, fields).await.map(drop),
            Undo::Restore { calendar_id, uid, moment, edit } => self.restore_occurrence(calendar_id, uid, *moment, edit.as_ref()).await,
            Undo::MoveBack { calendar_id, event_id, to } => self.move_event(calendar_id, event_id, to).await.map(drop),
            Undo::Rejoin { calendar_id, split, made } => self.rejoin(calendar_id, split, made.as_deref()).await,
            Undo::OwnReminders { calendar_id, event_id, reminders } => self.set_own_reminders(calendar_id, event_id, reminders.clone()).await.map(drop),
        }
    }
}

/// A series' own times `series`, moved as far as one of its occurrences was moved from `was` to `now`, as the web
/// calendar's `updateAllRecurrence` moves them: its first day by as many days, at the occurrence's new time of day,
/// as long as the occurrence now is.
pub(super) fn shifted(series: &When, was: &When, now: &When) -> Result<When, jiff::Error> {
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
/// single event (a copy of an occurrence does not repeat) with no one invited, so making it mails no one, and no
/// conference, whose meeting is the first event's (the web calendar makes a duplicate a meeting of its own).
pub fn copied(fields: &EventFields) -> EventFields {
    EventFields { repeat: None, attendees: Vec::new(), conference: None, ..fields.clone() }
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
    /// What a change mails, once the window knows the change ([`mailing`]); none for a delete, or a change not
    /// looked at, which mails each of [`Self::invitees`] the update.
    pub mailing: Option<Mailing>,
}

/// What a change to an event with invitees mails, as the core sends it (`edit::invite`): the invitation to those
/// added, the update to those kept when what the invitation says changed, a cancellation to those taken off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mailing {
    pub invited: usize,
    pub updated: usize,
    pub cancelled: usize,
}

impl Mailing {
    pub fn total(&self) -> usize {
        self.invited + self.updated + self.cancelled
    }
}

/// What changing an event from `before` to `after` mails (DESIGN.md, "Invitees told first"): an attendee is the same
/// one by address as Proton reads it; the update goes only when the title, place, notes, times or rule changed, so
/// a change only to the reminders mails no one.
pub fn mailing(before: &EventFields, after: &EventFields) -> Mailing {
    let held = |list: &[super::Invitee], email: &str| list.iter().any(|invitee| same_address(&invitee.email, email));
    let kept = after.attendees.iter().filter(|invitee| held(&before.attendees, &invitee.email)).count();
    let invited = after.attendees.len() - kept;
    let cancelled = before.attendees.iter().filter(|invitee| !held(&after.attendees, &invitee.email)).count();
    let text = |text: &str| text.trim().to_owned();
    let says_otherwise = text(&before.title) != text(&after.title)
        || text(&before.location) != text(&after.location)
        || text(&before.description) != text(&after.description)
        || before.when != after.when
        || before.repeat != after.repeat
        || before.conference != after.conference;
    Mailing { invited, updated: if says_otherwise { kept } else { 0 }, cancelled }
}

/// Who a change from `before` to `after` mails, each by `name_of` their address (their name, else the address), as
/// [`mailing`] counts them: those newly invited, those still invited when what the invitation says changed, and those
/// taken off; for the toast that says the change (DESIGN.md, "Changes show at once").
pub fn told(before: &EventFields, after: &EventFields, name_of: impl Fn(&str) -> String) -> Vec<String> {
    let held = |list: &[super::Invitee], email: &str| list.iter().any(|invitee| same_address(&invitee.email, email));
    let updated = mailing(before, after).updated > 0;
    let named = |email: &str| {
        let name = name_of(email);
        if name.trim().is_empty() { email.to_owned() } else { name }
    };
    let mut names: Vec<String> = after
        .attendees
        .iter()
        .filter(|invitee| updated || !held(&before.attendees, &invitee.email))
        .map(|invitee| named(&invitee.email))
        .collect();
    names.extend(before.attendees.iter().filter(|invitee| !held(&after.attendees, &invitee.email)).map(|invitee| named(&invitee.email)));
    names
}

/// What a toast adds for those `told` (R11 of the flow's review B): "John Smith was told", "Jane Doe and John Smith
/// were told", "Jane Doe and 3 others were told"; "No one was told" where the event has people (`with_people`) and
/// none needed to hear of the change; nothing for an event with no one invited.
pub fn told_words(told: &[String], with_people: bool) -> Option<String> {
    match told {
        [] if with_people => Some("No one was told".to_owned()),
        [] => None,
        [one] => Some(format!("{one} was told")),
        [first, rest @ ..] if rest.len() > 2 => Some(format!("{first} and {} others were told", rest.len())),
        _ => Some(format!("{} were told", names_listed(told))),
    }
}

/// A toast's words `said` ("Moved “Lunch”, Friday 5 February, 14:15") with who was told after them, where any word
/// of that is due.
pub fn said_told(said: &str, told: Option<&str>) -> String {
    match told {
        Some(told) => format!("{said}. {told}"),
        None => said.to_owned(),
    }
}

/// Which occurrences of a repeating event a change is for, asked in a small popover on the event (DESIGN.md,
/// "Repeating events"; the flow's review A, step 5): its heading ("Move “Standup”"), and the choices the web calendar
/// offers (WebClients, `getRecurringSaveType.ts`, `getRecurringDeleteType.ts`: All Future Events not from the first, a
/// new rule not for one occurrence), the narrowest first, which Return takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeriesQuestion {
    pub heading: String,
    pub choices: Vec<(Occurrences, &'static str)>,
}

/// What a change to the event `asking` describes is for: all of it for an event that does not repeat, and for a series
/// with people (Proton changes and deletes such a series whole, mailing them, so there is nothing to choose); else
/// none, the person choosing ([`series_question`]).
pub fn occurrences_for(asking: Asking) -> Option<Occurrences> {
    let given_people = asking.mailing.is_some_and(|mailing| mailing.invited > 0);
    (!asking.repeats || asking.invitees > 0 || given_people).then_some(Occurrences::All)
}

/// The series' question for `asking` an event titled `title`, `verb` saying the change ("Move", "Change", "Delete"):
/// none where [`occurrences_for`] knows the answer.
pub fn series_question(asking: Asking, title: &str, verb: &str) -> Option<SeriesQuestion> {
    if occurrences_for(asking).is_some() {
        return None;
    }
    let mut choices = Vec::new();
    if !asking.new_rule || asking.doing == Doing::Delete {
        choices.push((Occurrences::This, "Only This Event"));
    }
    if !asking.first {
        choices.push((Occurrences::ThisAndFollowing, "All Future Events"));
    }
    choices.push((Occurrences::All, "All Events"));
    let named = if title.trim().is_empty() { "the event".to_owned() } else { format!("“{}”", title.trim()) };
    Some(SeriesQuestion { heading: format!("{verb} {named}"), choices })
}

/// A list of names in words: "Jane Doe", "Jane Doe and John Smith", "Jane Doe, John Smith and Bo".
fn names_listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Those `after` invites that `before` did not, by `name_of` their address, as the invitation names them.
pub fn newly_invited(before: &EventFields, after: &EventFields, name_of: impl Fn(&str) -> String) -> Vec<String> {
    after
        .attendees
        .iter()
        .filter(|invitee| !before.attendees.iter().any(|held| same_address(&held.email, &invitee.email)))
        .map(|invitee| {
            let name = name_of(&invitee.email);
            if name.trim().is_empty() { invitee.email.clone() } else { name }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asking(doing: Doing, repeats: bool, first: bool, invitees: usize) -> Asking {
        Asking { doing, repeats, first, new_rule: false, invitees, mailing: None }
    }

    fn answers(question: &Option<SeriesQuestion>) -> Vec<Occurrences> {
        question.as_ref().map(|question| question.choices.iter().map(|(which, _)| *which).collect()).unwrap_or_default()
    }

    /// The four alerts went (the flow's review A, question 1): only which occurrences of a series is asked, in the
    /// popover; a one-off, or a series with people (Proton changes it whole), asks nothing.
    #[test]
    fn only_a_series_without_people_asks_which_occurrences() {
        for one_off in [asking(Doing::Change, false, false, 0), asking(Doing::Delete, false, false, 0), asking(Doing::Change, false, false, 3), asking(Doing::Delete, false, false, 1)] {
            assert_eq!(series_question(one_off, "Lunch", "Change"), None);
            assert_eq!(occurrences_for(one_off), Some(Occurrences::All));
        }
        for with_people in [asking(Doing::Change, true, false, 2), asking(Doing::Delete, true, false, 2)] {
            assert_eq!(series_question(with_people, "Standup", "Change"), None, "Proton changes it whole");
            assert_eq!(occurrences_for(with_people), Some(Occurrences::All));
        }
        let given_people = Asking { mailing: Some(Mailing { invited: 1, ..Mailing::default() }), ..asking(Doing::Change, true, false, 0) };
        assert_eq!(occurrences_for(given_people), Some(Occurrences::All), "a series given its first people changes whole too");

        let later = series_question(asking(Doing::Change, true, false, 0), "Standup", "Move");
        assert_eq!(answers(&later), [Occurrences::This, Occurrences::ThisAndFollowing, Occurrences::All]);
        assert_eq!(later.as_ref().map(|question| question.heading.as_str()), Some("Move “Standup”"));
        assert_eq!(later.as_ref().map(|question| question.choices[0].1), Some("Only This Event"), "the narrowest first, which Return takes");
        assert_eq!(answers(&series_question(asking(Doing::Delete, true, true, 0), "", "Delete")), [Occurrences::This, Occurrences::All], "from the first, all future is all");
        let new_rule = Asking { new_rule: true, ..asking(Doing::Change, true, false, 0) };
        assert_eq!(answers(&series_question(new_rule, "Standup", "Change")), [Occurrences::ThisAndFollowing, Occurrences::All], "one occurrence takes no rule");
        assert_eq!(occurrences_for(new_rule), None);
    }

    #[test]
    fn a_change_mails_only_those_who_need_to_hear_it() {
        use super::super::Invitee;
        let before = EventFields {
            title: "Planning".into(),
            location: String::new(),
            description: String::new(),
            when: When::AllDay { first: jiff::civil::date(2027, 2, 1), last: jiff::civil::date(2027, 2, 1) },
            repeat: None,
            reminders: None,
            attendees: vec![Invitee::new("anna@example.org"), Invitee::new("bo@proton.me")],
            conference: None,
        };
        let only_reminders = EventFields { reminders: Some(Vec::new()), ..before.clone() };
        assert_eq!(mailing(&before, &only_reminders).total(), 0, "a reminder is the person's own");

        let renamed = EventFields { title: "Planning 2".into(), ..before.clone() };
        assert_eq!(mailing(&before, &renamed), Mailing { updated: 2, ..Mailing::default() });

        // The same person by another spelling of a Proton address is kept, not invited again.
        let added = EventFields { attendees: vec![Invitee::new("Anna@example.org"), Invitee::new("b.o@proton.me"), Invitee::new("carl@example.org")], ..before.clone() };
        assert_eq!(mailing(&before, &added), Mailing { invited: 1, ..Mailing::default() });
        assert_eq!(newly_invited(&before, &added, |_| String::new()), ["carl@example.org"]);

        let removed = EventFields { attendees: vec![Invitee::new("anna@example.org")], ..before.clone() };
        let linked = EventFields {
            conference: Some(cera_calendar::conference::Conference::proton_meet("ABCDEFGHIJ", "aB3dE5gH9jK1", "jane@proton.me")),
            ..before.clone()
        };
        assert_eq!(mailing(&before, &linked), Mailing { updated: 2, ..Mailing::default() }, "a Meet link added is an update");
        assert_eq!(mailing(&before, &removed), Mailing { cancelled: 1, ..Mailing::default() }, "an attendee is never removed silently");

        let both = EventFields { title: "Moved".into(), attendees: vec![Invitee::new("anna@example.org"), Invitee::new("carl@example.org")], ..before.clone() };
        assert_eq!(mailing(&before, &both), Mailing { invited: 1, updated: 1, cancelled: 1 });

        // Made optional: saved, and no one is mailed.
        let optional = EventFields { attendees: vec![Invitee { optional: true, ..Invitee::new("anna@example.org") }, Invitee::new("bo@proton.me")], ..before.clone() };
        assert_ne!(before, optional, "the role is a change to save");
        assert_eq!(mailing(&before, &optional), Mailing::default());
    }

    /// The toast names who was told, as the change mails them: the update to those kept when what the invitation says
    /// changed, the invitation to those added, a cancellation to those taken off; "No one" for a change only to the
    /// reminders of a meeting; nothing for an event with no one invited.
    #[test]
    fn a_toast_names_who_was_told() {
        use super::super::Invitee;
        let name_of = |email: &str| match email {
            "john@proton.me" => "John Smith".to_owned(),
            "jane@proton.me" => "Jane Doe".to_owned(),
            _ => String::new(),
        };
        let before = EventFields {
            title: "Design sync".into(),
            location: String::new(),
            description: String::new(),
            when: When::AllDay { first: jiff::civil::date(2027, 1, 1), last: jiff::civil::date(2027, 1, 1) },
            repeat: None,
            reminders: None,
            attendees: vec![Invitee::new("john@proton.me")],
            conference: None,
        };
        let moved = EventFields { when: When::AllDay { first: jiff::civil::date(2027, 1, 2), last: jiff::civil::date(2027, 1, 2) }, ..before.clone() };
        let names = told(&before, &moved, name_of);
        assert_eq!(names, ["John Smith"]);
        assert_eq!(said_told("Moved “Design sync”", told_words(&names, true).as_deref()), "Moved “Design sync”. John Smith was told");

        let reminders = EventFields { reminders: Some(Vec::new()), ..before.clone() };
        assert!(told(&before, &reminders, name_of).is_empty());
        assert_eq!(told_words(&[], true).as_deref(), Some("No one was told"));
        assert_eq!(told_words(&[], false), None, "an event with no one invited says nothing of it");

        let swapped = EventFields { attendees: vec![Invitee::new("jane@proton.me"), Invitee::new("bo@example.org")], ..before.clone() };
        let names = told(&before, &swapped, name_of);
        assert_eq!(names, ["Jane Doe", "bo@example.org", "John Smith"], "the invited, then those taken off, by address where no name is known");
        assert_eq!(told_words(&names, true).as_deref(), Some("Jane Doe, bo@example.org and John Smith were told"));
        let many: Vec<String> = ["A", "B", "C", "D"].iter().map(|name| (*name).to_owned()).collect();
        assert_eq!(told_words(&many, true).as_deref(), Some("A and 3 others were told"));
        assert_eq!(told_words(&many[..2], true).as_deref(), Some("A and B were told"));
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
            conference: Some(cera_calendar::conference::Conference::proton_meet("ABCDEFGHIJ", "aB3dE5gH9jK1", "jane@proton.me")),
        };
        let copy = copied(&fields);
        assert_eq!((copy.repeat, copy.attendees.len(), copy.title.as_str()), (None, 0, "Standup"));
        assert_eq!(copy.conference, None, "the meeting is the first event's");
    }
}

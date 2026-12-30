//! A window's changes to events, each with what puts it back (DESIGN.md, "Making and changing events": each change
//! goes through the core at once and is undone with Ctrl+Z and the toast's Undo), and the question a change asks
//! first: which occurrences of a repeating event, and whether to mail those invited ("both questions in one alert").
//!
//! The window names an event as a view shows it ([`Target`]), reads what it says ([`OpenAccount::read_target`]),
//! and gives back the fields as the person changed them; the core makes the change and answers with the [`Undo`]
//! that puts it back, where one can: a change to following occurrences, or a series deleted from one of them on, is
//! joined back (the series' rule as it was, the new series deleted, the single edits from there made again); a
//! series with invitees deleted, or one deleted whole, has none.

use cera_calendar::recurrence::Moment;

use super::edit::{EventFields, Occurrences, Split, When, same_address};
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
}

impl Undo {
    /// How many it mails: undoing a change to an event with invitees sends them the change again, which the window
    /// asks about first.
    pub fn invitees(&self) -> usize {
        match self {
            Undo::Rewrite { fields, .. } | Undo::Remake { fields, .. } => fields.attendees.len(),
            Undo::Restore { edit, .. } => edit.as_ref().map_or(0, |edit| edit.attendees.len()),
            // Only a series with no one invited is split; one with invitees changes as a whole.
            Undo::Delete { .. } | Undo::MoveBack { .. } | Undo::Rejoin { .. } => 0,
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

    /// Puts a change back as `undo` says.
    pub async fn undo(&self, undo: &Undo) -> Result<(), MailError> {
        match undo {
            Undo::Delete { calendar_id, event_id } => self.delete_event(calendar_id, event_id).await,
            Undo::Rewrite { calendar_id, event_id, fields } => self.update_event(calendar_id, event_id, fields).await,
            Undo::Remake { calendar_id, fields } => self.create_event(calendar_id, fields).await.map(drop),
            Undo::Restore { calendar_id, uid, moment, edit } => self.restore_occurrence(calendar_id, uid, *moment, edit.as_ref()).await,
            Undo::MoveBack { calendar_id, event_id, to } => self.move_event(calendar_id, event_id, to).await.map(drop),
            Undo::Rejoin { calendar_id, split, made } => self.rejoin(calendar_id, split, made.as_deref()).await,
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

/// What `mailing` sends, as an alert's heading says it ("Send Update to 3 Invitees"); none when it mails no one.
fn mail_heading(mailing: Mailing) -> Option<String> {
    let Mailing { invited, updated, cancelled } = mailing;
    match (invited, updated, cancelled) {
        (0, 0, 0) => None,
        (0, count, 0) => Some(format!("Send Update to {}", invitees_words(count))),
        (count, 0, 0) => Some(format!("Send Invitation to {}", invitees_words(count))),
        (0, 0, count) => Some(format!("Send Cancellation to {}", invitees_words(count))),
        _ => Some(format!("Send Mail to {}", invitees_words(mailing.total()))),
    }
}

/// What `mailing` sends, as an alert's words say it: "1 is sent the invitation, 3 the update and 1 a cancellation".
fn mail_words(mailing: Mailing) -> String {
    let Mailing { invited, updated, cancelled } = mailing;
    let mut parts = Vec::new();
    if invited > 0 {
        parts.push(format!("{invited} newly invited {} sent the invitation", if invited == 1 { "is" } else { "are" }));
    }
    if updated > 0 {
        parts.push(format!("{updated} still invited {} sent the update", if updated == 1 { "is" } else { "are" }));
    }
    if cancelled > 0 {
        parts.push(format!("{cancelled} taken off {} sent a cancellation", if cancelled == 1 { "is" } else { "are" }));
    }
    match parts.as_slice() {
        [] => String::new(),
        [one] => format!("{one}, by mail."),
        [first, rest @ ..] => format!("{first}, {}, by mail.", rest.join(", and ")),
    }
}

/// The question for `asking` an event titled `title`. A repeating event with invitees changes as a whole, as Proton
/// changes such a series (the core refuses one occurrence of it), so its one answer says so and what it mails. A
/// change that mails no one (only its reminders, say) asks nothing of a one-off event: Undo puts it back.
pub fn question(asking: Asking, title: &str) -> Option<Question> {
    let named = if title.trim().is_empty() { "The event".to_owned() } else { format!("“{}”", title.trim()) };
    let Asking { doing, repeats, first, new_rule, invitees, mailing } = asking;
    let mails = match (doing, mailing) {
        (Doing::Change, Some(mailing)) => mailing,
        _ => Mailing { updated: invitees, ..Mailing::default() },
    };
    // An event that has invitees, or is given some, is changed by Proton as a whole when it repeats.
    let with_people = invitees > 0 || mails.invited > 0;
    match (repeats, with_people, doing) {
        (false, _, Doing::Change) => mail_heading(mails).map(|heading| Question {
            heading: format!("{heading}?"),
            body: format!("Saving {named} mails those it concerns: {}", mail_words(mails)),
            answers: vec![(Occurrences::All, "Send".to_owned())],
        }),
        (false, false, Doing::Delete) => None,
        (false, true, Doing::Delete) => Some(Question {
            heading: format!("Delete and Notify {}?", invitees_words(invitees)),
            body: format!("{named} is cancelled for those invited, and each is told by mail."),
            answers: vec![(Occurrences::All, "Delete and Notify".to_owned())],
        }),
        (true, false, doing) => {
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
        (true, true, Doing::Change) => Some(match mail_heading(mails) {
            Some(heading) => Question {
                heading: format!("Change All Events and {heading}?"),
                body: format!("{named} repeats and has invitees, so Proton changes all its events together: {}", mail_words(mails)),
                answers: vec![(Occurrences::All, "Change All and Send".to_owned())],
            },
            None => Question {
                heading: "Change All Events?".to_owned(),
                body: format!("{named} repeats and has invitees, so Proton changes all its events together. Nothing the invitation says changed, so no one is mailed."),
                answers: vec![(Occurrences::All, "Change All".to_owned())],
            },
        }),
        (true, true, Doing::Delete) => Some(Question {
            heading: format!("Delete All Events and Notify {}?", invitees_words(invitees)),
            body: format!("{named} repeats and has invitees, so Proton deletes all its events together, and each invitee is told by mail."),
            answers: vec![(Occurrences::All, "Delete All and Notify".to_owned())],
        }),
    }
}

/// The question Remove from Calendar… asks for an invitation titled `title`, as the web calendar's delete alert words
/// it for an attendee: the organiser is told that the person declines where they had said yes or maybe (and it was not
/// cancelled), and no one is told otherwise. One answer, Remove, besides Cancel; never a choice of occurrences.
pub fn removal_question(answer: Option<crate::invitations::Answer>, cancelled: bool, title: &str) -> Question {
    use crate::invitations::Answer;
    let named = if title.trim().is_empty() { "The event".to_owned() } else { format!("“{}”", title.trim()) };
    let tells = !cancelled && matches!(answer, Some(Answer::Yes | Answer::Maybe));
    Question {
        heading: "Remove from Calendar?".to_owned(),
        body: if tells {
            format!("{named} is taken off your calendar, and its organiser is told by mail that you decline.")
        } else {
            format!("{named} is taken off your calendar. No one is told.")
        },
        answers: vec![(Occurrences::All, "Remove".to_owned())],
    }
}

/// Who a change invites and when the event is, so the invitation's question can say them (DESIGN.md, "Invitees told
/// first"): "Send Invitation to Jane Doe?" over "“Design review”, Wednesday 30 December at 10:00. Jane Doe gets it by
/// mail."
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// Those newly invited, as the person knows them (their name, else their address).
    pub who: Vec<String>,
    /// When the event is: "Wednesday 30 December at 10:00".
    pub when: String,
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

/// A list of names in words: "Jane Doe", "Jane Doe and John Smith", "Jane Doe, John Smith and Bo".
fn names_listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// [`question`], where the change only invites (an event that does not repeat, and no one else to tell) saying who is
/// invited and when, as the review's V7 words it: the heading names one or two people, or counts more; the body names
/// the event as the person gave it and when it is, then who gets it by mail.
pub fn question_told(asking: Asking, title: &str, told: &Told) -> Option<Question> {
    let asked = question(asking, title)?;
    let invites_only = asking.doing == Doing::Change
        && !asking.repeats
        && asking.invitees == 0
        && asking.mailing.is_some_and(|mailing| mailing.invited > 0 && mailing.updated == 0 && mailing.cancelled == 0);
    if !invites_only || told.who.is_empty() {
        return Some(asked);
    }
    let named = if title.trim().is_empty() { "The event".to_owned() } else { format!("“{}”", title.trim()) };
    let heading = if told.who.len() <= 2 { names_listed(&told.who) } else { invitees_words(told.who.len()) };
    let gets = if told.who.len() == 1 { "gets" } else { "get" };
    let when = if told.when.is_empty() { String::new() } else { format!(", {}", told.when) };
    Some(Question {
        heading: format!("Send Invitation to {heading}?"),
        body: format!("{named}{when}. {} {gets} it by mail.", names_listed(&told.who)),
        ..asked
    })
}

/// The question as it says that a Proton Meet link is made with the change (`adds_meet`: the person asked for one,
/// or Proton's Add Proton Meet Links Automatically gives an event its first invitees), so the person reads it before
/// anyone is mailed (DESIGN.md, "Proton Meet links").
pub fn with_meet_said(asked: Option<Question>, adds_meet: bool) -> Option<Question> {
    asked.map(|mut question| {
        if adds_meet {
            question.body = format!("{} {MEET_ADDED}", question.body.trim_end());
        }
        question
    })
}

/// What a question adds where the change makes a Proton Meet link.
pub const MEET_ADDED: &str = "A Proton Meet link is added to it.";

#[cfg(test)]
mod tests {
    use super::*;

    fn asking(doing: Doing, repeats: bool, first: bool, invitees: usize) -> Asking {
        Asking { doing, repeats, first, new_rule: false, invitees, mailing: None }
    }

    fn answers(question: &Option<Question>) -> Vec<Occurrences> {
        question.as_ref().map(|question| question.answers.iter().map(|(which, _)| *which).collect()).unwrap_or_default()
    }

    #[test]
    fn removing_an_invitation_says_whether_the_organiser_is_told() {
        use crate::invitations::Answer;
        let yes = removal_question(Some(Answer::Yes), false, "Lunch");
        assert_eq!(yes.heading, "Remove from Calendar?");
        assert!(yes.body.contains("organiser is told"), "{}", yes.body);
        assert_eq!(yes.answers, [(Occurrences::All, "Remove".to_owned())], "one answer: an invitee never picks occurrences");
        assert!(removal_question(Some(Answer::Maybe), false, "Lunch").body.contains("organiser is told"));
        for quiet in [removal_question(None, false, "Lunch"), removal_question(Some(Answer::No), false, "Lunch"), removal_question(Some(Answer::Yes), true, "Lunch")] {
            assert!(quiet.body.ends_with("No one is told."), "{}", quiet.body);
        }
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
        let ask = |after: &EventFields| question(Asking { mailing: Some(mailing(&before, after)), ..asking(Doing::Change, false, false, 2) }, "Planning");
        assert_eq!(ask(&only_reminders), None, "nobody needs to hear it, so nothing is asked and nothing mailed");

        let renamed = EventFields { title: "Planning 2".into(), ..before.clone() };
        assert_eq!(mailing(&before, &renamed), Mailing { updated: 2, ..Mailing::default() });
        assert_eq!(ask(&renamed).expect("asked").heading, "Send Update to 2 Invitees?");

        // The same person by another spelling of a Proton address is kept, not invited again.
        let added = EventFields { attendees: vec![Invitee::new("Anna@example.org"), Invitee::new("b.o@proton.me"), Invitee::new("carl@example.org")], ..before.clone() };
        assert_eq!(mailing(&before, &added), Mailing { invited: 1, ..Mailing::default() });
        assert_eq!(ask(&added).expect("asked").heading, "Send Invitation to 1 Invitee?");

        let removed = EventFields { attendees: vec![Invitee::new("anna@example.org")], ..before.clone() };
        let linked = EventFields {
            conference: Some(cera_calendar::conference::Conference::proton_meet("ABCDEFGHIJ", "aB3dE5gH9jK1", "jane@proton.me")),
            ..before.clone()
        };
        assert_eq!(mailing(&before, &linked), Mailing { updated: 2, ..Mailing::default() }, "a Meet link added is an update");
        assert_eq!(mailing(&before, &removed), Mailing { cancelled: 1, ..Mailing::default() });
        assert_eq!(ask(&removed).expect("asked").heading, "Send Cancellation to 1 Invitee?", "an attendee is never removed silently");

        let both = EventFields { title: "Moved".into(), attendees: vec![Invitee::new("anna@example.org"), Invitee::new("carl@example.org")], ..before.clone() };
        let asked = ask(&both).expect("asked");
        assert_eq!(asked.heading, "Send Mail to 3 Invitees?");
        assert!(asked.body.contains("1 newly invited is sent the invitation") && asked.body.contains("1 taken off is sent a cancellation"), "{}", asked.body);

        // Invitees given to a repeating event that had none: Proton changes it as a whole.
        let no_one = EventFields { attendees: Vec::new(), repeat: Some("FREQ=WEEKLY".into()), ..before.clone() };
        let invited = EventFields { attendees: vec![Invitee::new("anna@example.org")], ..no_one.clone() };
        let asked = question(Asking { mailing: Some(mailing(&no_one, &invited)), ..asking(Doing::Change, true, false, 0) }, "Standup").expect("asked");
        assert_eq!(answers(&Some(asked.clone())), [Occurrences::All]);
        assert_eq!(asked.heading, "Change All Events and Send Invitation to 1 Invitee?");
    }

    /// The invitation's question names who and when (V7), and a role changed mails no one (Proton's `getAttendeesDiff`:
    /// a role alone is saved, never mailed).
    #[test]
    fn the_invitation_names_who_is_invited_and_when() {
        use super::super::Invitee;
        let nobody = EventFields {
            title: "Design review".into(),
            location: String::new(),
            description: String::new(),
            when: When::AllDay { first: jiff::civil::date(2026, 12, 30), last: jiff::civil::date(2026, 12, 30) },
            repeat: None,
            reminders: None,
            attendees: Vec::new(),
            conference: None,
        };
        let one = EventFields { attendees: vec![Invitee::new("jane@example.org")], ..nobody.clone() };
        let told = |before: &EventFields, after: &EventFields| Told {
            who: newly_invited(before, after, |email| if email == "jane@example.org" { "Jane Doe".to_owned() } else { String::new() }),
            when: "Wednesday 30 December at 10:00".to_owned(),
        };
        let ask = |before: &EventFields, after: &EventFields| {
            question_told(Asking { mailing: Some(mailing(before, after)), ..asking(Doing::Change, false, true, 0) }, &after.title, &told(before, after)).expect("asked")
        };
        let asked = ask(&nobody, &one);
        assert_eq!(asked.heading, "Send Invitation to Jane Doe?");
        assert_eq!(asked.body, "“Design review”, Wednesday 30 December at 10:00. Jane Doe gets it by mail.");
        let with_meet = with_meet_said(Some(asked.clone()), true).expect("asked");
        assert_eq!(with_meet.body, "“Design review”, Wednesday 30 December at 10:00. Jane Doe gets it by mail. A Proton Meet link is added to it.");
        assert_eq!(with_meet_said(Some(asked.clone()), false), Some(asked.clone()));
        assert_eq!(with_meet_said(None, true), None, "nothing asked, nothing said");
        assert_eq!(asked.answers, [(Occurrences::All, "Send".to_owned())]);

        let three = EventFields { attendees: vec![Invitee::new("jane@example.org"), Invitee::new("bo@example.org"), Invitee::new("cy@example.org")], ..nobody.clone() };
        let asked = ask(&nobody, &three);
        assert_eq!(asked.heading, "Send Invitation to 3 Invitees?");
        assert_eq!(asked.body, "“Design review”, Wednesday 30 December at 10:00. Jane Doe, bo@example.org and cy@example.org get it by mail.");
        let two = EventFields { attendees: three.attendees[..2].to_vec(), ..nobody.clone() };
        assert_eq!(ask(&nobody, &two).heading, "Send Invitation to Jane Doe and bo@example.org?");

        // An update, or a series, is worded as before.
        let renamed = EventFields { title: "Planning".into(), ..one.clone() };
        let before = EventFields { attendees: one.attendees.clone(), ..nobody.clone() };
        let update = question_told(Asking { mailing: Some(mailing(&before, &renamed)), ..asking(Doing::Change, false, true, 1) }, "Planning", &told(&before, &renamed)).expect("asked");
        assert_eq!(update.heading, "Send Update to 1 Invitee?");

        // Made optional: saved, and no one is mailed or asked.
        let optional = EventFields { attendees: vec![Invitee { optional: true, ..Invitee::new("jane@example.org") }], ..nobody.clone() };
        assert_ne!(one, optional, "the role is a change to save");
        assert_eq!(mailing(&one, &optional), Mailing::default());
        assert_eq!(question(Asking { mailing: Some(mailing(&one, &optional)), ..asking(Doing::Change, false, true, 1) }, "Design review"), None);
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

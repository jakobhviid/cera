//! Telling people, with Undo (DESIGN.md, "Telling people, with Undo"; ARCHITECTURE.md, "Calendar"): a change that
//! mails an event's people (an invitation, an update, a cancellation, an answer) waits the account's Undo Send delay,
//! at least [`LEAST_WAIT_SECONDS`], before anything of it goes to Proton. Meanwhile every view shows it as it will be,
//! marked as on its way ([`Shown`], laid over what the store holds as the occurrences are read), and Undo inside the
//! wait ends it with no request at all. Once the wait is over the change goes exactly as it went before the wait
//! existed, so it asks Proton what it always asked.
//!
//! The wait is Cera's, in memory. Proton's own Undo Send holds a message, but a change to an event is a write and its
//! mails together, and holding only the mails would write the event first, which an Undo would then write back. A
//! change to an event whose earlier change still waits sends that one first ([`OpenAccount::settle_held`], as
//! `asking` reads), so the second is made on what Proton will have; a read only to show the event (`read_target`)
//! has the waiting change laid over it and sends nothing. Quitting sends what waits
//! ([`OpenAccount::send_held_before_quit`]); a crash loses a change still waiting, which never reached Proton, so nothing
//! is ever half done.

use std::sync::Mutex;
use std::time::Duration;

use cera_calendar::recurrence::{Moment, Occurrence};
use mail_common::models::MailSettings;

use super::changes::shifted;
use super::edit::{EventFields, Occurrences, When, same_address};
use super::{Attendee, CalendarInfo, EventOccurrence, Invited, store};
use crate::core::OpenAccount;
use crate::invitations::{Answer, Person};
use crate::mail::MailError;

/// The least a change waits, whatever the account's Undo Send says: Off (0) still leaves a moment to take it back
/// (the flow's review A, question 1, approved 2026-12-30).
pub const LEAST_WAIT_SECONDS: u32 = 5;

/// What the views show of a change while it waits.
#[derive(Clone, Debug)]
pub enum Shown {
    /// The event changed: every occurrence of it says `fields`' words, its times as `times` says.
    Changed { calendar_id: String, event_id: String, fields: EventFields, times: HeldTimes },
    /// The event deleted: every occurrence (`which` all), the one at `from`, or those from it on.
    Deleted { calendar_id: String, event_id: String, from: Option<Moment>, which: Occurrences },
    /// The person's answer to an invitation.
    Answered { calendar_id: String, event_id: String, answer: Answer },
    /// A new event, not at Proton yet: its first occurrence.
    Made { calendar_id: String, fields: EventFields },
    /// Nothing a calendar shows (an answer from a message whose event is in no calendar).
    Nothing,
}

impl Shown {
    fn event(&self) -> Option<(&str, &str)> {
        match self {
            Shown::Changed { calendar_id, event_id, .. } | Shown::Deleted { calendar_id, event_id, .. } | Shown::Answered { calendar_id, event_id, .. } => {
                Some((calendar_id, event_id))
            }
            Shown::Made { .. } | Shown::Nothing => None,
        }
    }

    fn calendar(&self) -> Option<&str> {
        match self {
            Shown::Changed { calendar_id, .. } | Shown::Deleted { calendar_id, .. } | Shown::Answered { calendar_id, .. } | Shown::Made { calendar_id, .. } => {
                Some(calendar_id)
            }
            Shown::Nothing => None,
        }
    }
}

/// Where a changed event's occurrences are shown while the change waits.
#[derive(Clone, Debug)]
pub enum HeldTimes {
    /// An event that does not repeat: at the change's times.
    Own,
    /// A series changed whole from one of its occurrences: each moved as that one was moved, from `was`.
    Moved { was: When },
    /// Where they are (a new rule, whose occurrences Proton's copy will say).
    Kept,
}

/// A change waiting, as [`OpenAccount::hold`] gives it: its number, for Undo, and how long it waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hold {
    pub id: u64,
    pub seconds: u32,
}

/// How a change that waited ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Telling<T> {
    /// It went, as it always went, and this is what it gave.
    Sent(T),
    /// Undo took it back inside the wait: nothing was asked of Proton.
    Undone,
    /// A later change to the same event took its place before it went (a second answer): nothing was asked of Proton.
    Replaced,
}

tokio::task_local! {
    /// The change [`OpenAccount::after_hold`] is sending in this task.
    static SENDING: u64;
}

enum Release {
    Undo,
    Now,
    Replaced,
}

struct Entry {
    id: u64,
    shown: Shown,
    /// Rung to end the wait early; gone once the change is on its way.
    release: Option<tokio::sync::oneshot::Sender<Release>>,
    /// What the wait listens to, taken by [`OpenAccount::after_hold`].
    waiting: Option<tokio::sync::oneshot::Receiver<Release>>,
    /// Set once the change has gone or was taken back, for a change to the same event to wait for it.
    gone: tokio::sync::watch::Sender<bool>,
}

/// The changes an account holds back (`OpenAccount::holds`).
#[derive(Default)]
pub(crate) struct Holds {
    held: Mutex<(u64, Vec<Entry>)>,
}

impl Holds {
    fn lock(&self) -> std::sync::MutexGuard<'_, (u64, Vec<Entry>)> {
        self.held.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Lays the waiting changes of `calendar_id` over its occurrences from `from` to `to`, as read from the store.
    pub(crate) fn show(&self, calendar_id: &str, found: &mut Vec<EventOccurrence>, from: &jiff::Zoned, to: &jiff::Zoned) {
        let shown: Vec<(u64, Shown)> = self.lock().1.iter().filter(|entry| entry.shown.calendar() == Some(calendar_id)).map(|entry| (entry.id, entry.shown.clone())).collect();
        for (id, shown) in shown {
            lay_over(&shown, id, found, from, to);
        }
        found.sort_by_key(|found| found.occurrence.moment);
    }

    /// Whether a change of the event `event_id` in `calendar_id` is waiting to tell its people (what `fields_over` lays over).
    pub(crate) fn changes(&self, calendar_id: &str, event_id: &str) -> bool {
        self.lock().1.iter().any(|entry| matches!(&entry.shown, Shown::Changed { .. }) && entry.shown.event() == Some((calendar_id, event_id)))
    }

    /// Lays the last change waiting of the event `event_id` in `calendar_id` over `fields`, the event (or one of its
    /// occurrences) as read from the store: its words, people and rule, and its times as the views show them.
    pub(crate) fn fields_over(&self, calendar_id: &str, event_id: &str, fields: &mut EventFields) {
        let held = self.lock();
        let Some(Shown::Changed { fields: changed, times, .. }) = held.1.iter().rev().map(|entry| &entry.shown).find(|shown| shown.event() == Some((calendar_id, event_id))) else {
            return;
        };
        let when = match times {
            HeldTimes::Own => changed.when.clone(),
            HeldTimes::Moved { was } => shifted(&fields.when, was, &changed.when).unwrap_or_else(|_| fields.when.clone()),
            HeldTimes::Kept => fields.when.clone(),
        };
        *fields = EventFields { when, ..changed.clone() };
    }
}

/// The ID a new event waiting goes by until it is made: in no store, so a view's key for it is its own.
fn held_id(id: u64) -> String {
    format!("cera-held-{id}")
}

/// `shown` (the change numbered `id`) laid over `found`, the occurrences from `from` to `to` of its calendar.
fn lay_over(shown: &Shown, id: u64, found: &mut Vec<EventOccurrence>, from: &jiff::Zoned, to: &jiff::Zoned) {
    match shown {
        Shown::Changed { event_id, fields, times, .. } => {
            for occurrence in found.iter_mut().filter(|occurrence| occurrence.event_id == *event_id) {
                changed(occurrence, fields, times);
            }
        }
        Shown::Deleted { event_id, from: at, which, .. } => found.retain(|occurrence| {
            occurrence.event_id != *event_id
                || match (which, at) {
                    (Occurrences::All, _) | (_, None) => false,
                    (Occurrences::This, Some(at)) => occurrence.occurrence.moment != *at,
                    (Occurrences::ThisAndFollowing, Some(at)) => occurrence.occurrence.moment < *at,
                }
        }),
        Shown::Answered { event_id, answer, .. } => {
            for occurrence in found.iter_mut().filter(|occurrence| occurrence.event_id == *event_id) {
                occurrence.invited = Some(Invited { answer: Some(*answer) });
                occurrence.sending = true;
            }
        }
        Shown::Made { calendar_id, fields } => {
            let when: cera_calendar::recurrence::When = fields.when.clone().into();
            let zone = from.time_zone();
            let (start, end) = span(&when, zone);
            if start < to.timestamp() && end > from.timestamp() {
                let moment = match &when {
                    cera_calendar::recurrence::When::AllDay { first, .. } => Moment::Day(*first),
                    cera_calendar::recurrence::When::Timed { start, .. } => Moment::At(start.timestamp()),
                };
                found.push(made(calendar_id, &held_id(id), fields, Occurrence { moment, when }));
            }
        }
        Shown::Nothing => {}
    }
}

/// When an occurrence starts and ends, an all-day one's days read in `zone`.
fn span(when: &cera_calendar::recurrence::When, zone: &jiff::tz::TimeZone) -> (jiff::Timestamp, jiff::Timestamp) {
    match when {
        cera_calendar::recurrence::When::Timed { start, end } => (start.timestamp(), end.timestamp()),
        cera_calendar::recurrence::When::AllDay { first, last } => {
            let at = |day: jiff::civil::Date| day.to_zoned(zone.clone()).map_or(jiff::Timestamp::UNIX_EPOCH, |day| day.timestamp());
            (at(*first), last.tomorrow().map_or(jiff::Timestamp::MAX, at))
        }
    }
}

/// An occurrence as the waiting change `fields` will leave it.
fn changed(occurrence: &mut EventOccurrence, fields: &EventFields, times: &HeldTimes) {
    let words = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
    occurrence.summary = fields.title.trim().to_owned();
    occurrence.location = words(&fields.location);
    occurrence.description = words(&fields.description);
    occurrence.conference = fields.conference.is_some();
    occurrence.link = cera_calendar::links::meeting_link(fields.conference.as_ref().map(|conference| conference.url.as_str()), occurrence.location.as_deref(), occurrence.description.as_deref());
    occurrence.attendees = fields
        .attendees
        .iter()
        .map(|invitee| {
            occurrence.attendees.iter().find(|held| same_address(&held.person.email, &invitee.email)).cloned().unwrap_or(Attendee {
                person: Person { name: None, email: invitee.email.clone() },
                answer: invitee.answer,
            })
        })
        .collect();
    match times {
        HeldTimes::Own => occurrence.occurrence.when = fields.when.clone().into(),
        HeldTimes::Moved { was } => {
            let now: When = occurrence.occurrence.when.clone().into();
            if let Ok(moved) = shifted(&now, was, &fields.when) {
                occurrence.occurrence.when = moved.into();
            }
        }
        HeldTimes::Kept => {}
    }
    occurrence.sending = true;
}

/// A new event's occurrence while it waits to be made.
fn made(calendar_id: &str, event_id: &str, fields: &EventFields, occurrence: Occurrence) -> EventOccurrence {
    let words = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
    let (location, description) = (words(&fields.location), words(&fields.description));
    EventOccurrence {
        calendar_id: calendar_id.to_owned(),
        uid: None,
        event_id: event_id.to_owned(),
        summary: fields.title.trim().to_owned(),
        link: cera_calendar::links::meeting_link(fields.conference.as_ref().map(|conference| conference.url.as_str()), location.as_deref(), description.as_deref()),
        location,
        description,
        recurring: fields.repeat.is_some(),
        changed_occurrence: false,
        cancelled: false,
        occurrence,
        organizer: None,
        attendees: fields.attendees.iter().map(|invitee| Attendee { person: Person { name: None, email: invitee.email.clone() }, answer: None }).collect(),
        invited: None,
        conference: fields.conference.is_some(),
        waiting: false,
        sending: true,
        created: jiff::Timestamp::now().as_second(),
        refused: None,
        booked: None,
    }
}

impl OpenAccount {
    /// How long a change that tells people waits: the account's Undo Send (`DelaySendSeconds`, as the store keeps the
    /// mail settings), at least [`LEAST_WAIT_SECONDS`]. Read from the store only.
    pub async fn hold_seconds(&self) -> u32 {
        let tether = self.context().user_stash().connection();
        MailSettings::get_or_default(&tether).await.delay_send_seconds.max(LEAST_WAIT_SECONDS)
    }

    /// Holds a change that tells people, `shown` meanwhile in every view, and gives its number and wait, for the
    /// window's toast and Undo; [`Self::after_hold`] then waits and sends it. Nothing is asked of Proton. A change to the
    /// same event still waiting (an answer given twice) is replaced by this one.
    pub async fn hold(&self, shown: Shown) -> Result<Hold, MailError> {
        let seconds = self.hold_seconds().await;
        let (release, waiting) = tokio::sync::oneshot::channel();
        let (gone, _) = tokio::sync::watch::channel(false);
        let id = {
            let mut held = self.holds().lock();
            if let Some(event) = shown.event() {
                for entry in held.1.iter_mut().filter(|entry| entry.shown.event() == Some(event)) {
                    if let Some(release) = entry.release.take() {
                        let _ = release.send(Release::Replaced);
                    }
                }
            }
            held.0 += 1;
            let id = held.0;
            held.1.push(Entry { id, shown: shown.clone(), release: Some(release), waiting: Some(waiting), gone });
            id
        };
        self.mark_held(&shown, id, true).await?;
        Ok(Hold { id, seconds })
    }

    /// Waits out `hold`, then sends it with `send` (the change as it always went), unless Undo or a later change took it
    /// back first, when nothing is asked of Proton. The views show it as waiting until it has gone either way.
    pub async fn after_hold<T>(&self, hold: Hold, send: impl Future<Output = Result<T, MailError>>) -> Result<Telling<T>, MailError> {
        let waiting = {
            let mut held = self.holds().lock();
            held.1.iter_mut().find(|entry| entry.id == hold.id).and_then(|entry| entry.waiting.take())
        };
        let release = match waiting {
            Some(waiting) => tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(hold.seconds.into())) => Release::Now,
                released = waiting => released.unwrap_or(Release::Now),
            },
            None => Release::Now,
        };
        // On its way: Undo can no longer take it back.
        if let Some(entry) = self.holds().lock().1.iter_mut().find(|entry| entry.id == hold.id) {
            entry.release = None;
        }
        let outcome = match release {
            Release::Undo => Ok(Telling::Undone),
            Release::Replaced => Ok(Telling::Replaced),
            // The change going is its own: a read of its event for a change on the way (`asking`) does not wait for it.
            Release::Now => SENDING.scope(hold.id, send).await.map(Telling::Sent),
        };
        self.forget_held(hold.id).await;
        outcome
    }

    /// Undo inside the wait: the change numbered `id` is taken back and goes nowhere. False where it is on its way
    /// already, or gone.
    pub fn undo_hold(&self, id: u64) -> bool {
        let mut held = self.holds().lock();
        let Some(release) = held.1.iter_mut().find(|entry| entry.id == id).and_then(|entry| entry.release.take()) else { return false };
        release.send(Release::Undo).is_ok()
    }

    /// Whether any change waits.
    pub fn holds_waiting(&self) -> bool {
        self.holds().lock().1.iter().any(|entry| entry.release.is_some())
    }

    /// Every change waiting goes now (Send Now, or a quit).
    pub fn send_held_now(&self) {
        for entry in &mut self.holds().lock().1 {
            if let Some(release) = entry.release.take() {
                let _ = release.send(Release::Now);
            }
        }
    }

    /// A change to the event `event_id` of `calendar_id` waiting goes now, and this returns once it has gone: what is
    /// read of the event next for a change is what Proton will have (`asking`).
    pub async fn settle_held(&self, calendar_id: &str, event_id: &str) {
        let mut gone = Vec::new();
        let own = SENDING.try_with(|id| *id).ok();
        for entry in &mut self.holds().lock().1 {
            if entry.shown.event() == Some((calendar_id, event_id)) && Some(entry.id) != own {
                if let Some(release) = entry.release.take() {
                    let _ = release.send(Release::Now);
                }
                gone.push(entry.gone.subscribe());
            }
        }
        for mut gone in gone {
            let _ = gone.wait_for(|gone| *gone).await;
        }
    }

    /// Quitting: every change waiting goes now, and this returns once all have gone, or after `within`.
    pub async fn send_held_before_quit(&self, within: Duration) {
        self.send_held_now();
        let gone: Vec<_> = self.holds().lock().1.iter().map(|entry| entry.gone.subscribe()).collect();
        let all = async {
            for mut gone in gone {
                let _ = gone.wait_for(|gone| *gone).await;
            }
        };
        let _ = tokio::time::timeout(within, all).await;
    }

    /// The change numbered `id` has gone or was taken back: the views show the store again.
    async fn forget_held(&self, id: u64) {
        let entry = {
            let mut held = self.holds().lock();
            let at = held.1.iter().position(|entry| entry.id == id);
            at.map(|at| held.1.remove(at))
        };
        if let Some(entry) = entry {
            if let Err(error) = self.mark_held(&entry.shown, id, false).await {
                tracing::warn!(%error, "a waiting change's mark could not be taken off");
            }
            let _ = entry.gone.send(true);
        }
    }

    /// Marks the event `shown` changes as having a change on its way, or takes the mark off: what rings the windows'
    /// watch of the store, so they read it again with the change laid over it.
    async fn mark_held(&self, shown: &Shown, id: u64, on: bool) -> Result<(), MailError> {
        let Some(calendar_id) = shown.calendar() else { return Ok(()) };
        let event_id = shown.event().map_or_else(|| held_id(id), |(_, event_id)| event_id.to_owned());
        let mut tether = self.context().user_stash().connection();
        if on { store::mark_sending(&mut tether, calendar_id, &[event_id]).await } else { store::unmark_sending(&mut tether, calendar_id, &[event_id]).await }
    }
}

impl OpenAccount {
    /// The organiser of the invitation `event_id` in `calendar`, as the store keeps it, for an answer's toast to name
    /// where the window knows only the event (Go To, a notification); none where the store holds no copy. Asks Proton
    /// nothing.
    pub async fn invitation_organiser(&self, calendar: &CalendarInfo, event_id: &str) -> Option<Person> {
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let (bootstrap, keys) = self.unlocked_kept(&pgp, &calendar.id).await.ok()??;
        let raw = store::kept_event(&mut self.context().user_stash().connection(), &calendar.id, event_id).await.ok()??;
        let event: mail_calendar_api_v1::CalendarEvent = serde_json::from_value(raw.clone()).ok()?;
        let vevent = keys.decrypt(self, &pgp, &bootstrap, &event).await.ok()?;
        super::edit::people(&vevent, &raw, Some(&calendar.email)).0
    }
}

/// Those a change tells, as its toast says them with the wait: "John Smith is told in 10 s", "Jane Doe and John Smith
/// are told in 10 s", "Jane Doe and 3 others are told in 10 s". None where no one is told.
pub fn told_in(names: &[String], seconds: u32) -> Option<String> {
    let verb = if names.len() == 1 { "is" } else { "are" };
    Some(format!("{} {verb} told in {seconds} s", cera_calendar::pane::people_named(names)?))
}

/// A toast's words for a change taken back inside its wait: "Put back “Standup”. No one was told".
pub fn put_back(title: &str) -> String {
    format!("Put back {}. No one was told", quoted(title))
}

/// A toast's words for an answer taken back inside its wait.
pub fn answer_taken_back(title: &str) -> String {
    format!("Took back your answer to {}. No one was told", quoted(title))
}

/// What a toast says of an answer given: "Accepted “Design sync”".
pub fn answered_words(answer: Answer, title: &str) -> String {
    match answer {
        Answer::Yes => format!("Accepted {}", quoted(title)),
        Answer::Maybe => format!("Answered Maybe to {}", quoted(title)),
        Answer::No => format!("Declined {}", quoted(title)),
    }
}

/// A toast's words for a change Proton did not take once its wait was over, Try Again beside it for an answer.
pub fn not_sent(title: &str, problem: &MailError) -> String {
    format!("{} is as it was: Proton did not take it ({problem})", quoted(title))
}

fn quoted(title: &str) -> String {
    let title = title.trim();
    if title.is_empty() { "the event".to_owned() } else { format!("“{title}”") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_calendar::recurrence::When as Times;

    fn at(hour: i8) -> jiff::Zoned {
        jiff::civil::date(2027, 1, 4).at(hour, 0, 0, 0).to_zoned(jiff::tz::TimeZone::UTC).expect("a time")
    }

    fn occurrence(event_id: &str, day: i8, hour: i8) -> EventOccurrence {
        let start = jiff::civil::date(2027, 1, day).at(hour, 0, 0, 0).to_zoned(jiff::tz::TimeZone::UTC).expect("a time");
        let when = Times::Timed { start: start.clone(), end: start.checked_add(jiff::Span::new().hours(1)).expect("an hour") };
        let mut found = made("c", event_id, &fields("Standup", when.clone().into()), Occurrence { moment: Moment::At(start.timestamp()), when });
        found.sending = false;
        found
    }

    fn fields(title: &str, when: When) -> EventFields {
        EventFields { title: title.into(), location: String::new(), description: String::new(), when, repeat: None, reminders: None, attendees: Vec::new(), conference: None }
    }

    fn hours(found: &[EventOccurrence]) -> Vec<(String, i8, i8)> {
        found
            .iter()
            .map(|found| match &found.occurrence.when {
                Times::Timed { start, .. } => (found.summary.clone(), start.day(), start.hour()),
                Times::AllDay { first, .. } => (found.summary.clone(), first.day(), -1),
            })
            .collect()
    }

    /// A series changed whole from one occurrence: each occurrence moves as that one did, and says the new words; a
    /// one-off at the change's times.
    #[test]
    fn a_waiting_change_shows_where_it_will_be() {
        let (from, to) = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
        let mut found = vec![occurrence("s", 4, 9), occurrence("s", 5, 9), occurrence("o", 6, 14)];
        let was: When = found[1].occurrence.when.clone().into();
        let moved = fields("Standup, later", Times::Timed { start: at(11).checked_add(jiff::Span::new().days(1)).expect("a day"), end: at(12).checked_add(jiff::Span::new().days(1)).expect("a day") }.into());
        lay_over(&Shown::Changed { calendar_id: "c".into(), event_id: "s".into(), fields: moved, times: HeldTimes::Moved { was } }, 1, &mut found, &from, &to);
        assert_eq!(hours(&found), [("Standup, later".into(), 4, 11), ("Standup, later".into(), 5, 11), ("Standup".into(), 6, 14)]);
        assert!(found[0].sending && !found[2].sending, "the changed one is marked as on its way");

        let once = fields("Lunch", Times::Timed { start: at(15), end: at(16) }.into());
        lay_over(&Shown::Changed { calendar_id: "c".into(), event_id: "o".into(), fields: once, times: HeldTimes::Own }, 2, &mut found, &from, &to);
        assert_eq!(hours(&found)[2], ("Lunch".into(), 4, 15));
    }

    /// Deleted: the occurrence alone, those from it on, or all; an answer marks the invitation; a new event shows in
    /// its week only.
    #[test]
    fn a_waiting_deletion_answer_or_new_event_shows_at_once() {
        let (from, to) = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
        let series = || vec![occurrence("s", 4, 9), occurrence("s", 5, 9), occurrence("s", 6, 9)];
        let gone = |which, from_day: i8| {
            let mut found = series();
            let moment = found.iter().find(|found| matches!(&found.occurrence.when, Times::Timed { start, .. } if start.day() == from_day)).map(|found| found.occurrence.moment);
            lay_over(&Shown::Deleted { calendar_id: "c".into(), event_id: "s".into(), from: moment, which }, 1, &mut found, &at(0), &to);
            hours(&found).into_iter().map(|(_, day, _)| day).collect::<Vec<_>>()
        };
        assert_eq!(gone(Occurrences::This, 5), [4, 6]);
        assert_eq!(gone(Occurrences::ThisAndFollowing, 5), [4]);
        assert!(gone(Occurrences::All, 5).is_empty());

        let mut found = series();
        lay_over(&Shown::Answered { calendar_id: "c".into(), event_id: "s".into(), answer: Answer::Maybe }, 2, &mut found, &from, &to);
        assert!(found.iter().all(|found| found.invited == Some(Invited { answer: Some(Answer::Maybe) }) && found.sending));

        let mut found = Vec::new();
        let new = fields("Design review", Times::Timed { start: at(10), end: at(11) }.into());
        lay_over(&Shown::Made { calendar_id: "c".into(), fields: new.clone() }, 7, &mut found, &from, &to);
        assert_eq!(hours(&found), [("Design review".into(), 4, 10)]);
        assert_eq!(found[0].event_id, "cera-held-7");
        let mut elsewhere = Vec::new();
        let next_week = to.checked_add(jiff::Span::new().days(1)).expect("later");
        lay_over(&Shown::Made { calendar_id: "c".into(), fields: new }, 7, &mut elsewhere, &next_week, &next_week.checked_add(jiff::Span::new().days(7)).expect("a week"));
        assert!(elsewhere.is_empty(), "not in a week it is not in");
    }

    #[test]
    fn the_toast_names_who_is_told_and_when() {
        let names = |all: &[&str]| all.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        assert_eq!(told_in(&names(&["John Smith"]), 10).as_deref(), Some("John Smith is told in 10 s"));
        assert_eq!(told_in(&names(&["Jane Doe", "John Smith"]), 5).as_deref(), Some("Jane Doe and John Smith are told in 5 s"));
        assert_eq!(told_in(&names(&["A", "B", "C", "D"]), 20).as_deref(), Some("A and 3 others are told in 20 s"));
        assert_eq!(told_in(&[], 10), None);
        assert_eq!(put_back("Standup"), "Put back “Standup”. No one was told");
        assert_eq!(answered_words(Answer::Maybe, "Design sync"), "Answered Maybe to “Design sync”");
        assert_eq!(answer_taken_back(" "), "Took back your answer to the event. No one was told");
    }
}

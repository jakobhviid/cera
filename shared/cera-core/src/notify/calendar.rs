//! Reminders and invitations that notify (DESIGN.md, "Notifications"), decided from the calendar's store alone.
//!
//! A reminder is posted at its time from Proton's alarms as the store keeps them (`OpenAccount::kept_reminders`),
//! once, or again after a Snooze; one missed by more than a minute (asleep, not running) is not posted late, as the
//! web calendar drops it. One the store gets only after its time while Cera looked (an event made elsewhere a moment
//! before its reminder, the change log asked every five minutes with no window in use) is posted when it comes, as
//! long as its event has not begun. It is withdrawn when its event ends, or when its alarm goes from the store (the
//! event moved, deleted or cancelled elsewhere, the reminder taken off).
//!
//! An invitation is posted when the person's own calendar holds an event they are invited to and have not answered,
//! which Proton put there after Cera began watching (so a first run, or a calendar read for the first time, brings
//! up no backlog); it is withdrawn once answered here or elsewhere, cancelled, over or gone.
//!
//! **Nothing here asks Proton.** The store is kept current by the calendar's own steps (each account's timer,
//! `calendar::Background`, a window's first look, `keep_reminders` for the alarms); these only read it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use cera_calendar::alarms::LATE_BY_AT_MOST;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, Zoned};
use mail_stash::stash::WatcherHandle;

use crate::calendar::{self, CalendarKind, DueReminder};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// How long Snooze puts a reminder off (DESIGN.md: "Snooze (5 minutes)").
pub const SNOOZE: SignedDuration = SignedDuration::from_mins(5);

/// How far back the store is read for reminders shown: one shown stays while its alarm is kept, at most this long.
const SHOWN_AT_MOST: SignedDuration = SignedDuration::from_hours(24);

/// How far ahead the store is read for reminders to come, to know when to look next.
const AHEAD: SignedDuration = SignedDuration::from_hours(2);

/// How long the calendar's notifications wait between looks with nothing due sooner: the next event's countdown
/// and the invitations follow the store no later than this.
pub const LOOK_EVERY: Duration = Duration::from_secs(60);

/// A gap between two looks longer than this is Cera not looking (asleep, or a look held up): a reminder whose time
/// fell in it was missed, not kept late.
const LOOKING_GAP: SignedDuration = SignedDuration::from_mins(5);

/// The ID of a reminder's notification: its account, calendar and Proton's ID of the alarm.
pub fn reminder_id(account: &str, calendar_id: &str, alarm_id: &str) -> String {
    format!("reminder/{account}/{calendar_id}/{alarm_id}")
}

/// The ID of an invitation's notification: its account, calendar and Proton's ID of the event.
pub fn invitation_id(account: &str, calendar_id: &str, event_id: &str) -> String {
    format!("invitation/{account}/{calendar_id}/{event_id}")
}

/// What the platform does with a reminder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReminderChange {
    Post(DueReminder),
    Withdraw { calendar_id: String, alarm_id: String },
}

type Key = (String, String);

fn key_of(reminder: &DueReminder) -> Key {
    (reminder.calendar_id.clone(), reminder.alarm_id.clone())
}

/// One account's reminders: what is shown and snoozed, so each look says only what changed.
#[derive(Clone, Debug, Default)]
pub struct Reminders {
    /// Shown, until their event ends.
    shown: BTreeMap<Key, Timestamp>,
    /// Posted once or passed over: never posted again but by a Snooze.
    decided: BTreeSet<Key>,
    /// Put off until then.
    snoozed: BTreeMap<Key, Timestamp>,
    /// Since when the store has been looked at with no gap longer than [`LOOKING_GAP`], and the last look.
    looking_since: Option<Timestamp>,
    looked: Option<Timestamp>,
}

impl Reminders {
    /// The changes at `now` for the reminders the store keeps (`kept`, any order, read from a day back to a while
    /// ahead). One missing from `kept` is gone.
    pub fn update(&mut self, kept: &[DueReminder], now: Timestamp) -> Vec<ReminderChange> {
        if self.looked.is_none_or(|looked| now.duration_since(looked) > LOOKING_GAP) {
            self.looking_since = Some(now);
        }
        self.looked = Some(now);
        let looking_since = self.looking_since.unwrap_or(now);
        let by_key: BTreeMap<Key, &DueReminder> = kept.iter().map(|reminder| (key_of(reminder), reminder)).collect();
        let mut changes = Vec::new();
        let over: Vec<Key> = self
            .shown
            .iter()
            .filter(|(key, ends)| !by_key.contains_key(*key) || **ends <= now)
            .map(|(key, _)| key.clone())
            .collect();
        for key in over {
            self.shown.remove(&key);
            changes.push(ReminderChange::Withdraw { calendar_id: key.0, alarm_id: key.1 });
        }
        // A snooze ends: posted again, unless its event has gone or ended meanwhile.
        let woken: Vec<Key> = self.snoozed.iter().filter(|(_, until)| **until <= now).map(|(key, _)| key.clone()).collect();
        for key in woken {
            self.snoozed.remove(&key);
            if let Some(reminder) = by_key.get(&key).filter(|reminder| reminder.ends_at > now) {
                self.shown.insert(key, reminder.ends_at);
                changes.push(ReminderChange::Post((*reminder).clone()));
            }
        }
        let earliest = now.checked_sub(LATE_BY_AT_MOST).unwrap_or(now);
        let mut due: Vec<&DueReminder> = kept.iter().filter(|reminder| reminder.fires_at <= now && !self.decided.contains(&key_of(reminder))).collect();
        due.sort_by(|first, second| first.fires_at.cmp(&second.fires_at).then_with(|| first.alarm_id.cmp(&second.alarm_id)));
        for reminder in due {
            let key = key_of(reminder);
            self.decided.insert(key.clone());
            // Missed by more than a minute, or for an event over: not posted late. One that fired while the store was
            // looked at and is first seen now was kept late, not missed: posted while its event has not begun.
            let kept_late = reminder.fires_at >= looking_since && reminder.starts_at >= earliest;
            if (reminder.fires_at < earliest && !kept_late) || reminder.ends_at <= now {
                continue;
            }
            self.shown.insert(key, reminder.ends_at);
            changes.push(ReminderChange::Post(reminder.clone()));
        }
        changes
    }

    /// Snooze: the reminder is withdrawn by the platform (its button took it away) and posted again after
    /// [`SNOOZE`].
    pub fn snooze(&mut self, calendar_id: &str, alarm_id: &str, now: Timestamp) {
        let key = (calendar_id.to_owned(), alarm_id.to_owned());
        self.shown.remove(&key);
        self.decided.insert(key.clone());
        self.snoozed.insert(key, now.checked_add(SNOOZE).unwrap_or(now));
    }

    /// What is handed to the system ahead at `now`, so it fires though Cera has quit (the Mac's): each of `kept`
    /// firing after `now` not decided yet, at its time, and each snoozed, at its snooze's end while its event has not
    /// ended by then; soonest first.
    pub fn ahead(&self, kept: &[DueReminder], now: Timestamp) -> Vec<(DueReminder, Timestamp)> {
        let mut ahead: Vec<(DueReminder, Timestamp)> = kept
            .iter()
            .filter(|reminder| reminder.fires_at > now && !self.decided.contains(&key_of(reminder)))
            .map(|reminder| (reminder.clone(), reminder.fires_at))
            .collect();
        for (key, until) in &self.snoozed {
            if let Some(reminder) = kept.iter().find(|reminder| key_of(reminder) == *key && reminder.ends_at > *until) {
                ahead.push((reminder.clone(), *until));
            }
        }
        ahead.sort_by(|first, second| first.1.cmp(&second.1).then_with(|| first.0.alarm_id.cmp(&second.0.alarm_id)));
        ahead
    }

    /// When something next changes for `kept` after `now`: a reminder fires, a snooze ends, or an event shown ends.
    pub fn next_change(&self, kept: &[DueReminder], now: Timestamp) -> Option<Timestamp> {
        let firing = kept.iter().filter(|reminder| reminder.fires_at > now && !self.decided.contains(&key_of(reminder))).map(|reminder| reminder.fires_at);
        let snoozed = self.snoozed.values().copied();
        let ending = self.shown.values().copied().filter(|ends| *ends > now);
        firing.chain(snoozed).chain(ending).min()
    }
}

/// The meeting link a reminder posted at `now` offers as Join: as the tray and the popover offer it, from ten minutes
/// before its event starts until it ends (DESIGN.md, "Join Meeting"; `cera_core::tray::JOIN_BEFORE_MINUTES`).
pub fn join_offered(reminder: &DueReminder, now: Timestamp) -> Option<&str> {
    let opens = reminder.starts_at.as_second() - crate::tray::JOIN_BEFORE_MINUTES * 60;
    let open = !reminder.all_day && now.as_second() >= opens && now < reminder.ends_at;
    reminder.link.as_deref().filter(|_| open)
}

/// "In 10 minutes · Room 4", "Now", "Tomorrow": a reminder's body (DESIGN.md), `zone` the person's for an all-day
/// event's day.
pub fn reminder_body(reminder: &DueReminder, now: Timestamp, zone: &TimeZone) -> String {
    let when = if reminder.all_day {
        let (day, today) = (reminder.starts_at.to_zoned(zone.clone()).date(), now.to_zoned(zone.clone()).date());
        match (day - today).get_days() {
            ..=0 => "Today".to_owned(),
            1 => "Tomorrow".to_owned(),
            days => format!("In {days} days"),
        }
    } else {
        starts_in(reminder.starts_at, now)
    };
    // A place that is only the meeting's link (which may carry its password) is never said: the meeting is named by its
    // service instead ("In 10 minutes · Zoom Meeting"), as the event's card names it.
    let link = reminder.link.as_deref();
    let place = reminder.location.as_deref().and_then(|place| cera_calendar::links::place_shown(place, link));
    match (place, link) {
        (Some(place), _) => format!("{when} · {place}"),
        (None, Some(link)) if reminder.location.as_deref().is_some_and(|place| !place.trim().is_empty()) => format!("{when} · {}", cera_calendar::links::service_name(link)),
        _ => when,
    }
}

/// "Now", "In 1 minute", "In 10 minutes", "In 1 hour", "In 1 hour 30 minutes", "In 2 days".
pub fn starts_in(start: Timestamp, now: Timestamp) -> String {
    let minutes = (start.as_second() - now.as_second() + 59).div_euclid(60);
    let plural = |count: i64, one: &str| if count == 1 { format!("1 {one}") } else { format!("{count} {one}s") };
    match minutes {
        ..=0 => "Now".to_owned(),
        1..=59 => format!("In {}", plural(minutes, "minute")),
        60..=1439 if minutes % 60 == 0 => format!("In {}", plural(minutes / 60, "hour")),
        60..=1439 => format!("In {} {}", plural(minutes / 60, "hour"), plural(minutes % 60, "minute")),
        _ => format!("In {}", plural(minutes / 1440, "day")),
    }
}

/// An invitation waiting for the person's answer, as the store has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub calendar_id: String,
    pub event_id: String,
    pub title: String,
    /// Who invited them: the name the invitation gives, and their address, named by [`invitation_title`].
    pub organizer: Option<crate::invitations::Person>,
    /// Its first occurrence not over.
    pub start: Zoned,
    pub all_day: bool,
    /// When Proton put it in the calendar (seconds since the Unix epoch).
    pub created: i64,
}

/// "Anna invited you to Design review" (DESIGN.md): the organiser by the card's name where their address is on one of
/// `names`' cards (the account `user_id`'s first, `crate::card_names`), else the name the invitation gives, else their
/// address.
pub fn invitation_title(waiting: &Waiting, names: &crate::card_names::CardNames, user_id: &str) -> String {
    let title = if waiting.title.trim().is_empty() { "an event" } else { waiting.title.trim() };
    let organizer = waiting.organizer.as_ref().map(|person| {
        let name = names.name(Some(user_id), person.name.as_deref().unwrap_or_default(), &person.email);
        if name.is_empty() { person.email.trim().to_owned() } else { name }
    });
    match organizer.filter(|name| !name.is_empty()) {
        Some(name) => format!("{name} invited you to {title}"),
        None => format!("You are invited to {title}"),
    }
}

/// What the platform does with an invitation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InvitationChange {
    Post(Waiting),
    Withdraw { calendar_id: String, event_id: String },
}

/// One account's invitations: what is shown, so each look says only what changed.
#[derive(Clone, Debug, Default)]
pub struct Invitations {
    shown: BTreeSet<Key>,
    /// Posted once or passed over: an invitation is posted at most once.
    decided: BTreeSet<Key>,
}

impl Invitations {
    /// The changes for the invitations waiting now (`waiting`, any order), posting those Proton put in the calendar
    /// from `since` on.
    pub fn update(&mut self, waiting: &[Waiting], since: i64) -> Vec<InvitationChange> {
        let now: BTreeSet<Key> = waiting.iter().map(|waiting| (waiting.calendar_id.clone(), waiting.event_id.clone())).collect();
        let mut changes = Vec::new();
        let answered: Vec<Key> = self.shown.iter().filter(|key| !now.contains(*key)).cloned().collect();
        for key in answered {
            self.shown.remove(&key);
            changes.push(InvitationChange::Withdraw { calendar_id: key.0, event_id: key.1 });
        }
        let mut new: Vec<&Waiting> = waiting.iter().filter(|waiting| !self.decided.contains(&(waiting.calendar_id.clone(), waiting.event_id.clone()))).collect();
        new.sort_by(|first, second| first.created.cmp(&second.created).then_with(|| first.event_id.cmp(&second.event_id)));
        for waiting in new {
            let key = (waiting.calendar_id.clone(), waiting.event_id.clone());
            self.decided.insert(key.clone());
            if waiting.created >= since {
                self.shown.insert(key);
                changes.push(InvitationChange::Post(waiting.clone()));
            }
        }
        changes
    }

    /// The newest time decided on, from which the next run takes up.
    pub fn newest(&self, waiting: &[Waiting]) -> Option<i64> {
        waiting
            .iter()
            .filter(|waiting| self.decided.contains(&(waiting.calendar_id.clone(), waiting.event_id.clone())))
            .map(|waiting| waiting.created)
            .max()
    }
}

/// How far ahead invitations are looked for in the store: as far as the Calendar window reads them.
const INVITATIONS_AHEAD: SignedDuration = SignedDuration::from_hours(24 * calendar::INVITATIONS_AHEAD_DAYS);

impl OpenAccount {
    /// The invitations waiting for the person's answer in their own calendars, as the store holds them: each event
    /// once, at its first occurrence not over, **with no request to Proton** (`loaded_occurrences`). A calendar no
    /// window has read says none.
    pub async fn kept_invitations(&self, now: &Zoned) -> Result<Vec<Waiting>, MailError> {
        let own: Vec<_> = self.kept_calendars().await.into_iter().filter(|calendar| calendar.kind == CalendarKind::Mine).collect();
        if own.is_empty() {
            return Ok(Vec::new());
        }
        let loaded = self.loaded_occurrences(&own, now.time_zone()).await?;
        let until = now.timestamp().checked_add(INVITATIONS_AHEAD).map_err(sdk)?;
        let mut seen = BTreeSet::new();
        let mut found = Vec::new();
        for occurrence in loaded.occurrences {
            if !calendar::waiting(&occurrence, now) || !seen.insert((occurrence.calendar_id.clone(), occurrence.event_id.clone())) {
                continue;
            }
            use cera_calendar::recurrence::When;
            let (start, all_day) = match &occurrence.occurrence.when {
                When::Timed { start, .. } => (start.clone(), false),
                When::AllDay { first, .. } => (first.to_zoned(now.time_zone().clone()).map_err(sdk)?, true),
            };
            if start.timestamp() > until {
                continue;
            }
            found.push(Waiting {
                calendar_id: occurrence.calendar_id,
                event_id: occurrence.event_id,
                title: occurrence.summary,
                organizer: occurrence.organizer,
                start,
                all_day,
                created: occurrence.created,
            });
        }
        Ok(found)
    }

    /// The calendar's notifications for this account, following its store: [`CalendarNotifier::next`] says what to
    /// post and withdraw. `reminders` and `invitations` say which of the two the person wants.
    pub async fn calendar_notifier(self: &Arc<Self>, reminders: bool, invitations: bool) -> Result<CalendarNotifier, MailError> {
        let store = self.watch_calendar_store().await?;
        let mut tether = self.context().user_stash().connection();
        let since = match super::kept_since_of(&mut tether, INVITATIONS).await? {
            Some(since) => since,
            None => {
                let now = Timestamp::now().as_second();
                super::keep_since_of(&mut tether, INVITATIONS, now).await?;
                now
            }
        };
        Ok(CalendarNotifier {
            account: Arc::clone(self),
            store,
            reminders: Reminders::default(),
            invitations: Invitations::default(),
            want_reminders: reminders,
            want_invitations: invitations,
            since,
            kept: Vec::new(),
        })
    }
}

/// What the kept `since` of invitations is called among the notifications' kept times.
const INVITATIONS: &str = "invitations";

/// What changed for one look of the calendar's notifications.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarChanges {
    pub reminders: Vec<ReminderChange>,
    pub invitations: Vec<InvitationChange>,
}

impl CalendarChanges {
    pub fn is_empty(&self) -> bool {
        self.reminders.is_empty() && self.invitations.is_empty()
    }
}

/// One account's reminders and invitations, following its calendar store.
pub struct CalendarNotifier {
    account: Arc<OpenAccount>,
    /// Rings on each change to the events kept.
    store: WatcherHandle,
    reminders: Reminders,
    invitations: Invitations,
    want_reminders: bool,
    want_invitations: bool,
    /// Invitations put in a calendar from then on are news.
    since: i64,
    /// The reminders the last look read, to know when to look next.
    kept: Vec<DueReminder>,
}

impl CalendarNotifier {
    /// Looks at the store now: what to post and withdraw. Reads only.
    pub async fn look(&mut self) -> Result<CalendarChanges, MailError> {
        self.look_at(Timestamp::now()).await
    }

    /// Looks at the store as at `now` ([`Self::look`]), so a test can play looks over minutes in a moment.
    pub async fn look_at(&mut self, now: Timestamp) -> Result<CalendarChanges, MailError> {
        let zone = TimeZone::system();
        let mut changes = CalendarChanges::default();
        let calendars: Vec<String> = self.account.kept_calendars().await.into_iter().map(|calendar| calendar.id).collect();
        self.kept = if self.want_reminders {
            let from = now.checked_sub(SHOWN_AT_MOST).map_err(sdk)?;
            let to = now.checked_add(AHEAD).map_err(sdk)?;
            self.account.kept_reminders(&calendars, from, to).await?
        } else {
            Vec::new()
        };
        changes.reminders = self.reminders.update(&self.kept, now);
        let waiting = if self.want_invitations { self.account.kept_invitations(&now.to_zoned(zone)).await? } else { Vec::new() };
        changes.invitations = self.invitations.update(&waiting, self.since);
        if let Some(newest) = self.invitations.newest(&waiting).filter(|newest| newest + 1 > self.since) {
            let mut tether = self.account.context().user_stash().connection();
            super::keep_since_of(&mut tether, INVITATIONS, newest + 1).await?;
            self.since = newest + 1;
        }
        Ok(changes)
    }

    /// The reminders to hand to the system ahead at `now`, up to `horizon` after it (the Mac's 24 hours,
    /// [`Reminders::ahead`]): read from the store only, none while reminders are off.
    pub async fn ahead(&self, now: Timestamp, horizon: SignedDuration) -> Result<Vec<(DueReminder, Timestamp)>, MailError> {
        if !self.want_reminders {
            return Ok(Vec::new());
        }
        let calendars: Vec<String> = self.account.kept_calendars().await.into_iter().map(|calendar| calendar.id).collect();
        let from = now.checked_sub(SHOWN_AT_MOST).map_err(sdk)?;
        let to = now.checked_add(horizon).map_err(sdk)?;
        let kept = self.account.kept_reminders(&calendars, from, to).await?;
        Ok(self.reminders.ahead(&kept, now))
    }

    /// Waits ([`Self::wait`]), then looks ([`Self::look`]). Changes that come in a burst make one look.
    pub async fn next(&mut self) -> Result<CalendarChanges, MailError> {
        self.wait().await;
        self.look().await
    }

    /// Waits until something may have changed: the store changed, a reminder is due or a shown one's event ends, or
    /// [`LOOK_EVERY`] passed. Safe to drop unfinished (a `select!` beside a platform's commands).
    pub async fn wait(&mut self) {
        let now = Timestamp::now();
        let wait = self
            .reminders
            .next_change(&self.kept, now)
            .map(|at| Duration::from_secs(u64::try_from((at.as_second() - now.as_second()).max(0)).unwrap_or(0)))
            .map_or(LOOK_EVERY, |until| until.min(LOOK_EVERY));
        tokio::select! {
            _ = self.store.receiver.recv_async() => {}
            () = tokio::time::sleep(wait) => {}
        }
        while self.store.receiver.try_recv().is_ok() {}
    }

    /// Snoozes a reminder shown (its button): posted again after [`SNOOZE`].
    pub fn snooze(&mut self, calendar_id: &str, alarm_id: &str) {
        self.reminders.snooze(calendar_id, alarm_id, Timestamp::now());
    }

    /// Which of the two the person wants, changed in Preferences: one turned off withdraws what it showed at the next
    /// look.
    pub fn want(&mut self, reminders: bool, invitations: bool) {
        self.want_reminders = reminders;
        self.want_invitations = invitations;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(minutes: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + minutes * 60).unwrap()
    }

    fn reminder(alarm: &str, fires: i64, starts: i64) -> DueReminder {
        DueReminder {
            calendar_id: "c".into(),
            event_id: "e".into(),
            alarm_id: alarm.into(),
            fires_at: at(fires),
            starts_at: at(starts),
            ends_at: at(starts + 60),
            all_day: false,
            title: "Design review".into(),
            location: Some("Room 4".into()),
            link: None,
        }
    }

    fn posted(changes: &[ReminderChange]) -> Vec<String> {
        changes.iter().filter_map(|change| if let ReminderChange::Post(reminder) = change { Some(reminder.alarm_id.clone()) } else { None }).collect()
    }

    #[test]
    fn a_reminder_is_posted_at_its_time_once() {
        let mut reminders = Reminders::default();
        let kept = [reminder("a", 10, 20)];
        assert!(reminders.update(&kept, at(9)).is_empty(), "not yet");
        assert_eq!(reminders.next_change(&kept, at(9)), Some(at(10)));
        assert_eq!(posted(&reminders.update(&kept, at(10))), ["a"]);
        assert!(reminders.update(&kept, at(11)).is_empty(), "once");
    }

    #[test]
    fn ahead_are_those_still_to_fire_and_those_snoozed() {
        let mut reminders = Reminders::default();
        let kept = [reminder("a", 10, 20), reminder("b", 30, 40)];
        let alarms = |ahead: Vec<(DueReminder, Timestamp)>| ahead.into_iter().map(|(reminder, at)| (reminder.alarm_id, at)).collect::<Vec<_>>();
        assert_eq!(alarms(reminders.ahead(&kept, at(9))), [("a".to_owned(), at(10)), ("b".to_owned(), at(30))]);
        assert_eq!(posted(&reminders.update(&kept, at(10))), ["a"]);
        assert_eq!(alarms(reminders.ahead(&kept, at(10))), [("b".to_owned(), at(30))], "posted: no longer ahead");
        reminders.snooze("c", "a", at(11));
        assert_eq!(alarms(reminders.ahead(&kept, at(11))), [("a".to_owned(), at(16)), ("b".to_owned(), at(30))], "snoozed: at its end");
    }

    #[test]
    fn an_event_already_over_is_not_posted() {
        let mut reminders = Reminders::default();
        let kept = [reminder("a", 60, 0)];
        assert!(reminders.update(&kept, at(60)).is_empty(), "its event ends at 60");
        assert!(reminders.update(&kept, at(61)).is_empty(), "not later either");
    }

    #[test]
    fn an_all_day_reminder_posts_and_goes_at_the_end_of_its_day() {
        let mut reminders = Reminders::default();
        let all_day = DueReminder {
            alarm_id: "all-day".into(),
            fires_at: "2027-01-12T22:45:00Z".parse().unwrap(),
            starts_at: "2027-01-13T00:00:00Z".parse().unwrap(),
            ends_at: "2027-01-14T00:00:00Z".parse().unwrap(),
            all_day: true,
            location: None,
            ..reminder("all-day", 0, 0)
        };
        let kept = [all_day];
        assert_eq!(reminder_body(&kept[0], kept[0].fires_at, &TimeZone::UTC), "Tomorrow");
        assert_eq!(reminder_body(&kept[0], kept[0].starts_at, &TimeZone::UTC), "Today");
        assert_eq!(posted(&reminders.update(&kept, kept[0].fires_at)), ["all-day"]);
        assert_eq!(
            reminders.update(&kept, kept[0].ends_at),
            [ReminderChange::Withdraw { calendar_id: "c".into(), alarm_id: "all-day".into() }]
        );
    }

    #[test]
    fn a_repeating_event_posts_its_next_occurrence() {
        let first = reminder("first", 10, 20);
        let next = DueReminder {
            alarm_id: "next".into(),
            fires_at: at(20),
            starts_at: at(30),
            ends_at: at(90),
            ..first.clone()
        };
        let kept = [first, next];
        let mut reminders = Reminders::default();
        assert_eq!(posted(&reminders.update(&kept, at(10))), ["first"]);
        assert_eq!(reminders.next_change(&kept, at(10)), Some(at(20)), "the next occurrence");
        assert_eq!(posted(&reminders.update(&kept, at(20))), ["next"]);
        assert_eq!(
            reminders.update(&kept, at(80)),
            [ReminderChange::Withdraw { calendar_id: "c".into(), alarm_id: "first".into() }]
        );
    }

    #[test]
    fn a_reminder_crosses_a_copenhagen_dst_change() {
        let zone = TimeZone::get("Europe/Copenhagen").unwrap();
        let alarm = cera_calendar::alarms::Alarm {
            id: "dst".into(),
            calendar_id: "c".into(),
            event_id: "e".into(),
            fires_at: "2026-03-28T09:00:00Z".parse().unwrap(),
            trigger: "-P1D".into(),
        };
        let starts_at = alarm.event_start(&zone).unwrap();
        assert_eq!(starts_at, "2026-03-29T08:00:00Z".parse().unwrap());
        let due = DueReminder {
            alarm_id: alarm.id,
            fires_at: alarm.fires_at,
            starts_at,
            ends_at: starts_at.checked_add(SignedDuration::from_hours(1)).unwrap(),
            ..reminder("dst", 0, 0)
        };
        let kept = [due];
        let mut reminders = Reminders::default();
        assert_eq!(posted(&reminders.update(&kept, kept[0].fires_at)), ["dst"]);
        assert_eq!(reminders.next_change(&kept, kept[0].fires_at), Some(kept[0].ends_at));
        assert_eq!(
            reminders.update(&kept, kept[0].ends_at),
            [ReminderChange::Withdraw { calendar_id: "c".into(), alarm_id: "dst".into() }]
        );
    }

    #[test]
    fn one_missed_by_more_than_a_minute_is_not_posted_late() {
        let mut reminders = Reminders::default();
        assert!(reminders.update(&[reminder("a", 10, 20)], at(12)).is_empty());
        assert!(reminders.update(&[reminder("a", 10, 20)], at(13)).is_empty(), "nor later");
    }

    #[test]
    fn one_kept_after_its_time_while_looking_is_posted_when_it_comes() {
        let mut reminders = Reminders::default();
        for minute in 0..5 {
            assert!(reminders.update(&[], at(minute)).is_empty());
        }
        let kept = [reminder("late", 2, 8), reminder("begun", 1, 3)];
        assert_eq!(posted(&reminders.update(&kept, at(5))), ["late"], "its event not begun; the other's has");
        assert!(reminders.update(&kept, at(6)).is_empty(), "once");
    }

    #[test]
    fn one_whose_time_fell_in_a_gap_between_looks_was_missed() {
        let mut reminders = Reminders::default();
        assert!(reminders.update(&[], at(0)).is_empty());
        assert!(reminders.update(&[reminder("asleep", 10, 30)], at(20)).is_empty(), "asleep from 0 to 20");
        let kept = [reminder("asleep", 10, 30), reminder("since", 22, 30)];
        assert_eq!(posted(&reminders.update(&kept, at(24))), ["since"], "looking again since 20");
    }

    #[test]
    fn a_reminder_goes_when_its_event_ends_or_its_alarm_goes() {
        let mut reminders = Reminders::default();
        let kept = [reminder("a", 10, 20), reminder("b", 10, 20)];
        assert_eq!(posted(&reminders.update(&kept, at(10))), ["a", "b"], "two reminders on one event");
        let withdrawn = reminders.update(&kept[..1], at(11));
        assert_eq!(withdrawn, [ReminderChange::Withdraw { calendar_id: "c".into(), alarm_id: "b".into() }], "moved or deleted elsewhere");
        assert_eq!(reminders.next_change(&kept[..1], at(11)), Some(at(80)), "its end");
        assert_eq!(reminders.update(&kept[..1], at(80)), [ReminderChange::Withdraw { calendar_id: "c".into(), alarm_id: "a".into() }]);
    }

    #[test]
    fn snooze_posts_it_again_five_minutes_later() {
        let mut reminders = Reminders::default();
        let kept = [reminder("a", 10, 20)];
        reminders.update(&kept, at(10));
        reminders.snooze("c", "a", at(11));
        assert!(reminders.update(&kept, at(12)).is_empty(), "snoozed");
        assert_eq!(reminders.next_change(&kept, at(12)), Some(at(16)));
        assert_eq!(posted(&reminders.update(&kept, at(16))), ["a"]);
        reminders.snooze("c", "a", at(16));
        assert!(reminders.update(&[], at(21)).is_empty(), "deleted while snoozed: not posted again");
    }

    #[test]
    fn join_is_offered_as_the_tray_offers_it() {
        let meeting = DueReminder { link: Some("https://meet.proton.me/join/x".into()), ..reminder("a", 0, 20) };
        assert_eq!(join_offered(&meeting, at(9)), None, "eleven minutes before");
        assert_eq!(join_offered(&meeting, at(10)), Some("https://meet.proton.me/join/x"), "ten minutes before");
        assert_eq!(join_offered(&meeting, at(80)), None, "over");
        assert_eq!(join_offered(&reminder("a", 10, 20), at(15)), None, "no link");
    }

    #[test]
    fn a_reminders_words() {
        let zone = TimeZone::UTC;
        assert_eq!(reminder_body(&reminder("a", 10, 20), at(10), &zone), "In 10 minutes · Room 4");
        assert_eq!(reminder_body(&DueReminder { location: None, ..reminder("a", 10, 20) }, at(20), &zone), "Now");
        // A place that is only the meeting's link, which may carry its password, is never said: the service is.
        let link = "https://us02web.zoom.us/j/81234567890?pwd=secret";
        let online = DueReminder { location: Some(link.to_owned()), link: Some(link.to_owned()), ..reminder("a", 10, 20) };
        assert_eq!(reminder_body(&online, at(10), &zone), "In 10 minutes · Zoom Meeting");
        let unknown = "https://talk.acme.example/call/abc?password=secret";
        let online = DueReminder { location: Some(unknown.to_owned()), link: Some(unknown.to_owned()), ..reminder("a", 10, 20) };
        assert_eq!(reminder_body(&online, at(10), &zone), "In 10 minutes · Meeting on talk.acme.example");
        let with_room = DueReminder { link: Some(link.to_owned()), ..reminder("a", 10, 20) };
        assert_eq!(reminder_body(&with_room, at(10), &zone), "In 10 minutes · Room 4", "a room with a link in the notes");
        assert_eq!(starts_in(at(1), at(0)), "In 1 minute");
        assert_eq!(starts_in(at(60), at(0)), "In 1 hour");
        assert_eq!(starts_in(at(90), at(0)), "In 1 hour 30 minutes");
        assert_eq!(starts_in(at(24 * 60), at(0)), "In 1 day");
        assert_eq!(starts_in(at(0).checked_add(SignedDuration::from_secs(30)).unwrap(), at(0)), "In 1 minute", "rounded up");
        let all_day = DueReminder { all_day: true, starts_at: "2027-01-13T00:00:00Z".parse().unwrap(), location: None, ..reminder("a", 0, 0) };
        assert_eq!(reminder_body(&all_day, "2027-01-12T09:00:00Z".parse().unwrap(), &zone), "Tomorrow");
        assert_eq!(reminder_body(&all_day, "2027-01-13T09:00:00Z".parse().unwrap(), &zone), "Today");
    }

    fn waiting(event: &str, created: i64) -> Waiting {
        Waiting {
            calendar_id: "c".into(),
            event_id: event.into(),
            title: "Design review".into(),
            organizer: Some(crate::invitations::Person { name: Some("Anna".into()), email: "anna@example.org".into() }),
            start: "2027-01-13T09:00:00[UTC]".parse().unwrap(),
            all_day: false,
            created,
        }
    }

    #[test]
    fn a_new_invitation_is_posted_once_and_a_backlog_is_not() {
        let mut invitations = Invitations::default();
        let changes = invitations.update(&[waiting("old", 50), waiting("new", 150)], 100);
        assert_eq!(changes, [InvitationChange::Post(waiting("new", 150))]);
        assert!(invitations.update(&[waiting("old", 50), waiting("new", 150)], 100).is_empty());
        assert_eq!(invitations.newest(&[waiting("old", 50), waiting("new", 150)]), Some(150));
    }

    #[test]
    fn an_invitation_answered_before_the_first_look_is_not_posted() {
        let mut invitations = Invitations::default();
        // kept_invitations leaves an answered event out of `waiting`, as it does for cancelled, over or gone events.
        assert!(invitations.update(&[], 100).is_empty());
        assert!(invitations.update(&[], 100).is_empty(), "still answered");
    }

    #[test]
    fn an_invitation_answered_elsewhere_is_withdrawn() {
        let mut invitations = Invitations::default();
        invitations.update(&[waiting("new", 150)], 100);
        assert_eq!(invitations.update(&[], 100), [InvitationChange::Withdraw { calendar_id: "c".into(), event_id: "new".into() }]);
        assert!(invitations.update(&[waiting("new", 150)], 100).is_empty(), "waiting again is not news");
    }

    #[test]
    fn an_invitations_words() {
        let none = crate::card_names::CardNames::default();
        assert_eq!(invitation_title(&waiting("e", 0), &none, "u"), "Anna invited you to Design review");
        assert_eq!(invitation_title(&Waiting { organizer: None, title: " ".into(), ..waiting("e", 0) }, &none, "u"), "You are invited to an event");
        // The organiser by the card's name where their address is on one, else their address when the event names none.
        let card = crate::contacts::ContactRow { id: 1, name: "Prof. Anna Berg".into(), emails: vec!["Anna@Example.org".into()] };
        let names = crate::card_names::CardNames::of([("u".to_owned(), vec![card])]);
        assert_eq!(invitation_title(&waiting("e", 0), &names, "u"), "Prof. Anna Berg invited you to Design review");
        let nameless = Waiting { organizer: Some(crate::invitations::Person { name: None, email: "bob@example.org".into() }), ..waiting("e", 0) };
        assert_eq!(invitation_title(&nameless, &names, "u"), "bob@example.org invited you to Design review");
    }

    #[test]
    fn ids_are_the_account_and_protons_ids() {
        assert_eq!(reminder_id("u1", "c1", "a1"), "reminder/u1/c1/a1");
        assert_eq!(invitation_id("u1", "c1", "e1"), "invitation/u1/c1/e1");
    }
}

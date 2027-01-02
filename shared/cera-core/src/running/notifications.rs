//! Each open account's notifications followed, for as long as Cera runs with it open (DESIGN.md, "Notifications"):
//! the mail notifier and the calendar's (`crate::notify`), each looked at when its store rings, and the reminders'
//! alarms kept. What to post and withdraw is told to the platform, which posts it (GNOME's `gio::Notification`, the
//! Mac's core process's `UNUserNotificationCenter`); reading asks Proton nothing (`tests/core/guard.rs`,
//! `deciding_notifications_asks_nothing`). The one fetch is the reminders' own step ([`keep_reminders`]). Where the
//! system keeps notifications for later (the Mac's), the next day of reminders is handed to it ahead ([`Posting`],
//! [`Told::Ahead`]), so they fire though Cera has quit.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use jiff::{SignedDuration, Timestamp};

use crate::calendar::DueReminder;
use crate::core::OpenAccount;
use crate::invite_names::{InviteName, Mail, read_subject};
use crate::notify::calendar::{CalendarChanges, ReminderChange, reminder_id};
use crate::notify::once::Once;
use crate::notify::{Change, Choices};

/// How far ahead reminders are handed to the system where it keeps them (the Mac's), so they fire though Cera has
/// quit (docs/design/mac.md, 3.8).
pub const AHEAD: SignedDuration = SignedDuration::from_hours(24);

/// How the platform shows what an account's loop tells it.
#[derive(Clone, Debug, Default)]
pub struct Posting {
    /// Each message its own notification, grouped by the platform by conversation, never a summary (the Mac's).
    pub each_alone: bool,
    /// How far ahead reminders are handed to the system ([`Told::Ahead`]); none where it keeps none (GNOME).
    pub ahead: Option<SignedDuration>,
    /// The notifications the system shows or holds already, from an earlier run, by ID: a reminder among them was
    /// handed to it ahead, so it is not posted again at its time.
    pub shown: BTreeSet<String>,
}

impl Posting {
    /// GNOME's: many at once make a summary, nothing handed ahead.
    pub fn gnome() -> Self {
        Self::default()
    }

    /// The Mac's: each message alone, the next [`AHEAD`] of reminders handed to the system, and what it shows or
    /// holds already from an earlier run.
    pub fn mac(shown: BTreeSet<String>) -> Self {
        Self { each_alone: true, ahead: Some(AHEAD), shown }
    }
}

/// How often the reminders' fetching step may run for an account at most: it asks only once a calendar's kept span
/// runs out, and waits this long after a try that failed (offline).
pub const KEEP_EVERY: Duration = Duration::from_secs(5 * 60);

/// How long an account's loop waits after a look at the store failed, so a broken store does not spin.
pub const AFTER_A_FAILURE: Duration = Duration::from_secs(30);

/// What the platform asks of an account's loop.
#[derive(Clone, Debug)]
pub enum Ask {
    /// The person changed the account's new-mail notifications.
    Choices(Choices),
    /// Reminders and invitations on or off (for every account).
    Want { reminders: bool, invitations: bool },
    /// A reminder's Snooze.
    Snooze { calendar_id: String, alarm_id: String },
    /// The conversation open and in front of the person, if it is this account's: new mail in it does not notify.
    Focus(Option<u64>),
}

/// What an account's loop tells the platform to post and withdraw.
#[derive(Debug)]
pub enum Told {
    Mail(Vec<Change>),
    Calendar(CalendarChanges),
    /// The reminders the system holds ahead, each at its time: the whole set now, in place of the last
    /// ([`Posting::ahead`]). One posted at its time while in the set is not told again (the system shows it).
    Ahead(Vec<(DueReminder, Timestamp)>),
}

/// What is handed to the system ahead, and what it showed before this run, so a reminder it fires is not posted too.
#[derive(Debug, Default)]
struct Handed {
    ahead: Vec<(DueReminder, Timestamp)>,
    shown: BTreeSet<String>,
}

impl Handed {
    /// `changes` less the reminders the system shows itself: those handed to it ahead whose time has come (a snooze's
    /// end too), and those it shows or holds from an earlier run.
    fn not_handed(&mut self, user_id: &str, mut changes: CalendarChanges, now: Timestamp) -> CalendarChanges {
        changes.reminders.retain(|change| {
            let ReminderChange::Post(reminder) = change else { return true };
            let id = reminder_id(user_id, &reminder.calendar_id, &reminder.alarm_id);
            let handed = self.ahead.iter().any(|(ahead, at)| {
                (&ahead.calendar_id, &ahead.alarm_id) == (&reminder.calendar_id, &reminder.alarm_id) && *at <= now
            });
            !(handed || self.shown.remove(&id))
        });
        changes
    }
}

/// Follows `open`'s notifications (`user_id`'s), reminders and invitations wanted as `reminders` and `invitations`
/// say, telling `told` each change; ends when `asked` or `told` closes.
pub async fn follow(
    open: Arc<OpenAccount>,
    user_id: String,
    (reminders, invitations): (bool, bool),
    posting: Posting,
    mut asked: tokio::sync::mpsc::UnboundedReceiver<Ask>,
    told: tokio::sync::mpsc::UnboundedSender<(String, Told)>,
) {
    let choices = open.notification_choices().await.unwrap_or_else(|error| {
        tracing::warn!(%error, "the notification settings could not be read");
        Choices::default()
    });
    // The mail notifications an earlier run posted that the system still shows (the Mac's keeps them): withdrawn by
    // this run once read, moved or gone, as its own are.
    let earlier: BTreeSet<String> = posting
        .shown
        .iter()
        .filter_map(|id| id.strip_prefix(&format!("mail/{user_id}/")).map(str::to_owned))
        .collect();
    let mut mail = match open.mail_notifier(&choices).await {
        Ok(mail) if posting.each_alone => mail.each_alone().earlier(earlier),
        Ok(mail) => mail,
        Err(error) => return tracing::warn!(%error, "new mail cannot notify"),
    };
    let mut handed = Handed { ahead: Vec::new(), shown: posting.shown.clone() };
    let mut reminders = reminders;
    let mut calendar = match open.calendar_notifier(reminders, invitations).await {
        Ok(calendar) => calendar,
        Err(error) => return tracing::warn!(%error, "the calendar cannot notify"),
    };
    let mut kept_at: Option<Instant> = None;
    let mut once = Once::default();
    tracing::info!(since = mail.watch().since, places = mail.watch().places.len(), "notifications follow an account");
    loop {
        tokio::select! {
            () = mail.wait() => match mail.look().await {
                Ok(mut changes) if !changes.is_empty() => {
                    tracing::info!(changes = changes.len(), "new mail's notifications change");
                    name_invitations(&open, &mut changes).await;
                    let changes = once.mail(changes, Timestamp::now());
                    if changes.is_empty() {
                        continue;
                    }
                    if told.send((user_id.clone(), Told::Mail(changes))).is_err() {
                        return;
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%error, "new mail could not be looked at");
                    tokio::time::sleep(AFTER_A_FAILURE).await;
                }
            },
            () = calendar.wait() => {
                if reminders && kept_at.is_none_or(|at| at.elapsed() >= KEEP_EVERY) {
                    kept_at = keep_reminders(&open).await.or(kept_at);
                }
                let now = Timestamp::now();
                match calendar.look_at(now).await {
                    Ok(changes) => {
                        let changes = if posting.ahead.is_some() { handed.not_handed(&user_id, changes, now) } else { changes };
                        // An invitation's notice replaces its mail's, or the mail's is named now the store holds the event.
                        let mut mail_changes = once.calendar(&changes);
                        mail_changes.extend(name_pending(&open, &mut once, now).await);
                        if !mail_changes.is_empty() && told.send((user_id.clone(), Told::Mail(mail_changes))).is_err() {
                            return;
                        }
                        if !changes.is_empty() {
                            tracing::info!(reminders = changes.reminders.len(), invitations = changes.invitations.len(), "the calendar's notifications change");
                            if told.send((user_id.clone(), Told::Calendar(changes))).is_err() {
                                return;
                            }
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, "the calendar's notifications could not be looked at");
                        tokio::time::sleep(AFTER_A_FAILURE).await;
                        continue;
                    }
                }
                if let Some(horizon) = posting.ahead {
                    match calendar.ahead(now, horizon).await {
                        Ok(ahead) if ahead != handed.ahead => {
                            handed.ahead.clone_from(&ahead);
                            if told.send((user_id.clone(), Told::Ahead(ahead))).is_err() {
                                return;
                            }
                        }
                        Ok(_) => {}
                        Err(error) => tracing::warn!(%error, "the reminders ahead could not be read"),
                    }
                }
            },
            ask = asked.recv() => match ask {
                None => return,
                Some(Ask::Choices(new)) => {
                    match open.watched_places(&new).await {
                        Ok(places) => mail.set_places(places),
                        Err(error) => tracing::warn!(%error, "the places to notify of could not be read"),
                    }
                }
                Some(Ask::Focus(thread)) => mail.focus(thread),
                Some(Ask::Want { reminders: on, invitations }) => {
                    calendar.want(on, invitations);
                    reminders = on;
                }
                Some(Ask::Snooze { calendar_id, alarm_id }) => {
                    calendar.snooze(&calendar_id, &alarm_id);
                    // Its snooze's end handed to the system ahead at once, so it fires though Cera quits meanwhile.
                    if let Some(horizon) = posting.ahead
                        && let Ok(ahead) = calendar.ahead(Timestamp::now(), horizon).await
                        && ahead != handed.ahead
                    {
                        handed.ahead.clone_from(&ahead);
                        if told.send((user_id.clone(), Told::Ahead(ahead))).is_err() {
                            return;
                        }
                    }
                }
            },
        }
    }
}

/// The events of the invitation mails among `changes`' posts, named from the calendar's store (no request to Proton):
/// a notice says the event, not Proton's generic subject. A mail whose event the store does not hold yet is left as
/// it is ([`Once::pending`] names it later).
async fn name_invitations(open: &OpenAccount, changes: &mut [Change]) {
    let wanted: Vec<Mail> = changes
        .iter()
        .filter_map(|change| match change {
            Change::Post { id, from, subject, .. } if read_subject(subject).is_some() => Some(Mail { id: *id, subject, from: std::slice::from_ref(from) }),
            _ => None,
        })
        .collect();
    let mut names = match named(open, &wanted).await {
        Some(names) => names,
        None => return,
    };
    for change in changes {
        if let Change::Post { id, invite, .. } = change {
            *invite = names.remove(id).map(Box::new);
        }
    }
}

/// The mail notices posted without a name, named now where the store holds their events (`Once::named_now`).
async fn name_pending(open: &OpenAccount, once: &mut Once, now: Timestamp) -> Vec<Change> {
    let pending = once.pending(now);
    if pending.is_empty() {
        return Vec::new();
    }
    let wanted: Vec<Mail> = pending.iter().map(|pending| Mail { id: pending.id, subject: &pending.subject, from: std::slice::from_ref(&pending.from) }).collect();
    match named(open, &wanted).await {
        Some(names) if !names.is_empty() => once.named_now(names),
        _ => Vec::new(),
    }
}

async fn named(open: &OpenAccount, wanted: &[Mail<'_>]) -> Option<std::collections::BTreeMap<u64, InviteName>> {
    if wanted.is_empty() {
        return None;
    }
    match open.invite_names(wanted, &jiff::tz::TimeZone::system()).await {
        Ok(names) => Some(names),
        Err(error) => {
            tracing::info!(%error, "an invitation mail's event could not be named");
            None
        }
    }
}

/// The reminders' fetching step: the kept calendars' alarms, asked only once a kept span runs out, and an alarm's event
/// the store lacks (only once the calendars have been listed). Gives when it asked, if what it asked failed (offline)
/// or left something still to ask, so the next try waits [`KEEP_EVERY`]: one that left nothing due (an event made
/// elsewhere, brought in by the calendar's background poll, now whole) is not waited out, so its reminder is kept at
/// the store's ring and not five minutes later.
pub async fn keep_reminders(open: &OpenAccount) -> Option<Instant> {
    let calendars: Vec<String> = open.kept_calendars().await.into_iter().map(|calendar| calendar.id).collect();
    if calendars.is_empty() {
        return None;
    }
    let due = |now: jiff::Timestamp| {
        let calendars = &calendars;
        async move { open.reminders_kept_until(calendars, now).await.ok().flatten().is_some_and(|until| until <= now) }
    };
    if !due(jiff::Timestamp::now()).await {
        return None;
    }
    let asked = Instant::now();
    if let Err(error) = open.keep_reminders(&calendars, jiff::Timestamp::now()).await {
        tracing::info!(%error, "the reminders could not be kept");
        return Some(asked);
    }
    due(jiff::Timestamp::now()).await.then_some(asked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notify::calendar::InvitationChange;

    fn at(minutes: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + minutes * 60).expect("a time")
    }

    fn due(alarm: &str, fires: i64) -> DueReminder {
        DueReminder {
            calendar_id: "c".into(),
            event_id: "e".into(),
            alarm_id: alarm.into(),
            fires_at: at(fires),
            starts_at: at(fires + 10),
            ends_at: at(fires + 70),
            all_day: false,
            title: "Design review".into(),
            location: None,
            link: None,
        }
    }

    fn posted(changes: &CalendarChanges) -> Vec<String> {
        changes.reminders.iter().filter_map(|change| if let ReminderChange::Post(reminder) = change { Some(reminder.alarm_id.clone()) } else { None }).collect()
    }

    #[test]
    fn a_reminder_handed_ahead_is_not_posted_again_at_its_time() {
        let mut handed = Handed { ahead: vec![(due("a", 10), at(10))], shown: BTreeSet::from([reminder_id("u1", "c", "old")]) };
        let changes = CalendarChanges {
            reminders: vec![
                ReminderChange::Post(due("a", 10)),
                ReminderChange::Post(due("late", 9)),
                ReminderChange::Post(due("old", 8)),
                ReminderChange::Withdraw { calendar_id: "c".into(), alarm_id: "x".into() },
            ],
            invitations: vec![InvitationChange::Withdraw { calendar_id: "c".into(), event_id: "e".into() }],
        };
        let left = handed.not_handed("u1", changes.clone(), at(10));
        assert_eq!(posted(&left), ["late"], "the system shows the one handed ahead and the earlier run's; one kept late is posted");
        assert_eq!((left.reminders.len(), left.invitations.len()), (2, 1), "withdrawals and invitations pass");
        let again = handed.not_handed("u1", changes, at(10));
        assert_eq!(posted(&again), ["late", "old"], "the earlier run's is passed over once");
        let early = Handed { ahead: vec![(due("a", 10), at(10))], ..Handed::default() }.not_handed(
            "u1",
            CalendarChanges { reminders: vec![ReminderChange::Post(due("a", 10))], invitations: vec![] },
            at(9),
        );
        assert_eq!(posted(&early), ["a"], "handed for later: posted now when it comes sooner");
    }

    #[test]
    fn the_mac_posts_each_alone_and_hands_a_day_ahead() {
        let mac = Posting::mac(BTreeSet::new());
        assert!(mac.each_alone);
        assert_eq!(mac.ahead, Some(SignedDuration::from_hours(24)));
        let gnome = Posting::gnome();
        assert!(!gnome.each_alone && gnome.ahead.is_none());
    }
}

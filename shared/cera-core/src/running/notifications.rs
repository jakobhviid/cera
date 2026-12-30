//! Each open account's notifications followed, for as long as Cera runs with it open (DESIGN.md, "Notifications"):
//! the mail notifier and the calendar's (`crate::notify`), each looked at when its store rings, and the reminders'
//! alarms kept. What to post and withdraw is told to the platform, which posts it (GNOME's `gio::Notification`, the
//! Mac's core process's `UNUserNotificationCenter`); reading asks Proton nothing (`tests/core/guard.rs`,
//! `deciding_notifications_asks_nothing`). The one fetch is the reminders' own step ([`keep_reminders`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::core::OpenAccount;
use crate::notify::calendar::CalendarChanges;
use crate::notify::{Change, Choices};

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
}

/// What an account's loop tells the platform to post and withdraw.
#[derive(Debug)]
pub enum Told {
    Mail(Vec<Change>),
    Calendar(CalendarChanges),
}

/// Follows `open`'s notifications (`user_id`'s), reminders and invitations wanted as `reminders` and `invitations`
/// say, telling `told` each change; ends when `asked` or `told` closes.
pub async fn follow(
    open: Arc<OpenAccount>,
    user_id: String,
    (reminders, invitations): (bool, bool),
    mut asked: tokio::sync::mpsc::UnboundedReceiver<Ask>,
    told: tokio::sync::mpsc::UnboundedSender<(String, Told)>,
) {
    let choices = open.notification_choices().await.unwrap_or_else(|error| {
        tracing::warn!(%error, "the notification settings could not be read");
        Choices::default()
    });
    let mut mail = match open.mail_notifier(&choices).await {
        Ok(mail) => mail,
        Err(error) => return tracing::warn!(%error, "new mail cannot notify"),
    };
    let mut reminders = reminders;
    let mut calendar = match open.calendar_notifier(reminders, invitations).await {
        Ok(calendar) => calendar,
        Err(error) => return tracing::warn!(%error, "the calendar cannot notify"),
    };
    let mut kept_at: Option<Instant> = None;
    tracing::info!(since = mail.watch().since, places = mail.watch().places.len(), "notifications follow an account");
    loop {
        tokio::select! {
            () = mail.wait() => match mail.look().await {
                Ok(changes) if !changes.is_empty() => {
                    tracing::info!(changes = changes.len(), "new mail's notifications change");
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
                match calendar.look().await {
                    Ok(changes) if !changes.is_empty() => {
                        tracing::info!(reminders = changes.reminders.len(), invitations = changes.invitations.len(), "the calendar's notifications change");
                        if told.send((user_id.clone(), Told::Calendar(changes))).is_err() {
                            return;
                        }
                    }
                    Ok(_) => {}
                    Err(error) => {
                        tracing::warn!(%error, "the calendar's notifications could not be looked at");
                        tokio::time::sleep(AFTER_A_FAILURE).await;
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
                Some(Ask::Want { reminders: on, invitations }) => {
                    calendar.want(on, invitations);
                    reminders = on;
                }
                Some(Ask::Snooze { calendar_id, alarm_id }) => calendar.snooze(&calendar_id, &alarm_id),
            },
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

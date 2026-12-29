//! Notifications on GNOME (DESIGN.md, "Notifications"): new mail, reminders, invitations and an account that must
//! sign in again, posted as `gio::Notification`s through the application (GNOME Shell's `org.gtk.Notifications`, or the
//! Notification portal in the Flatpak), withdrawn when what they are about is handled elsewhere, and their buttons
//! answered through the core's own paths (`application.rs` holds the actions).
//!
//! **The core decides; nothing here asks Proton.** Each open account has a task on the runtime following its store
//! (`cera_core::notify`: `Notifier` for mail, `CalendarNotifier` for reminders and invitations) and telling the main
//! loop what to post and withdraw; their reading asks Proton nothing (`tests/core/guard.rs`,
//! `deciding_notifications_asks_nothing`). The one fetch, apart from the reading, is the reminders' own step
//! (`OpenAccount::keep_reminders`): a calendar's next two days of alarms, asked once its kept span runs out, as
//! Proton's web calendar asks them. Every notification's ID is its account and Proton's ID (`notify::mail_id` and the
//! rest), so the one posted is the one withdrawn.
//!
//! The lock screen: GNOME Shell shows a notification's words there only when the person turns on "Show Details" for
//! the app in GNOME Settings, Notifications (its `details-in-lock-screen`, off by default), so Cera's mail stays
//! hidden there without a setting of its own; GNotification has no way to say the portal's `display-hint`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use cera_calendar::recurrence::When as Times;
use cera_core::core::OpenAccount;
use cera_core::invitations::Answer;
use cera_core::notify::calendar::{
    CalendarChanges, InvitationChange, ReminderChange, Waiting, invitation_id, invitation_title, join_offered, reminder_body,
    reminder_id,
};
use cera_core::notify::{self, Change, Choices};
use gtk::{gio, glib};

use crate::mail_window::MailWindow;
use crate::model::{Model, label, shown_name};
use crate::tasks;

/// How often the reminders' fetching step may run for an account at most: it asks only once a calendar's kept span
/// runs out, and waits this long after a try that failed (offline).
const KEEP_EVERY: Duration = Duration::from_secs(5 * 60);

/// How long an account's task waits after a look at the store failed, so a broken store does not spin.
const AFTER_A_FAILURE: Duration = Duration::from_secs(30);

/// What the main loop asks of an account's task.
enum Ask {
    Choices(Choices),
    /// Reminders and invitations on or off (Preferences, for every account).
    Want { reminders: bool, invitations: bool },
    Snooze { calendar_id: String, alarm_id: String },
}

/// What an account's task tells the main loop.
enum Told {
    Mail(Vec<Change>),
    Calendar(CalendarChanges),
}

/// An account followed: its task's line, and what the person chose for it.
struct Followed {
    open: Arc<OpenAccount>,
    asks: tokio::sync::mpsc::UnboundedSender<Ask>,
}

thread_local! {
    static FOLLOWED: RefCell<HashMap<String, Followed>> = RefCell::default();
    /// The accounts told to sign in again, once each while they stay closed.
    static TOLD_SIGN_IN: RefCell<HashSet<String>> = RefCell::default();
    static MODEL: RefCell<Weak<Model>> = const { RefCell::new(Weak::new()) };
    /// Where the tasks' news goes to the main loop.
    static TOLD: RefCell<Option<async_channel::Sender<(String, Told)>>> = const { RefCell::new(None) };
    /// What this run has posted and not withdrawn: withdrawn at quit, and an account's when it stops being followed,
    /// since nothing keeps them current after that (a later run cannot know them).
    static POSTED: RefCell<HashSet<String>> = RefCell::default();
}

fn post(app: &gio::Application, id: String, notice: &gio::Notification) {
    app.send_notification(Some(&id), notice);
    POSTED.with(|posted| posted.borrow_mut().insert(id));
}

fn withdraw(app: &gio::Application, id: &str) {
    app.withdraw_notification(id);
    POSTED.with(|posted| posted.borrow_mut().remove(id));
}

/// Withdraws every notification `user_id`'s account posted in this run, or every one when `None` (at quit).
pub fn withdraw_all(user_id: Option<&str>) {
    let Some(app) = gio::Application::default() else { return };
    let gone: Vec<String> = POSTED.with(|posted| {
        posted.borrow().iter().filter(|id| user_id.is_none_or(|user_id| id.split('/').nth(1) == Some(user_id))).cloned().collect()
    });
    for id in gone {
        withdraw(&app, &id);
    }
}

/// Follows every open account's notifications, and says once of each account that must sign in again; called once the
/// core is open and again whenever its accounts change (a task per account, started once).
pub fn start(model: &Rc<Model>) {
    MODEL.with(|kept| *kept.borrow_mut() = Rc::downgrade(model));
    let told = TOLD.with(|kept| {
        if let Some(told) = kept.borrow().as_ref() {
            return told.clone();
        }
        let (told, heard) = async_channel::unbounded::<(String, Told)>();
        glib::spawn_future_local(async move {
            while let Ok((user_id, news)) = heard.recv().await {
                show(&user_id, news);
            }
        });
        kept.borrow_mut().replace(told.clone());
        told
    });
    let open = model.open_accounts();
    FOLLOWED.with(|followed| {
        let mut followed = followed.borrow_mut();
        // An account gone (signed out, closed) stops: dropping its line ends its task.
        let gone: Vec<String> = followed.keys().filter(|user_id| !open.iter().any(|(account, _)| account.user_id == **user_id)).cloned().collect();
        for user_id in gone {
            followed.remove(&user_id);
            withdraw_all(Some(&user_id));
        }
        for (account, open) in &open {
            if followed.contains_key(&account.user_id) {
                continue;
            }
            let (asks, asked) = tokio::sync::mpsc::unbounded_channel();
            tasks::runtime().spawn(follow(Arc::clone(open), account.user_id.clone(), asked, told.clone()));
            followed.insert(account.user_id.clone(), Followed { open: Arc::clone(open), asks });
        }
    });
    sign_in_notices(model);
}

/// "Jane Doe must sign in again", once per account while it stays closed (DESIGN.md), with Sign In…; withdrawn once it
/// is open again.
fn sign_in_notices(model: &Model) {
    let Some(app) = gio::Application::default() else { return };
    let closed = model.closed_accounts();
    TOLD_SIGN_IN.with(|told| {
        let mut told = told.borrow_mut();
        let open_again: Vec<String> = told.iter().filter(|user_id| !closed.iter().any(|(account, _)| account.user_id == **user_id)).cloned().collect();
        for user_id in open_again {
            withdraw(&app, &sign_in_id(&user_id));
            told.remove(&user_id);
        }
        for (account, problem) in &closed {
            if !told.insert(account.user_id.clone()) {
                continue;
            }
            let notice = gio::Notification::new(&format!("{} must sign in again", shown_name(account)));
            if !problem.is_empty() {
                notice.set_body(Some(problem));
            }
            notice.add_button_with_target_value("Sign In…", "app.sign-in", Some(&account.user_id.to_variant()));
            notice.set_default_action_and_target_value("app.sign-in", Some(&account.user_id.to_variant()));
            post(&app, sign_in_id(&account.user_id), &notice);
        }
    });
}

fn sign_in_id(user_id: &str) -> String {
    format!("sign-in/{user_id}")
}

/// One account's notifications, for as long as Cera runs with it open: the mail notifier and the calendar's, each
/// looked at when its store rings, and the reminders' alarms kept.
async fn follow(
    open: Arc<OpenAccount>,
    user_id: String,
    mut asked: tokio::sync::mpsc::UnboundedReceiver<Ask>,
    told: async_channel::Sender<(String, Told)>,
) {
    let choices = open.notification_choices().await.unwrap_or_else(|error| {
        tracing::warn!(%error, "the notification settings could not be read");
        Choices::default()
    });
    let mut mail = match open.mail_notifier(&choices).await {
        Ok(mail) => mail,
        Err(error) => return tracing::warn!(%error, "new mail cannot notify"),
    };
    let wanted = crate::settings::get();
    let mut reminders = wanted.notify_reminders;
    let mut calendar = match open.calendar_notifier(wanted.notify_reminders, wanted.notify_invitations).await {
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
                    if told.send((user_id.clone(), Told::Mail(changes))).await.is_err() {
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
                        if told.send((user_id.clone(), Told::Calendar(changes))).await.is_err() {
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
/// or left something still to ask, so the next try waits `KEEP_EVERY`: one that left nothing due (an event made
/// elsewhere, brought in by the calendar's background poll, now whole) is not waited out, so its reminder is kept at
/// the store's ring and not five minutes later.
async fn keep_reminders(open: &OpenAccount) -> Option<Instant> {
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

/// The account's label, said first in a notification when two or more accounts are open.
fn account_words(user_id: &str) -> Option<String> {
    let model = MODEL.with(|kept| kept.borrow().upgrade())?;
    let open = model.open_accounts();
    if open.len() < 2 {
        return None;
    }
    open.iter().find(|(account, _)| account.user_id == user_id).map(|(account, _)| label(account))
}

/// Posts and withdraws what an account's task said.
fn show(user_id: &str, news: Told) {
    let Some(app) = gio::Application::default() else { return };
    let whose = account_words(user_id);
    let with_account = |text: &str| match &whose {
        Some(whose) => format!("{whose}: {text}"),
        None => text.to_owned(),
    };
    match news {
        Told::Mail(changes) => {
            for change in changes {
                match change {
                    Change::Post { id, remote, thread, from, from_name, subject } => {
                        if reading(user_id, id, thread) {
                            continue;
                        }
                        // By the card's name where the sender's address is on one (`cera_core::card_names`).
                        let from_name = crate::card_names::get().name(Some(user_id), &from_name, &from);
                        let sender = if from_name.is_empty() { from } else { from_name };
                        let notice = gio::Notification::new(&sender);
                        let subject = if subject.trim().is_empty() { "(No Subject)" } else { subject.trim() };
                        notice.set_body(Some(&with_account(subject)));
                        let target = (user_id.to_owned(), id).to_variant();
                        notice.set_default_action_and_target_value("app.notification-open", Some(&target));
                        notice.add_button_with_target_value("Archive", "app.notification-archive", Some(&target));
                        notice.add_button_with_target_value("Mark as Read", "app.notification-read", Some(&target));
                        notice.add_button_with_target_value("Reply", "app.notification-reply", Some(&target));
                        post(&app, notify::mail_id(user_id, &remote), &notice);
                    }
                    Change::Summary { ids, news } => {
                        let notice = gio::Notification::new(&notify::summary_title(ids.len()));
                        notice.set_body(Some(&with_account("In the Inbox")));
                        notice.set_default_action("app.inbox");
                        // Grown by new mail, it goes and comes again, so the server shows it as new: posted over itself,
                        // GLib replaces it in place (`replaces_id`), for which KDE Plasma shows no popup.
                        if news {
                            withdraw(&app, &notify::summary_id(user_id));
                        }
                        post(&app, notify::summary_id(user_id), &notice);
                    }
                    Change::Withdraw { remote, .. } => withdraw(&app, &notify::mail_id(user_id, &remote)),
                    Change::WithdrawSummary => withdraw(&app, &notify::summary_id(user_id)),
                }
            }
        }
        Told::Calendar(changes) => {
            let now = jiff::Timestamp::now();
            let zone = jiff::tz::TimeZone::system();
            for change in changes.reminders {
                match change {
                    ReminderChange::Post(reminder) => {
                        let title = if reminder.title.trim().is_empty() { "Event" } else { reminder.title.trim() };
                        let notice = gio::Notification::new(title);
                        notice.set_body(Some(&with_account(&reminder_body(&reminder, now, &zone))));
                        // DESIGN.md: reminders at high priority, not the portal's alarm-clock category.
                        notice.set_priority(gio::NotificationPriority::High);
                        if let Some(link) = join_offered(&reminder, now) {
                            notice.add_button_with_target_value("Join", "app.join", Some(&link.to_variant()));
                        }
                        let snooze = (user_id.to_owned(), reminder.calendar_id.clone(), reminder.alarm_id.clone()).to_variant();
                        notice.add_button_with_target_value("Snooze", "app.notification-snooze", Some(&snooze));
                        let event = event_target(user_id, &reminder.calendar_id, &reminder.event_id, reminder.starts_at, reminder.all_day);
                        notice.set_default_action_and_target_value("app.notification-event", Some(&event));
                        post(&app, reminder_id(user_id, &reminder.calendar_id, &reminder.alarm_id), &notice);
                    }
                    ReminderChange::Withdraw { calendar_id, alarm_id } => withdraw(&app, &reminder_id(user_id, &calendar_id, &alarm_id)),
                }
            }
            for change in changes.invitations {
                match change {
                    InvitationChange::Post(waiting) => {
                        let notice = gio::Notification::new(&invitation_title(&waiting, &crate::card_names::get(), user_id));
                        notice.set_body(Some(&with_account(&when_words(&waiting))));
                        for (answer, words) in crate::calendar::answers::ANSWERS {
                            let target = (user_id.to_owned(), waiting.calendar_id.clone(), waiting.event_id.clone(), answer_key(answer).to_owned(), waiting.title.clone());
                            notice.add_button_with_target_value(words, "app.notification-answer", Some(&target.to_variant()));
                        }
                        let event = event_target(user_id, &waiting.calendar_id, &waiting.event_id, waiting.start.timestamp(), waiting.all_day);
                        notice.set_default_action_and_target_value("app.notification-event", Some(&event));
                        post(&app, invitation_id(user_id, &waiting.calendar_id, &waiting.event_id), &notice);
                    }
                    InvitationChange::Withdraw { calendar_id, event_id } => withdraw(&app, &invitation_id(user_id, &calendar_id, &event_id)),
                }
            }
        }
    }
}

/// Whether the person is reading `message`'s conversation in the Mail window in front of them: no notification then.
fn reading(user_id: &str, message: u64, thread: u64) -> bool {
    let Some(mail) = crate::application::mail() else { return false };
    let Some(open) = FOLLOWED.with(|followed| followed.borrow().get(user_id).map(|followed| Arc::clone(&followed.open))) else { return false };
    mail.window().is_active() && mail.is_reading(&open, message, thread)
}

/// "Monday 28 December, 14:00", or the day alone for an all-day event: an invitation's time in the desktop's clock.
fn when_words(waiting: &Waiting) -> String {
    let local = waiting.start.with_time_zone(jiff::tz::TimeZone::system());
    let Ok(time) = glib::DateTime::from_local(
        i32::from(local.year()),
        i32::from(local.month()),
        i32::from(local.day()),
        i32::from(local.hour()),
        i32::from(local.minute()),
        0.0,
    ) else {
        return String::new();
    };
    let day = time.format("%A %-d %B").map(|day| day.to_string()).unwrap_or_default();
    if waiting.all_day { day } else { format!("{day}, {}", crate::clock::clock_of(&time)) }
}

fn answer_key(answer: Answer) -> &'static str {
    match answer {
        Answer::Yes => "yes",
        Answer::Maybe => "maybe",
        Answer::No => "no",
    }
}

fn answer_of(key: &str) -> Option<Answer> {
    match key {
        "yes" => Some(Answer::Yes),
        "maybe" => Some(Answer::Maybe),
        "no" => Some(Answer::No),
        _ => None,
    }
}

/// An event to open in the Calendar window: its account, calendar, event, its occurrence's start and whether it is
/// all day.
fn event_target(user_id: &str, calendar_id: &str, event_id: &str, start: jiff::Timestamp, all_day: bool) -> glib::Variant {
    (user_id.to_owned(), calendar_id.to_owned(), event_id.to_owned(), start.as_second(), all_day).to_variant()
}

/// The account whose key is `user_id`, if open.
fn account(user_id: &str) -> Option<Arc<OpenAccount>> {
    FOLLOWED.with(|followed| followed.borrow().get(user_id).map(|followed| Arc::clone(&followed.open)))
}

/// Reminders or invitations turned on or off (Preferences): every account follows at once.
pub fn settings_changed(before: &cera_core::preferences::Preferences, after: &cera_core::preferences::Preferences) {
    if (before.notify_reminders, before.notify_invitations) == (after.notify_reminders, after.notify_invitations) {
        return;
    }
    FOLLOWED.with(|followed| {
        for followed in followed.borrow().values() {
            let _ = followed.asks.send(Ask::Want { reminders: after.notify_reminders, invitations: after.notify_invitations });
        }
    });
}

/// The person changed an account's new-mail notifications (Preferences): followed at once.
pub fn choices_changed(user_id: &str, choices: Choices) {
    FOLLOWED.with(|followed| {
        if let Some(followed) = followed.borrow().get(user_id) {
            let _ = followed.asks.send(Ask::Choices(choices));
        }
    });
}

// What the notifications' buttons and clicks do, from the application's actions (`application.rs`).

/// The message's notification clicked: the place the message is in now, of its account, in the Mail window (open by
/// now, its places read), with the message's row selected and open (`MailWindow::show_notified`).
pub fn open_message(mail: &MailWindow, user_id: String, id: u64) {
    let Some(open) = account(&user_id) else { return };
    let mail = mail.clone();
    tasks::run(
        async move {
            let Some(located) = open.locate(id).await? else { return Ok(None) };
            Ok(open.message_row(id).await?.map(|row| (located, row)))
        },
        move |found: Result<_, cera_core::mail::MailError>| match found {
            Ok(Some((located, row))) => {
                if !mail.show_notified(&user_id, located, row) {
                    mail.toast("The message’s account is not open");
                }
            }
            Ok(None) => mail.toast("The message is no longer here"),
            Err(error) => mail.toast(&format!("The message could not be opened: {error}")),
        },
    );
}

/// Reply: a reply to the message in a window of its own, as Reply in a New Window makes it.
pub fn reply(mail: &MailWindow, user_id: &str, id: u64) {
    let Some(open) = account(user_id) else { return };
    let Some(at) = mail.account_index(&open) else { return };
    let how = match crate::settings::get().default_reply {
        cera_core::preferences::DefaultReply::Reply => cera_core::sending::Reply::Sender,
        cera_core::preferences::DefaultReply::ReplyAll => cera_core::sending::Reply::All,
    };
    crate::composer::Composer::reply_in_window(mail, at, id, how);
}

/// Archive or Mark as Read, with no window: the core's own action (the SDK's queue, as a window's), its failure said
/// in a notification of its own, as no window shows it.
pub fn act(user_id: &str, id: u64, archive: bool) {
    let Some(open) = account(user_id) else { return };
    tasks::run(
        async move {
            let act = if archive {
                let places = open.places().await?;
                let Some(archive) = places.system.iter().find(|place| place.kind == cera_core::places::Kind::Archive) else {
                    return Err(cera_core::mail::MailError::Sdk("the account has no Archive".to_owned()));
                };
                cera_core::actions::Act::MoveTo(archive.id)
            } else {
                cera_core::actions::Act::Read
            };
            open.act(act, &[id]).await?.done(Duration::from_secs(30)).await
        },
        move |done| {
            if let Err(error) = done {
                let Some(app) = gio::Application::default() else { return };
                let notice = gio::Notification::new(if archive { "The message was not archived" } else { "The message was not marked as read" });
                notice.set_body(Some(&error.to_string()));
                app.send_notification(None, &notice);
            }
        },
    );
}

/// Snooze: the reminder again in five minutes.
pub fn snooze(user_id: &str, calendar_id: String, alarm_id: String) {
    FOLLOWED.with(|followed| {
        if let Some(followed) = followed.borrow().get(user_id) {
            let _ = followed.asks.send(Ask::Snooze { calendar_id, alarm_id });
        }
    });
}

/// Accept, Maybe or Decline: the invitation answered through the Calendar's own answering (`answer_event`), said in a
/// window's toast where one is open.
pub fn answer(user_id: &str, calendar_id: &str, event_id: String, key: &str, title: String) {
    let (Some(open), Some(answer)) = (account(user_id), answer_of(key)) else { return };
    let calendar_id = calendar_id.to_owned();
    tasks::run(
        {
            let open = Arc::clone(&open);
            async move { open.kept_calendars().await.into_iter().find(|calendar| calendar.id == calendar_id) }
        },
        move |calendar| {
            if let Some(calendar) = calendar {
                crate::calendar::answers::answer(open, calendar, event_id, title, answer, |_| {});
            }
        },
    );
}

/// The event clicked: its occurrence in the Calendar window, its popover open.
pub fn open_event(window: &crate::calendar::CalendarWindow, target: (String, String, String, i64, bool)) {
    let (user_id, calendar_id, event_id, start, all_day) = target;
    let zone = jiff::tz::TimeZone::system();
    let Ok(start) = jiff::Timestamp::from_second(start).map(|start| start.to_zoned(zone.clone())) else { return };
    let times = if all_day { Times::AllDay { first: start.date(), last: start.date() } } else { Times::Timed { start: start.clone(), end: start.clone() } };
    let laid = cera_calendar::view::event_of(&times, &zone).start;
    window.open_occurrence(&format!("{user_id}/{calendar_id}/{event_id}/{laid}"), start.date());
}

//! Sending (DESIGN.md, "The composer", Sending): a composer's message on its way, after its window has closed. The
//! message goes through the SDK's queue (`cera_core::sending`); the Mail window says how it stands in a toast,
//! "Sending…" with Undo for Proton's undo-send delay (Ctrl+Z too while the toast shows), then "Sent", or "Not Sent"
//! with the reason, Open Draft and, where sending again may help, Retry. Offline the toast says the message goes once
//! Cera is back online. With no Mail window open, a notification says the same, with the same buttons. A scheduled
//! message says when it goes, and Undo takes it out of Scheduled. Undo opens the message in a composer as it was.
//!
//! Cera stays running while a message is on its way, so its outcome is heard though every window closed.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::drafts::OpenDraft;
use cera_core::mail::{MailError, SendFailure, Sent};
use cera_core::sending::{Sending, TakenBack};
use gtk::{gio, glib};

use crate::composer::Composer;
use crate::mail_window::MailWindow;
use crate::tasks;

/// How long an outcome is waited for before asking whether the account is offline.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long Undo and a cancel wait for Proton.
const WAIT: Duration = Duration::from_secs(30);

/// A message to send: its account, its draft, and its subject for the notification.
pub struct Outgoing {
    pub user_id: String,
    pub open: Arc<OpenAccount>,
    pub draft: Arc<OpenDraft>,
    pub subject: String,
}

/// What the queue said of a message on its way.
enum Heard {
    Queued(u64),
    Offline,
    Online,
    Done(Sent),
    Failed(String, bool),
}

/// One message on its way, until its outcome is told and its Undo is over.
struct Flight {
    outgoing: Outgoing,
    /// Its local ID, once queued.
    id: Option<u64>,
    /// When a scheduled message goes.
    at: Option<u64>,
    /// When Proton's undo-send delay ends, once Proton holds it.
    undo_until: Option<u64>,
    toast: Option<adw::Toast>,
    /// The notification standing for the toast with no Mail window open.
    notified: bool,
    /// Undo was asked before the message had an ID.
    undo_wanted: bool,
    /// Taken back: what the queue says after is not told.
    stopped: Arc<AtomicBool>,
    _hold: Option<gio::ApplicationHoldGuard>,
    /// When it was queued, and whether it waits for the network: neither holds a restart for an update for long
    /// (`in_flight`).
    began: Instant,
    offline: bool,
}

thread_local! {
    static FLIGHTS: RefCell<HashMap<u64, Flight>> = RefCell::default();
    static NEXT: Cell<u64> = const { Cell::new(1) };
    /// The messages sent in this run, by the account's user ID and the message's local ID, the newest last: the
    /// conversation shows each one open when it arrives in its thread, rather than folded as mail from someone else
    /// is (DESIGN.md, "The composer", Sending).
    static SENT_HERE: RefCell<Vec<(String, u64)>> = RefCell::default();
}

/// How many sent messages [`sent_here`] remembers: far more than are sent in the moment it is asked about.
const SENT_REMEMBERED: usize = 64;

/// Whether message `id` of account `user_id` was sent from this run.
pub fn sent_here(user_id: &str, id: u64) -> bool {
    SENT_HERE.with(|sent| sent.borrow().iter().any(|(user, known)| user == user_id && *known == id))
}

/// Remembers message `id` of `user_id` as sent from here, and opens it in the conversation shown, if it is there
/// already, folded: the store may have it before the queue says it took it.
fn sent_from_here(user_id: &str, id: u64) {
    SENT_HERE.with(|sent| {
        let mut sent = sent.borrow_mut();
        sent.retain(|(user, known)| !(user == user_id && *known == id));
        sent.push((user_id.to_owned(), id));
        let over = sent.len().saturating_sub(SENT_REMEMBERED);
        sent.drain(..over);
    });
    if let Some(mail) = crate::application::mail() {
        mail.with_conversation(|view| view.open_sent(user_id, id));
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_secs()).unwrap_or_default()
}

/// The Mail window, when one is open.
fn mail() -> Option<MailWindow> {
    crate::application::mail().filter(|mail| mail.window().is_visible())
}

fn app() -> Option<gio::Application> {
    gio::Application::default()
}

fn notification_id(key: u64) -> String {
    format!("cera-send-{key}")
}

/// Sends `outgoing`, queued by `queued` (after the composer's own work on the draft): now, or at `at` (seconds since
/// the Unix epoch) for a scheduled send.
pub fn start(outgoing: Outgoing, at: Option<u64>, queued: impl Future<Output = Result<Sending, MailError>> + Send + 'static) {
    let key = NEXT.with(|next| next.replace(next.get() + 1));
    let stopped = Arc::new(AtomicBool::new(false));
    let hold = app().map(|app| app.hold());
    FLIGHTS.with(|flights| {
        flights.borrow_mut().insert(
            key,
            Flight { outgoing, id: None, at, undo_until: None, toast: None, notified: false, undo_wanted: false, stopped: Arc::clone(&stopped), _hold: hold, began: Instant::now(), offline: false },
        )
    });
    show_sending(key, false);
    let (tell, told) = async_channel::unbounded::<Heard>();
    tasks::runtime().spawn(async move {
        let mut sending = match queued.await {
            Ok(sending) => sending,
            Err(error) => {
                let _ = tell.send(Heard::Failed(words(&error), retry_helps(&error))).await;
                return;
            }
        };
        let _ = tell.send(Heard::Queued(sending.id())).await;
        let mut offline = false;
        loop {
            if stopped.load(Ordering::Relaxed) {
                break;
            }
            match sending.outcome(PATIENCE).await {
                None => {
                    if sending.online() == offline {
                        offline = !offline;
                        let _ = tell.send(if offline { Heard::Offline } else { Heard::Online }).await;
                    }
                }
                Some(Ok(sent)) => {
                    let _ = tell.send(Heard::Done(sent)).await;
                    break;
                }
                Some(Err(error)) => {
                    let _ = tell.send(Heard::Failed(words(&error), retry_helps(&error))).await;
                    break;
                }
            }
        }
    });
    glib::spawn_future_local(async move {
        while let Ok(heard) = told.recv().await {
            heard_of(key, heard);
        }
    });
}

/// How long a message on its way holds a restart for an update: Proton's undo-send delay is 30 seconds at most, so a
/// flight older than this is stuck, and a restart does not wait for it (its message is in the SDK's queue, which a
/// restart keeps as Quit does).
const HOLDS_RESTART: Duration = Duration::from_secs(300);

/// Whether a message is on its way that a restart for an update waits for (ARCHITECTURE.md, "Restarting for an
/// update"): sent, or going out, while its Undo shows. A message waiting for the network does not hold it: it is in the
/// queue on disk and goes at the next start, as it does when Cera quits.
pub fn in_flight() -> bool {
    FLIGHTS.with(|flights| flights.borrow().values().any(|flight| !flight.offline && flight.began.elapsed() < HOLDS_RESTART))
}

/// Runs `with` on the flight `key`, if it is still on its way.
fn with<T>(key: u64, with: impl FnOnce(&mut Flight) -> T) -> Option<T> {
    FLIGHTS.with(|flights| flights.borrow_mut().get_mut(&key).map(with))
}

fn heard_of(key: u64, heard: Heard) {
    let stopped = with(key, |flight| flight.stopped.load(Ordering::Relaxed)).unwrap_or(true);
    if stopped {
        return;
    }
    match heard {
        Heard::Queued(id) => {
            let (wanted, user_id) = with(key, |flight| {
                flight.id = Some(id);
                (flight.undo_wanted, flight.outgoing.user_id.clone())
            })
            .unzip();
            if let Some(user_id) = user_id {
                sent_from_here(&user_id, id);
            }
            if wanted == Some(true) {
                undo(key);
            }
        }
        Heard::Offline => show_sending(key, true),
        Heard::Online => show_sending(key, false),
        Heard::Done(sent) => {
            let scheduled = with(key, |flight| {
                flight.undo_until = Some(sent.undo_until);
                flight.at
            })
            .flatten();
            if let Some(at) = scheduled {
                show_scheduled(key, at);
                return;
            }
            let left = sent.undo_until.saturating_sub(now());
            if left == 0 {
                show_sent(key);
                return;
            }
            // Undo stays offered for Proton's delay, then the message is delivered.
            glib::timeout_add_seconds_local_once(u32::try_from(left).unwrap_or(u32::MAX), move || show_sent(key));
        }
        Heard::Failed(why, retry) => show_failed(key, &why, retry),
    }
}

/// The toast or notification while the message is on its way, with Undo.
fn show_sending(key: u64, offline: bool) {
    with(key, |flight| flight.offline = offline);
    if offline {
        crate::restart::changed();
    }
    let scheduled = with(key, |flight| flight.at.is_some()).unwrap_or(false);
    let title = match (offline, scheduled) {
        (true, _) => "Offline: the message is sent when Cera is back online",
        (false, true) => "Scheduling…",
        (false, false) => "Sending…",
    };
    if let Some(mail) = mail() {
        let toast = with(key, |flight| flight.toast.clone()).flatten();
        if let Some(toast) = toast {
            toast.set_title(title);
            return;
        }
        let toast = adw::Toast::builder().title(title).button_label("Undo").timeout(0).priority(adw::ToastPriority::High).build();
        toast.connect_button_clicked(move |_| undo(key));
        mail.add_toast(&toast);
        mail.push_undo(crate::triage::Undo::Send(key));
        with(key, |flight| flight.toast = Some(toast));
        return;
    }
    let Some(subject) = with(key, |flight| flight.outgoing.subject.clone()) else { return };
    let verb = if scheduled { "Scheduling" } else { "Sending" };
    let notification = gio::Notification::new(&format!("{verb} “{}”", shown_subject(&subject)));
    if offline {
        notification.set_body(Some("Offline: it is sent when Cera is back online."));
    }
    notification.add_button_with_target_value("Undo", "app.undo-send", Some(&key.to_variant()));
    if let Some(app) = app() {
        app.send_notification(Some(&notification_id(key)), &notification);
    }
    with(key, |flight| flight.notified = true);
}

fn shown_subject(subject: &str) -> &str {
    if subject.trim().is_empty() { "(No Subject)" } else { subject.trim() }
}

/// Takes the toast or notification of the flight `key` away, and its Undo from Ctrl+Z.
fn clear(key: u64) {
    let shown = with(key, |flight| (flight.toast.take(), std::mem::take(&mut flight.notified))).unwrap_or_default();
    dismiss(key, shown);
}

fn dismiss(key: u64, (toast, notified): (Option<adw::Toast>, bool)) {
    if notified && let Some(app) = app() {
        app.withdraw_notification(&notification_id(key));
    }
    if let Some(mail) = crate::application::mail() {
        mail.forget_undo(|undo| matches!(undo, crate::triage::Undo::Send(sent) if *sent == key));
    }
    // Last: a toast's own handler may land the flight as it goes.
    if let Some(toast) = toast {
        toast.dismiss();
    }
}

/// The flight is over: out of the list first, so a toast's handler finds it gone.
fn land(key: u64) -> Option<Flight> {
    let mut flight = FLIGHTS.with(|flights| flights.borrow_mut().remove(&key))?;
    dismiss(key, (flight.toast.take(), std::mem::take(&mut flight.notified)));
    // A restart for an update may have waited for it.
    crate::restart::changed();
    Some(flight)
}

fn show_sent(key: u64) {
    if land(key).is_none() {
        return;
    }
    // A notification for a message sent with no window open would only say what was asked.
    if let Some(mail) = mail() {
        mail.toast("Sent");
    }
}

/// A scheduled message: when it goes, and Undo to take it out of Scheduled.
fn show_scheduled(key: u64, at: u64) {
    clear(key);
    let when = crate::composer::schedule_words(at);
    if let Some(mail) = mail() {
        let toast =
            adw::Toast::builder().title(format!("Scheduled for {when}")).button_label("Undo").timeout(10).priority(adw::ToastPriority::High).build();
        toast.connect_button_clicked(move |_| undo(key));
        // Once it goes, Undo is the message's Edit in Scheduled.
        toast.connect_dismissed(move |_| {
            land(key);
        });
        mail.add_toast(&toast);
        mail.push_undo(crate::triage::Undo::Send(key));
        with(key, |flight| flight.toast = Some(toast));
        return;
    }
    land(key);
}

/// "Not Sent" with the reason, Open Draft and Retry: the message is a draft again.
fn show_failed(key: u64, why: &str, retry: bool) {
    let Some(flight) = land(key) else { return };
    let (user_id, id) = (flight.outgoing.user_id.clone(), flight.id);
    let Some(id) = id else {
        // Never queued: the composer's draft is as it was.
        if let Some(mail) = mail() {
            mail.toast(&format!("Not Sent: {why}"));
        }
        return;
    };
    let target = format!("{user_id}:{id}");
    if let Some(mail) = mail() {
        let words = gtk::Label::builder().label(format!("Not Sent: {why}")).wrap(true).build();
        let open = gtk::Button::builder().label("Open Draft").valign(gtk::Align::Center).build();
        open.add_css_class("flat");
        let title = gtk::Box::builder().spacing(12).build();
        title.append(&words);
        title.append(&open);
        let builder = adw::Toast::builder().custom_title(&title).timeout(0).priority(adw::ToastPriority::High);
        let toast = if retry { builder.button_label("Retry").build() } else { builder.build() };
        let opening = target.clone();
        let shown = toast.clone();
        open.connect_clicked(move |_| {
            shown.dismiss();
            open_draft(&opening);
        });
        toast.connect_button_clicked(move |_| retry_send(&target));
        mail.add_toast(&toast);
        return;
    }
    let notification = gio::Notification::new("Message not sent");
    notification.set_body(Some(&format!("“{}”: {why}", shown_subject(&flight.outgoing.subject))));
    notification.add_button_with_target_value("Open Draft", "app.open-draft", Some(&target.to_variant()));
    if retry {
        notification.add_button_with_target_value("Retry", "app.retry-send", Some(&target.to_variant()));
    }
    notification.set_default_action_and_target_value("app.open-draft", Some(&target.to_variant()));
    if let Some(app) = app() {
        app.send_notification(Some(&format!("cera-not-sent-{user_id}-{id}")), &notification);
    }
}

/// The Mail window, opened if it is not: Open Draft and Undo from a notification open the composer from it.
fn mail_opened() -> Option<MailWindow> {
    if let Some(mail) = mail() {
        return Some(mail);
    }
    let app = app()?;
    app.activate_action("mail", None);
    crate::application::mail()
}

/// The account `user_id`'s place among the Mail window's open accounts.
fn account_in(mail: &MailWindow, user_id: &str) -> Option<usize> {
    mail.opened().iter().position(|(account, _)| account.user_id == user_id)
}

/// Opens the draft named by `target` ("user_id:id") in a composer.
pub fn open_draft(target: &str) {
    let Some((user_id, id)) = target.rsplit_once(':') else { return };
    let Ok(id) = id.parse::<u64>() else { return };
    let Some(mail) = mail_opened() else { return };
    if let Some(app) = app() {
        app.withdraw_notification(&format!("cera-not-sent-{user_id}-{id}"));
    }
    if let Some(account) = account_in(&mail, user_id) {
        Composer::open_draft(&mail, account, id);
    }
}

/// Sends the draft named by `target` ("user_id:id") again, as it is.
pub fn retry_send(target: &str) {
    let Some((user_id, id)) = target.rsplit_once(':') else { return };
    let Ok(id) = id.parse::<u64>() else { return };
    if let Some(app) = app() {
        app.withdraw_notification(&format!("cera-not-sent-{user_id}-{id}"));
    }
    let Some(window) = crate::application::mail() else { return };
    let Some((_, open)) = window.opened().into_iter().find(|(account, _)| account.user_id == user_id) else { return };
    let user_id = user_id.to_owned();
    tasks::run(
        {
            let open = Arc::clone(&open);
            async move {
                let draft = open.open_draft(id).await?;
                let fields = draft.fields().await?;
                Ok::<_, MailError>((Arc::new(draft), fields))
            }
        },
        move |opened| match opened {
            Ok((draft, fields)) => {
                let sending = Arc::clone(&draft);
                let subject = fields.subject.clone();
                start(Outgoing { user_id, open, draft, subject }, None, async move { sending.send_now(&fields).await });
            }
            Err(error) => {
                if let Some(mail) = mail() {
                    mail.toast(&format!("Could not send again: {}", words(&error)));
                }
            }
        },
    );
}

/// Undo: takes the message back and opens it in a composer as it was. A scheduled message leaves Scheduled for
/// Drafts.
pub fn undo(key: u64) {
    let Some((id, at, undo_until)) = with(key, |flight| (flight.id, flight.at, flight.undo_until)) else { return };
    let Some(id) = id else {
        // Not yet queued: taken back once it is.
        with(key, |flight| flight.undo_wanted = true);
        return;
    };
    with(key, |flight| flight.stopped.store(true, Ordering::Relaxed));
    let Some(flight) = land(key) else { return };
    let Outgoing { user_id, open, draft, .. } = flight.outgoing;
    let taking = Arc::clone(&open);
    tasks::run(
        async move {
            if at.is_some() {
                taking.cancel_scheduled(id).await.map(|_| TakenBack::FromProton)
            } else {
                taking.take_back_send(id, undo_until, WAIT).await
            }
        },
        move |taken| {
            let Some(mail) = mail_opened() else { return };
            match taken {
                Ok(how) => {
                    let Some(account) = account_in(&mail, &user_id) else { return };
                    match how {
                        TakenBack::BeforeSending => Composer::reopen(&mail, account, open, draft, false, Some(id)),
                        TakenBack::FromProton => Composer::open_draft(&mail, account, id),
                    }
                }
                Err(MailError::TooLateToUndo) => mail.toast(if at.is_some() { "Too late to undo: the message was sent" } else { "Too late to undo: the message was delivered" }),
                Err(error) => mail.toast(&format!("Could not undo: {}", words(&error))),
            }
        },
    );
}

/// Why a message was not sent, in words.
pub fn words(error: &MailError) -> String {
    match error {
        MailError::Send(failure) => failure.to_string(),
        MailError::Proton(problem) => problem.to_string(),
        MailError::Timeout(_) => "Proton did not answer in time".to_owned(),
        other => other.to_string(),
    }
}

/// Whether sending again as it is may succeed: not when the message itself must change first.
fn retry_helps(error: &MailError) -> bool {
    match error {
        MailError::Send(failure) => matches!(failure, SendFailure::Attachments | SendFailure::Other(_)),
        MailError::TooLateToUndo | MailError::Unsupported(_) => false,
        _ => true,
    }
}

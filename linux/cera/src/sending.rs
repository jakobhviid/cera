//! Sending (DESIGN.md, "The composer", Sending): a composer's message on its way, after its window has closed, drawn
//! on GNOME. The flights, what each word from the queue means, Undo's request and every word said are the core's
//! (`cera_core::sending::flights`); here the Mail window says it in a toast, "Sending…" with Undo (Ctrl+Z too while the
//! toast shows), then "Sent", or "Not Sent" with the reason, Open Draft and, where sending again may help, Retry. With
//! no Mail window open, a notification says the same, with the same buttons.
//!
//! Cera stays running while a message is on its way, so its outcome is heard though every window closed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::mail::MailError;
use cera_core::sending::flights::{self, Flights, Heard, Show, UndoNow};
use cera_core::sending::{Sending, TakenBack};
use gtk::{gio, glib};

pub use cera_core::sending::flights::{Outgoing, words};

use crate::composer::Composer;
use crate::mail_window::MailWindow;
use crate::tasks;

/// What a flight shows on GNOME: its toast, or the notification standing for it with no Mail window open, and the hold
/// that keeps Cera running while it is on its way.
#[derive(Default)]
struct Shown {
    toast: Option<adw::Toast>,
    notified: bool,
    _hold: Option<gio::ApplicationHoldGuard>,
}

thread_local! {
    static FLIGHTS: RefCell<Flights> = RefCell::default();
    static SHOWN: RefCell<HashMap<u64, Shown>> = RefCell::default();
}

/// Whether message `id` of account `user_id` was sent from this run.
pub fn sent_here(user_id: &str, id: u64) -> bool {
    FLIGHTS.with_borrow(|flights| flights.sent_here(user_id, id))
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

fn not_sent_id(user_id: &str, id: u64) -> String {
    format!("cera-not-sent-{user_id}-{id}")
}

/// Sends `outgoing`, queued by `queued` (after the composer's own work on the draft): now, or at `at` (seconds since
/// the Unix epoch) for a scheduled send.
pub fn start(outgoing: Outgoing, at: Option<u64>, queued: impl Future<Output = Result<Sending, MailError>> + Send + 'static) {
    let (key, stopped) = FLIGHTS.with_borrow_mut(|flights| flights.start(outgoing, at));
    SHOWN.with_borrow_mut(|shown| shown.insert(key, Shown { _hold: app().map(|app| app.hold()), ..Shown::default() }));
    show_sending(key, false);
    let (tell, told) = async_channel::unbounded::<Heard>();
    tasks::runtime().spawn(flights::follow(queued, stopped, move |heard| {
        let _ = tell.try_send(heard);
    }));
    glib::spawn_future_local(async move {
        while let Ok(heard) = told.recv().await {
            heard_of(key, heard);
        }
    });
}

/// Whether a message is on its way that a restart for an update waits for (`Flights::in_flight`).
pub fn in_flight() -> bool {
    FLIGHTS.with_borrow(Flights::in_flight)
}

fn heard_of(key: u64, heard: Heard) {
    let shown = FLIGHTS.with_borrow_mut(|flights| flights.heard(key, heard, flights::now()));
    match shown {
        Show::Nothing => {}
        Show::Queued { user_id, id, undo: wanted } => {
            // Opened in the conversation shown, if it is there already, folded: the store may have it before the queue
            // says it took it.
            if let Some(mail) = crate::application::mail() {
                mail.with_conversation(|view| view.open_sent(&user_id, id));
            }
            if wanted {
                undo(key);
            }
        }
        Show::Sending { offline } => show_sending(key, offline),
        Show::Scheduled { at } => show_scheduled(key, at),
        Show::Sent { left: 0 } => show_sent(key),
        // Undo stays offered for Proton's delay, then the message is delivered.
        Show::Sent { left } => {
            glib::timeout_add_seconds_local_once(u32::try_from(left).unwrap_or(u32::MAX), move || show_sent(key));
        }
        Show::Failed { why, retry, draft, subject } => show_failed(key, &why, retry, draft, &subject),
    }
}

fn with_shown<T>(key: u64, with: impl FnOnce(&mut Shown) -> T) -> Option<T> {
    SHOWN.with_borrow_mut(|shown| shown.get_mut(&key).map(with))
}

/// The toast or notification while the message is on its way, with Undo.
fn show_sending(key: u64, offline: bool) {
    if offline {
        crate::restart::changed();
    }
    let Some((scheduled, subject)) =
        FLIGHTS.with_borrow(|flights| flights.get(key).map(|flight| (flight.at.is_some(), flight.outgoing.subject.clone())))
    else {
        return;
    };
    let title = flights::sending_title(offline, scheduled);
    if let Some(mail) = mail() {
        if let Some(toast) = with_shown(key, |shown| shown.toast.clone()).flatten() {
            toast.set_title(title);
            return;
        }
        let toast = adw::Toast::builder().title(title).button_label("Undo").timeout(0).priority(adw::ToastPriority::High).build();
        toast.connect_button_clicked(move |_| undo(key));
        mail.add_toast(&toast);
        mail.push_undo(crate::triage::Undo::Send(key));
        with_shown(key, |shown| shown.toast = Some(toast));
        return;
    }
    let (title, body) = flights::sending_notification(&subject, offline, scheduled);
    let notification = gio::Notification::new(&title);
    notification.set_body(body);
    notification.add_button_with_target_value("Undo", "app.undo-send", Some(&key.to_variant()));
    if let Some(app) = app() {
        app.send_notification(Some(&notification_id(key)), &notification);
    }
    with_shown(key, |shown| shown.notified = true);
}

/// Takes the toast or notification of the flight `key` away, and its Undo from Ctrl+Z.
fn clear(key: u64) {
    let shown = with_shown(key, |shown| (shown.toast.take(), std::mem::take(&mut shown.notified))).unwrap_or_default();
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

/// What the flight `key` showed is taken away, out of the list first, so a toast's handler finds it gone.
fn unshow(key: u64) -> bool {
    let Some(mut shown) = SHOWN.with_borrow_mut(|shown| shown.remove(&key)) else { return false };
    dismiss(key, (shown.toast.take(), std::mem::take(&mut shown.notified)));
    // A restart for an update may have waited for it.
    crate::restart::changed();
    true
}

/// The flight is over.
fn land(key: u64) -> bool {
    FLIGHTS.with_borrow_mut(|flights| flights.land(key));
    unshow(key)
}

fn show_sent(key: u64) {
    if !land(key) {
        return;
    }
    // A notification for a message sent with no window open would only say what was asked.
    if let Some(mail) = mail() {
        mail.toast(flights::SENT);
    }
}

/// A scheduled message: when it goes, and Undo to take it out of Scheduled.
fn show_scheduled(key: u64, at: u64) {
    clear(key);
    let when = crate::composer::schedule_words(at);
    if let Some(mail) = mail() {
        let seconds = u32::try_from(flights::SCHEDULED_SHOWN.as_secs()).unwrap_or(u32::MAX);
        let toast =
            adw::Toast::builder().title(flights::scheduled_title(&when)).button_label("Undo").timeout(seconds).priority(adw::ToastPriority::High).build();
        toast.connect_button_clicked(move |_| undo(key));
        // Once it goes, Undo is the message's Edit in Scheduled.
        toast.connect_dismissed(move |_| {
            land(key);
        });
        mail.add_toast(&toast);
        mail.push_undo(crate::triage::Undo::Send(key));
        with_shown(key, |shown| shown.toast = Some(toast));
        return;
    }
    land(key);
}

/// "Not Sent" with the reason, Open Draft and Retry: the message is a draft again.
fn show_failed(key: u64, why: &str, retry: bool, draft: Option<(String, u64)>, subject: &str) {
    if !unshow(key) {
        return;
    }
    let Some((user_id, id)) = draft else {
        // Never queued: the composer's draft is as it was.
        if let Some(mail) = mail() {
            mail.toast(&flights::not_sent_words(why));
        }
        return;
    };
    let target = flights::draft_target(&user_id, id);
    if let Some(mail) = mail() {
        let words = gtk::Label::builder().label(flights::not_sent_words(why)).wrap(true).build();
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
    let (title, body) = flights::not_sent_notification(subject, why);
    let notification = gio::Notification::new(title);
    notification.set_body(Some(&body));
    notification.add_button_with_target_value("Open Draft", "app.open-draft", Some(&target.to_variant()));
    if retry {
        notification.add_button_with_target_value("Retry", "app.retry-send", Some(&target.to_variant()));
    }
    notification.set_default_action_and_target_value("app.open-draft", Some(&target.to_variant()));
    if let Some(app) = app() {
        app.send_notification(Some(&not_sent_id(&user_id, id)), &notification);
    }
}

/// The account `user_id`'s place among the Mail window's open accounts.
fn account_in(mail: &MailWindow, user_id: &str) -> Option<usize> {
    mail.opened().iter().position(|(account, _)| account.user_id == user_id)
}

/// Opens the draft named by `target` ("user_id:id") in a composer, once the Mail window shows its accounts: a
/// notification's Open may be the first thing to wake the window (Cera in the background), which then stays hidden
/// behind the composer (`with_mail_for`).
pub fn open_draft(target: &str) {
    let Some((user_id, id)) = flights::draft_of(target) else { return };
    let user_id = user_id.to_owned();
    crate::application::with_mail_for(cera_core::one_list::Needs::Composer, move |mail| {
        if let Some(app) = app() {
            app.withdraw_notification(&not_sent_id(&user_id, id));
        }
        if let Some(account) = account_in(mail, &user_id) {
            Composer::open_draft(mail, account, id);
        }
    });
}

/// Sends the draft named by `target` ("user_id:id") again, as it is.
pub fn retry_send(target: &str) {
    let Some((user_id, id)) = flights::draft_of(target) else { return };
    if let Some(app) = app() {
        app.withdraw_notification(&not_sent_id(user_id, id));
    }
    let Some(window) = crate::application::mail() else { return };
    let Some((_, open)) = window.opened().into_iter().find(|(account, _)| account.user_id == user_id) else { return };
    let user_id = user_id.to_owned();
    let reading = Arc::clone(&open);
    tasks::run(async move { flights::reopen(&reading, id).await }, move |opened| match opened {
        Ok((draft, fields)) => {
            let sending = Arc::clone(&draft);
            let subject = fields.subject.clone();
            start(Outgoing { user_id, open, draft, subject }, None, async move { sending.send_now(&fields).await });
        }
        Err(error) => {
            if let Some(mail) = mail() {
                mail.toast(&flights::retry_failed_words(&error));
            }
        }
    });
}

/// Undo: takes the message back and opens it in a composer as it was. A scheduled message leaves Scheduled for
/// Drafts.
pub fn undo(key: u64) {
    let flight = match FLIGHTS.with_borrow_mut(|flights| flights.undo(key)) {
        UndoNow::Gone | UndoNow::Later => return,
        UndoNow::TakeBack(flight) => flight,
    };
    unshow(key);
    let (Some(id), at, undo_until) = (flight.id, flight.at, flight.undo_until) else { return };
    let Outgoing { user_id, open, draft, .. } = flight.outgoing;
    let taking = Arc::clone(&open);
    tasks::run(async move { flights::take_back(&taking, id, at, undo_until).await }, move |taken| {
        // The Mail window may be asleep (Cera in the background): once it shows its accounts, hidden behind the composer.
        crate::application::with_mail_for(cera_core::one_list::Needs::Composer, move |mail| match taken {
            Ok(how) => {
                let Some(account) = account_in(mail, &user_id) else { return };
                match how {
                    TakenBack::BeforeSending => Composer::reopen(mail, account, open, draft, false, Some(id)),
                    TakenBack::FromProton => Composer::open_draft(mail, account, id),
                }
            }
            Err(error) => mail.toast(&flights::undo_failed_words(&error, at.is_some())),
        });
    });
}

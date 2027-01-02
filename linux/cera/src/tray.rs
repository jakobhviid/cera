//! The top bar icon on GNOME (DESIGN.md, "The tray and the menu bar item"), and Cera staying open with its windows
//! closed. `cera_linux::tray` serves the icon on the runtime; this side hands it what the core says
//! (`cera_core::tray::Summary`, read from the store alone) and does what its menu asks.
//!
//! **Nothing here asks Proton.** The summary is read from what the core holds (`OpenAccount::tray_reading`: the Inbox's
//! count and its newest unread messages, and the calendar events the store has for the weeks a window read), on a change of the places' counts and
//! once a minute; a read of the store never fetches, and the request-budget test says so
//! (`tests/core/guard.rs`, `the_trays_reading_asks_nothing`). The calendar's events are shown whether or not the
//! Calendar window is open: each account's calendar timer keeps them current, every 30 s while any window is open and
//! every five minutes while none is (`calendar::keep_current`). While that poll is held back the events stay, and the menu says, dimmed, since
//! when they are not updated (`cera_core::tray::Summary::not_updated`).
//!
//! The pattern, and `focus_next_with`, are Vox Nubis's (`linux/vox-nubis/src/tray.rs`, `util.rs`, revision 76c9a3d),
//! MIT License, Copyright (c) 2026 Jakob Hviid; Cera depends on none of the maintainer's other apps.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use adw::prelude::*;
use cera_core::tray::{Accounts, Command, NextRow, Reading, SignIn, Summary};
use cera_linux::tray::{Tray, View};
use gtk::{gio, glib};

use crate::model::{Model, shown_name};
use crate::tasks;

/// How often the menu's words (the countdown, the next event) are made again, and the store read again
/// (`running::SUMMARY_EVERY`).
const EVERY: u32 = cera_core::running::SUMMARY_EVERY.as_secs() as u32;

/// A follower of the Next event row: told the new row, it answers whether it lives.
type NextFollower = Box<dyn Fn(Option<NextRow>) -> bool>;

/// A follower of the events the summary holds (the Calendar's Up Next): told them at each reading, it answers whether
/// it lives.
type EventsFollower = Box<dyn Fn(&[cera_core::tray::Event]) -> bool>;

thread_local! {
    /// Where the views go: the task on the runtime that keeps the icon up to date.
    static VIEWS: RefCell<Option<tokio::sync::watch::Sender<View>>> = const { RefCell::new(None) };
    /// What was last read, to make the view again when only a setting changed.
    static LAST: RefCell<Summary> = RefCell::new(Summary::default());
    /// The accounts whose places are watched, so a new unread message shows at once.
    static WATCHED: RefCell<HashSet<String>> = RefCell::default();
    /// What tells the main loop that a store changed.
    static NUDGE: RefCell<Option<async_channel::Sender<()>>> = const { RefCell::new(None) };
    /// What Mail's Next event row says, and the rows that follow it (`crate::next_event`): each is told the new row and
    /// answers whether it lives.
    static NEXT: RefCell<Option<NextRow>> = const { RefCell::new(None) };
    static NEXT_FOLLOWERS: RefCell<Vec<NextFollower>> = const { RefCell::new(Vec::new()) };
    /// The Calendar's Up Next: told the summary's events at each reading, from the store alone.
    static EVENT_FOLLOWERS: RefCell<Vec<EventsFollower>> = const { RefCell::new(Vec::new()) };
    /// The hold that keeps the application running with no window (Run in Background).
    static HOLD: RefCell<Option<gio::ApplicationHoldGuard>> = const { RefCell::new(None) };
}

/// The icon, once it is on the bus: asked whether a tray shows it.
static TRAY: Mutex<Option<Arc<Tray>>> = Mutex::new(None);

/// Puts the icon on the session bus and keeps it current, and does what its menu asks, for as long as Cera runs.
/// Called once the core is open; again, it only reads the store anew.
pub fn start(model: &Rc<Model>) {
    if VIEWS.with(|views| views.borrow().is_some()) {
        refresh(model);
        return;
    }
    let (views, mut receiver) = tokio::sync::watch::channel(view_of(&compose(model, &[])));
    let (commands, mut asked) = tokio::sync::mpsc::unbounded_channel();
    tasks::runtime().spawn(async move {
        let first = receiver.borrow_and_update().clone();
        let Some(tray) = Tray::start(first, commands).await.map(Arc::new) else { return };
        *TRAY.lock().expect("tray lock") = Some(tray.clone());
        while receiver.changed().await.is_ok() {
            let view = receiver.borrow_and_update().clone();
            tray.update(view).await;
        }
    });
    VIEWS.with(|kept| *kept.borrow_mut() = Some(views));
    // A card renamed, added or deleted names the senders again, from what was last read.
    crate::card_names::connect(|_| {
        show(view_of(&LAST.with(|last| last.borrow().clone())));
        true
    });
    // The menu's commands cross from the runtime to the main loop.
    let (sender, from_menu) = async_channel::unbounded();
    tasks::runtime().spawn(async move {
        while let Some(command) = asked.recv().await {
            if sender.send(command).await.is_err() {
                break;
            }
        }
    });
    glib::spawn_future_local(async move {
        while let Ok(command) = from_menu.recv().await {
            run(command);
        }
    });
    // A change to the places' counts, from any account's store, reads again a moment later.
    let (nudge, nudged) = async_channel::unbounded();
    NUDGE.with(|kept| *kept.borrow_mut() = Some(nudge));
    let weak = Rc::downgrade(model);
    glib::spawn_future_local(async move {
        while nudged.recv().await.is_ok() {
            glib::timeout_future(Duration::from_millis(500)).await;
            while nudged.try_recv().is_ok() {}
            if let Some(model) = weak.upgrade() {
                refresh(&model);
            }
        }
    });
    let weak = Rc::downgrade(model);
    glib::timeout_add_seconds_local(EVERY, move || {
        let Some(model) = weak.upgrade() else { return glib::ControlFlow::Break };
        refresh(&model);
        glib::ControlFlow::Continue
    });
    refresh(model);
}

/// Reads the store anew and shows it: the counts, the events, the accounts to sign in again.
pub fn refresh(model: &Rc<Model>) {
    watch_places(model);
    let accounts: Vec<_> = model.open_accounts().into_iter().map(|(_, open)| open).collect();
    let model = Rc::clone(model);
    // The calendars shown on this computer (D-0099), as kept on disk.
    let (shown, everywhere) = crate::calendar::shown_now();
    tasks::run(
        async move {
            let now = jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::system());
            let mut readings = Vec::new();
            for account in accounts {
                match account.tray_reading(&now, &shown, everywhere).await {
                    Ok(reading) => readings.push(reading),
                    Err(error) => glib::g_warning!("cera", "The tray could not read the store: {error}"),
                }
            }
            readings
        },
        move |readings| show(view_of(&compose(&model, &readings))),
    );
}

/// Starts watching each open account's places once, telling the main loop of a change.
fn watch_places(model: &Rc<Model>) {
    let Some(nudge) = NUDGE.with(|kept| kept.borrow().clone()) else { return };
    for (account, open) in model.open_accounts() {
        if !WATCHED.with(|watched| watched.borrow_mut().insert(account.user_id.clone())) {
            continue;
        }
        let nudge = nudge.clone();
        tasks::runtime().spawn(async move {
            let Ok(mut watch) = open.watch_places().await else { return };
            loop {
                watch.next().await;
                if nudge.send(()).await.is_err() {
                    break;
                }
            }
        });
    }
}

/// The summary of what was read, with the accounts the model knows of.
fn compose(model: &Rc<Model>, readings: &[Reading]) -> Summary {
    let closed = model.closed_accounts();
    let accounts = Accounts {
        count: crate::settings::get().unread_count,
        sign_in: closed.iter().map(|(account, _)| SignIn { key: account.user_id.clone(), name: shown_name(account) }).collect(),
        open: model.open_accounts().into_iter().map(|(account, _)| (account.user_id.clone(), crate::model::label(&account))).collect(),
    };
    let summary = Summary::compose(readings, &accounts);
    LAST.with(|last| last.replace(summary.clone()));
    tell_next_row(&summary);
    EVENT_FOLLOWERS.with(|followers| followers.borrow_mut().retain(|follow| follow(&summary.events)));
    summary
}

/// The events the tray last read (today's and tomorrow's not over, from the store alone).
pub fn events() -> Vec<cera_core::tray::Event> {
    LAST.with(|last| last.borrow().events.clone())
}

/// Calls `follow` with the events each time the store is read again, until it answers false.
pub fn follow_events(follow: impl Fn(&[cera_core::tray::Event]) -> bool + 'static) {
    EVENT_FOLLOWERS.with(|followers| followers.borrow_mut().push(Box::new(follow)));
}

/// The Next event row as last read: the first timed event not over, today's or tomorrow's.
pub fn next_row() -> Option<NextRow> {
    NEXT.with(|next| next.borrow().clone())
}

/// Calls `follow` with the Next event row each time it is read again, until it answers false.
pub fn follow_next_row(follow: impl Fn(Option<NextRow>) -> bool + 'static) {
    NEXT_FOLLOWERS.with(|followers| followers.borrow_mut().push(Box::new(follow)));
}

/// Makes the Next event row from what was read and tells the rows that follow it, when it changed.
pub(crate) fn tell_next_row(summary: &Summary) {
    let now = jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::system());
    let row = summary.next_row(&now, &clock);
    if NEXT.with(|next| next.replace(row.clone())) == row {
        return;
    }
    NEXT_FOLLOWERS.with(|followers| followers.borrow_mut().retain(|follow| follow(row.clone())));
}

/// A time of day as the desktop's clock shows it, in the time's own zone.
pub(crate) fn clock(time: &jiff::Zoned) -> String {
    glib::DateTime::from_local(i32::from(time.year()), i32::from(time.month()), i32::from(time.day()), i32::from(time.hour()), i32::from(time.minute()), 0.0)
        .map(|time| crate::clock::clock_of(&time))
        .unwrap_or_default()
}

/// The icon's view of `summary` now, by the settings now: what it counts and whether it is in colour.
fn view_of(summary: &Summary) -> View {
    let now = jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::system());
    let settings = crate::settings::get();
    // The senders by their cards' names (`cera_core::card_names`).
    let summary = &Summary { count: settings.unread_count, ..summary.named_by(&crate::card_names::get()) };
    View {
        lines: summary.lines(&now, &clock),
        badge: summary.badge(),
        status_line: summary.status_line(&now, &clock),
        shown: settings.show_in_top_bar,
        icon_folder: crate::icons::tray_folder().unwrap_or_default(),
        colour: settings.top_bar_colour,
    }
}

/// Shows `view` in the icon, and its status line in GNOME's Background Apps in a Flatpak (`background::status`).
fn show(view: View) {
    crate::background::status(&view.status_line);
    VIEWS.with(|kept| {
        if let Some(views) = kept.borrow().as_ref() {
            views.send_if_modified(|current| {
                let changed = *current != view;
                *current = view;
                changed
            });
        }
    });
}

/// The status line the icon shows now (its tooltip, and the Background Apps' line in a Flatpak).
pub fn status_line() -> String {
    VIEWS.with(|kept| kept.borrow().as_ref().map(|views| views.borrow().status_line.clone()).unwrap_or_default())
}

/// Makes the view again from what was last read, after a setting changed.
pub fn settings_changed(before: &cera_core::preferences::Preferences, after: &cera_core::preferences::Preferences) {
    // What was read is kept, so a setting that only changes how it is shown makes the view again, asking nothing.
    if (before.show_in_top_bar, before.unread_count, before.top_bar_colour) != (after.show_in_top_bar, after.unread_count, after.top_bar_colour) {
        show(view_of(&LAST.with(|last| last.borrow().clone())));
    }
    if before.run_in_background != after.run_in_background
        && let Some(app) = gio::Application::default()
    {
        keep_running(&app, after.run_in_background);
        // Turned on in a Flatpak: the portal's leave first, or it goes off again with a word.
        if after.run_in_background {
            crate::background::ask();
        }
    }
}

/// Whether a tray shows the icon: one took it (on GNOME, the AppIndicator extension), and it is not hidden.
pub fn is_shown() -> bool {
    TRAY.lock().expect("tray lock").as_ref().is_some_and(|tray| tray.is_shown())
}

/// The activation token the tray sent with the click just made, once.
fn take_activation_token() -> Option<String> {
    TRAY.lock().expect("tray lock").as_ref().and_then(|tray| tray.take_activation_token())
}

/// Keeps Cera running with no window while Run in Background is on (DESIGN.md): the application holds itself, so closing
/// the last window leaves it, and its notifications and icon, going. Off, closing the last window quits.
pub fn keep_running(app: &impl IsA<gio::Application>, on: bool) {
    HOLD.with(|hold| {
        let mut hold = hold.borrow_mut();
        match (on, hold.is_some()) {
            (true, false) => *hold = Some(app.hold()),
            (false, true) => *hold = None,
            _ => {}
        }
    });
}

/// A main window closed: if none is left and Cera stays running, say so once where no tray shows it (DESIGN.md: "the
/// first close says once 'Cera is still running' with Quit"). With a tray showing the icon the person can see it
/// runs, and the notice is not spent. In a Flatpak the Background portal's leave is asked again first
/// (`background::ask`), and the notice names Background Apps, where GNOME lists Cera while it runs with no window.
pub fn window_closed(app: &adw::Application) {
    let app = app.clone();
    // After the close: the window is still among the application's until then.
    glib::idle_add_local_once(move || {
        if app.windows().iter().any(|window| window.is_visible()) {
            return;
        }
        crate::background::ask();
        let settings = crate::settings::get();
        if !settings.run_in_background || settings.told_running || is_shown() {
            return;
        }
        let notice = gio::Notification::new("Cera is still running");
        notice.set_body(Some(if crate::background::needed() {
            "Cera keeps checking your mail and calendar with its windows closed. GNOME lists it under Background Apps in the quick settings; open it again from the app grid, or quit it here."
        } else {
            "Cera keeps checking your mail and calendar with its windows closed. Open it again from the app grid, or quit it here."
        }));
        notice.add_button("Quit Cera", "app.quit");
        notice.set_default_action("app.mail");
        notice.set_icon(&gio::ThemedIcon::new(cera_linux::ICON));
        app.send_notification(Some("still-running"), &notice);
        crate::settings::change(|kept| kept.told_running = true);
    });
}

/// Does what a menu item asks, through the application's actions (`application.rs`), which the desktop's own entries
/// use as well.
fn run(command: Command) {
    let Some(app) = gio::Application::default() else { return };
    // The window a click shows takes the focus with the click's token, which GNOME's AppIndicator extension sends:
    // without one, GNOME says "'…' is ready" rather than raising it. Taken for every click, so none is left over.
    let token = take_activation_token();
    if let Some(token) = token.filter(|_| !matches!(command, Command::Quit | Command::Join(_))) {
        focus_next_with(&token);
    }
    // An event's row is its Open (the one list's first action on an event, `cera_core::one_list::event_actions`): the
    // Calendar window at the event, its popover open, as its notification and Mail's Next row open it.
    // A message's row opens it in the Mail window, as its notification's click does (`notification-open`).
    if let Command::Message(at) = command {
        if let Some(message) = LAST.with(|last| last.borrow().messages.get(at).cloned()) {
            app.activate_action("notification-open", Some(&(message.account, message.id).to_variant()));
        }
        return;
    }
    let event = match command {
        Command::Event(at) => LAST.with(|last| last.borrow().events.get(at).cloned()),
        _ => None,
    };
    if let Some(event) = event {
        let target = (event.account, event.calendar_id, event.event_id, event.start.timestamp().as_second(), event.all_day).to_variant();
        app.activate_action("notification-event", Some(&target));
        return;
    }
    let (name, target): (&str, Option<glib::Variant>) = match command {
        Command::Mail => ("mail", None),
        Command::Calendar | Command::Tomorrow | Command::Event(_) => ("calendar", None),
        Command::Message(_) => ("mail", None),
        Command::Contacts => ("contacts", None),
        Command::Inbox => ("inbox", None),
        Command::Invitations => ("invitations", None),
        Command::NewMessage => ("new-message", None),
        Command::NewEvent => ("new-event", None),
        Command::NewContact => ("new-contact", None),
        Command::Join(link) => ("join", Some(link.to_variant())),
        Command::SignIn(key) => ("sign-in", Some(key.to_variant())),
        Command::Preferences => ("preferences", None),
        Command::Quit => ("quit", None),
    };
    app.activate_action(name, target.as_ref());
}

/// Lets the next window shown or raised take the focus with `token`, an activation token from the click that asked for
/// it (the top bar icon's menu, through StatusNotifierItem's `ProvideXdgActivationToken`; KRunner's `SetActivationToken`, in
/// `krunner.rs`): on Wayland a window takes
/// the focus only with one, and GNOME otherwise shows "'…' is ready" instead. The token goes where GTK keeps a D-Bus
/// activation's (`gdk_wayland_display_set_startup_notification_id`, as GtkApplication does), so the next `present`
/// uses it, whether its window is shown already or not. Looked up at run time: it is GDK Wayland's, deprecated since
/// 4.10 though still there. Elsewhere (X11) nothing happens.
pub(crate) fn focus_next_with(token: &str) {
    use glib::translate::ToGlibPtr;
    type SetId = unsafe extern "C" fn(*mut gtk::gdk::ffi::GdkDisplay, *const libc::c_char);
    let Some(display) = gtk::gdk::Display::default() else { return };
    if display.type_().name() != "GdkWaylandDisplay" {
        return;
    }
    let Ok(token) = std::ffi::CString::new(token) else { return };
    // SAFETY: looked up by name in the libraries already loaded, with GDK's signature; the display is a Wayland one,
    // and GDK copies the string.
    unsafe {
        let set = libc::dlsym(libc::RTLD_DEFAULT, c"gdk_wayland_display_set_startup_notification_id".as_ptr());
        if set.is_null() {
            return;
        }
        let set = std::mem::transmute::<*mut libc::c_void, SetId>(set);
        set(display.to_glib_none().0, token.as_ptr());
    }
}

//! The application: one instance (GApplication's own), its actions, and the windows it opens by them.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use cera_core::windows::Kind;

use crate::calendar::CalendarWindow;
use crate::contacts::ContactsWindow;
use crate::mail_window::MailWindow;
use crate::model::Model;

/// What the application holds: the core, opened once for the process when the first window asks for it, and the
/// Mail window while it is open.
#[derive(Default)]
struct Held {
    model: RefCell<Option<Rc<Model>>>,
    mail: RefCell<Option<MailWindow>>,
    /// The secondary Mail windows: messages opened in windows of their own (`MailWindow::viewer`) and whole Mail windows
    /// (`MailWindow::another`, New Viewer Window), as many as the person opened.
    viewers: RefCell<Vec<MailWindow>>,
    calendar: RefCell<Option<CalendarWindow>>,
    contacts: RefCell<Option<ContactsWindow>>,
}

thread_local! {
    /// The Mail window while it is open, for what outlives a window: a message on its way (`crate::sending`).
    static MAIL: RefCell<Option<MailWindow>> = const { RefCell::new(None) };
}

/// The Mail window, while one is open.
pub fn mail() -> Option<MailWindow> {
    MAIL.with(|mail| mail.borrow().clone())
}

/// Every Mail window open, the main one and the secondary ones (viewers, whole Mail windows), none of them raised: for
/// what one window's act does to the others' lists (`crate::triage::leaving`).
pub fn mail_windows() -> Vec<MailWindow> {
    let Some(held) = HELD.with(|held| held.borrow().upgrade()) else { return Vec::new() };
    let mut all: Vec<MailWindow> = held.mail.borrow().iter().cloned().collect();
    all.extend(held.viewers.borrow().iter().cloned());
    all
}

/// The window a notice not tied to one window goes to (the request guard's stop): the one in use, else Mail's, else
/// the Calendar's, else the Contacts'. `active` and `open` are each window's state, in the order Mail, Calendar, Contacts.
fn front(active: [bool; 3], open: [bool; 3]) -> Option<Opens> {
    const ORDER: [Opens; 3] = [Opens::Mail, Opens::Calendar, Opens::Contacts];
    (0..3).find(|&at| open[at] && active[at]).or_else(|| (0..3).find(|&at| open[at])).map(|at| ORDER[at])
}

/// Says `text` in the window in use: Mail's, the Calendar's or the Contacts', whichever is in front; when none is, the
/// first open in that order.
pub fn toast_in_front(text: &str) {
    let (mail, calendar, contacts) = (mail(), crate::calendar::open_window(), crate::contacts::open_window());
    let active = [
        mail.as_ref().is_some_and(|window| window.window().is_active()),
        calendar.as_ref().is_some_and(|window| window.window().is_active()),
        contacts.as_ref().is_some_and(|window| window.window().is_active()),
    ];
    let open = [mail.is_some(), calendar.is_some(), contacts.is_some()];
    match front(active, open) {
        Some(Opens::Mail) => mail.iter().for_each(|window| window.toast(text)),
        Some(Opens::Calendar) => calendar.iter().for_each(|window| window.toast(text)),
        Some(Opens::Contacts) => contacts.iter().for_each(|window| window.toast(text)),
        None => {}
    }
}

/// [`toast_in_front`] for a toast with a button (an answer's Undo or Try Again).
pub fn toast_in_front_with(toast: adw::Toast) {
    let (mail, calendar, contacts) = (mail(), crate::calendar::open_window(), crate::contacts::open_window());
    let active = [
        mail.as_ref().is_some_and(|window| window.window().is_active()),
        calendar.as_ref().is_some_and(|window| window.window().is_active()),
        contacts.as_ref().is_some_and(|window| window.window().is_active()),
    ];
    let open = [mail.is_some(), calendar.is_some(), contacts.is_some()];
    match front(active, open) {
        Some(Opens::Mail) => mail.iter().for_each(|window| window.add_toast(&toast)),
        Some(Opens::Calendar) => calendar.iter().for_each(|window| window.add_toast(toast.clone())),
        Some(Opens::Contacts) => contacts.iter().for_each(|window| window.add_toast(&toast)),
        None => {}
    }
}

thread_local! {
    /// What was asked of a window that was not ready yet (the tray's items, the launcher's options): run when the window
    /// says it is ([`ready`]).
    static AFTER: RefCell<Vec<Waiting>> = const { RefCell::new(Vec::new()) };
}

/// The window an action waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    Mail,
    Calendar,
    Contacts,
}

/// An action waiting for its window: whether it needs an account open (New Message does, Preferences does not), and what
/// it does.
struct Waiting {
    window: Opens,
    accounts: bool,
    run: Box<dyn FnOnce()>,
}

/// A window has shown what the core has (`has_accounts`: with an account open, else the sign-in page or its empty page):
/// what waited for it is done now, or dropped if it needs an account and there is none.
pub fn ready(window: Opens, has_accounts: bool) {
    let mine: Vec<Waiting> = AFTER.with(|after| {
        let mut after = after.borrow_mut();
        let (mine, rest): (Vec<_>, Vec<_>) = after.drain(..).partition(|waiting| waiting.window == window);
        *after = rest;
        mine
    });
    for waiting in mine {
        if has_accounts || !waiting.accounts {
            (waiting.run)();
        }
    }
}

/// A window closed: what waited for it is dropped, not done in the next one.
fn forget(window: Opens) {
    AFTER.with(|after| after.borrow_mut().retain(|waiting| waiting.window != window));
}

/// Runs `then` once `window` has shown what the core has: at once when it has, else when it says so ([`ready`], which the
/// window calls as its accounts are listed), so New Event never finds its calendars unlisted. With `accounts`, `then`
/// is dropped for a window that shows no account. The one way a window is opened and then acted on, for the tray's items
/// and the launcher's options alike.
fn when_open(held: &Rc<Held>, window: Opens, accounts: bool, then: impl FnOnce(&Rc<Held>) + 'static) {
    let state = match window {
        Opens::Mail => held.mail.borrow().as_ref().and_then(MailWindow::shown),
        Opens::Calendar => held.calendar.borrow().as_ref().and_then(CalendarWindow::shown),
        Opens::Contacts => held.contacts.borrow().as_ref().and_then(ContactsWindow::shown),
    };
    match state {
        Some(has_accounts) if has_accounts || !accounts => then(held),
        Some(_) => {}
        None => {
            let held = Rc::clone(held);
            AFTER.with(|after| after.borrow_mut().push(Waiting { window, accounts, run: Box::new(move || then(&held)) }));
        }
    }
}

thread_local! {
    /// What the application holds, for opening a window from another and acting in it once it is ready.
    static HELD: RefCell<std::rc::Weak<Held>> = const { RefCell::new(std::rc::Weak::new()) };
}

/// Raises the Calendar window (opening it if need be) and runs `then` in it once it shows an account (New Event from
/// Message…, New Event With…): never on calendars not listed yet. Raised once the main loop is idle, so a popover or
/// menu the person acted from has closed first: raised from inside one, the desktop does not bring the window forward.
pub fn in_calendar(then: impl FnOnce(&CalendarWindow) + 'static) {
    glib::idle_add_local_once(move || in_calendar_now(then));
}

fn in_calendar_now(then: impl FnOnce(&CalendarWindow) + 'static) {
    let (Some(held), Some(app)) = (HELD.with(|held| held.borrow().upgrade()), gio::Application::default().and_downcast::<adw::Application>()) else { return };
    present_calendar(&app, &held);
    when_open(&held, Opens::Calendar, true, move |held| {
        let window = held.calendar.borrow().clone();
        if let Some(window) = window {
            then(&window);
        }
    });
}

/// Raises the Mail window (opening it if need be) and runs `then` in it once it shows an account (Email Attendees…,
/// Show Message), once the main loop is idle as [`in_calendar`] does.
pub fn in_mail(then: impl FnOnce(&MailWindow) + 'static) {
    glib::idle_add_local_once(move || in_mail_now(then));
}

fn in_mail_now(then: impl FnOnce(&MailWindow) + 'static) {
    let (Some(held), Some(app)) = (HELD.with(|held| held.borrow().upgrade()), gio::Application::default().and_downcast::<adw::Application>()) else { return };
    present_mail(&app, &held);
    when_open(&held, Opens::Mail, true, move |held| {
        let window = held.mail.borrow().clone();
        if let Some(window) = window {
            then(&window);
        }
    });
}

/// Runs `then` with the Mail window once it shows an account, for a row that `needs` it (`cera_core::one_list::needs`):
/// shown and raised only where the row is done in it (`Needs::Mail`); for a composer or a viewer it is
/// left as it was, made hidden if it was not open, so only what the row needs comes forward (DESIGN.md, "Go To from
/// anywhere"). With Run in Background off a hidden window would keep Cera running unseen, so it shows, as at a start.
pub fn with_mail_for(needs: cera_core::one_list::Needs, then: impl FnOnce(&MailWindow) + 'static) {
    if needs == cera_core::one_list::Needs::Mail {
        return in_mail(then);
    }
    glib::idle_add_local_once(move || {
        let (Some(held), Some(app)) = (HELD.with(|held| held.borrow().upgrade()), gio::Application::default().and_downcast::<adw::Application>()) else { return };
        if held.mail.borrow().is_none() {
            present_mail_with(&app, &held, !crate::settings::get().run_in_background);
        }
        when_open(&held, Opens::Mail, true, move |held| {
            let window = held.mail.borrow().clone();
            if let Some(window) = window {
                then(&window);
            }
        });
    });
}

/// Runs `then` with the model of the accounts: at once once the core is open, else when it is, the core opened first
/// if nothing has opened it (the Mail window made for it hidden where Cera runs in the background, as a Calendar
/// window asked for first opens it). For what needs the accounts but no window of its own kind (Preferences).
pub fn with_model(then: impl FnOnce(Rc<Model>) + 'static) {
    let (Some(held), Some(app)) = (HELD.with(|held| held.borrow().upgrade()), gio::Application::default().and_downcast::<adw::Application>()) else { return };
    let known = held.model.borrow().clone();
    if let Some(model) = known {
        return then(model);
    }
    let none = held.mail.borrow().is_none();
    if none {
        open_core(&app, &held);
    }
    when_open(&held, Opens::Mail, false, move |held| {
        let known = held.model.borrow().clone();
        if let Some(model) = known {
            then(model);
        }
    });
}

/// The open accounts' user ids and labels, in the core's order, for the settings Go To finds once for each account
/// (`cera_core::settings_rows::goto_rows_for`); none before the core is open.
pub fn accounts_for_go_to() -> Vec<(String, String)> {
    let Some(held) = HELD.with(|held| held.borrow().upgrade()) else { return Vec::new() };
    let Some(model) = held.model.borrow().clone() else { return Vec::new() };
    model.open_accounts().into_iter().map(|(account, _)| (account.user_id.clone(), crate::model::label(&account))).collect()
}

/// The window Preferences is asked from, and its page (DESIGN.md, "Settings and Preferences"): the Calendar window
/// and Calendar's page; the Contacts window and Contacts' page; a Mail window and Mail's page. Asked from outside the windows (the top bar's menu, Go To from anywhere, a
/// notification), none: Preferences is a window of its own at its first page.
pub fn asked_from() -> crate::preferences::Asked {
    use cera_core::settings_rows::Page;
    let (Some(held), Some(app)) = (HELD.with(|held| held.borrow().upgrade()), gio::Application::default().and_downcast::<adw::Application>()) else {
        return crate::preferences::Asked::default();
    };
    let Some(active) = app.active_window().filter(|window| window.is_visible() && window.is_active()) else {
        return crate::preferences::Asked::default();
    };
    let is = |window: &adw::ApplicationWindow| window.upcast_ref::<gtk::Window>() == &active;
    let page = if held.calendar.borrow().as_ref().is_some_and(|calendar| is(calendar.window())) {
        Page::Calendar
    } else if held.contacts.borrow().as_ref().is_some_and(|contacts| is(contacts.window())) {
        Page::Sync
    } else if held.mail.borrow().iter().chain(held.viewers.borrow().iter()).any(|mail| is(mail.window())) {
        Page::Mail
    } else {
        return crate::preferences::Asked::default();
    };
    crate::preferences::Asked { over: Some(active), page: Some(page) }
}

/// **Go To from anywhere** (the desktop's key, `cera --go-to`): with one of Cera's windows in front, that window's own
/// Go To, the thing in view first (it is the same Go To); else Go To in a window of its own (`crate::go_to_window`),
/// once the core is open, Cera started in the background first if it was not running.
pub fn go_to_anywhere() {
    let (Some(held), Some(app)) = (HELD.with(|held| held.borrow().upgrade()), gio::Application::default().and_downcast::<adw::Application>()) else { return };
    if let Some(window) = app.active_window().filter(|window| window.is_visible() && window.is_active())
        && !crate::go_to_window::is_open()
        && window.downcast_ref::<gtk::ApplicationWindow>().and_then(|window| gio::prelude::ActionMapExt::lookup_action(window, "go-to")).is_some()
    {
        let _ = WidgetExt::activate_action(&window, "win.go-to", None);
        return;
    }
    if held.mail.borrow().is_none() {
        crate::window_state::none_open();
        present_mail_with(&app, &held, !crate::settings::get().run_in_background);
    }
    when_open(&held, Opens::Mail, false, |held| {
        let model = held.model.borrow().clone();
        crate::go_to_window::open(None, model);
    });
}

/// Opens the conversation `opening` names in a viewer window of its own (Open in New Window), over the accounts `model`
/// has open. Each asking opens one more; a viewer shows what the store holds, as the reading pane does.
pub fn open_viewer(model: Rc<Model>, opening: crate::conversation::Opening) {
    let (Some(held), Some(app)) = (HELD.with(|held| held.borrow().upgrade()), gio::Application::default().and_downcast::<adw::Application>()) else { return };
    let Some(window) = MailWindow::viewer(&app, &model, opening) else { return };
    held.viewers.borrow_mut().push(window.clone());
    let (closing, application, shut) = (Rc::downgrade(&held), app.clone(), window.clone());
    window.window().connect_close_request(move |_| {
        if let Some(held) = closing.upgrade() {
            held.viewers.borrow_mut().retain(|viewer| viewer.window() != shut.window());
        }
        crate::tray::window_closed(&application);
        glib::Propagation::Proceed
    });
    window.window().present();
}

/// Opens another Mail window on the same mailboxes (New Viewer Window, Ctrl+Alt+N, DESIGN.md, "Viewer windows"): its own
/// places, list and conversation, over the accounts the core has open, reading the store as the first does.
pub fn open_mail_window() {
    let (Some(held), Some(app)) = (HELD.with(|held| held.borrow().upgrade()), gio::Application::default().and_downcast::<adw::Application>()) else { return };
    let Some(model) = held.model.borrow().clone() else { return };
    let window = MailWindow::another(&app);
    held.viewers.borrow_mut().push(window.clone());
    let (closing, application, shut) = (Rc::downgrade(&held), app.clone(), window.clone());
    window.window().connect_close_request(move |_| {
        if let Some(held) = closing.upgrade() {
            held.viewers.borrow_mut().retain(|viewer| viewer.window() != shut.window());
        }
        crate::tray::window_closed(&application);
        glib::Propagation::Proceed
    });
    window.window().present();
    window.show(model);
}

/// Tells each viewer a setting changed (the text size, the conversation's order and colours), as the Mail window is
/// told, for what its conversation shows.
pub fn viewers_follow(before: &cera_core::preferences::Preferences, after: &cera_core::preferences::Preferences) {
    let Some(held) = HELD.with(|held| held.borrow().upgrade()) else { return };
    let viewers = held.viewers.borrow().clone();
    for viewer in viewers {
        viewer.settings_changed(before, after);
    }
}

/// What says a failure in the window that is active (Calendar, Contacts or a Mail window), else in the Mail window,
/// else only in the log.
fn said_in_active(app: &adw::Application, held: &Rc<Held>) -> Rc<dyn Fn(&str)> {
    let active = app.active_window();
    let is_active = |window: &adw::ApplicationWindow| active.as_ref().is_some_and(|active| active == window.upcast_ref::<gtk::Window>());
    if let Some(calendar) = held.calendar.borrow().as_ref().filter(|calendar| is_active(calendar.window())) {
        let calendar = calendar.clone();
        return Rc::new(move |text| calendar.toast(text));
    }
    if let Some(contacts) = held.contacts.borrow().as_ref().filter(|contacts| is_active(contacts.window())) {
        let contacts = contacts.clone();
        return Rc::new(move |text| contacts.toast(text));
    }
    let viewer = held.viewers.borrow().iter().find(|viewer| is_active(viewer.window())).cloned();
    let mail = viewer.or_else(|| held.mail.borrow().clone());
    match mail {
        Some(mail) => Rc::new(move |text| mail.toast(text)),
        None => Rc::new(|_| {}),
    }
}

/// The options of the launcher's actions (`linux/packaging/dev.hviid.Cera.desktop`), each the action of the same name;
/// `--go-to` beside them (`go_to_anywhere`), for a shortcut of the person's own (Preferences, Shortcuts Outside Cera).
const OPTIONS: [(&str, &str); 6] = [
    ("mail", "Open the Mail window"),
    ("calendar", "Open the Calendar window"),
    ("contacts", "Open the Contacts window"),
    ("new-message", "Write a new message"),
    ("new-event", "Make a new event"),
    ("new-contact", "Make a new contact"),
];

/// One thing a command line asks, in the order it is done (`steps`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// `--background`, a start at login: nothing else is done.
    Background,
    /// `--go-to`.
    GoTo,
    /// One of `OPTIONS`, the application's action of that name.
    Action(&'static str),
    /// The links and files handed to Cera to open (`open_from_outside`).
    Outside,
    /// Nothing asked: the application's activation (`bare`).
    Bare,
}

/// What a command line asks, given which options it has and whether it hands Cera anything to open. Mail's launcher
/// runs `cera --mail %U`: what it hands Cera opens in the window it belongs to (an `.ics` in Calendar, a `mailto:` link
/// in a composer of Mail's), so `--mail` beside it is not a window of its own; alone, it opens or raises Mail.
fn steps(has: impl Fn(&str) -> bool, outside: bool) -> Vec<Step> {
    if has("background") {
        return vec![Step::Background];
    }
    let mut steps = Vec::new();
    if has("go-to") {
        steps.push(Step::GoTo);
    }
    for (name, _) in OPTIONS {
        if has(name) && !(name == "mail" && outside) {
            steps.push(Step::Action(name));
        }
    }
    if outside {
        steps.push(Step::Outside);
    }
    if steps.is_empty() {
        steps.push(Step::Bare);
    }
    steps
}

/// What a start with nothing asked does in a running Cera.
#[derive(Debug, PartialEq, Eq)]
enum Bare {
    /// The window at this place in the application's list is raised.
    Raise(usize),
    /// The Mail window opens (or shows, made hidden).
    OpenMail,
    /// As a first start: the windows open at quit, else Mail.
    AtStart,
}

/// What `cera` alone does, given the application's windows most recently used first (GTK's order), each as whether it
/// shows and whether it is Mail's app (not the Calendar or Contacts window, each an app of its own: `dock`): the
/// last used window of Mail's app that shows is raised; with only Calendar's or Contacts' showing, Mail opens; with no
/// window at all, Cera starts as a first start does. A Mail window made hidden (a start at login, or the one that opens
/// the core behind Calendar) does not show: opening Mail shows it.
fn bare(windows: &[(bool, bool)]) -> Bare {
    if windows.is_empty() {
        return Bare::AtStart;
    }
    match windows.iter().position(|(shows, mails)| *shows && *mails) {
        Some(at) => Bare::Raise(at),
        None => Bare::OpenMail,
    }
}

/// The Calendar or Contacts window: each its own app for the desktop (`dock`), with its own launcher.
fn is_own_app(held: &Held, window: &gtk::Window) -> bool {
    let calendar = held.calendar.borrow().as_ref().is_some_and(|calendar| calendar.window().upcast_ref::<gtk::Window>() == window);
    let contacts = held.contacts.borrow().as_ref().is_some_and(|contacts| contacts.window().upcast_ref::<gtk::Window>() == window);
    calendar || contacts
}

/// Ended by a signal (the session's end, `kill`, Ctrl+C), Cera quits as from its menu, so its shutdown runs. GLib's
/// `g_unix_signal_add` calls back on the main loop; glib 0.22 left its wrapper to a crate of its own, so it is declared
/// here.
fn quit_on_signals() {
    unsafe extern "C" {
        fn g_unix_signal_add(signum: libc::c_int, handler: unsafe extern "C" fn(*mut libc::c_void) -> libc::c_int, data: *mut libc::c_void) -> libc::c_uint;
    }
    unsafe extern "C" fn quit(_: *mut libc::c_void) -> libc::c_int {
        if let Some(app) = gio::Application::default() {
            app.quit();
        }
        0 // G_SOURCE_REMOVE
    }
    for signal in [libc::SIGINT, libc::SIGTERM] {
        // SAFETY: GLib's own call, with a callback of the type it asks and no data; it runs on the main context.
        unsafe { g_unix_signal_add(signal, quit, std::ptr::null_mut()) };
    }
}

pub fn run() -> glib::ExitCode {
    // The name a notification is headed by where the desktop does not look up the desktop file (GLib sends this, else the
    // program's name, "cera"): KDE Plasma's server shows it as it is.
    glib::set_application_name("Cera");
    let app = adw::Application::builder().application_id(cera_linux::APP_ID).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    for (name, help) in OPTIONS {
        app.add_main_option(name, glib::Char(0), glib::OptionFlags::NONE, glib::OptionArg::None, help, None);
    }
    // What a login starts (Open at Login): no window, only the top bar icon and the notifications.
    app.add_main_option("go-to", glib::Char(0), glib::OptionFlags::NONE, glib::OptionArg::None, "Open Go To in a window of its own", None);
    app.add_main_option("background", glib::Char(0), glib::OptionFlags::NONE, glib::OptionArg::None, "Start with no window, for the top bar icon and notifications", None);
    // After an update (`restart`): the cask's postflight asks a running Cera to restart as the new version, and the old
    // one starts the new with `--replacing` and its process id, which waits for the old to end before it registers.
    app.add_main_option("restart-for-update", glib::Char(0), glib::OptionFlags::NONE, glib::OptionArg::None, "Ask a running Cera to restart as this version, and exit", None);
    app.add_main_option("replacing", glib::Char(0), glib::OptionFlags::HIDDEN, glib::OptionArg::Int, "Wait for the version this one replaces to end", Some("PID"));
    app.connect_handle_local_options(|_, options| {
        // Before the application registers, or this one would hand its start to the old one, which is quitting.
        if let Ok(Some(pid)) = options.lookup::<i32>("replacing") {
            crate::restart::wait_for(pid);
        }
        std::ops::ControlFlow::Continue(())
    });
    let held = Rc::new(Held::default());
    HELD.with(|kept| kept.replace(Rc::downgrade(&held)));
    // A second `cera --calendar` hands over to the running Cera, which does what it asks (GApplication's own forwarding;
    // the activation token goes with it, so the window comes forward).
    app.connect_command_line({
        let held = Rc::clone(&held);
        move |app, line| {
        let options = line.options_dict();
        // What the desktop hands Cera to open (`Exec=cera --mail %U`): a `mailto:` or `webcal:` link, an `.ics` or a `.vcf`.
        let arguments: Vec<String> = line.arguments().iter().skip(1).map(|argument| argument.to_string_lossy().into_owned()).collect();
        let launch = cera_core::outside::launch(arguments.iter().map(String::as_str));
        let mut launch = Some(launch).filter(|launch| !launch.is_none());
        for step in steps(|name| options.contains(name), launch.is_some()) {
            match step {
                Step::Background => {
                    // At a login: the Mail window is made and kept hidden, which opens the core and starts the icon;
                    // with Run in Background off nothing would keep Cera running with no window, so it opens as
                    // ever. Cera already running has nothing to do.
                    if app.windows().is_empty() {
                        crate::window_state::none_open();
                        if crate::settings::get().run_in_background {
                            present_mail_with(app, &held, false);
                        } else {
                            app.activate();
                        }
                    }
                }
                Step::GoTo => go_to_anywhere(),
                Step::Action(name) => gio::prelude::ActionGroupExt::activate_action(app, name, None),
                Step::Outside => {
                    if let Some(launch) = launch.take() {
                        open_from_outside(app, &held, line, launch);
                    }
                }
                Step::Bare => app.activate(),
            }
        }
        glib::ExitCode::SUCCESS
        }
    });
    // Nothing keeps a notification current once Cera quits, and the next run cannot know it: it goes with Cera.
    app.connect_shutdown(|_| {
        // A Calendar window open as Cera quits was left now (`CalendarPlace::opening`).
        if let Some(calendar) = crate::calendar::open_window() {
            calendar.keep_place();
        }
        crate::window_state::flush();
        crate::attachments::clear_staging();
        crate::notifications::withdraw_all(None);
        crate::mcp::shut_down();
        // Changes waiting to tell people go before Cera does (DESIGN.md, "Telling people, with Undo").
        crate::calendar::answers::send_held_before_quit();
    });
    app.connect_startup(|app| {
        quit_on_signals();
        // Quitting while contacts are being synced into Proton says so first (ARCHITECTURE.md, "What Cera may keep itself").
        let quit = gio::ActionEntry::builder("quit").activate(|app: &adw::Application, _, _| crate::system_contacts::quit_asking(app)).build();
        app.add_action_entries([quit]);
        crate::restart::install(app);
        // A message's notification's buttons (`crate::sending`), which work with no window open.
        let undo_send = gio::SimpleAction::new("undo-send", Some(glib::VariantTy::UINT64));
        undo_send.connect_activate(|_, key| {
            if let Some(key) = key.and_then(|key| key.get::<u64>()) {
                crate::sending::undo(key);
            }
        });
        app.add_action(&undo_send);
        // A draft discarded with no Mail window showing: its notification's Undo (`crate::composer::said`).
        let undo_discard = gio::SimpleAction::new("undo-discard", Some(glib::VariantTy::UINT64));
        undo_discard.connect_activate(|_, key| {
            if let Some(key) = key.and_then(|key| key.get::<u64>()) {
                crate::composer::undo_discard(key);
            }
        });
        app.add_action(&undo_discard);
        for (name, run) in [("open-draft", crate::sending::open_draft as fn(&str)), ("retry-send", crate::sending::retry_send)] {
            let action = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
            action.connect_activate(move |_, target| {
                if let Some(target) = target.and_then(|target| target.get::<String>()) {
                    run(&target);
                }
            });
            app.add_action(&action);
        }
        // Closing the last window leaves Cera running unless Run in Background is off (DESIGN.md); in a Flatpak with
        // the Background portal's leave, asked now, before a window could close (a login's start shows none).
        crate::tray::keep_running(app, crate::settings::get().run_in_background);
        crate::background::ask();
        // What a drag out of an attachment wrote is cleared at each start and stop (`attachments`).
        crate::attachments::clear_staging();
        // Every window's keys for the keyboard's layout, bound again when it changes (`keys`).
        crate::keys::follow_layout(app);
        // The calendars' timers keep Proton's interval while one of Cera's windows is open, five minutes with none;
        // the event loop 30 s while one is in use, 60 s behind or with none.
        crate::calendar::follow_windows(app);
        style();
        // Follow System, Light or Dark (Preferences, Appearance), before the first window shows.
        crate::preferences::apply_style(crate::settings::get().style);
        icons_from_checkout();
        crate::icons::install();
        cera_core::settings_rows::set_sandboxed(cera_linux::portal::sandboxed());
        // The window's and the launcher entry's icon, the look chosen for the desktop's style.
        crate::icons::start();
        // The autostart entry follows the Open at Login setting (the program may have moved).
        crate::login::follow_setting();
        // Times drawn after a change follow it; rows drawn already keep theirs until drawn again.
        crate::clock::follow_clock_format(|| {});
        // GNOME Shell's search, on the application's own connection; it finds nothing until the core is open.
        crate::search_provider::register(app);
        // KDE Plasma's KRunner, the same rows, beside it.
        crate::krunner::register(app);
        // The server for AI agents while Allow AI Agents is on; it reads the accounts once the core is open.
        crate::mcp::follow();
        // Shortcuts Outside Cera: what the person bound with the desktop before, heard again (nothing is bound unasked).
        crate::global_keys::start();
    });
    let mail = gio::ActionEntry::builder("mail")
        .activate({
            let held = Rc::clone(&held);
            move |app: &adw::Application, _, _| present_mail(app, &held)
        })
        .build();
    let calendar = gio::ActionEntry::builder("calendar")
        .activate({
            let held = Rc::clone(&held);
            move |app: &adw::Application, _, _| present_calendar(app, &held)
        })
        .build();
    let contacts = gio::ActionEntry::builder("contacts")
        .activate({
            let held = Rc::clone(&held);
            move |app: &adw::Application, _, _| present_contacts(app, &held)
        })
        .build();
    app.add_action_entries([mail, calendar, contacts]);
    add_tray_actions(&app, &held);
    add_notification_actions(&app, &held);
    app.connect_activate(move |app| {
        // Cera started with nothing asked (`cera` alone; Mail's launcher names Mail): Mail's app, as the desktop draws
        // it (`dock`), raises its window last used, and opens the Mail window where none of its windows shows, so a
        // start beside a Calendar or Contacts window shows Mail and never only raises that other window (DESIGN.md,
        // "The three windows").
        let windows: Vec<gtk::Window> = app.windows();
        let seen: Vec<(bool, bool)> = windows.iter().map(|window| (window.is_visible(), !is_own_app(&held, window))).collect();
        match bare(&seen) {
            Bare::Raise(at) => {
                windows[at].present();
                // The Mail window made hidden by a start at login, shown now, is open.
                note_open(&held);
            }
            Bare::OpenMail => present_mail(app, &held),
            // The windows open when Cera quit are open again; with none (a first run, or every window closed),
            // Mail (`cera_core::windows`).
            Bare::AtStart => {
                for kind in crate::window_state::get().at_start() {
                    match kind {
                        Kind::Mail => present_mail(app, &held),
                        Kind::Calendar => present_calendar(app, &held),
                        Kind::Contacts => present_contacts(app, &held),
                        Kind::Viewer => {}
                    }
                }
                reopen_composers(&held);
            }
        }
    });
    app.run()
}

/// After a restart for an update (`restart`): the composers that were open are open again, each on its draft, once the
/// Mail window shows its accounts. Nothing at any other start: the old version kept the drafts for this one only.
fn reopen_composers(held: &Rc<Held>) {
    let drafts = crate::restart::drafts_to_reopen();
    if drafts.is_empty() {
        return;
    }
    when_open(held, Opens::Mail, true, move |_| {
        for target in &drafts {
            crate::sending::open_draft(target);
        }
    });
}

/// Opens what a launch handed Cera (`cera_core::outside::launch`), each in the window it belongs to once the window shows
/// what the core has: a `mailto:` link as a composer, a `webcal:` link as Subscribe to Calendar…, an `.ics` as Import…,
/// `.vcf` files as Contacts' import. None of it does anything by itself: the composer is the person's to send or
/// throw away, and Subscribe and the two imports ask first, so nothing reaches Proton before they say yes. A launch
/// with no account to open them in says so, and what was refused is said in the front window.
fn open_from_outside(app: &adw::Application, held: &Rc<Held>, line: &gio::ApplicationCommandLine, launch: cera_core::outside::Launch) {
    if let Some(link) = launch.message {
        present_mail(app, held);
        when_open(held, Opens::Mail, false, move |held| {
            let mail = held.mail.borrow().clone();
            if let Some(mail) = mail {
                mail.new_message_from_link(link);
            }
        });
    }
    if let Some(address) = launch.subscribe {
        present_calendar(app, held);
        when_open(held, Opens::Calendar, false, move |held| {
            let calendar = held.calendar.borrow().clone();
            if let Some(calendar) = calendar {
                calendar.subscribe_opened(&address);
            }
        });
    }
    if let Some(argument) = launch.calendar {
        let file = line.create_file_for_arg(&argument);
        present_calendar(app, held);
        when_open(held, Opens::Calendar, false, move |held| {
            let calendar = held.calendar.borrow().clone();
            if let Some(calendar) = calendar {
                calendar.import_opened(&file);
            }
        });
    }
    if !launch.contacts.is_empty() {
        let files: Vec<gio::File> = launch.contacts.iter().map(|argument| line.create_file_for_arg(argument)).collect();
        present_contacts(app, held);
        when_open(held, Opens::Contacts, false, move |held| {
            let contacts = held.contacts.borrow().clone();
            if let Some(contacts) = contacts {
                contacts.import_files(files);
            }
        });
    }
    // A `proton-meet:` link (Meet's "Join from Proton Meet app") by the core's route: the browser, Cera's Meet window
    // or Proton's Meet app, never back to Cera as the scheme's handler.
    if let Some(link) = launch.meeting {
        crate::meeting::join(app.active_window().as_ref(), &link);
    }
    if !launch.notes.is_empty() {
        present_mail(app, held);
        when_open(held, Opens::Mail, false, move |_| {
            for note in &launch.notes {
                toast_in_front(note);
            }
        });
    }
}

/// The actions the tray's menu asks for, which the desktop's own entries can use too: a window made and raised, then what
/// the item says done in it once the core is open.
fn add_tray_actions(app: &adw::Application, held: &Rc<Held>) {
    fn plain(app: &adw::Application, name: &str, run: impl Fn(&adw::Application) + 'static) {
        let action = gio::SimpleAction::new(name, None);
        let weak = app.downgrade();
        action.connect_activate(move |_, _| {
            if let Some(app) = weak.upgrade() {
                run(&app);
            }
        });
        app.add_action(&action);
    }
    fn with_text(app: &adw::Application, name: &str, run: impl Fn(&adw::Application, String) + 'static) {
        let action = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
        let weak = app.downgrade();
        action.connect_activate(move |_, text| {
            if let (Some(app), Some(text)) = (weak.upgrade(), text.and_then(|text| text.get::<String>())) {
                run(&app, text);
            }
        });
        app.add_action(&action);
    }
    // A composer alone (`cera_core::one_list::needs`): the Mail window is left as it was.
    plain(app, "new-message", |_| {
        with_mail_for(cera_core::one_list::Needs::Composer, |mail| {
            let _ = WidgetExt::activate_action(mail.window(), "win.new-message", None);
        });
    });
    plain(app, "new-event", {
        let held = Rc::clone(held);
        move |app| {
            present_calendar(app, &held);
            when_open(&held, Opens::Calendar, true, |held| {
                if let Some(calendar) = held.calendar.borrow().as_ref() {
                    let _ = WidgetExt::activate_action(calendar.window(), "win.new-event", None);
                }
            });
        }
    });
    plain(app, "new-contact", {
        let held = Rc::clone(held);
        move |app| {
            present_contacts(app, &held);
            when_open(&held, Opens::Contacts, true, |held| {
                if let Some(contacts) = held.contacts.borrow().as_ref() {
                    let _ = WidgetExt::activate_action(contacts.window(), "win.new-contact", None);
                }
            });
        }
    });
    // Refresh (`crate::refresh`), from any window and from Go To outside them; a failure is said in the window the press
    // came from, else in the Mail window.
    plain(app, "refresh", {
        let held = Rc::clone(held);
        move |app| {
            let Some(model) = held.model.borrow().clone() else { return };
            crate::refresh::run(&model, said_in_active(app, &held));
        }
    });
    // Preferences over the window it was asked from, at its page, every other window left as it was; with no account
    // open it still opens, for Add Account….
    plain(app, "preferences", |_| crate::preferences::show_here());
    plain(app, "inbox", {
        let held = Rc::clone(held);
        move |app| {
            present_mail(app, &held);
            when_open(&held, Opens::Mail, true, |held| {
                if let Some(mail) = held.mail.borrow().as_ref() {
                    mail.show_inbox();
                }
            });
        }
    });
    plain(app, "invitations", {
        let held = Rc::clone(held);
        move |app| {
            present_calendar(app, &held);
            when_open(&held, Opens::Calendar, true, |held| {
                if let Some(calendar) = held.calendar.borrow().as_ref() {
                    calendar.show_invitations();
                }
            });
        }
    });
    with_text(app, "sign-in", {
        let held = Rc::clone(held);
        move |app, user_id| {
            present_mail(app, &held);
            when_open(&held, Opens::Mail, false, move |held| {
                if let Some(mail) = held.mail.borrow().as_ref() {
                    mail.show_sign_in(&user_id);
                }
            });
        }
    });
    // The desktop's search asked for more (Cera's icon among its results): Go To with the words.
    with_text(app, "go-to", {
        let held = Rc::clone(held);
        move |app, words| {
            present_mail(app, &held);
            when_open(&held, Opens::Mail, false, move |held| {
                if let Some(mail) = held.mail.borrow().as_ref() {
                    mail.go_to(&words);
                }
            });
        }
    });
    with_text(app, "join", |app, link| {
        let parent = app.active_window();
        crate::meeting::join(parent.as_ref(), &link);
    });
}

/// What the notifications' clicks and buttons ask for (`crate::notifications`): a message or an event opened in its
/// window once the window shows the accounts, and Mark as Read, Archive, Trash, Snooze and an invitation's answer with
/// no window at all.
fn add_notification_actions(app: &adw::Application, held: &Rc<Held>) {
    fn with<T: glib::variant::FromVariant + glib::variant::StaticVariantType + 'static>(app: &adw::Application, name: &str, run: impl Fn(&adw::Application, T) + 'static) {
        let kind = T::static_variant_type();
        let action = gio::SimpleAction::new(name, Some(kind.as_ref()));
        let weak = app.downgrade();
        action.connect_activate(move |_, target| {
            if let (Some(app), Some(target)) = (weak.upgrade(), target.and_then(|target| target.get::<T>())) {
                run(&app, target);
            }
        });
        app.add_action(&action);
    }
    with(app, "notification-open", {
        let held = Rc::clone(held);
        move |app, (user_id, id): (String, u64)| {
            present_mail(app, &held);
            when_open(&held, Opens::Mail, true, move |held| {
                if let Some(mail) = held.mail.borrow().as_ref() {
                    crate::notifications::open_message(mail, user_id, id);
                }
            });
        }
    });
    with(app, "notification-read", |_, (account, id): (String, u64)| crate::notifications::act(cera_core::notify::notice::Target::Read { account, id }));
    with(app, "notification-archive", |_, (account, id): (String, u64)| crate::notifications::act(cera_core::notify::notice::Target::Archive { account, id }));
    with(app, "notification-trash", |_, (account, id): (String, u64)| crate::notifications::act(cera_core::notify::notice::Target::Trash { account, id }));
    with(app, "notification-snooze", |_, (user_id, calendar_id, alarm_id): (String, String, String)| {
        crate::notifications::snooze(&user_id, calendar_id, alarm_id);
    });
    with(app, "notification-answer", |_, (user_id, calendar_id, event_id, answer, title): (String, String, String, String, String)| {
        crate::notifications::answer(&user_id, &calendar_id, event_id, &answer, title);
    });
    with(app, "notification-event", {
        let held = Rc::clone(held);
        move |app, target: (String, String, String, i64, bool)| {
            present_calendar(app, &held);
            when_open(&held, Opens::Calendar, true, move |held| {
                if let Some(calendar) = held.calendar.borrow().as_ref() {
                    crate::notifications::open_event(calendar, target);
                }
            });
        }
    });
}

/// Lets a build run from the checkout find Cera's icon (`cera_linux::ICON`), which nothing has installed in the icon
/// theme there: the drawings' own folder, `linux/packaging/icons`, added to the theme, as Vox Nubis adds its. An
/// installed Cera has its icons in the theme, so a release build adds nothing and carries no path of the checkout.
fn icons_from_checkout() {
    #[cfg(debug_assertions)]
    {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../packaging/icons");
        if let (Some(display), true) = (gtk::gdk::Display::default(), folder.is_dir()) {
            gtk::IconTheme::for_display(&display).add_search_path(folder);
        }
    }
}

/// Shows the Mail window, opening it (and the core, the first time) if it is not open.
fn present_mail(app: &adw::Application, held: &Rc<Held>) {
    present_mail_with(app, held, true);
}

/// The Mail window, made and opened on the core; `visible` false keeps it hidden (a start at login with no window: the
/// window is there for the core and the icon, and the icon's Mail shows it).
fn present_mail_with(app: &adw::Application, held: &Rc<Held>, visible: bool) {
    if let Some(window) = held.mail.borrow().as_ref() {
        if visible {
            window.present();
            crate::window_state::opened(Kind::Mail, true);
        }
        return;
    }
    let window = MailWindow::new(app);
    held.mail.replace(Some(window.clone()));
    MAIL.with(|mail| mail.replace(Some(window.clone())));
    let (closing, application) = (Rc::downgrade(held), app.clone());
    window.window().connect_close_request(move |_| {
        if let Some(held) = closing.upgrade() {
            held.mail.replace(None);
        }
        forget(Opens::Mail);
        MAIL.with(|mail| mail.replace(None));
        crate::window_state::opened(Kind::Mail, false);
        crate::tray::window_closed(&application);
        glib::Propagation::Proceed
    });
    if visible {
        window.present();
        crate::window_state::opened(Kind::Mail, true);
    }
    let known = held.model.borrow().clone();
    match known {
        Some(model) => window.show(model),
        None => open_into_mail(window, Rc::clone(held)),
    }
}

/// Opens the core and every kept account into the Mail window, or says why it could not; a locked keyring is offered
/// again, as the person unlocks it (KWallet's prompt dismissed, the login keyring locked).
fn open_into_mail(window: MailWindow, held: Rc<Held>) {
    Model::open(move |opened| match opened {
        Ok(model) => {
            crate::keyring_page::opened();
            // An account signed out while Cera runs shows at once in the Mail window, if open.
            let (showing, weak) = (Rc::downgrade(&held), Rc::downgrade(&model));
            model.on_change(move |mail_too| {
                let (Some(held), Some(model)) = (showing.upgrade(), weak.upgrade()) else { return };
                let window = held.mail.borrow().clone();
                if mail_too && let Some(window) = window {
                    window.show(Rc::clone(&model));
                }
                let calendar = held.calendar.borrow().clone();
                if let Some(calendar) = calendar {
                    calendar.show(Rc::clone(&model));
                }
                let contacts = held.contacts.borrow().clone();
                if let Some(contacts) = contacts {
                    contacts.show(Rc::clone(&model));
                }
                // A viewer of an account that is no longer open closes: its conversation has no account to read.
                let open: Vec<String> = model.open_accounts().into_iter().map(|(account, _)| account.user_id).collect();
                let viewers = held.viewers.borrow().clone();
                for viewer in viewers {
                    if viewer.viewed_account().is_some_and(|account| !open.contains(&account)) {
                        viewer.window().close();
                    } else if !viewer.is_viewer() {
                        // Another Mail window shows the accounts as the first does.
                        viewer.show(Rc::clone(&model));
                    }
                }
                crate::tray::refresh(&model);
                crate::notifications::start(&model);
                crate::system_calendar::start(&model);
                crate::local_dav::start(&model);
                crate::calendar::keep_current(&model);
                crate::search_provider::start(&model);
                crate::mcp::start(&model);
                crate::content_search::fill(&model);
                crate::avatars::fill(&model);
                crate::states::learn_auto_replies(&model);
            });
            held.model.replace(Some(Rc::clone(&model)));
            crate::tray::start(&model);
            crate::notifications::start(&model);
            crate::system_calendar::start(&model);
            crate::local_dav::start(&model);
            crate::calendar::keep_current(&model);
            crate::search_provider::start(&model);
            crate::mcp::start(&model);
            // The content index's fill, for each account with Search Message Content on, after the first looks.
            crate::content_search::start(&model);
            // Pictures from Gravatar and Libravatar, if turned on: asked after the first looks, then now and then.
            crate::avatars::start(&model);
            // What Go To from anywhere searches, read from the store for its first opening.
            crate::go_to_window::warm(&model);
            let calendar = held.calendar.borrow().clone();
            if let Some(calendar) = calendar {
                calendar.show(Rc::clone(&model));
            }
            let contacts = held.contacts.borrow().clone();
            if let Some(contacts) = contacts {
                contacts.show(Rc::clone(&model));
            }
            // The Calendar window's first look, made ahead of it once Mail has started; a Calendar window
            // open by then reads for itself.
            let (warming, warm_model) = (Rc::downgrade(&held), Rc::downgrade(&model));
            glib::timeout_add_local_once(crate::calendar::WARM_AFTER, move || {
                if let (Some(held), Some(model)) = (warming.upgrade(), warm_model.upgrade()) {
                    if held.calendar.borrow().is_none() {
                        crate::calendar::warm(&model);
                    } else {
                        // A Calendar window open by then makes the first look itself; the fills go on.
                        crate::calendar::fill(&model);
                    }
                }
            });
            // Each account's auto-reply, for its notice, after the first looks.
            let learning = Rc::downgrade(&model);
            glib::timeout_add_local_once(crate::states::AUTO_REPLY_AFTER, move || {
                if let Some(model) = learning.upgrade() {
                    crate::states::learn_auto_replies(&model);
                }
            });
            // Every contact's card, after the first looks; with the Contacts window open or not.
            let filling = Rc::downgrade(&model);
            glib::timeout_add_local_once(crate::contacts::FILL_AFTER, move || {
                if let Some(model) = filling.upgrade() {
                    crate::contacts::fill(&model);
                }
            });
            // The system's address books and calendars chosen to sync into Proton, after the first looks, then on
            // their pace.
            crate::system_contacts::start(&model);
            crate::system_calendars::start(&model);
            window.show(model);
        }
        Err(problem) => {
            let again = (window.clone(), Rc::clone(&held));
            window.cannot_open(&problem, move || open_into_mail(again.0.clone(), Rc::clone(&again.1)));
        }
    });
}

/// Shows the Calendar window, opening it (and the core, the first time) if it is not open: one, raised when asked
/// for again (DESIGN.md, "The three windows").
fn present_calendar(app: &adw::Application, held: &Rc<Held>) {
    if let Some(window) = held.calendar.borrow().as_ref() {
        window.present();
        crate::window_state::opened(Kind::Calendar, true);
        return;
    }
    let window = CalendarWindow::new(app);
    held.calendar.replace(Some(window.clone()));
    let (closing, application) = (Rc::downgrade(held), app.clone());
    window.window().connect_close_request(move |_| {
        if let Some(held) = closing.upgrade() {
            held.calendar.replace(None);
        }
        forget(Opens::Calendar);
        crate::window_state::opened(Kind::Calendar, false);
        crate::tray::window_closed(&application);
        glib::Propagation::Proceed
    });
    window.present();
    crate::window_state::opened(Kind::Calendar, true);
    let known = held.model.borrow().clone();
    // Else the Mail window opens the core (`present_mail`), which shows this window too once it has.
    if let Some(model) = known {
        window.show(model);
    } else if held.mail.borrow().is_none() {
        open_core(app, held);
    }
}

/// Shows the Contacts window, opening it (and the core, the first time) if it is not open: one, raised when asked for
/// again (DESIGN.md, "The three windows").
fn present_contacts(app: &adw::Application, held: &Rc<Held>) {
    if let Some(window) = held.contacts.borrow().as_ref() {
        window.present();
        crate::window_state::opened(Kind::Contacts, true);
        return;
    }
    let window = ContactsWindow::new(app);
    held.contacts.replace(Some(window.clone()));
    let (closing, application) = (Rc::downgrade(held), app.clone());
    window.window().connect_close_request(move |_| {
        if let Some(held) = closing.upgrade() {
            held.contacts.replace(None);
        }
        forget(Opens::Contacts);
        crate::window_state::opened(Kind::Contacts, false);
        crate::tray::window_closed(&application);
        glib::Propagation::Proceed
    });
    window.present();
    crate::window_state::opened(Kind::Contacts, true);
    let known = held.model.borrow().clone();
    // Else the Mail window opens the core (`present_mail`), which shows this window too once it has.
    if let Some(model) = known {
        window.show(model);
    } else if held.mail.borrow().is_none() {
        open_core(app, held);
    }
}

/// Opens the core by making the Mail window, for a Calendar or Contacts window asked for first: Mail's window opens
/// the core and shows the others once it has. Kept hidden where Cera stays running with no window (Run in Background,
/// the default), so a person who had only Calendar open finds only Calendar; with Run in Background off the hidden
/// window would keep Cera running after the last window closed, so Mail shows, as it always has.
fn open_core(app: &adw::Application, held: &Rc<Held>) {
    present_mail_with(app, held, !crate::settings::get().run_in_background);
}

/// Notes each of the three windows that is shown as open, for the next start.
fn note_open(held: &Rc<Held>) {
    let shown = [
        (Kind::Mail, held.mail.borrow().as_ref().is_some_and(|window| window.window().is_visible())),
        (Kind::Calendar, held.calendar.borrow().as_ref().is_some_and(|window| window.window().is_visible())),
        (Kind::Contacts, held.contacts.borrow().as_ref().is_some_and(|window| window.window().is_visible())),
    ];
    for (kind, open) in shown {
        if open {
            crate::window_state::opened(kind, true);
        }
    }
}

/// Cera's few styles beyond libadwaita's.
const STYLE: &str = "
/* The sidebar's disclosure arrows show on hover and focus, and while open (DESIGN.md, \"The sidebar\"). */
listview.cera-places > row treeexpander > expander { transition: opacity 150ms ease-out; }
listview.cera-places > row:not(:hover):not(:focus-within) treeexpander > expander:not(:checked) { opacity: 0; }
/* A section's button the same, and always while the section is closed. */
listview.cera-places > row .cera-section-toggle { transition: opacity 150ms ease-out; min-width: 24px; min-height: 24px; padding: 0; }
listview.cera-places > row:not(:hover):not(:focus-within) .cera-section-toggle:not(.closed) { opacity: 0; }
/* A message that arrived while its conversation was open is outlined in the accent for a moment, then fades
   (DESIGN.md, \"The conversation\"). */
.cera-message { transition: box-shadow 900ms ease-out; }
.cera-message.cera-arrived { box-shadow: 0 0 0 2px @accent_color; }
/* Preferences, Appearance, Style: the style chosen is outlined in the accent colour, as GNOME's Settings marks it. */
.cera-style-choice { padding: 6px; }
.cera-style-choice:checked { background: none; }
.cera-style-choice .cera-style-preview { border-radius: 8px; }
.cera-style-choice:checked .cera-style-preview { outline: 3px solid @accent_color; outline-offset: 2px; }
/* The keyboard's place in an area that is no list row or button (DESIGN.md, \"Moving between the areas\"): the head of the
   message being read, and the contact's card, carry GTK's own focus ring, drawn inside their edge. */
.cera-focus-ring:focus-visible { outline: 2px solid @accent_color; outline-offset: -2px; -gtk-outline-radius: 12px; }
/* A conversation's count of messages, as a pill (DESIGN.md, \"The list\"). */
.cera-count { background-color: alpha(currentColor, 0.1); border-radius: 999px; padding: 0 6px; min-width: 8px; }
/* A row's hierarchy (DESIGN.md, \"The list\"): unread is bold on the sender and the time; the subject is never bold, at
   full colour when unread and quieter when read. */
.cera-unread-time { font-weight: bold; }
/* A label's chip under a row's subject (DESIGN.md, \"The list\"): its name in its colour on a quiet pill, 20 high. */
.cera-chip { background-color: alpha(@window_fg_color, 0.1); border-radius: 999px; padding: 0 8px; min-height: 20px; }
.cera-read-subject { opacity: 0.75; }
/* The hover buttons take the time's place on a row's first line (DESIGN.md, \"The list\", Hover actions): the account's
   label and the time are hidden by opacity while they show, so nothing moves; the bar has the row's own colour, the
   pane's ground with the row's state over it (libadwaita's navigation-sidebar: hovered 7%, selected and hovered 13%,
   pressed 16% and 19%), as a band over the first line with a short fade at its leading edge, so a long sender fades
   under it. The pane's ground is libadwaita's own: the window's, a sidebar's, or a sidebar inside a content pane's. */
.cera-row.cera-hovering .cera-trailing { opacity: 0; }
.cera-hover { --cera-ground: var(--window-bg-color); --cera-wash: transparent; padding: 0 0 0 24px;
  background-image: linear-gradient(to right, transparent, var(--cera-wash) 24px), linear-gradient(to right, transparent, var(--cera-ground) 24px);
  background-size: 100% 20px; background-position: left center; background-repeat: no-repeat; }
.sidebar-pane .cera-hover { --cera-ground: var(--sidebar-bg-color); }
.sidebar-pane:backdrop .cera-hover { --cera-ground: var(--sidebar-backdrop-color); }
:not(.isolated) > .content-pane :not(.isolated) > .sidebar-pane .cera-hover { --cera-ground: var(--secondary-sidebar-bg-color); }
:not(.isolated) > .content-pane :not(.isolated) > .sidebar-pane:backdrop .cera-hover { --cera-ground: var(--secondary-sidebar-backdrop-color); }
.navigation-sidebar row.activatable:hover .cera-hover { --cera-wash: color-mix(in srgb, currentColor 7%, transparent); }
.navigation-sidebar row.activatable:selected:hover .cera-hover { --cera-wash: color-mix(in srgb, currentColor 13%, transparent); }
.navigation-sidebar row.activatable:active .cera-hover { --cera-wash: color-mix(in srgb, currentColor 16%, transparent); }
.navigation-sidebar row.activatable:selected:active .cera-hover { --cera-wash: color-mix(in srgb, currentColor 19%, transparent); }
/* The divider's handle (DESIGN.md, \"Layout\"): a 6 pixel hit area over the 1 pixel separator, a line on hover. */
.cera-divider { background: transparent; min-width: 6px; }
.cera-divider:hover, .cera-divider:focus-visible, .cera-divider.dragging { background-image: linear-gradient(to right, transparent 2px, alpha(@accent_bg_color, 0.6) 2px, alpha(@accent_bg_color, 0.6) 4px, transparent 4px); }
/* Proton's verified mark on a sender's avatar (DESIGN.md, \"Sender pictures\"): the accent's check in a ring of the
   window's colour, so it stands off any picture. */
/* The composer (DESIGN.md, \"The composer\"). From's address in the text's weight, its words where the fields'
   words start; Cc and Bcc small and quiet; the format bar's letters the size of its icons; an extra that is on, and
   the folded menu holding it, in the accent colour; the row saying what the extras mean, quietly tinted. */
menubutton.cera-from { margin-left: -7px; }
menubutton.cera-from > button { font-weight: normal; }
button.cera-summary { font-weight: normal; }
button.cera-quiet { font-weight: normal; min-height: 24px; min-width: 0; padding: 2px 6px; color: alpha(currentColor, 0.6); }
button.cera-letter label { font-size: 15px; min-width: 16px; }
.cera-on { color: @accent_color; }
/* The composer's trash: grey at rest, GNOME's destructive red on hover and keyboard focus (DESIGN.md, \"The composer\"). */
button.cera-discard { color: alpha(currentColor, 0.6); }
button.cera-discard:hover, button.cera-discard:focus-visible { color: @destructive_color; }
/* The one colour picker (DESIGN.md, \"The colour picker\"): a 32 px round button around a 24 px dot, the chosen one ringed. */
button.cera-swatch { min-width: 32px; min-height: 32px; padding: 0; border-radius: 999px; background: none; box-shadow: none; }
button.cera-swatch:hover { background-color: alpha(currentColor, 0.08); }
button.cera-swatch:checked { background: none; box-shadow: inset 0 0 0 2px @window_fg_color; }
button.cera-swatch:focus-visible { outline: 2px solid @accent_color; outline-offset: 1px; }
.cera-dot.cera-swatch-dot { min-width: 24px; min-height: 24px; border-radius: 999px; }
.cera-extras { background-color: alpha(@accent_bg_color, 0.08); }
/* A recipient's token: a quiet pill; selected, the accent; being checked or not checked, dimmed; mail that cannot go
   to it, the error colour; the lock in the accent colour, a key problem's warning in the warning colour; one being
   dragged, faint where it was; a field a token would drop in, outlined in the accent. */
.cera-token { background-color: alpha(currentColor, 0.08); border-radius: 999px; padding: 2px 8px; min-height: 22px; }
.cera-token:focus, .cera-token.selected { background-color: @accent_bg_color; color: @accent_fg_color; outline: none; }
.cera-token.waiting { opacity: 0.55; }
.cera-token.dragged { opacity: 0.4; }
.cera-recipients:drop(active) { box-shadow: inset 0 0 0 2px @accent_color; border-radius: 6px; }
.cera-token.invalid { background-color: alpha(@error_color, 0.12); color: @error_color; }
.cera-token image.lock { color: @accent_color; }
.cera-token image.warning { color: @warning_color; }
.cera-token.selected image, .cera-token:focus image { color: inherit; }
popover.cera-completion row { padding: 4px 6px; }
/* A file attached: a quiet pill like a token, the focus in the accent; one that did not upload in the error colour.
   A drop of files shows its hint over the whole composer. */
.cera-file { background-color: alpha(currentColor, 0.08); border-radius: 999px; padding: 2px 2px 2px 10px; min-height: 28px; }
.cera-file:focus-visible { outline: 2px solid @accent_color; outline-offset: -2px; }
.cera-file.failed { background-color: alpha(@error_color, 0.12); }
.cera-file.failed > box > image { color: @error_color; }
.cera-drop { background-color: alpha(@accent_bg_color, 0.15); border: 2px dashed @accent_color; border-radius: 12px; margin: 6px; }
.cera-drop.refused { background-color: alpha(@error_bg_color, 0.15); border-color: @error_color; color: @error_color; }
/* The filter's button while a filter or an order other than newest first applies (DESIGN.md, \"The list\"). */
.cera-shaped { color: @accent_color; }
/* A setting Go To found, lit in the accent colour for two seconds, then fading (Vox Nubis's `setting-found`). */
.setting-found-fade { transition: background-color 600ms ease-out, box-shadow 600ms ease-out; }
list.boxed-list > row.setting-found { background-color: alpha(@accent_bg_color, 0.25); transition: background-color 150ms ease-in; }
.cera-verified { background-color: @accent_bg_color; color: @accent_fg_color; border-radius: 999px; padding: 2px;
  box-shadow: 0 0 0 2px @window_bg_color; }
";

fn style() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(&format!("{STYLE}{}{}{}{}{}", crate::calendar::STYLE, crate::list_row::mark_style(), crate::drag::STYLE, crate::composer::FREE_TIMES_STYLE, crate::meet_window::STYLE));
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A notice goes to the window in use, Contacts included, and with none in use to the first open.
    #[test]
    fn a_notice_goes_to_the_window_in_use() {
        assert_eq!(front([false, false, true], [true, true, true]), Some(Opens::Contacts), "Contacts in front");
        assert_eq!(front([false, true, false], [true, true, true]), Some(Opens::Calendar));
        assert_eq!(front([true, false, false], [true, true, true]), Some(Opens::Mail));
        assert_eq!(front([false, false, false], [true, true, true]), Some(Opens::Mail), "none in use: Mail's");
        assert_eq!(front([false, false, false], [false, true, true]), Some(Opens::Calendar), "Mail closed");
        assert_eq!(front([false, false, false], [false, false, true]), Some(Opens::Contacts), "only Contacts is open");
        assert_eq!(front([false, false, false], [false, false, false]), None, "no window to say it in");
    }

    /// A command line's routing: Mail's launcher (`cera --mail %U`) opens Mail, or only what it hands Cera where it
    /// hands any; each other option its own window; nothing asked, the activation.
    #[test]
    fn a_command_line_asks_for_its_window() {
        let with = |options: &'static [&'static str]| move |name: &str| options.contains(&name);
        assert_eq!(steps(with(&["mail"]), false), [Step::Action("mail")], "Mail's launcher, clicked");
        assert_eq!(steps(with(&["mail"]), true), [Step::Outside], "a file or link through Mail's launcher opens where it belongs");
        assert_eq!(steps(with(&["calendar"]), false), [Step::Action("calendar")]);
        assert_eq!(steps(with(&["contacts"]), false), [Step::Action("contacts")]);
        assert_eq!(steps(with(&["new-event"]), false), [Step::Action("new-event")]);
        assert_eq!(steps(with(&["calendar", "mail"]), false), [Step::Action("mail"), Step::Action("calendar")], "both asked, both open");
        assert_eq!(steps(with(&["calendar"]), true), [Step::Action("calendar"), Step::Outside]);
        assert_eq!(steps(with(&[]), true), [Step::Outside], "`cera %U` of an older entry, with a link");
        assert_eq!(steps(with(&[]), false), [Step::Bare], "`cera` alone");
        assert_eq!(steps(with(&["go-to"]), false), [Step::GoTo]);
        assert_eq!(steps(with(&["background", "mail"]), true), [Step::Background], "a login's start does nothing else");
    }

    /// `cera` alone in a running Cera: Mail's app raises its window last used, and Mail opens where only Calendar's or
    /// Contacts' window shows (the report of 2026-12-29: Calendar, then Mail's launcher, raised Calendar again).
    #[test]
    fn cera_alone_shows_mail() {
        // (shows, Mail's app), most recently used first.
        assert_eq!(bare(&[(true, false), (false, true)]), Bare::OpenMail, "Calendar in use, Mail made hidden behind it");
        assert_eq!(bare(&[(true, false), (true, false)]), Bare::OpenMail, "Calendar and Contacts only");
        assert_eq!(bare(&[(true, false), (true, true)]), Bare::Raise(1), "Mail shows behind Calendar: Mail comes forward");
        assert_eq!(bare(&[(true, true), (true, true)]), Bare::Raise(0), "a composer last used, before Mail");
        assert_eq!(bare(&[(false, true)]), Bare::OpenMail, "Mail made hidden at login, shown now");
        assert_eq!(bare(&[]), Bare::AtStart, "no window: as a first start");
    }
}

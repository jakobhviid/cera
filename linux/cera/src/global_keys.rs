//! Shortcuts Outside Cera (DESIGN.md, "Go To from anywhere"; `cera_core::outside_shortcuts`): the desktop's Global
//! Shortcuts portal (`cera_linux::portal::GlobalShortcuts`), its keys pressed anywhere starting Go To, New Message and
//! the rest. Nothing is bound until the person presses an action's Set… in Preferences, and Cera never records a key:
//! the desktop's own dialog is where the key is chosen, and what the desktop bound is read back from it.
//!
//! One session at a time, opened at the start: it binds again what an earlier run set (kept in the data folder, since
//! GNOME 50's portal lists nothing to a new session; with what the desktop lists, where it does), the desktop knowing
//! them and asking nothing, and hears their keys. Set… binds every action bound already and the new one
//! ([`cera_core::outside_shortcuts::to_bind`]) in that session again where the desktop allows it (KDE Plasma 6.8), else
//! (GNOME 50: a session binds once, the portal's rule) in a new session that takes over. A session taken over is never
//! closed while Cera runs, and its keys are still heard: Plasma 6.8 took the keys of a closed session's actions from
//! the app's other sessions too, and GNOME 50 sends a key to the session that first bound it. Change… opens the
//! desktop's own settings of the session (the portal's ConfigureShortcuts, version 2) where it has them, else binds
//! again. What changes in the desktop's settings comes back as the portal's
//! ShortcutsChanged and shows in the rows.
//!
//! A key pressed comes with the portal's activation token, given to GTK before the window it opens is presented, so
//! that window takes the focus on Wayland.
//!
//! Flatpak impact: none. The portal is reached from the sandbox with no permission of its own, and knows the app ID;
//! outside one the connection tells it the ID first (`org.freedesktop.host.portal.Registry`).

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use cera_core::outside_shortcuts::{self, Bound};
use cera_linux::portal::{GlobalShortcuts, ShortcutEvent};
use futures::StreamExt as _;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use crate::tasks;

/// Whether the desktop has the portal: not known yet, has it, or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Portal {
    Asking,
    Present { configures: bool },
    Missing,
}

thread_local! {
    static PORTAL: Cell<Portal> = const { Cell::new(Portal::Asking) };
    static BOUND: RefCell<Vec<Bound>> = const { RefCell::new(Vec::new()) };
    /// Told of every change, while they live: Preferences' rows.
    static WATCHERS: RefCell<Vec<Box<dyn Fn() -> bool>>> = const { RefCell::new(Vec::new()) };
    /// A bind or a listing is under way: the rows' buttons wait.
    static BUSY: Cell<bool> = const { Cell::new(false) };
    /// The last key heard, the action and the desktop's timestamp: one press sent to two sessions acts once.
    static LAST_PRESS: RefCell<Option<(String, u64)>> = const { RefCell::new(None) };
}

/// The session open now, and whether its hearing passes on what the desktop says changed (only the current one's).
struct Current {
    session: Arc<GlobalShortcuts>,
    current: Arc<AtomicBool>,
}

static CURRENT: Mutex<Option<Current>> = Mutex::new(None);

/// Where the keys go, on the main loop.
fn events() -> &'static (async_channel::Sender<ShortcutEvent>, async_channel::Receiver<ShortcutEvent>) {
    static CHANNEL: std::sync::OnceLock<(async_channel::Sender<ShortcutEvent>, async_channel::Receiver<ShortcutEvent>)> = std::sync::OnceLock::new();
    CHANNEL.get_or_init(async_channel::unbounded)
}

/// Whether the desktop has the portal, as far as known.
pub fn portal() -> Portal {
    PORTAL.with(Cell::get)
}

/// The shortcuts the desktop has bound for Cera, as last read.
pub fn bound() -> Vec<Bound> {
    BOUND.with(|bound| bound.borrow().clone())
}

/// Whether a bind is under way.
pub fn busy() -> bool {
    BUSY.with(Cell::get)
}

/// `watch` is told each time the portal's state or the shortcuts change, until it returns false (its rows are gone).
pub fn watch(watch: impl Fn() -> bool + 'static) {
    WATCHERS.with(|watchers| watchers.borrow_mut().push(Box::new(watch)));
}

fn tell() {
    let mut watchers = WATCHERS.with(|watchers| std::mem::take(&mut *watchers.borrow_mut()));
    watchers.retain(|watcher| watcher());
    WATCHERS.with(|kept| {
        let mut kept = kept.borrow_mut();
        let added = std::mem::take(&mut *kept);
        *kept = watchers;
        kept.extend(added);
    });
}

/// The file the actions set are kept in between runs ([`outside_shortcuts::remembered`]).
fn kept_file() -> Option<std::path::PathBuf> {
    cera_linux::paths::paths().map(|paths| paths.data.join("outside-shortcuts"))
}

/// What the desktop bound, as it said: shown, and kept for the next start.
fn set_bound(bound: Vec<Bound>) {
    if let Some(file) = kept_file() {
        let text = outside_shortcuts::to_remember(&bound);
        let unchanged = std::fs::read_to_string(&file).is_ok_and(|kept| kept == text);
        if !unchanged && let Err(error) = std::fs::write(&file, text) {
            glib::g_warning!("cera", "The shortcuts set could not be kept: {error}");
        }
    }
    BOUND.with(|kept| kept.replace(bound));
    tell();
}

/// At the start: a session, what an earlier run bound bound again, and its keys heard. Nothing is bound that the
/// person did not bind before; where the desktop has no portal, the page says so.
pub fn start() {
    let (sender, receiver) = events().clone();
    glib::spawn_future_local(async move {
        while let Ok(event) = receiver.recv().await {
            match event {
                ShortcutEvent::Activated { id, at, token } => {
                    let press = Some((id.clone(), at));
                    if LAST_PRESS.with(|last| last.replace(press.clone())) != press {
                        pressed(&id, token);
                    }
                }
                ShortcutEvent::Changed(bound) => set_bound(bound),
            }
        }
    });
    BUSY.with(|busy| busy.set(true));
    let kept = kept_file().and_then(|file| std::fs::read_to_string(file).ok());
    tasks::run(
        async move {
            let session = GlobalShortcuts::open(cera_linux::APP_ID).await?;
            // What an earlier run set: kept by Cera, since GNOME lists nothing to a new session, and what the
            // desktop lists where it does.
            let kept = kept.map(|kept| outside_shortcuts::remembered(&kept)).unwrap_or_default();
            let listed = session.list().await.unwrap_or_default();
            let wanted: Vec<_> = outside_shortcuts::ACTIONS
                .iter()
                .filter(|action| kept.contains(&action.id) || listed.iter().any(|bound| bound.id == action.id))
                .map(|action| (action.id, action.description, None))
                .collect();
            // Bound again in this session, so its keys reach it; the desktop knows them and asks nothing. Where it
            // asks after all (its settings forgot them) and the person cancels, they are no longer set.
            let bound = if wanted.is_empty() { Vec::new() } else { session.bind(&wanted, "").await.unwrap_or_default() };
            let configures = session.version() >= 2;
            take_over(Arc::new(session), sender);
            Ok::<_, String>((bound, configures))
        },
        |answer| {
            BUSY.with(|busy| busy.set(false));
            match answer {
                Ok((bound, configures)) => {
                    PORTAL.with(|portal| portal.set(Portal::Present { configures }));
                    set_bound(bound);
                }
                Err(problem) => {
                    glib::g_message!("cera", "No global shortcuts: {problem}");
                    PORTAL.with(|portal| portal.set(Portal::Missing));
                    tell();
                }
            }
        },
    );
}

/// Makes `session` the current one, whose word on what is bound is taken. The one before stays open and heard until
/// Cera quits: closing it makes KDE Plasma 6.8 take the keys of its actions from the app's other sessions too, and
/// GNOME 50 sends a key to the session that first bound it.
fn take_over(session: Arc<GlobalShortcuts>, sender: async_channel::Sender<ShortcutEvent>) {
    let current = Arc::new(AtomicBool::new(true));
    tasks::runtime().spawn({
        let session = Arc::clone(&session);
        let current = Arc::clone(&current);
        async move {
            let Ok(events) = session.events().await else { return };
            let mut events = std::pin::pin!(events);
            while let Some(event) = events.next().await {
                if matches!(event, ShortcutEvent::Changed(_)) && !current.load(Ordering::Relaxed) {
                    continue;
                }
                if sender.send(event).await.is_err() {
                    return;
                }
            }
        }
    });
    let before = CURRENT.lock().ok().and_then(|mut now| now.replace(Current { session, current }));
    if let Some(before) = before {
        before.current.store(false, Ordering::Relaxed);
        if let Ok(mut kept) = KEPT_OPEN.lock() {
            kept.push(before.session);
        }
    }
}

/// Sessions replaced during this run, left open (see `take_over`).
static KEPT_OPEN: Mutex<Vec<Arc<GlobalShortcuts>>> = Mutex::new(Vec::new());

/// Set…: asks the desktop to bind `id`, every action bound already kept, in its own dialog; `done` is told what it
/// said (`Err` when the person cancelled or the desktop refused).
pub fn set(id: &str, done: impl FnOnce(Result<(), String>) + 'static) {
    let wanted = outside_shortcuts::to_bind(&bound(), id);
    bind(wanted, done);
}

/// Change…: the desktop's own settings of Cera's shortcuts where the portal has them, else the bind again. A desktop
/// that binds again what it knows without asking (GNOME 50) leaves the keys as they were: `done` is then told where
/// the desktop keeps them, `Ok(Some(words))`.
pub fn change(id: &str, done: impl FnOnce(Result<Option<String>, String>) + 'static) {
    let session = CURRENT.lock().ok().and_then(|current| current.as_ref().map(|current| Arc::clone(&current.session)));
    match (portal(), session) {
        (Portal::Present { configures: true }, Some(session)) => {
            tasks::run(async move { session.configure("", None).await }, move |answer| done(answer.map(|()| None)));
        }
        _ => {
            let before = bound();
            set(id, move |answer| {
                done(answer.map(|()| {
                    (bound() == before).then(|| {
                        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
                        // The name of Cera's app ID in its desktop file, as the desktop's settings list it.
                        outside_shortcuts::change_where(&desktop, "Cera Mail")
                    })
                }))
            });
        }
    }
}

fn bind(wanted: Vec<(&'static str, &'static str, Option<&'static str>)>, done: impl FnOnce(Result<(), String>) + 'static) {
    if BUSY.with(|busy| busy.replace(true)) {
        return done(Err("The desktop is still asking".to_owned()));
    }
    tell();
    let sender = events().0.clone();
    let current = CURRENT.lock().ok().and_then(|current| current.as_ref().map(|current| Arc::clone(&current.session)));
    tasks::run(
        async move {
            // Bound again in the session open now, where the portal allows it.
            if let Some(session) = current {
                match session.bind(&wanted, "").await {
                    Ok(bound) => return Ok(bound),
                    Err(problem) if problem.ends_with("cancelled") => return Err(problem),
                    Err(problem) => tracing::info!(%problem, "the open session would not bind again; a new session binds"),
                }
            }
            let session = GlobalShortcuts::open(cera_linux::APP_ID).await?;
            let bound = session.bind(&wanted, "").await?;
            take_over(Arc::new(session), sender);
            Ok::<_, String>(bound)
        },
        move |answer| {
            BUSY.with(|busy| busy.set(false));
            match answer {
                Ok(bound) => {
                    set_bound(bound);
                    done(Ok(()));
                }
                Err(problem) => {
                    tell();
                    done(Err(problem));
                }
            }
        },
    );
}

/// Reads the shortcuts again (Preferences' page opening): the desktop's settings may have changed them.
pub fn refresh() {
    let session = CURRENT.lock().ok().and_then(|current| current.as_ref().map(|current| Arc::clone(&current.session)));
    let Some(session) = session else { return };
    tasks::run(async move { session.list().await }, |listed| {
        // An empty list is not taken for "none set": GNOME may list nothing; a shortcut removed in the desktop's
        // settings comes as ShortcutsChanged.
        if let Ok(bound) = listed
            && !bound.is_empty()
        {
            set_bound(bound);
        }
    });
}

/// A key pressed: the action it is bound to, its window taking the focus with the portal's token.
fn pressed(id: &str, token: Option<String>) {
    if let Some(token) = token.as_deref() {
        give_token(token);
    }
    let Some(app) = gio::Application::default() else { return };
    match id {
        "go-to" => crate::application::go_to_anywhere(),
        "new-message" | "new-event" | "new-contact" | "mail" | "calendar" | "contacts" => app.activate_action(id, None),
        _ => {}
    }
}

/// Hands GTK the activation token the next window presented shows itself with, as GTK does with the token a launch
/// brings (`GtkApplication`'s own, on Wayland). Nothing elsewhere: on X11 the window is raised as ever.
pub fn give_token(token: &str) {
    unsafe extern "C" {
        fn gdk_wayland_display_set_startup_notification_id(display: *mut gdk::ffi::GdkDisplay, startup_id: *const std::ffi::c_char);
    }
    let Some(display) = gdk::Display::default() else { return };
    if display.type_().name() != "GdkWaylandDisplay" {
        return;
    }
    let Ok(token) = std::ffi::CString::new(token) else { return };
    use glib::translate::ToGlibPtr as _;
    // SAFETY: a Wayland display, alive for the call; GTK copies the string.
    unsafe { gdk_wayland_display_set_startup_notification_id(display.to_glib_none().0, token.as_ptr()) };
}

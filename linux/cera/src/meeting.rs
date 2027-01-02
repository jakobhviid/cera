//! A meeting's link opened from a GNOME window (Join on an event's card, its menu, Go To, Ctrl+J, a reminder's
//! notification, the invitation card, a link in a message's body) or from outside (`proton-meet:`, which Mail's
//! launcher is registered for): sent where the core's one route for Proton Meet links says (`cera_core::meet::route`,
//! Preferences, General: Open Meet Links In): the browser, Cera's own Meet window ([`crate::meet_window`], in a build
//! with Meet), or Proton's Meet app, found by asking GIO which apps open `proton-meet:` and launched by its desktop
//! file, never as the scheme's default, which may be Cera.
//!
//! The meetings are the core's (`cera_core::meeting::Meetings`), opened in this process by `cera_meet`'s host where
//! the build links Meet's core (the feature `meet`): one at a time, each on a fork of the account's session.

use std::cell::OnceCell;

use cera_core::meet::{self, Link, MeetApp, Offered, Route};
use cera_core::meeting::Meetings;
use gtk::gio;
#[cfg(feature = "meet")]
use gtk::glib;
use gtk::prelude::*;

/// Cera's Meet window is in this build.
pub const WINDOW_BUILT: bool = cfg!(feature = "meet");

/// What this GNOME build has for Meet links: its window where Meet is built in, and Proton's Meet app where GIO knows
/// one.
pub fn offered() -> Offered {
    Offered { window: WINDOW_BUILT, app: meet_app() }
}

/// Whether the desktop file `id` is one of Cera's (Mail's launcher opens `proton-meet:` too, in every build).
fn is_cera(id: &str) -> bool {
    id.starts_with("dev.hviid.Cera")
}

/// Proton's Meet app, if GIO knows an app, not Cera, whose desktop file says it opens `proton-meet:` links: wherever
/// it came from (a package, a Flatpak, a download with its desktop file). In Cera's Flatpak only what the sandbox sees.
pub fn meet_app() -> Option<MeetApp> {
    gio::AppInfo::all_for_type("x-scheme-handler/proton-meet").into_iter().find_map(|info| {
        let id = info.id()?.to_string();
        (!is_cera(&id)).then(|| MeetApp { id, name: info.display_name().to_string() })
    })
}

/// Opens the meeting `link` where the core's route sends it, over `parent`.
pub fn join(parent: Option<&impl IsA<gtk::Window>>, link: &str) {
    join_as(parent, link, None);
}

/// Opens `link` as [`join`] does; in Cera's window with `account` (Proton's user ID) where one is given, else the first
/// open account.
pub fn join_as(parent: Option<&impl IsA<gtk::Window>>, link: &str, account: Option<&str>) {
    match meet::route(&crate::settings::get(), &offered(), link) {
        Route::Browser { href } => browser(parent, &href),
        Route::App { app, href } => {
            if let Err(why) = launch_app(parent, &app, &href) {
                tracing::warn!("Proton's Meet app did not open the link: {why}");
                crate::application::toast_in_front(&cera_core::reading::link_not_opened(&why));
                browser(parent, &meet::browser_address(&href));
            }
        }
        Route::Cera { link } => open_in_cera(link, account.map(str::to_owned)),
    }
}

fn browser(parent: Option<&impl IsA<gtk::Window>>, href: &str) {
    gtk::UriLauncher::new(href).launch(parent, gio::Cancellable::NONE, |_| {});
}

/// Launches the desktop file `app` with `href`: that app, by name, as GIO lists it for the scheme.
fn launch_app(parent: Option<&impl IsA<gtk::Window>>, app: &str, href: &str) -> Result<(), String> {
    let info = gio::AppInfo::all_for_type("x-scheme-handler/proton-meet")
        .into_iter()
        .find(|info| info.id().is_some_and(|id| id == app))
        .ok_or_else(|| format!("{app} is not installed"))?;
    let context = parent
        .map(|parent| gtk::prelude::WidgetExt::display(parent.as_ref()))
        .or_else(gtk::gdk::Display::default)
        .map(|display| display.app_launch_context());
    info.launch_uris(&[href], context.as_ref()).map_err(|error| error.message().to_owned())
}

thread_local! {
    static MEETINGS: OnceCell<Meetings> = const { OnceCell::new() };
}

/// The meetings of this process, made the first time one is opened (after the core, which Meet's core needs open).
pub fn meetings() -> Meetings {
    MEETINGS.with(|meetings| meetings.get_or_init(make_meetings).clone())
}

#[cfg(not(feature = "meet"))]
fn make_meetings() -> Meetings {
    Meetings::default()
}

#[cfg(feature = "meet")]
fn make_meetings() -> Meetings {
    use std::sync::{Arc, OnceLock};
    let runtime = crate::tasks::runtime().handle().clone();
    let stores = cera_linux::paths::paths().map(|paths| paths.cache.join("meet")).unwrap_or_else(|| std::env::temp_dir().join("cera-meet"));
    let accounts: cera_meet::live::Accounts = Arc::new(joining::find);
    // One media loop for both platforms (`cera_meet::media`) on GNOME's devices (`crate::meet_media`): the test sources
    // of a build of one's own are GStreamer's, in those devices.
    let devices = crate::meet_media::devices(runtime.clone());
    let made = Arc::new(OnceLock::new());
    // What this machine encodes and decodes video with: probed once, from the first meeting opened, ready by the time
    // its call connects (`crate::meet_video`).
    crate::meet_video::start();
    let codecs: cera_meet::media::Codecs = Arc::new(|| crate::meet_video::probe().codecs());
    let calls = cera_meet::live::RoomCalls { media: Some(cera_meet::media::sink(Arc::clone(&devices), Arc::clone(&made), runtime.clone(), false)), codecs: Some(codecs) };
    let host = cera_meet::live::MeetHost::new(stores, accounts, calls, runtime.clone());
    let host = cera_meet::media::following(Arc::new(host), devices, runtime);
    let meetings = Meetings::new(Some(host)).remembering(Arc::new(KeptChoices));
    let _ = made.set(meetings.clone());
    meetings
}

/// The devices each account chose, kept in the settings (`Preferences::meet_devices`): read from the file, which holds
/// what the process holds since every change is kept at once, so the meeting may open on any thread; written on the
/// main loop, where the settings are.
#[cfg(feature = "meet")]
struct KeptChoices;

#[cfg(feature = "meet")]
impl cera_core::meeting::Remember for KeptChoices {
    fn chosen(&self, account: &str) -> cera_core::meeting::Choices {
        crate::settings::on_disk().meet_devices.get(account).cloned().unwrap_or_default()
    }

    fn keep(&self, account: &str, choices: &cera_core::meeting::Choices) {
        let (account, choices) = (account.to_owned(), choices.clone());
        glib::MainContext::default().invoke(move || {
            crate::settings::change(|settings| {
                if choices == cera_core::meeting::Choices::default() {
                    settings.meet_devices.remove(&account);
                } else {
                    settings.meet_devices.insert(account, choices);
                }
            });
        });
    }
}

/// The accounts a meeting may be joined with, put here on the main loop as a meeting is opened, for Meet's host, which
/// asks from the runtime.
#[cfg(feature = "meet")]
mod joining {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, PoisonError};

    use cera_core::core::OpenAccount;

    /// Each account by its user ID: open, and the name its lobby starts with.
    type Kept = HashMap<String, (Arc<OpenAccount>, String)>;

    static ACCOUNTS: Mutex<Option<Kept>> = Mutex::new(None);

    pub fn put(user_id: &str, open: Arc<OpenAccount>, name: String) {
        ACCOUNTS.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default().insert(user_id.to_owned(), (open, name));
    }

    pub fn find(user_id: &str) -> Option<cera_meet::live::Joining> {
        let accounts = ACCOUNTS.lock().unwrap_or_else(PoisonError::into_inner);
        let (open, name) = accounts.as_ref()?.get(user_id)?;
        Some(cera_meet::live::Joining { open: Arc::clone(open), name: name.clone() })
    }
}

/// Opens `link`'s meeting in Cera's window with `account`, or the first open account: its window if it is open, else
/// a new one following the meeting from its opening; refused in the front window's words (another meeting open, no
/// account, no Meet in this build).
fn open_in_cera(link: Link, account: Option<String>) {
    crate::application::with_model(move |model| {
        let accounts = model.open_accounts();
        let chosen = account.as_deref().and_then(|wanted| accounts.iter().find(|(kept, _)| kept.user_id == wanted)).or_else(|| accounts.first());
        let Some((kept, open)) = chosen else {
            crate::application::toast_in_front(cera_core::meeting::words::NO_ACCOUNT);
            return;
        };
        #[cfg(feature = "meet")]
        joining::put(&kept.user_id, std::sync::Arc::clone(open), crate::model::shown_name(kept));
        #[cfg(not(feature = "meet"))]
        let _ = open;
        let meetings = meetings();
        match meetings.open(&kept.user_id, link) {
            Ok(key) => show_window(&meetings, &key),
            Err(refused) => {
                // Another meeting open: its window comes forward, with the words.
                if let Some(window) = meetings.open_keys().first().and_then(|key| crate::meet_window::window_of(key)) {
                    window.present();
                }
                crate::application::toast_in_front(refused.words());
            }
        }
    });
}

/// The meeting `key`'s window, brought forward, or made and following the meeting.
fn show_window(meetings: &Meetings, key: &str) {
    if let Some(window) = crate::meet_window::window_of(key) {
        window.present();
        return;
    }
    let Some(state) = meetings.watch(key) else { return };
    // The call's pictures, drawn in the window as the media put them. (The devices are followed from the meeting's
    // opening by `cera_meet::media::following`, once its lobby is read: GStreamer loads its plugins, and with them the
    // system's own crypto library, into the process, which raced the opening of Meet's store, SQLCipher on the OpenSSL
    // built in, and failed it with "out of memory" on the lab's VM, MN6, two opens of five.)
    #[cfg(feature = "meet")]
    crate::meet_media::show_pictures(meetings, key);
    let Some(app) = gio::Application::default().and_downcast::<adw::Application>() else { return };
    let (acting, key_owned) = (meetings.clone(), key.to_owned());
    let window = crate::meet_window::MeetWindow::new(Some(&app), std::rc::Rc::new(move |act| {
        acting.act(&key_owned, act);
    }));
    crate::meet_window::remember(key, &window);
    crate::meet_window::follow(&window, state);
    window.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cera_is_never_its_own_meet_app() {
        for id in ["dev.hviid.Cera.desktop", "dev.hviid.Cera.Dev.desktop", "dev.hviid.Cera.Calendar.desktop"] {
            assert!(is_cera(id), "{id}");
        }
        assert!(!is_cera("me.proton.Meet.desktop"));
        assert!(!is_cera("proton-meet.desktop"));
    }
}

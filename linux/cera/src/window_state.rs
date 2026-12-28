//! Where the windows were (`cera_core::windows`): a window opens at the size it had and maximized if it was, and the
//! windows open at quit are open again at the next plain start. Kept in `windows.json` in the data folder, read once
//! and kept for the process. GNOME's compositor places a window itself and GTK 4 cannot ask it to, so what is kept
//! is the size and whether the window was maximized.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use adw::prelude::*;
use cera_core::windows::{FILE, Kind, Windows};
use gtk::glib;

/// How long after the last resize the size is kept: a drag changes it at every frame.
const SETTLE: Duration = Duration::from_millis(700);

/// How long after the last change of a place it is written: arrowing down a list changes it at every row.
const PLACE_SETTLE: Duration = Duration::from_millis(400);

thread_local! {
    static KEPT: RefCell<Option<Windows>> = const { RefCell::new(None) };
    /// The write of the places waiting for the last change to settle.
    static WRITING: RefCell<Option<glib::SourceId>> = const { RefCell::new(None) };
}

fn path() -> Option<PathBuf> {
    // A test keeps nothing on disk: it would write into the developer's own data folder.
    if cfg!(test) {
        return None;
    }
    cera_linux::paths::paths().map(|paths| paths.data.join(FILE))
}

/// What is kept now.
pub fn get() -> Windows {
    KEPT.with(|kept| kept.borrow_mut().get_or_insert_with(|| path().map(|path| Windows::load(&path)).unwrap_or_default()).clone())
}

/// Changes what is kept with `change` and writes it, when it is a change.
fn change(change: impl FnOnce(&mut Windows)) {
    let before = get();
    let mut after = before.clone();
    change(&mut after);
    if after == before {
        return;
    }
    KEPT.with(|kept| kept.replace(Some(after.clone())));
    if let Some(path) = path()
        && let Err(error) = after.save(&path)
    {
        glib::g_warning!("cera", "Cera could not keep where its windows are: {error}");
    }
}

/// Changes the place inside a window with `change`, in memory at once and on disk once it has settled (and when a window
/// closes, [`flush`]).
fn change_place(change: impl FnOnce(&mut Windows)) {
    let before = get();
    let mut after = before.clone();
    change(&mut after);
    if after == before {
        return;
    }
    KEPT.with(|kept| kept.replace(Some(after)));
    WRITING.with(|writing| {
        if let Some(source) = writing.borrow_mut().take() {
            source.remove();
        }
        writing.replace(Some(glib::timeout_add_local_once(PLACE_SETTLE, || {
            WRITING.with(|writing| writing.take());
            write();
        })));
    });
}

/// Writes what is kept now.
fn write() {
    if let Some(path) = path()
        && let Err(error) = get().save(&path)
    {
        glib::g_warning!("cera", "Cera could not keep where its windows are: {error}");
    }
}

/// Writes at once what a change of place waits to write: a window is closing.
pub fn flush() {
    let waiting = WRITING.with(|writing| writing.borrow_mut().take());
    if let Some(source) = waiting {
        source.remove();
        write();
    }
}

/// Mail's place changed: the list and the message shown.
pub fn keep_mail(place: Option<cera_core::windows::MailPlace>) {
    change_place(|windows| windows.set_mail(place));
}

/// The Calendar's place changed.
pub fn keep_calendar(place: cera_core::windows::CalendarPlace) {
    change_place(|windows| windows.set_calendar(Some(place)));
}

/// Contacts' place changed.
pub fn keep_contacts(place: cera_core::windows::ContactsPlace) {
    change_place(|windows| windows.set_contacts(Some(place)));
}

/// The person showed or hid the sidebar of `kind`'s window.
pub fn keep_sidebar(kind: Kind, shown: bool) {
    change(|windows| windows.set_sidebar(kind, shown));
}

/// The person dragged the list of `kind`'s window to `width` (within its divider's limits).
pub fn keep_list_width(kind: Kind, width: u16) {
    change(|windows| windows.set_list_width(kind, width));
}

/// A window of `kind` opened (shown) or closed, which is what the next plain start opens again.
pub fn opened(kind: Kind, open: bool) {
    change(|windows| windows.set_open(kind, open));
}

/// No window is open: a start at login opens none, and what was kept of the last run is not what is open now.
pub fn none_open() {
    change(Windows::none_open);
}

/// Makes `window` the size it had and maximized if it was; to be called before it is shown.
pub fn restore(window: &adw::ApplicationWindow, kind: Kind) {
    let frame = get().frame(kind);
    window.set_default_size(frame.width, frame.height);
    if frame.maximized {
        window.maximize();
    }
}

/// Keeps `window`'s size and whether it is maximized as they change, a moment after the last change, and when it closes.
pub fn follow(window: &adw::ApplicationWindow, kind: Kind) {
    let pending: std::rc::Rc<RefCell<Option<glib::SourceId>>> = std::rc::Rc::default();
    let weak = window.downgrade();
    let settle = move || {
        if let Some(window) = weak.upgrade() {
            keep(&window, kind);
        }
    };
    for property in ["default-width", "default-height", "maximized"] {
        let (pending, settle) = (std::rc::Rc::clone(&pending), settle.clone());
        window.connect_notify_local(Some(property), move |_, _| {
            if let Some(source) = pending.borrow_mut().take() {
                source.remove();
            }
            let (later, settle) = (std::rc::Rc::clone(&pending), settle.clone());
            pending.replace(Some(glib::timeout_add_local_once(SETTLE, move || {
                later.take();
                settle();
            })));
        });
    }
    // Closed at once: the last change is not waited for.
    let pending_at_close = std::rc::Rc::clone(&pending);
    window.connect_close_request(move |window| {
        if let Some(source) = pending_at_close.borrow_mut().take() {
            source.remove();
        }
        keep(window, kind);
        flush();
        glib::Propagation::Proceed
    });
}

/// Keeps `window`'s size now, when it is a size a person has (a hidden or minimized window has none worth keeping).
fn keep(window: &adw::ApplicationWindow, kind: Kind) {
    let (width, height) = window.default_size();
    let maximized = window.is_maximized();
    change(|windows| windows.set_frame(kind, width, height, maximized));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> adw::ApplicationWindow {
        let app = adw::Application::builder().application_id("dev.hviid.CeraTest").build();
        adw::ApplicationWindow::new(&app)
    }

    /// A window opens at the size kept for its kind, and a resize and a maximize are kept for the next one.
    #[test]
    fn a_window_opens_at_its_kept_size_and_keeps_a_new_one() {
        crate::gtk_test::run("a_window_opens_at_its_kept_size_and_keeps_a_new_one", || {
            change(|windows| windows.set_frame(Kind::Contacts, 820, 540, false));
            let first = window();
            restore(&first, Kind::Contacts);
            assert_eq!(first.default_size(), (820, 540));
            assert!(!first.is_maximized());
            first.set_default_size(900, 600);
            keep(&first, Kind::Contacts);
            assert_eq!(get().frame(Kind::Contacts).width, 900);
            // Not moved: the kind's own size.
            let other = window();
            restore(&other, Kind::Viewer);
            assert_eq!(other.default_size(), (760, 640));
            // Opened and closed windows are what the next start opens.
            opened(Kind::Calendar, true);
            assert_eq!(get().open(), [Kind::Calendar]);
            opened(Kind::Calendar, false);
            assert!(get().open().is_empty());
        });
    }
}

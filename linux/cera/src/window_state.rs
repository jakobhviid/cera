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

/// The person showed or hid the Calendar window's event pane, in Day (`day`) or the other views.
pub fn keep_pane(day: bool, shown: bool) {
    change(|windows| windows.set_pane(Kind::Calendar, day, shown));
}

/// The person showed or hid Mail's person pane.
pub fn keep_person_pane(shown: bool) {
    change(|windows| windows.set_pane(Kind::Mail, false, shown));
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

/// Makes `window` the size it had and maximized if it was; to be called before it is shown. A window kept not
/// maximized stays so: where the desktop maximizes it as it is shown, it is given back its size ([`stay_unmaximized`]).
pub fn restore(window: &adw::ApplicationWindow, kind: Kind) {
    let frame = get().frame(kind);
    window.set_default_size(frame.width, frame.height);
    if frame.maximized {
        window.maximize();
    }
    stay_unmaximized(window, kind);
}

/// How long after a window is shown a maximize is taken for the desktop's own rather than the person's.
const OPENING: Duration = Duration::from_secs(1);

/// How long after the desktop unmaximized a window the kept size is asked for: after the desktop's own size has come.
const RESIZE_AFTER: Duration = Duration::from_millis(250);

/// Each time `window` is shown with a size kept not maximized (`Windows::kept_unmaximized`), a maximize in its first
/// moment is undone and the kept size asked for again. GNOME's compositor maximizes a new window that covers more than
/// four fifths of the screen (mutter's `auto-maximize`, on by default), and unmaximizing it then gives a size of the
/// compositor's own, a little smaller: a Mail window left at 1200 by 720 on a 1280 by 800 screen came back maximized at
/// every start, and the person had to size it again (seen 2026-12-29). GTK 4 sizes a shown window again when its
/// default size changes.
fn stay_unmaximized(window: &adw::ApplicationWindow, kind: Kind) {
    // When the window was shown, the size to give back, and whether the unmaximize was asked for.
    let opening: std::rc::Rc<std::cell::Cell<Option<(std::time::Instant, cera_core::windows::Frame, bool)>>> = std::rc::Rc::default();
    let undo = {
        let opening = std::rc::Rc::clone(&opening);
        move |window: &adw::ApplicationWindow| {
            let Some((shown, frame, asked)) = opening.get() else { return };
            if !asked && shown.elapsed() > OPENING {
                opening.set(None);
            } else if window.is_maximized() && !asked {
                opening.set(Some((shown, frame, true)));
                window.unmaximize();
            } else if !window.is_maximized() && asked {
                opening.set(None);
                // The desktop's own size for the unmaximized window comes just after its state, and would be the
                // one kept: the kept size is asked for once it has come.
                let weak = window.downgrade();
                glib::timeout_add_local_once(RESIZE_AFTER, move || {
                    if let Some(window) = weak.upgrade()
                        && !window.is_maximized()
                    {
                        window.set_default_size(frame.width, frame.height);
                    }
                });
            }
        }
    };
    window.connect_map({
        let (opening, undo) = (std::rc::Rc::clone(&opening), undo.clone());
        move |window| {
            opening.set(get().kept_unmaximized(kind).map(|frame| (std::time::Instant::now(), frame, false)));
            undo(window);
        }
    });
    window.connect_notify_local(Some("maximized"), move |window, _| undo(window));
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
    // Hidden or gone without a close (Quit, a signal, the restart after an update): a change still settling is kept
    // now, as the process may end before it would have been.
    window.connect_unmap(move |window| {
        if let Some(source) = pending.borrow_mut().take() {
            source.remove();
            keep(window, kind);
        }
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

    fn spin(wait: Duration) {
        let context = glib::MainContext::default();
        let until = std::time::Instant::now() + wait;
        while std::time::Instant::now() < until {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A window kept unmaximized that the desktop maximizes as it is shown (GNOME's auto-maximize, stood in for here)
    /// is given back its size, and that size is what is kept; one the person maximizes later stays maximized.
    #[test]
    fn a_window_maximized_by_the_desktop_as_it_opens_gets_its_size_back() {
        crate::gtk_test::run("a_window_maximized_by_the_desktop_as_it_opens_gets_its_size_back", || {
            change(|windows| windows.set_frame(Kind::Calendar, 700, 500, false));
            let window = window();
            restore(&window, Kind::Calendar);
            follow(&window, Kind::Calendar);
            window.connect_map(|window| window.maximize());
            window.present();
            spin(RESIZE_AFTER + Duration::from_millis(400));
            assert!(!window.is_maximized(), "unmaximized again");
            assert_eq!(window.default_size(), (700, 500));
            spin(SETTLE + Duration::from_millis(300));
            assert_eq!(get().frame(Kind::Calendar), cera_core::windows::Frame { width: 700, height: 500, maximized: false });

            spin(OPENING);
            window.maximize();
            spin(SETTLE + Duration::from_millis(300));
            assert!(window.is_maximized(), "the person's own maximize stays");
            assert!(get().frame(Kind::Calendar).maximized);
            window.close();
        });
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

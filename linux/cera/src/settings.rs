//! Cera's own settings on this computer (`cera_core::preferences`), kept in `settings.json` in the data folder, read
//! once and kept for the process. A change is kept at once and told to the Mail window, which follows it in what it
//! shows (the conversation's order, the Reply button and message text size); the rest is read where it is used (what
//! is selected after a move, when a message is marked read, whether a link asks).

use std::cell::RefCell;
use std::path::PathBuf;

use cera_core::preferences::{FILE, Preferences};
use gtk::glib;

thread_local! {
    static KEPT: RefCell<Option<Preferences>> = const { RefCell::new(None) };
}

fn path() -> Option<PathBuf> {
    cera_linux::paths::paths().map(|paths| paths.data.join(FILE))
}

/// The settings now.
pub fn get() -> Preferences {
    KEPT.with(|kept| kept.borrow_mut().get_or_insert_with(|| path().map(|path| Preferences::load(&path)).unwrap_or_default()).clone())
}

/// The settings as kept on disk, for a task on another thread (the settings in use are the main thread's).
pub fn on_disk() -> Preferences {
    path().map(|path| Preferences::load(&path)).unwrap_or_default()
}

/// Changes the settings with `change`, keeps them, and tells the Mail window, if open, what changed.
pub fn change(change: impl FnOnce(&mut Preferences)) {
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
        glib::g_warning!("cera", "Cera could not keep its settings: {error}");
    }
    if let Some(mail) = crate::application::mail() {
        mail.settings_changed(&before, &after);
    }
    crate::application::viewers_follow(&before, &after);
    crate::tray::settings_changed(&before, &after);
    crate::notifications::settings_changed(&before, &after);
    crate::icons::settings_changed(&before, &after);
    crate::mcp::settings_changed(&before, &after);
    crate::avatars::settings_changed(&before, &after);
    crate::site_icons::settings_changed(&before, &after);
    if before.save_contacts_in != after.save_contacts_in {
        crate::card_names::save_in_changed();
        crate::contacts_area::save_in_changed();
    }
    if before.colours != after.colours {
        crate::calendar::colours_changed(after.colours);
        // A one-line tile's time is dimmed in Soft only, and is part of its words: the events are drawn again.
        if let Some(calendar) = crate::calendar::open_window() {
            calendar.redraw();
        }
    }
    if before.show_up_next != after.show_up_next
        && let Some(calendar) = crate::calendar::open_window()
    {
        calendar.up_next_changed();
    }
    if before.calendar_hours != after.calendar_hours
        && let Some(calendar) = crate::calendar::open_window()
    {
        calendar.hours_changed();
    }
    if before.calendars_on_every_device != after.calendars_on_every_device
        && let Some(calendar) = crate::calendar::open_window()
    {
        calendar.relist();
    } else if (before.show_declined, before.days_per_week, before.day_starts, before.day_ends)
        != (after.show_declined, after.days_per_week, after.day_starts, after.day_ends)
        && let Some(calendar) = crate::calendar::open_window()
    {
        calendar.read();
    }
}

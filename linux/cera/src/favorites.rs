//! Favorites on GNOME (DESIGN.md, "The sidebar", "Favorites"): the places pinned to the top of Mail's sidebar, in the
//! order pinned, the first nine on Ctrl+1 to Ctrl+9. Which places may be pinned, their order and their keys are the
//! core's (`cera_core::favorites`); this holds the one copy every Mail window shares, in `favorites.json` in Cera's
//! data folder, and tells the windows when it changes. **A view kept on this computer, never state**: pinning and
//! reordering ask Proton nothing.

use std::cell::RefCell;
use std::path::PathBuf;

use cera_core::favorites::Favorites;
use gtk::glib;

thread_local! {
    static KEPT: RefCell<Option<Favorites>> = const { RefCell::new(None) };
    /// Each window's sidebar, told when they change (a closed window's channel is dropped at the next change).
    static WATCHING: RefCell<Vec<async_channel::Sender<()>>> = const { RefCell::new(Vec::new()) };
}

fn folder() -> Option<PathBuf> {
    // A test keeps nothing on disk: it would write into the developer's own data folder.
    if cfg!(test) {
        return None;
    }
    cera_linux::paths::paths().map(|paths| paths.data)
}

/// What is kept now, read from the file once.
pub fn get() -> Favorites {
    KEPT.with(|kept| kept.borrow_mut().get_or_insert_with(|| folder().map(|folder| Favorites::load(&folder)).unwrap_or_default()).clone())
}

/// Changes what is kept with `change`, which says whether it changed anything; writes it and tells every window when it
/// did. The same act a drag, a menu's choice and Move Up make, so every way of changing them keeps them the same.
pub fn change(change: impl FnOnce(&mut Favorites) -> bool) -> bool {
    let mut after = get();
    if !change(&mut after) {
        return false;
    }
    KEPT.with(|kept| kept.replace(Some(after.clone())));
    if let Some(folder) = folder()
        && let Err(error) = after.save(&folder)
    {
        glib::g_warning!("cera", "Cera could not keep the favorites: {error}");
    }
    ring();
    true
}

/// `ring` is sent a unit each time the favorites change, for as long as its receiver lives.
pub fn watch(ring: async_channel::Sender<()>) {
    WATCHING.with(|watching| watching.borrow_mut().push(ring));
}

/// Tells every window's sidebar to show again with nothing changed in what is kept: a place drag began or ended, which
/// shows and takes away Pinned as the target of an empty one.
pub fn ring() {
    WATCHING.with(|watching| watching.borrow_mut().retain(|ring| ring.try_send(()).is_ok()));
}

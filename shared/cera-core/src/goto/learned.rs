//! What Go To and the pickers learn (DESIGN.md, "What Go To is for, and its rules": "it learns per typed text, on
//! this device only, with Forget in Privacy"), kept in two files of the data folder: [`GO_TO`] for Go To's lists (its
//! top level and every level opened from it, in every window), [`PICKERS`] for Move to… and Label As…, so a folder
//! picked to move to does not rank above a place to go to.
//!
//! **The rule:** a row picked with nothing typed is counted as used (it heads the list before anything is typed);
//! picked for a text, it is learned for that text's key (`quickpick::Query::key`) and comes first the next time that
//! text is typed. **One copy of each file in a process** ([`Learned::shared`]): every window of GNOME's app, and every
//! app the Mac's core process serves, holds the same learning, so what one learns or forgets all of them have.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

use quickpick::{FileStore, Query, Store};

/// Go To's learning, in the data folder.
pub const GO_TO: &str = "goto.json";
/// Move to…'s and Label As…'s learning, in the data folder.
pub const PICKERS: &str = "pickers.json";

/// What is learned of one family of lists, in one file; none kept where there is no file (a test, a tool).
pub struct Learned {
    store: Mutex<Option<FileStore>>,
}

fn shared() -> &'static Mutex<HashMap<PathBuf, Arc<Learned>>> {
    static SHARED: OnceLock<Mutex<HashMap<PathBuf, Arc<Learned>>>> = OnceLock::new();
    SHARED.get_or_init(Mutex::default)
}

impl Learned {
    /// The process's one copy of the learning in `path` (`data/goto.json`), read the first time it is asked for.
    pub fn shared(path: &Path) -> Arc<Self> {
        let mut kept = shared().lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(kept.entry(path.to_owned()).or_insert_with(|| Arc::new(Self { store: Mutex::new(Some(FileStore::open(path))) })))
    }

    /// The process's one copy of `file` ([`GO_TO`], [`PICKERS`]) in the data folder `data`; nothing kept where there is
    /// none.
    pub fn of(data: Option<&Path>, file: &str) -> Arc<Self> {
        match data {
            Some(data) => Self::shared(&data.join(file)),
            None => Self::none(),
        }
    }

    /// Nothing learned and nothing kept.
    pub fn none() -> Arc<Self> {
        Arc::new(Self { store: Mutex::new(None) })
    }

    fn locked(&self) -> std::sync::MutexGuard<'_, Option<FileStore>> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `id` picked for `typed`: used, with nothing typed; else learned for the text. Kept on disk at once.
    pub fn learn(&self, id: &str, typed: &str) -> std::io::Result<()> {
        let mut store = self.locked();
        let Some(store) = store.as_mut() else { return Ok(()) };
        let key = Query::parse(typed).key();
        let now = SystemTime::now();
        store.change(|learned| if key.is_empty() { learned.used(id, now) } else { learned.picked(id, &key, now) });
        store.save()
    }

    /// Forgets everything learned (Forget What Go To Has Learned): the lists show the first run's order again.
    pub fn forget_all(&self) -> std::io::Result<()> {
        let mut store = self.locked();
        let Some(store) = store.as_mut() else { return Ok(()) };
        store.change(Store::forget_all);
        store.save()
    }

    /// Whether `id` was ever picked.
    pub fn used(&self, id: &str) -> bool {
        self.locked().as_ref().is_some_and(|store| store.store().last_used(id).is_some())
    }

    /// Reads what is learned.
    pub fn with<T>(&self, read: impl FnOnce(&Store) -> T) -> T {
        let store = self.locked();
        let empty = Store::new();
        read(store.as_ref().map_or(&empty, FileStore::store))
    }
}

/// The question Forget What Go To Has Learned asks first, and what is said once it is done (GNOME's dialog and the
/// Mac's sheet read these).
pub const FORGET_TITLE: &str = "Forget What Go To Has Learned?";
pub const FORGET_WORDS: &str = "Go To, Move to… and Label As… list their rows as on the first run again. Nothing else is removed.";
pub const FORGET_CONFIRM: &str = "Forget";
pub const FORGET_CANCEL: &str = "Cancel";
pub const FORGET_BUTTON: &str = "Forget…";
pub const FORGET_DONE: &str = "Go To has forgotten what it learned";

/// Forget What Go To Has Learned: both files of the data folder `data` forgotten, Go To's and the pickers', in every
/// window that holds them.
pub fn forget_everything(data: Option<&Path>) -> std::io::Result<()> {
    Learned::of(data, GO_TO).forget_all()?;
    Learned::of(data, PICKERS).forget_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_copy_of_each_file_serves_the_whole_process() {
        let folder = tempfile::tempdir().expect("a folder");
        let (first, second) = (Learned::of(Some(folder.path()), GO_TO), Learned::of(Some(folder.path()), GO_TO));
        assert!(Arc::ptr_eq(&first, &second), "one copy");
        assert!(!Arc::ptr_eq(&first, &Learned::of(Some(folder.path()), PICKERS)), "the pickers' file is its own");

        first.learn("place:inbox", "").expect("kept");
        assert!(second.used("place:inbox"), "what one learns the other has");
        // Learned for a text once picked for it twice (`quickpick::store::LEARNED_AFTER`).
        first.learn("cmd:archive", "arc").expect("kept");
        first.learn("cmd:archive", "arc").expect("kept");
        assert_eq!(second.with(|store| store.learned("arc").map(str::to_owned)).as_deref(), Some("cmd:archive"));
        assert!(folder.path().join(GO_TO).exists(), "on disk at once");

        forget_everything(Some(folder.path())).expect("forgotten");
        assert!(!second.used("place:inbox") && second.with(|store| store.learned("arc").is_none()));
    }

    #[test]
    fn nothing_is_kept_without_a_folder() {
        let none = Learned::of(None, GO_TO);
        none.learn("place:inbox", "").expect("nothing to keep");
        assert!(!none.used("place:inbox"));
    }
}

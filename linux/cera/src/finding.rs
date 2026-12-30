//! What each mailbox's list is filtered and sorted by, remembered per mailbox across runs: the core's
//! (`cera_core::list_views`), in Cera's data folder.

pub use cera_core::list_views::{Saved, Shapes, sort_name, sort_named, words};

/// Every mailbox's filter and order, as kept in Cera's data folder.
pub fn load() -> Shapes {
    let data = cera_linux::paths::paths().map(|paths| paths.data);
    Shapes::load(data.as_deref())
}

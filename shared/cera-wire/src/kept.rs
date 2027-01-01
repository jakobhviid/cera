//! Where the person was in an app's window, kept by the core across runs (`cera_core::windows`, DESIGN.md, "Where the
//! windows were is kept"). The app says where it is each time that changes ([`crate::messages::ToCore::Kept`]); the core
//! keeps it in its own file, and at the window's opening gives the place back as routes the window already takes
//! ([`crate::messages::ToCore::Restore`], [`crate::messages::Route`]).
//! Nothing here asks Proton anything, and a place that cannot be found again (a folder deleted, an account gone, a
//! contact gone) is left out: the window opens on its first place.

use serde::{Deserialize, Serialize};

use crate::calendar::CalendarView;

/// What an app says of where it is, or asks to be put back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "at", rename_all = "kebab-case")]
pub enum KeptRequest {
    /// Mail shows the list of the sidebar row `list` (`crate::views::PlaceRow::key`) and the conversation of the list's
    /// row `shown` ([`crate::views::MessageLine::key`]), either none.
    Mail { list: Option<String>, shown: Option<String> },
    /// The Calendar is on `view`, at the day `date` (`YYYY-MM-DD`). Said again when the window closes, which is when
    /// it was left (`cera_core::windows::CalendarPlace::opening`).
    Calendar { view: CalendarView, date: String },
    /// Contacts lists the group of the sidebar row `group` (none: All Contacts) and shows the contact of the list's
    /// row `contact` ([`crate::views::ContactRow::key`]), either none.
    Contacts { group: Option<String>, contact: Option<String> },
}

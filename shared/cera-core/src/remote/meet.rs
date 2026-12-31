//! Proton Meet links from the apps (an event's Join, Go To's Join Meeting, a link in a message's body), each sent by
//! the core's one route (`crate::meet::route`): today the browser, with Open Proton Meet in Cera on or off. Asks Proton
//! nothing.

use cera_wire::messages::LinkOpening;

use super::Inner;
use crate::meet::{self, Route};
use crate::reading;

/// Where a link an app asks about goes, as the route says, for `account` (none: the core's choice; the account a
/// window would join with, once there is a window).
pub(super) fn link(inner: &Inner, _account: Option<&str>, href: &str) -> LinkOpening {
    match meet::route(&super::settings::preferences(inner), href) {
        Route::Browser { href } => LinkOpening::Open { href, failed: reading::link_not_opened("") },
    }
}

/// A link in a message's body that opens at once, sent by the same route: a `proton-meet:` link as Meet's own address.
pub(super) fn in_body(inner: &Inner, opening: LinkOpening) -> LinkOpening {
    match opening {
        LinkOpening::Open { href, failed } => match meet::route(&super::settings::preferences(inner), &href) {
            Route::Browser { href } => LinkOpening::Open { href, failed },
        },
        asked => asked,
    }
}

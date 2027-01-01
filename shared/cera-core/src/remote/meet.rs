//! Proton Meet links from the apps (an event's Join, Go To's Join Meeting, a link in a message's body), each sent by
//! the core's one route (`crate::meet::route`): the browser, or Proton's Meet app where Open Meet Links In chose it and
//! the system has it. Cera's own window is not offered on the Mac until its window comes (MN5). Asks Proton nothing.

use cera_wire::messages::LinkOpening;

use super::Inner;
use crate::meet::{self, Offered, Route};
use crate::reading;

/// What the Mac has for Meet links: Proton's Meet app, if the system says it has one; Cera's window not yet (MN5).
pub(super) fn offered(inner: &Inner) -> Offered {
    Offered { window: false, app: inner.serving.meet_app.as_ref().and_then(|find| find()) }
}

/// The route's answer as the wire says it, `failed` what to say where the platform cannot open it.
fn opening(route: Route, failed: String) -> LinkOpening {
    match route {
        Route::Browser { href } => LinkOpening::Open { href, failed },
        Route::App { app, href } => LinkOpening::OpenWith { href, app, failed },
        // Not offered on the Mac: its window is MN5's.
        Route::Cera { link } => LinkOpening::Open { href: link.https(), failed },
    }
}

/// Where a link an app asks about goes, as the route says, for `account` (none: the core's choice; the account a
/// window would join with, once there is a window).
pub(super) fn link(inner: &Inner, _account: Option<&str>, href: &str) -> LinkOpening {
    opening(meet::route(&super::settings::preferences(inner), &offered(inner), href), reading::link_not_opened(""))
}

/// A link in a message's body that opens at once, sent by the same route.
pub(super) fn in_body(inner: &Inner, opening_now: LinkOpening) -> LinkOpening {
    match opening_now {
        LinkOpening::Open { href, failed } => opening(meet::route(&super::settings::preferences(inner), &offered(inner), &href), failed),
        asked => asked,
    }
}

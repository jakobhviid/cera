//! Proton Meet links from the apps (an event's Join, Go To's Join Meeting, a link in a message's body), each sent by
//! the core's one route (`crate::meet::route`): the browser, Cera's own Meet window (Mail's) where this build opens
//! meetings, or Proton's Meet app where Open Meet Links In chose it and the system has it. Asks Proton nothing.

use cera_wire::messages::LinkOpening;

use super::Inner;
use crate::meet::{self, Offered, Route};
use crate::reading;

/// What the Mac has for Meet links: Cera's window where this build opens meetings (Meet's core linked in the core
/// process), and Proton's Meet app, if the system says it has one.
pub(super) fn offered(inner: &Inner) -> Offered {
    Offered { window: inner.serving.meetings.built(), app: inner.serving.meet_app.as_ref().and_then(|find| find()) }
}

/// The route's answer as the wire says it, `failed` what to say where the platform cannot open it, `account` the one
/// Cera's window joins with (none: the core's choice).
fn opening(route: Route, failed: String, account: Option<&str>) -> LinkOpening {
    match route {
        Route::Browser { href } => LinkOpening::Open { href, failed },
        Route::App { app, href } => LinkOpening::OpenWith { href, app, failed },
        Route::Cera { link } => LinkOpening::Meeting { account: account.map(str::to_owned), href: link.https() },
    }
}

/// Where a link an app asks about goes, as the route says, for `account` (none: the core's choice): Cera's window
/// joins with it.
pub(super) fn link(inner: &Inner, account: Option<&str>, href: &str) -> LinkOpening {
    opening(meet::route(&super::settings::preferences(inner), &offered(inner), href), reading::link_not_opened(""), account)
}

/// A link in a message's body that opens at once, sent by the same route.
pub(super) fn in_body(inner: &Inner, opening_now: LinkOpening) -> LinkOpening {
    match opening_now {
        LinkOpening::Open { href, failed } => opening(meet::route(&super::settings::preferences(inner), &offered(inner), &href), failed, None),
        asked => asked,
    }
}

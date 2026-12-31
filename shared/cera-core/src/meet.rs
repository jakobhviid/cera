//! Proton Meet links, and the one place that decides where each goes (ROADMAP.md, "Proton Meet inside Cera"; DESIGN.md,
//! "Proton Meet in Cera"). Every Meet link Cera opens comes here first: an event's Join (Calendar, Go To, the menu bar
//! item, a reminder's notification), a link in a message's body, the invitation card's, and `proton-meet:` from
//! outside (Meet's "Join from Proton Meet app", registered by the Mac's core process). [`route`] says where it goes.
//!
//! Meet inside Cera is an opt-in, marked Beta wherever it shows, even in a stable release (`Preferences::meet_in_cera`,
//! off by default; maintainer, 2026-12-31). Its window is not built: a spike on a native Meet runs first (ROADMAP.md,
//! "MT-native"), and the window it decides on, native or Proton's web client, joins here. Until then every route is the
//! browser, with the switch on or off, as Cera did before: a `proton-meet:` link as Meet's own `https` address.
//!
//! Routing asks Proton nothing (`tests/core/guard.rs`, `the_meet_switch_and_its_route_ask_proton_nothing`).

use crate::preferences::Preferences;

/// Where Proton Meet's web client is.
pub const ORIGIN: &str = "https://meet.proton.me";
const HOST: &str = "meet.proton.me";

/// The scheme Meet's "Join from Proton Meet app" opens (WebClients, `desktopAppDetector.ts`, `tryOpenInDesktopApp`):
/// `proton-meet://meet.proton.me/join/…#pwd-…`, registered by the Mac's core process (its Info.plist).
pub const SCHEME: &str = "proton-meet";

/// The words of Meet in Cera, the same on every platform.
pub mod words {
    /// The mark Meet carries wherever it shows, even in a stable release (maintainer, 2026-12-31).
    pub const BETA: &str = "Beta";
}

/// A Proton Meet link: `meet.proton.me/join/…` (an event's, a message's, an invitation's), or the same through
/// `proton-meet:`.
#[derive(Clone, PartialEq, Eq)]
pub struct Link {
    /// The path on meet.proton.me, from `/join/`, with its query.
    path: String,
    /// The fragment, which holds the meeting's password (`pwd-…`): never logged.
    fragment: Option<String>,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link").field("path", &self.path).field("fragment", &self.fragment.as_ref().map(|_| "…")).finish()
    }
}

impl Link {
    /// The Meet link `href` is, if it is one: `https://meet.proton.me/join/…` or `proton-meet://meet.proton.me/join/…`.
    pub fn read(href: &str) -> Option<Self> {
        let url = url::Url::parse(href.trim()).ok()?;
        if !matches!(url.scheme(), "https" | SCHEME) || url.host_str() != Some(HOST) || url.port().is_some() {
            return None;
        }
        if !url.username().is_empty() || url.password().is_some() {
            return None;
        }
        let path = url.path();
        if !path.starts_with("/join/") || path.len() <= "/join/".len() {
            return None;
        }
        let path = match url.query() {
            Some(query) => format!("{path}?{query}"),
            None => path.to_owned(),
        };
        Some(Self { path, fragment: url.fragment().filter(|fragment| !fragment.is_empty()).map(str::to_owned) })
    }

    /// The meeting's page on meet.proton.me, its password with it: `/join/…#pwd-…`.
    pub fn page(&self) -> String {
        match &self.fragment {
            Some(fragment) => format!("{}#{fragment}", self.path),
            None => self.path.clone(),
        }
    }

    /// The link as a browser opens it: `https://meet.proton.me/join/…#pwd-…`.
    pub fn https(&self) -> String {
        format!("{ORIGIN}{}", self.page())
    }
}

/// Where a link goes.
#[derive(Clone, PartialEq, Eq)]
pub enum Route {
    /// The person's browser, at `href`: today every Meet link's route, with Meet in Cera on or off, and every other
    /// link's. Cera's own Meet window, once the native spike has decided what it is, is added beside it.
    Browser { href: String },
}

impl std::fmt::Debug for Route {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // The address may hold a meeting's password.
            Route::Browser { .. } => f.write_str("Browser"),
        }
    }
}

/// Where `href` goes, as `preferences` stand: the one decision for every Meet link Cera opens. A `proton-meet:` link
/// goes to the browser as Meet's own `https` address; anything else as it is. With Open Proton Meet in Cera on, a Meet
/// link goes to the browser too until Cera's window is built.
pub fn route(preferences: &Preferences, href: &str) -> Route {
    let Some(link) = Link::read(href) else { return Route::Browser { href: href.to_owned() } };
    // The switch decides nothing yet: no window takes the link. The window the native spike decides on is chosen here
    // when `preferences.meet_in_cera` is on.
    let _wanted = preferences.meet_in_cera;
    Route::Browser { href: link.https() }
}

/// The address the browser opens for `href` ([`route`]'s, while every route is the browser).
pub fn browser_address(preferences: &Preferences, href: &str) -> String {
    match route(preferences, href) {
        Route::Browser { href } => href,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meet_link_is_read_from_https_and_proton_meet_and_nothing_else() {
        let link = Link::read("https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1").expect("a link");
        assert_eq!(link.page(), "/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1");
        assert_eq!(link.https(), "https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1");
        let scheme = Link::read("proton-meet://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1").expect("Meet's app link");
        assert_eq!(scheme, link);
        assert!(!format!("{link:?}").contains("aB3dE5"), "the password is never in a log: {link:?}");
        for not in [
            "https://meet.proton.me/",
            "https://meet.proton.me/join/",
            "https://meet.proton.me/u/0/dashboard",
            "http://meet.proton.me/join/id-A#pwd-b",
            "https://meet.proton.me:8443/join/id-A#pwd-b",
            "https://evil.example/join/id-A#pwd-b",
            "https://meet.proton.me.evil.example/join/id-A",
            "https://user@meet.proton.me/join/id-A",
            "proton-meet://elsewhere.example/join/id-A",
            "not a link",
        ] {
            assert_eq!(Link::read(not), None, "{not}");
        }
    }

    #[test]
    fn every_route_is_the_browser_until_the_window_comes_with_the_switch_on_or_off() {
        let href = "https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-x";
        let on = Preferences { meet_in_cera: true, ..Preferences::default() };
        for preferences in [Preferences::default(), on] {
            assert_eq!(route(&preferences, href), Route::Browser { href: href.to_owned() });
            assert_eq!(browser_address(&preferences, "proton-meet://meet.proton.me/join/id-A#pwd-b"), "https://meet.proton.me/join/id-A#pwd-b");
            assert_eq!(browser_address(&preferences, "https://zoom.us/j/1"), "https://zoom.us/j/1");
        }
        assert!(!Preferences::default().meet_in_cera, "an opt-in, off by default");
        assert_eq!(format!("{:?}", route(&Preferences::default(), href)), "Browser", "no password in a log");
    }
}

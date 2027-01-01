//! Proton Meet links, and the one place that decides where each goes (ROADMAP.md, "Proton Meet inside Cera"; DESIGN.md,
//! "Proton Meet in Cera"). Every Meet link Cera opens comes here first: an event's Join (Calendar, Go To, the menu bar
//! item, a reminder's notification), a link in a message's body, the invitation card's, and `proton-meet:` from
//! outside (Meet's "Join from Proton Meet app", registered by the Mac's core process and GNOME's launchers). [`route`]
//! says where it goes.
//!
//! **Open Meet Links In** (`Preferences::meet_links`; maintainer, 2026-12-31: "Let's have it on both platforms."): the
//! default browser, the default; Cera, marked Beta wherever it shows, even in a stable release, offered once the
//! platform has Cera's Meet window (GNOME's, MN4; the Mac's with MN5); or Proton's Meet app, offered only where the
//! system has one that opens `proton-meet:` links, found by asking the system which apps open the scheme (never where
//! one lives), Cera left out since it opens the scheme too, and launched by name, never as "the default", so a link is
//! never handed back to Cera. What the platform has is its to say ([`Offered`]); the words, what is offered and where a
//! link goes are decided here.
//!
//! Routing asks Proton nothing (`tests/core/guard.rs`, `the_meet_switch_and_its_route_ask_proton_nothing`).

use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use secrecy::SecretString;
use serde_json::{Value, json};

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::preferences::{MeetLinks, Preferences};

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
    /// Open Meet Links In's choices: the browser, and Cera (marked Beta in its title, since a choice in a list has no
    /// capsule of its own). Meet's app is named as the system names it.
    pub const BROWSER: &str = "Default Browser";
    pub const CERA: &str = "Cera (Beta)";
    /// The Meet app's name where the system gives none.
    pub const MEET_APP: &str = "Proton Meet";
}

/// What the platform has for Meet links: Cera's own Meet window, and Proton's Meet app if the system has one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offered {
    /// Cera's Meet window is built on this platform (GNOME's, with Meet in the build; the Mac's once MN5 comes).
    pub window: bool,
    /// The Meet app the system says opens `proton-meet:` links, Cera left out.
    pub app: Option<MeetApp>,
}

/// An app, not Cera, that the system says opens `proton-meet:` links: launched by `id`, never as the scheme's default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeetApp {
    /// How the platform launches it: its desktop file's ID on GNOME (`me.proton.Meet.desktop`), its bundle's path on
    /// the Mac.
    pub id: String,
    /// Its name as the system shows it.
    pub name: String,
}

/// What finds Proton's Meet app where a platform's process asks the system each time (the Mac's core process): the app
/// may be installed or removed while Cera runs.
pub type MeetAppFinder = std::sync::Arc<dyn Fn() -> Option<MeetApp> + Send + Sync>;

/// Open Meet Links In's choices as `offered` stands, each with its words, in their order: the browser always, Cera
/// where its window is, the Meet app where the system has one.
pub fn choices(offered: &Offered) -> Vec<(MeetLinks, String)> {
    let mut choices = vec![(MeetLinks::Browser, words::BROWSER.to_owned())];
    if offered.window {
        choices.push((MeetLinks::Cera, words::CERA.to_owned()));
    }
    if let Some(app) = &offered.app {
        let name = if app.name.trim().is_empty() { words::MEET_APP } else { app.name.trim() };
        choices.push((MeetLinks::MeetApp, name.to_owned()));
    }
    choices
}

/// Where Meet links go now: the person's choice where it is offered, else the browser.
pub fn chosen(preferences: &Preferences, offered: &Offered) -> MeetLinks {
    match preferences.meet_links {
        MeetLinks::Cera if offered.window => MeetLinks::Cera,
        MeetLinks::MeetApp if offered.app.is_some() => MeetLinks::MeetApp,
        _ => MeetLinks::Browser,
    }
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

    /// The meeting's link name, as Meet's API names the meeting: `/join/id-<name>`.
    pub fn name(&self) -> Option<&str> {
        let rest = self.path.strip_prefix("/join/id-")?;
        let name = rest.split(['?', '/']).next().unwrap_or(rest);
        (!name.is_empty()).then_some(name)
    }

    /// The meeting's password, from the fragment (`#pwd-<password>`): never logged, never sent to Proton (Meet proves
    /// it by SRP).
    pub fn password(&self) -> Option<&str> {
        self.fragment.as_deref()?.strip_prefix("pwd-").filter(|password| !password.is_empty())
    }
}

/// The fork's request (`POST auth/v4/sessions/forks`), counted by the request guard although it is under `auth/`
/// (`guard::check_at`): a fork is a person's act, one per meeting, and never sign-in or sign-out.
pub const FORKS_PATH: &str = "/auth/v4/sessions/forks";

/// A fork of the account's session for Meet's core in Cera, which takes it by its selector: the key passphrase goes
/// beside it in memory, never in the fork's payload, since the core runs in this process.
pub struct MeetFork {
    pub selector: SecretString,
    pub passphrase: SecretString,
}

impl std::fmt::Debug for MeetFork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MeetFork")
    }
}

impl OpenAccount {
    /// Forks the account's session for Meet's core, for one meeting: one request (`POST auth/v4/sessions/forks`, for
    /// Cera's own client, `linux-mail-cera` or `macos-mail-cera`, dependent on this session, no payload). The fork is
    /// ended by its own session with `Child=1` (`cera_meet::Meet::end_fork`), never otherwise: without it Proton ends
    /// this session too (ARCHITECTURE.md, "Using the SDK").
    pub async fn meet_fork(&self) -> Result<MeetFork, MailError> {
        let session = self.context().session();
        let secret = session.expose_key_secret().await.ok_or(MailError::Unsupported("a session with no key password"))?;
        let passphrase = SecretString::from(std::str::from_utf8(secret.expose_secret().as_bytes()).map_err(sdk)?.to_owned());
        drop(secret);
        let body = json!({ "ChildClientID": crate::identity::client_id(), "Independent": 0 });
        let request = HttpReq::new(Method::POST, FORKS_PATH).body_json(body).map_err(sdk)?;
        let response = request.send_with(session).await.map_err(sdk)?;
        let answer: Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let selector = answer["Selector"].as_str().ok_or(MailError::Sdk("Proton's fork had no selector".to_owned()))?;
        Ok(MeetFork { selector: SecretString::from(selector.to_owned()), passphrase })
    }
}

/// Where a link goes.
#[derive(Clone, PartialEq, Eq)]
pub enum Route {
    /// The person's browser, at `href`: every link not Meet's, and Meet's with the browser chosen (or what was chosen
    /// not offered now).
    Browser { href: String },
    /// Cera's own Meet window, opened on the link (Open Meet Links In: Cera).
    Cera { link: Link },
    /// Proton's Meet app, launched by its `app` ID with `href`, the link as `proton-meet:` (Open Meet Links In: the Meet
    /// app): never the scheme's default, which may be Cera.
    App { app: String, href: String },
}

impl std::fmt::Debug for Route {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The address may hold a meeting's password.
        match self {
            Route::Browser { .. } => f.write_str("Browser"),
            Route::Cera { .. } => f.write_str("Cera"),
            Route::App { app, .. } => write!(f, "App({app})"),
        }
    }
}

impl Link {
    /// The link as Meet's app opens it: `proton-meet://meet.proton.me/join/…#pwd-…`.
    pub fn app_address(&self) -> String {
        format!("{SCHEME}://{HOST}{}", self.page())
    }
}

/// Where `href` goes, as `preferences` and what the platform `offered` stand: the one decision for every Meet link Cera
/// opens. A link not Meet's goes to the browser as it is; a Meet link where Open Meet Links In says, as far as it is
/// offered: the browser (a `proton-meet:` link as Meet's own `https` address), Cera's window, or the Meet app.
pub fn route(preferences: &Preferences, offered: &Offered, href: &str) -> Route {
    let Some(link) = Link::read(href) else { return Route::Browser { href: href.to_owned() } };
    match chosen(preferences, offered) {
        MeetLinks::Cera => Route::Cera { link },
        MeetLinks::MeetApp => match &offered.app {
            Some(app) => Route::App { app: app.id.clone(), href: link.app_address() },
            None => Route::Browser { href: link.https() },
        },
        MeetLinks::Browser => Route::Browser { href: link.https() },
    }
}

/// The address the browser opens for `href`: a Meet link as Meet's own `https` address, whatever Open Meet Links In
/// says (where the route is not the caller's to follow, or to fall back to when an app did not open).
pub fn browser_address(href: &str) -> String {
    Link::read(href).map_or_else(|| href.to_owned(), |link| link.https())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_links_name_and_password_are_read_from_its_path_and_fragment() {
        let link = Link::read("https://meet.proton.me/join/id-ABC123#pwd-s3cret").expect("a link");
        assert_eq!((link.name(), link.password()), (Some("ABC123"), Some("s3cret")));
        let bare = Link::read("proton-meet://meet.proton.me/join/id-ABC123?x=1").expect("a link");
        assert_eq!((bare.name(), bare.password()), (Some("ABC123"), None));
        assert_eq!(Link::read("https://meet.proton.me/join/other").and_then(|link| link.name().map(str::to_owned)), None);
        assert!(!format!("{link:?}").contains("s3cret"), "the password is never in a log");
    }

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
    fn a_meet_link_goes_where_open_meet_links_in_says_as_far_as_it_is_offered() {
        let href = "https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-x";
        let app = MeetApp { id: "me.proton.Meet.desktop".to_owned(), name: "Proton Meet".to_owned() };
        let all = Offered { window: true, app: Some(app.clone()) };
        let none = Offered::default();
        let with = |meet_links| Preferences { meet_links, ..Preferences::default() };
        assert_eq!(Preferences::default().meet_links, MeetLinks::Browser, "the browser until the person chooses");
        assert_eq!(route(&Preferences::default(), &all, href), Route::Browser { href: href.to_owned() });
        assert_eq!(route(&with(MeetLinks::Cera), &all, "proton-meet://meet.proton.me/join/id-ABCDEFGHIJ#pwd-x"), Route::Cera { link: Link::read(href).unwrap() });
        assert_eq!(
            route(&with(MeetLinks::MeetApp), &all, href),
            Route::App { app: app.id.clone(), href: "proton-meet://meet.proton.me/join/id-ABCDEFGHIJ#pwd-x".to_owned() }
        );
        for chosen in [MeetLinks::Cera, MeetLinks::MeetApp] {
            assert_eq!(route(&with(chosen), &none, href), Route::Browser { href: href.to_owned() }, "{chosen:?} not offered is the browser");
            assert_eq!(route(&with(chosen), &all, "https://zoom.us/j/1"), Route::Browser { href: "https://zoom.us/j/1".to_owned() }, "another link as it is");
        }
        assert_eq!(browser_address("proton-meet://meet.proton.me/join/id-A#pwd-b"), "https://meet.proton.me/join/id-A#pwd-b");
        assert_eq!(browser_address("https://zoom.us/j/1"), "https://zoom.us/j/1");
        for route in [route(&Preferences::default(), &all, href), route(&with(MeetLinks::Cera), &all, href), route(&with(MeetLinks::MeetApp), &all, href)] {
            assert!(!format!("{route:?}").contains("pwd"), "no password in a log: {route:?}");
        }
    }

    #[test]
    fn the_choices_are_the_browser_then_cera_then_the_meet_app_each_where_offered() {
        let titles = |offered: &Offered| choices(offered).into_iter().map(|(_, title)| title).collect::<Vec<_>>();
        assert_eq!(titles(&Offered::default()), ["Default Browser"]);
        assert_eq!(titles(&Offered { window: true, app: None }), ["Default Browser", "Cera (Beta)"]);
        let app = |name: &str| Some(MeetApp { id: "x".to_owned(), name: name.to_owned() });
        assert_eq!(titles(&Offered { window: true, app: app("Proton Meet") }), ["Default Browser", "Cera (Beta)", "Proton Meet"]);
        assert_eq!(titles(&Offered { window: false, app: app(" ") }), ["Default Browser", "Proton Meet"], "the system's name, or Meet's");
        let cera = Preferences { meet_links: MeetLinks::Cera, ..Preferences::default() };
        assert_eq!(chosen(&cera, &Offered::default()), MeetLinks::Browser, "a choice not offered now is the browser");
    }
}

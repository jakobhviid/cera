//! The bridge the Mac's core process calls from Swift (docs/design/mac-process-model.md, 2 and 5): Cera's core process
//! (`cera_core::remote::Process`) with what only the Mac knows given as foreign traits, the Keychain ([`Keychain`]),
//! and the clock's words, the check of each app's code, whether the background is held back and the end
//! ([`Platform`]), and the notifications, which Swift posts under the core's bundle as it is told ([`Notifications`]),
//! every word and target the core's. The core process runs on the bridge's own runtime; Swift starts it, asks Quit
//! Cera of it, hands it a notification's click or button ([`CoreProcess::answer`]), and is told when it has ended, to
//! end the app.
//!
//! Opening a URL is not here: Proton's sign-in page is opened by the app that asked, from the front (the wire's
//! `SignInPage`), so the core never opens one. Open at Login is Swift's (`SMAppService.mainApp`), the core's own
//! bundle.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cera_core::core::{Paths, Server};
use cera_core::keyring::{ExposeSecret as _, Keyring, KeyringError, Secret, Timed};
use cera_core::keyring_page::Keeper;
use cera_core::remote::lock::{Lock, LockError};
use cera_core::remote::agents::Socket as AgentsSocket;
use cera_core::preferences::Preferences;
use cera_core::remote::{Asked, Conditions, Identity, LoginItem, Opening, Pacing, PeerCheck, Process, SOCKET, Standing};
use cera_core::settings_page::LoginState;
use cera_core::update_restart::Answer;
use tokio::sync::{Notify, mpsc};

mod meet;
mod menu_bar;
mod video;

pub use meet::{CallDevices, CallFeed, CallFound, CallKind, CallShare, CallTrouble, CallWatch};
pub use video::{EncodedSample, PlatformDecoder, PlatformEncoder, PlatformVideo, SampleFormat, VideoFailure, VideoKind, VideoPicture, set_platform_video, video_probe_lines};

pub use menu_bar::{
    Chosen, MenuBadge, MenuBarListener, MenuBarView, MenuMark, MenuPanel, MenuRow, PanelAlert, PanelAlertKind, PanelButton, PanelDay, PanelEvent, PanelInbox,
    PanelJoin, PanelLine, PanelMessage, PanelNext, PanelSymbol,
};

uniffi::setup_scaffolding!();

/// How long Quit Cera waits for the apps to go before the core quits all the same.
pub const QUIT_PATIENCE: Duration = Duration::from_secs(10);

/// Where the core process keeps its files: its own container's data and cache, and the App Group's container, where
/// the apps find its socket.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Folders {
    pub data: String,
    pub cache: String,
    pub group: String,
}

/// Why the Keychain refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum KeychainError {
    /// Locked: the data-protection Keychain before this Mac is unlocked once after it starts.
    #[error("the Keychain is locked")]
    Locked,
    /// Anything else, in Security's words.
    #[error("{said}")]
    Failed { said: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for KeychainError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed { said: error.reason }
    }
}

/// The core's items in the Mac's data-protection Keychain, in the core's own access group, this device only, after
/// the first unlock (Swift's `CoreKeychain`). Called on a thread that may wait.
#[uniffi::export(with_foreign)]
pub trait Keychain: Send + Sync {
    /// The item `name`, if it is kept.
    fn load(&self, name: String) -> Result<Option<String>, KeychainError>;
    /// Keeps `secret` as `name`, replacing one kept before.
    fn store(&self, name: String, secret: String) -> Result<(), KeychainError>;
    /// Forgets `name`; one not kept is not an error.
    fn delete(&self, name: String) -> Result<(), KeychainError>;
}

/// The month and weekday names of the person's language, as the platform's date formatter writes them (the Calendar's
/// titles and spoken dates are made of them, `cera_calendar::view::DateNames`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DateWords {
    /// January first, in full.
    pub months: Vec<String>,
    /// January first, short.
    pub short_months: Vec<String>,
    /// Monday first, short.
    pub short_weekdays: Vec<String>,
    /// Monday first, in full.
    pub weekdays: Vec<String>,
}

impl DateWords {
    /// The core's names: a list of the wrong length, or a name left empty, keeps the English one.
    #[must_use]
    pub fn names(&self) -> cera_calendar::view::DateNames {
        fn kept<const N: usize>(given: &[String], english: [String; N]) -> [String; N] {
            let mut kept = english;
            if given.len() == N {
                for (name, given) in kept.iter_mut().zip(given) {
                    if !given.trim().is_empty() {
                        given.trim().clone_into(name);
                    }
                }
            }
            kept
        }
        let english = cera_calendar::view::DateNames::default();
        cera_calendar::view::DateNames {
            months: kept(&self.months, english.months),
            short_months: kept(&self.short_months, english.short_months),
            short_weekdays: kept(&self.short_weekdays, english.short_weekdays),
            weekdays: kept(&self.weekdays, english.weekdays),
        }
    }
}

/// What only the Mac knows, for the core process. Called on the bridge's threads, never the main thread.
#[uniffi::export(with_foreign)]
pub trait Platform: Send + Sync {
    /// A time of day in the person's clock ("14:05", "2:05 PM"), the Unix second given.
    fn time_words(&self, unix: i64) -> String;
    /// The month and weekday names of the person's language, asked once as the core starts.
    fn date_words(&self) -> DateWords;
    /// The check of the app at the socket `fd`'s other end (mac-process-model.md, 3, "Who may connect"): its
    /// identifier when it is one of Cera's apps of this build's team, why not when it is not.
    fn check_peer(&self, fd: i32) -> PeerAnswer;
    /// The check of the process at the AI agents' socket `fd`'s other end: the stdio tool, which is the core's own
    /// binary run with `--mcp` (its identifier when it is, why not when it is not).
    fn check_agent(&self, fd: i32) -> PeerAnswer;
    /// Whether the background's fills hold back: a constrained or expensive network, Low Power Mode.
    fn held_back(&self) -> bool;
    /// The core process has ended (Quit Cera, or the last app gone with Keep Running in the Background off): the app
    /// terminates.
    fn ended(&self);
    /// Open at Login as `SMAppService.mainApp` reads it now.
    fn login_status(&self) -> LoginStatus;
    /// Registers the core as a login item, or unregisters it, and says how `SMAppService` reads afterwards (a failure
    /// is the status it was).
    fn set_login(&self, on: bool) -> LoginStatus;
    /// Shows Sparkle's window (Check for Updates… in an app, which has yielded its activation to the core, or Update
    /// Cera… in a window's notice): the update found, or a check now.
    fn check_for_updates(&self);
    /// The restart for the update is ready ([`CoreProcess::restart_for_update`]): every app has quit and what to open
    /// again is kept, so Sparkle installs now, which ends this core and opens the new one.
    fn install_update(&self);
    /// The apps that had a window shown before a restart for an update: opened again, without bringing them forward.
    fn reopen(&self, apps: Vec<AppKind>);
    /// Go To from Anywhere's key as it is kept (`cera_core::hotkey`, written as the Mac writes a key: `⌃⌥Space`), empty
    /// where the person has none: the process registers it with the system, and registers none for an empty one. Told
    /// once as the core starts and again each time Settings changes it.
    fn set_go_to_key(&self, key: String);
    /// The key Go To from Anywhere has was pressed with no app of Cera's running: `app` is started for Go To alone, shows
    /// it, and opens no window of its own (`-goToOnly YES`).
    fn open_for_go_to(&self, app: AppKind);
    /// Proton's Meet app, if the system has one that opens `proton-meet:` links
    /// (`NSWorkspace.urlsForApplications(toOpen:)`), Cera's own bundles left out: Open Meet Links In offers it. Asked
    /// each time Settings shows the row or a Meet link goes by the route, since it may be installed or removed while Cera
    /// runs.
    fn meet_app(&self) -> Option<FoundApp>;
}

/// An app the system has, found by what it opens: its bundle's path, which it is launched by, and its name as the Finder
/// shows it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FoundApp {
    pub path: String,
    pub name: String,
}

/// Where a link goes, by the core's route for Proton Meet links (`cera_core::meet::route`): the address, and the app
/// to open it with (Proton's Meet app, by its bundle's path), none for the browser; or, `meeting`, Cera's own Meet
/// window, which is Cera Mail's: the core has carried the meeting to Mail, and Swift opens Mail.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Routed {
    pub href: String,
    pub app: Option<String>,
    pub meeting: bool,
}

/// The core's Meet app finder on the platform's.
fn meet_app_finder(platform: Arc<dyn Platform>) -> cera_core::meet::MeetAppFinder {
    Arc::new(move || platform.meet_app().map(|found| cera_core::meet::MeetApp { id: found.path, name: found.name }))
}

/// Where `href` goes on the Mac, as the preferences kept at `settings` and the Meet app `platform` finds stand, Cera's
/// own window offered where `window` (this build opens meetings).
fn routed(settings: &std::path::Path, platform: &dyn Platform, window: bool, href: &str) -> Routed {
    use cera_core::meet::{Offered, Route};
    let offered = Offered { window, app: platform.meet_app().map(|found| cera_core::meet::MeetApp { id: found.path, name: found.name }) };
    match cera_core::meet::route(&Preferences::load(settings), &offered, href) {
        Route::Browser { href } => Routed { href, app: None, meeting: false },
        Route::App { app, href } => Routed { href, app: Some(app), meeting: false },
        Route::Cera { link } => Routed { href: link.https(), app: None, meeting: true },
    }
}

/// One item of Sparkle's feed, as Get Beta Versions' default is decided from them.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FeedItem {
    /// Its build number (`sparkle:version`).
    pub build: String,
    /// Its channel (`sparkle:channel`): `beta`, or none for a release.
    pub channel: Option<String>,
}

/// The core process's notifications, posted by the platform under the core's bundle, "Cera" (Swift's
/// `CoreNotifications`, `UNUserNotificationCenter`): every word, button and target the core's
/// (`cera_core::notify::notice`). Called on the bridge's threads, which may wait.
#[uniffi::export(with_foreign)]
pub trait Notifications: Send + Sync {
    /// Posts `notice` now, replacing one posted under its ID.
    fn post(&self, notice: Posted);
    /// Withdraws the notifications `ids`, shown or held for later.
    fn withdraw(&self, ids: Vec<String>);
    /// The reminders of `account` the system holds ahead, each at its time: the whole set now, in place of what was
    /// handed before (none takes back every one held for the account), so they fire though the core has quit.
    fn hand_ahead(&self, account: String, notices: Vec<Posted>);
    /// The IDs of Cera's notifications the system shows or holds now.
    fn shown(&self) -> Vec<String>;
    /// Asks the person's leave to post, once a person has an account (after the first sign-in, or at a start with
    /// one): the system asks only the first time.
    fn allow(&self);
}

/// A notification as the platform posts it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Posted {
    pub id: String,
    /// Its kind's category ([`categories`]).
    pub category: String,
    pub title: String,
    /// The account's label, with two or more accounts open.
    pub subtitle: Option<String>,
    pub body: String,
    /// What its click and buttons do, kept with it (`userInfo`) and given back to [`CoreProcess::answer`].
    pub answers: String,
    /// It breaks through a Focus: a reminder (time-sensitive).
    pub urgent: bool,
    /// What it is grouped with: a message's conversation.
    pub group: Option<String>,
    /// A new message's sender, for the communication notification.
    pub sender: Option<PostedSender>,
    /// When it is shown, the Unix second, for one handed ahead; none now.
    pub at: Option<i64>,
}

/// A new message's sender.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PostedSender {
    pub name: String,
    pub address: String,
    /// The contact's photo as the store keeps it.
    pub picture: Option<Vec<u8>>,
}

impl From<cera_core::notify::notice::Notice> for Posted {
    fn from(notice: cera_core::notify::notice::Notice) -> Self {
        Self {
            category: notice.kind.key().to_owned(),
            answers: notice.answers(),
            subtitle: notice.account.clone(),
            urgent: notice.urgent,
            group: notice.group.clone(),
            sender: notice.sender.clone().map(|sender| PostedSender { name: sender.name, address: sender.address, picture: sender.picture }),
            at: notice.at.map(jiff::Timestamp::as_second),
            id: notice.id,
            title: notice.title,
            body: notice.body,
        }
    }
}

/// A kind of notification, as the platform registers it before any is posted (the Mac's category).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Category {
    pub id: String,
    /// Its buttons, in order.
    pub buttons: Vec<CategoryButton>,
    /// What the lock screen says in its place while previews are hidden.
    pub hidden_words: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CategoryButton {
    /// Its key, the action's identifier, given back to [`CoreProcess::answer`].
    pub key: String,
    pub title: String,
    /// It opens something in front of the person (a window, a link): the platform brings it forward.
    pub opens: bool,
}

/// Every kind of notification the core posts, with its buttons, in the core's words.
#[uniffi::export]
pub fn categories() -> Vec<Category> {
    use cera_core::notify::notice::{KINDS, opens};
    KINDS
        .iter()
        .map(|kind| Category {
            id: kind.key().to_owned(),
            buttons: kind
                .buttons()
                .into_iter()
                .map(|(key, title)| CategoryButton { key: key.to_owned(), title: title.to_owned(), opens: opens(key) })
                .collect(),
            hidden_words: kind.hidden_words().to_owned(),
        })
        .collect()
}

/// The key a click on the notification itself is given back as.
#[uniffi::export]
pub fn click_key() -> String {
    cera_core::notify::notice::CLICK.to_owned()
}

/// What a notification's click or button comes to, for the platform to do at once (the person has just clicked): the
/// app to bring forward, the link to open. The rest is the core's, queued until it is open.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Answering {
    pub open: Option<AppKind>,
    /// The link, where the core's route sends it: the address and the app to open it with (none: the browser).
    pub link: Option<Routed>,
}

/// The core's notifications for the platform's.
struct Poster(Arc<dyn Notifications>);

impl cera_core::remote::notices::Notices for Poster {
    fn post(&self, notice: cera_core::notify::notice::Notice) {
        self.0.post(notice.into());
    }

    fn withdraw(&self, ids: Vec<String>) {
        self.0.withdraw(ids);
    }

    fn hand_ahead(&self, account: String, notices: Vec<cera_core::notify::notice::Notice>) {
        self.0.hand_ahead(account, notices.into_iter().map(Posted::from).collect());
    }

    fn shown(&self) -> Vec<String> {
        self.0.shown()
    }

    fn allow(&self) {
        self.0.allow();
    }
}

/// A kind of thing Spotlight's index holds (Settings, Privacy and Security: Show in Spotlight).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum IndexKind {
    Contact,
    Event,
    Message,
}

impl From<cera_core::desktop_search::Kind> for IndexKind {
    fn from(kind: cera_core::desktop_search::Kind) -> Self {
        match kind {
            cera_core::desktop_search::Kind::Contact => Self::Contact,
            cera_core::desktop_search::Kind::Event => Self::Event,
            cera_core::desktop_search::Kind::Message => Self::Message,
        }
    }
}

/// One thing in Spotlight's index, in the core's words: a click on it gives its `id` back
/// ([`CoreProcess::spotlight_opened`]). A message's text is never in it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Indexed {
    pub id: String,
    pub title: String,
    pub detail: String,
    /// An event's start or a message's time, in Unix seconds.
    pub at: Option<i64>,
    pub all_day: bool,
}

/// The Mac's search index, Core Spotlight (Swift's `CoreSpotlight`), written by the core process alone and only of the
/// kinds the person turned on. Called on the bridge's threads, which may wait.
#[uniffi::export(with_foreign)]
pub trait Spotlight: Send + Sync {
    /// Everything indexed of `kind` becomes `items`.
    fn replace(&self, kind: IndexKind, items: Vec<Indexed>);
    /// Everything indexed of `kind` goes, whole.
    fn remove(&self, kind: IndexKind);
}

/// The core's index for the platform's.
struct Indexer(Arc<dyn Spotlight>);

impl cera_core::remote::spotlight::Index for Indexer {
    fn replace(&self, kind: cera_core::desktop_search::Kind, entries: Vec<cera_core::remote::spotlight::Entry>) {
        let items = entries
            .into_iter()
            .map(|entry| Indexed { id: entry.id, title: entry.title, detail: entry.detail, at: entry.at, all_day: entry.all_day })
            .collect();
        self.0.replace(kind.into(), items);
    }

    fn remove(&self, kind: cera_core::desktop_search::Kind) {
        self.0.remove(kind.into());
    }
}

/// An address book of the Mac's, as the Contacts framework has it (a container: "On My Mac", iCloud's).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AddressBook {
    pub id: String,
    pub name: String,
    /// Where it lives, in the system's words ("On My Mac", "iCloud"), or empty.
    pub place: String,
}

/// One contact of an address book: the Contacts framework's identifier of it, and its card as the framework writes it
/// (vCard 3.0, with no UID of its own).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AddressCard {
    pub id: String,
    pub vcard: String,
}

/// Why the system's contacts could not be read, in its words (access refused, the book gone).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum SystemError {
    #[error("{said}")]
    Refused { said: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for SystemError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Refused { said: error.reason }
    }
}

/// The Mac's address books, read only, through the Contacts framework (Swift's `SystemContacts`): the core decides
/// what is synced and asks Proton (`cera_core::system_contacts`, `contacts::sync`), never Swift. Called on the
/// bridge's threads, which may wait; the first call asks the person's leave, in Cera Mail's name
/// (docs/design/system-calendars.md, "On the Mac").
#[uniffi::export(with_foreign)]
pub trait SystemContacts: Send + Sync {
    /// Whether the person lets Cera read them, without asking.
    fn access(&self) -> ContactsAccess;
    /// Asks the person (the system's question, the first time only) and says what they let.
    fn ask(&self) -> ContactsAccess;
    /// The address books there are.
    fn books(&self) -> Result<Vec<AddressBook>, SystemError>;
    /// Every card of the book `id`.
    fn cards(&self, id: String) -> Result<Vec<AddressCard>, SystemError>;
}

/// Whether the person lets Cera read the Mac's contacts (`CNAuthorizationStatus`, limited counted as allowed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ContactsAccess {
    NotAsked,
    Allowed,
    Denied,
}

impl From<ContactsAccess> for cera_core::system_contacts::Access {
    fn from(access: ContactsAccess) -> Self {
        match access {
            ContactsAccess::NotAsked => Self::NotAsked,
            ContactsAccess::Allowed => Self::Allowed,
            ContactsAccess::Denied => Self::Denied,
        }
    }
}

/// The platform's books for the core.
struct Books(Arc<dyn SystemContacts>);

#[async_trait::async_trait]
impl cera_core::system_contacts::Books for Books {
    async fn access(&self) -> cera_core::system_contacts::Access {
        let platform = Arc::clone(&self.0);
        tokio::task::spawn_blocking(move || platform.access()).await.map_or(cera_core::system_contacts::Access::Denied, Into::into)
    }

    async fn ask(&self) -> cera_core::system_contacts::Access {
        let platform = Arc::clone(&self.0);
        tokio::task::spawn_blocking(move || platform.ask()).await.map_or(cera_core::system_contacts::Access::Denied, Into::into)
    }

    async fn books(&self) -> Result<Vec<cera_core::system_contacts::SystemBook>, String> {
        let platform = Arc::clone(&self.0);
        let books = tokio::task::spawn_blocking(move || platform.books()).await.map_err(|error| error.to_string())?.map_err(|error| error.to_string())?;
        Ok(books.into_iter().map(|book| cera_core::system_contacts::SystemBook { id: book.id, name: book.name, place: book.place }).collect())
    }

    async fn cards(&self, book: &str) -> Result<Vec<cera_core::contacts::SystemCard>, String> {
        let (platform, book) = (Arc::clone(&self.0), book.to_owned());
        let cards = tokio::task::spawn_blocking(move || platform.cards(book)).await.map_err(|error| error.to_string())?.map_err(|error| error.to_string())?;
        Ok(cards.into_iter().map(|card| cera_core::contacts::SystemCard { uid: card.id, vcard: card.vcard }).collect())
    }
}

/// An event's or occurrence's own fields, as EventKit holds them (`cera_core::calendar::records::Fields`): times in
/// seconds since 1970, an all-day event's from the Mac's midnight of its first day to the last second of its last.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EventFields {
    pub title: String,
    pub location: String,
    pub notes: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    /// The zone a timed event is kept in (IANA); none for a floating time or an all-day event.
    pub zone: Option<String>,
    pub free: bool,
    /// Reminders, seconds from the start (before it is negative).
    pub alarms: Vec<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RuleFrequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// A day of the week in a rule: 1 Sunday to 7 Saturday (EKWeekday), in the week `week` (0 every week).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct RuleDay {
    pub weekday: u8,
    pub week: i32,
}

/// A repeating rule in `EKRecurrenceRule`'s terms.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EventRule {
    pub frequency: RuleFrequency,
    pub interval: u32,
    pub count: Option<u32>,
    /// The last moment an occurrence may start, seconds since 1970.
    pub until: Option<i64>,
    pub days_of_week: Vec<RuleDay>,
    pub days_of_month: Vec<i32>,
    pub months: Vec<i32>,
    pub weeks_of_year: Vec<i32>,
    pub days_of_year: Vec<i32>,
    pub set_positions: Vec<i32>,
    /// 1 Sunday to 7 Saturday; 0 where the rule does not say.
    pub first_weekday: u8,
}

/// A new event to write: its fields and, for a series, its rule.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EventWrite {
    pub fields: EventFields,
    pub rule: Option<EventRule>,
}

/// A changed occurrence: the moment its series' rule gives it, and its fields now.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChangedOccurrence {
    pub original: i64,
    pub fields: EventFields,
}

/// A calendar of EventKit's.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EventCalendar {
    pub id: String,
    pub name: String,
    /// Its source's title ("On My Mac", "iCloud").
    pub place: String,
}

/// One occurrence EventKit lists in a span.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ListedOccurrence {
    /// `calendarItemIdentifier`.
    pub item: String,
    /// `calendarItemExternalIdentifier`.
    pub uid: String,
    /// `occurrenceDate`, seconds since 1970.
    pub occurrence: i64,
    /// `isDetached`.
    pub detached: bool,
    /// `hasRecurrenceRules`.
    pub repeats: bool,
    pub fields: EventFields,
}

/// A repeating event's series as EventKit keeps it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EventMaster {
    pub item: String,
    pub fields: EventFields,
    pub rules: Vec<EventRule>,
}

/// Whether the person lets Cera use the Mac's calendars (`EKAuthorizationStatus`: full access counted as allowed,
/// write-only as refused, since the mirror reads back what it wrote and the sync reads every calendar).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CalendarAccess {
    NotAsked,
    Allowed,
    Denied,
}

impl From<CalendarAccess> for cera_core::system_contacts::Access {
    fn from(access: CalendarAccess) -> Self {
        match access {
            CalendarAccess::NotAsked => Self::NotAsked,
            CalendarAccess::Allowed => Self::Allowed,
            CalendarAccess::Denied => Self::Denied,
        }
    }
}

/// The Mac's calendars through EventKit (Swift's `SystemCalendars`), its plain operations only: which calendar the
/// mirror writes into, what is written and read, and what Proton is asked are the core's
/// (`cera_core::calendar::event_store`, `cera_core::system_calendars`, `cera_core::system_mirror`). Called on the
/// bridge's threads, which may wait; asking the person's leave is in Cera Mail's name (docs/design/system-calendars.md,
/// "On the Mac").
#[uniffi::export(with_foreign)]
pub trait SystemCalendars: Send + Sync {
    /// Whether the person lets Cera use them, without asking.
    fn access(&self) -> CalendarAccess;
    /// Asks the person for full access (the system's question, the first time only) and says what they let.
    fn ask(&self) -> CalendarAccess;
    /// The Mac's zone (`TimeZone.current`), as IANA names it.
    fn local_zone(&self) -> String;
    /// Whether EventKit has a source of kind local ("On My Mac"), by its kind alone.
    fn local_source(&self) -> bool;
    /// Every calendar of events.
    fn calendars(&self) -> Result<Vec<EventCalendar>, SystemError>;
    /// Makes a calendar in the source of kind local and nowhere else (an error where there is none); gives its ID.
    fn make_calendar(&self, name: String, red: f64, green: f64, blue: f64) -> Result<String, SystemError>;
    /// Names and colours the calendar `id`; false where it is gone.
    fn style_calendar(&self, id: String, name: String, red: f64, green: f64, blue: f64) -> Result<bool, SystemError>;
    /// Takes the calendar `id` away with its events; gone already is no error.
    fn remove_calendar(&self, id: String) -> Result<(), SystemError>;
    /// Which of `items` the calendar `calendar` holds.
    fn present(&self, calendar: String, items: Vec<String>) -> Result<Vec<String>, SystemError>;
    /// Stages, uncommitted, `removes` taken away (each with all its occurrences) and `writes` saved as new events in
    /// `calendar`; gives their IDs as far as EventKit knows them before the commit.
    fn stage(&self, calendar: String, writes: Vec<EventWrite>, removes: Vec<String>) -> Result<Vec<String>, SystemError>;
    /// Commits what is staged; gives the staged writes' IDs, in order.
    fn commit(&self) -> Result<Vec<String>, SystemError>;
    /// Forgets what is staged.
    fn reset(&self);
    /// In one commit: the occurrences of the series `item` at `exceptions` taken away, those of `changed` changed.
    fn amend(&self, calendar: String, item: String, exceptions: Vec<i64>, changed: Vec<ChangedOccurrence>) -> Result<(), SystemError>;
    /// The occurrences of the calendar's events from `from` to `to`.
    fn occurrences(&self, calendar: String, from: i64, to: i64) -> Result<Vec<ListedOccurrence>, SystemError>;
    /// The series of the repeating events `items`.
    fn masters(&self, items: Vec<String>) -> Result<Vec<EventMaster>, SystemError>;
}

mod event_records {
    use cera_core::calendar::records as core;

    use super::{ChangedOccurrence, EventFields, EventMaster, EventRule, ListedOccurrence, RuleDay, RuleFrequency};

    pub(super) fn fields_out(fields: core::Fields) -> EventFields {
        let core::Fields { title, location, notes, start, end, all_day, zone, free, alarms } = fields;
        EventFields { title, location, notes, start, end, all_day, zone, free, alarms }
    }

    pub(super) fn fields_in(fields: EventFields) -> core::Fields {
        let EventFields { title, location, notes, start, end, all_day, zone, free, alarms } = fields;
        core::Fields { title, location, notes, start, end, all_day, zone, free, alarms }
    }

    pub(super) fn rule_out(rule: core::Rule) -> EventRule {
        EventRule {
            frequency: match rule.frequency {
                core::Frequency::Daily => RuleFrequency::Daily,
                core::Frequency::Weekly => RuleFrequency::Weekly,
                core::Frequency::Monthly => RuleFrequency::Monthly,
                core::Frequency::Yearly => RuleFrequency::Yearly,
            },
            interval: rule.interval,
            count: rule.count,
            until: rule.until,
            days_of_week: rule.days_of_week.into_iter().map(|day| RuleDay { weekday: day.weekday, week: day.week }).collect(),
            days_of_month: rule.days_of_month,
            months: rule.months,
            weeks_of_year: rule.weeks_of_year,
            days_of_year: rule.days_of_year,
            set_positions: rule.set_positions,
            first_weekday: rule.first_weekday,
        }
    }

    pub(super) fn rule_in(rule: EventRule) -> core::Rule {
        core::Rule {
            frequency: match rule.frequency {
                RuleFrequency::Daily => core::Frequency::Daily,
                RuleFrequency::Weekly => core::Frequency::Weekly,
                RuleFrequency::Monthly => core::Frequency::Monthly,
                RuleFrequency::Yearly => core::Frequency::Yearly,
            },
            interval: rule.interval.max(1),
            count: rule.count,
            until: rule.until,
            days_of_week: rule.days_of_week.into_iter().map(|day| core::WeekDay { weekday: day.weekday, week: day.week }).collect(),
            days_of_month: rule.days_of_month,
            months: rule.months,
            weeks_of_year: rule.weeks_of_year,
            days_of_year: rule.days_of_year,
            set_positions: rule.set_positions,
            first_weekday: rule.first_weekday,
        }
    }

    pub(super) fn changed_out(occurrence: core::Occurrence) -> ChangedOccurrence {
        ChangedOccurrence { original: occurrence.original, fields: fields_out(occurrence.fields) }
    }

    pub(super) fn listed_in(listed: ListedOccurrence) -> cera_core::calendar::event_store::Listed {
        cera_core::calendar::event_store::Listed {
            item: listed.item,
            uid: listed.uid,
            occurrence: listed.occurrence,
            detached: listed.detached,
            repeats: listed.repeats,
            fields: fields_in(listed.fields),
        }
    }

    pub(super) fn master_in(master: EventMaster) -> cera_core::calendar::event_store::Master {
        cera_core::calendar::event_store::Master { item: master.item, fields: fields_in(master.fields), rules: master.rules.into_iter().map(rule_in).collect() }
    }
}

/// The platform's calendars for the core.
struct Events(Arc<dyn SystemCalendars>);

impl Events {
    /// Calls the platform on a thread that may wait.
    async fn on<T: Send + 'static>(&self, call: impl FnOnce(&dyn SystemCalendars) -> Result<T, SystemError> + Send + 'static) -> Result<T, String> {
        let platform = Arc::clone(&self.0);
        tokio::task::spawn_blocking(move || call(platform.as_ref())).await.map_err(|error| error.to_string())?.map_err(|error| error.to_string())
    }
}

#[async_trait::async_trait]
impl cera_core::calendar::event_store::EventStore for Events {
    async fn access(&self) -> cera_core::system_contacts::Access {
        self.on(|platform| Ok(platform.access())).await.map_or(cera_core::system_contacts::Access::Denied, Into::into)
    }

    async fn ask(&self) -> cera_core::system_contacts::Access {
        self.on(|platform| Ok(platform.ask())).await.map_or(cera_core::system_contacts::Access::Denied, Into::into)
    }

    async fn local_zone(&self) -> String {
        self.on(|platform| Ok(platform.local_zone())).await.unwrap_or_default()
    }

    async fn local_source(&self) -> bool {
        self.on(|platform| Ok(platform.local_source())).await.unwrap_or(false)
    }

    async fn calendars(&self) -> Result<Vec<cera_core::calendar::event_store::StoreCalendar>, String> {
        let calendars = self.on(|platform| platform.calendars()).await?;
        Ok(calendars.into_iter().map(|calendar| cera_core::calendar::event_store::StoreCalendar { id: calendar.id, name: calendar.name, place: calendar.place }).collect())
    }

    async fn make_calendar(&self, name: &str, color: cera_core::calendar::event_store::Rgb) -> Result<String, String> {
        let name = name.to_owned();
        self.on(move |platform| platform.make_calendar(name, color.0, color.1, color.2)).await
    }

    async fn style_calendar(&self, id: &str, name: &str, color: cera_core::calendar::event_store::Rgb) -> Result<bool, String> {
        let (id, name) = (id.to_owned(), name.to_owned());
        self.on(move |platform| platform.style_calendar(id, name, color.0, color.1, color.2)).await
    }

    async fn remove_calendar(&self, id: &str) -> Result<(), String> {
        let id = id.to_owned();
        self.on(move |platform| platform.remove_calendar(id)).await
    }

    async fn present(&self, calendar: &str, items: Vec<String>) -> Result<Vec<String>, String> {
        let calendar = calendar.to_owned();
        self.on(move |platform| platform.present(calendar, items)).await
    }

    async fn stage(
        &self,
        calendar: &str,
        writes: Vec<(cera_core::calendar::records::Fields, Option<cera_core::calendar::records::Rule>)>,
        removes: Vec<String>,
    ) -> Result<Vec<String>, String> {
        let calendar = calendar.to_owned();
        let writes = writes.into_iter().map(|(fields, rule)| EventWrite { fields: event_records::fields_out(fields), rule: rule.map(event_records::rule_out) }).collect();
        self.on(move |platform| platform.stage(calendar, writes, removes)).await
    }

    async fn commit(&self) -> Result<Vec<String>, String> {
        self.on(|platform| platform.commit()).await
    }

    async fn reset(&self) {
        let _ = self.on(|platform| {
            platform.reset();
            Ok(())
        })
        .await;
    }

    async fn amend(&self, calendar: &str, item: &str, exceptions: Vec<i64>, changed: Vec<cera_core::calendar::records::Occurrence>) -> Result<(), String> {
        let (calendar, item) = (calendar.to_owned(), item.to_owned());
        let changed = changed.into_iter().map(event_records::changed_out).collect();
        self.on(move |platform| platform.amend(calendar, item, exceptions, changed)).await
    }

    async fn occurrences(&self, calendar: &str, from: i64, to: i64) -> Result<Vec<cera_core::calendar::event_store::Listed>, String> {
        let calendar = calendar.to_owned();
        let listed = self.on(move |platform| platform.occurrences(calendar, from, to)).await?;
        Ok(listed.into_iter().map(event_records::listed_in).collect())
    }

    async fn masters(&self, items: Vec<String>) -> Result<Vec<cera_core::calendar::event_store::Master>, String> {
        let masters = self.on(move |platform| platform.masters(items)).await?;
        Ok(masters.into_iter().map(event_records::master_in).collect())
    }
}

/// A list of Apple's Reminders (`EKCalendar` for reminders): its colour as `#rrggbb`, and whether it takes changes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReminderList {
    pub id: String,
    pub name: String,
    pub colour: String,
    pub writable: bool,
}

/// One of Apple's Reminders (`EKReminder`), its plain fields: `due_day` `YYYY-MM-DD` and `due_time` `HH:MM` from its
/// `dueDateComponents` (no time: a day's reminder; none: no date), `zone` the components' zone where they carry one.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SystemReminder {
    /// `calendarItemIdentifier`.
    pub id: String,
    pub list: String,
    pub title: String,
    pub due_day: Option<String>,
    pub due_time: Option<String>,
    pub zone: Option<String>,
    pub done: bool,
    /// `EKReminderPriority`'s number (0 none, 1 high, 5 medium, 9 low).
    pub priority: u32,
    pub notes: String,
    pub url: String,
    /// Its `recurrenceRules`, as EventKit reads them; the core tells a plain rule from one of its own.
    pub rules: Vec<EventRule>,
    /// Written only: leave its rules as they are (a rule of its own, shown as Custom, which the core never writes).
    pub keep_rules: bool,
}

/// The Mac's reminders through EventKit (Swift's `SystemReminders`), its plain operations only: which show, what a
/// change means and every word are the core's (`cera_core::reminders`). Called on the bridge's threads, which may wait;
/// the person is asked in Cera's name, the core process's, once they turn Scheduled Reminders on.
#[uniffi::export(with_foreign)]
pub trait SystemReminders: Send + Sync {
    /// Whether the person lets Cera use them, without asking (full access counted as allowed).
    fn access(&self) -> CalendarAccess;
    /// Asks the person for full access to reminders (the system's question, the first time only).
    fn ask(&self) -> CalendarAccess;
    /// Every list of reminders.
    fn lists(&self) -> Result<Vec<ReminderList>, SystemError>;
    /// The reminders with a due date, done or not, due from `from` to `to` (seconds since 1970).
    fn reminders(&self, from: i64, to: i64) -> Result<Vec<SystemReminder>, SystemError>;
    /// Writes the reminder `reminder.id` with these fields (an `Other` rule left as it is).
    fn write(&self, reminder: SystemReminder) -> Result<(), SystemError>;
    /// Makes a reminder in the list `reminder.list`; gives its `calendarItemIdentifier`.
    fn make(&self, reminder: SystemReminder) -> Result<String, SystemError>;
    /// Deletes the reminder `id`; gone already is no error.
    fn remove(&self, id: String) -> Result<(), SystemError>;
    /// Opens Reminders at the reminder `id`.
    fn show(&self, id: String) -> Result<(), SystemError>;
}

mod reminder_records {
    use cera_calendar::reminders::{Due, Priority, Reminder, Repeat};

    use super::{EventRule, RuleFrequency, SystemReminder};

    /// A plain rule, every `frequency` with no end and nothing chosen, as Reminders' first choices write it.
    fn plain(frequency: RuleFrequency) -> EventRule {
        EventRule {
            frequency,
            interval: 1,
            count: None,
            until: None,
            days_of_week: Vec::new(),
            days_of_month: Vec::new(),
            months: Vec::new(),
            weeks_of_year: Vec::new(),
            days_of_year: Vec::new(),
            set_positions: Vec::new(),
            first_weekday: 0,
        }
    }

    /// How the rules read: none, one plain rule, or any other (Custom).
    fn repeat_of(rules: &[EventRule]) -> Repeat {
        match rules {
            [] => Repeat::Never,
            // The week's first day EventKit fills in says nothing of the rule.
            [rule] if *rule == EventRule { first_weekday: rule.first_weekday, ..plain(rule.frequency) } => match rule.frequency {
                RuleFrequency::Daily => Repeat::Daily,
                RuleFrequency::Weekly => Repeat::Weekly,
                RuleFrequency::Monthly => Repeat::Monthly,
                RuleFrequency::Yearly => Repeat::Yearly,
            },
            _ => Repeat::Custom,
        }
    }

    /// A reminder of EventKit's for the core, its floating time in `local`.
    pub(super) fn reminder_in(reminder: SystemReminder, local: &jiff::tz::TimeZone) -> Reminder {
        let day = reminder.due_day.as_deref().and_then(|day| day.parse::<jiff::civil::Date>().ok());
        let due = day.map(|day| match reminder.due_time.as_deref().and_then(|time| time.parse::<jiff::civil::Time>().ok()) {
            Some(time) => {
                let zone = reminder.zone.as_deref().and_then(|zone| jiff::tz::TimeZone::get(zone).ok()).unwrap_or_else(|| local.clone());
                day.to_datetime(time).to_zoned(zone).map_or(Due::Day(day), Due::Timed)
            }
            None => Due::Day(day),
        });
        let repeat = repeat_of(&reminder.rules);
        Reminder {
            id: reminder.id,
            list: reminder.list,
            title: reminder.title,
            due,
            done: reminder.done,
            priority: Priority::of(reminder.priority),
            notes: reminder.notes,
            url: reminder.url,
            repeat,
        }
    }

    /// A reminder of the core's for EventKit: a time written in the zone it is in.
    pub(super) fn reminder_out(reminder: &Reminder) -> SystemReminder {
        let (due_day, due_time, zone) = match &reminder.due {
            Some(Due::Timed(at)) => (
                Some(at.date().strftime("%Y-%m-%d").to_string()),
                Some(at.time().strftime("%H:%M").to_string()),
                at.time_zone().iana_name().map(str::to_owned),
            ),
            Some(Due::Day(day)) => (Some(day.strftime("%Y-%m-%d").to_string()), None, None),
            None => (None, None, None),
        };
        let rules = match reminder.repeat {
            Repeat::Never | Repeat::Custom => Vec::new(),
            Repeat::Daily => vec![plain(RuleFrequency::Daily)],
            Repeat::Weekly => vec![plain(RuleFrequency::Weekly)],
            Repeat::Monthly => vec![plain(RuleFrequency::Monthly)],
            Repeat::Yearly => vec![plain(RuleFrequency::Yearly)],
        };
        SystemReminder {
            id: reminder.id.clone(),
            list: reminder.list.clone(),
            title: reminder.title.clone(),
            due_day,
            due_time,
            zone,
            done: reminder.done,
            priority: reminder.priority.number(),
            notes: reminder.notes.clone(),
            url: reminder.url.clone(),
            rules,
            keep_rules: reminder.repeat == Repeat::Custom,
        }
    }
}

/// The platform's reminders for the core.
struct Reminding(Arc<dyn SystemReminders>);

impl Reminding {
    async fn on<T: Send + 'static>(&self, call: impl FnOnce(&dyn SystemReminders) -> Result<T, SystemError> + Send + 'static) -> Result<T, String> {
        let platform = Arc::clone(&self.0);
        tokio::task::spawn_blocking(move || call(platform.as_ref())).await.map_err(|error| error.to_string())?.map_err(|error| error.to_string())
    }
}

#[async_trait::async_trait]
impl cera_core::reminders::Store for Reminding {
    async fn access(&self) -> cera_core::system_contacts::Access {
        self.on(|platform| Ok(platform.access())).await.map_or(cera_core::system_contacts::Access::Denied, Into::into)
    }

    async fn ask(&self) -> cera_core::system_contacts::Access {
        self.on(|platform| Ok(platform.ask())).await.map_or(cera_core::system_contacts::Access::Denied, Into::into)
    }

    async fn lists(&self) -> Result<Vec<cera_calendar::reminders::List>, String> {
        let lists = self.on(|platform| platform.lists()).await?;
        Ok(lists.into_iter().map(|list| cera_calendar::reminders::List { id: list.id, name: list.name, colour: list.colour, writable: list.writable }).collect())
    }

    async fn reminders(&self, from: &jiff::Zoned, to: &jiff::Zoned) -> Result<Vec<cera_calendar::reminders::Reminder>, String> {
        let (start, end) = (from.timestamp().as_second(), to.timestamp().as_second());
        let local = from.time_zone().clone();
        let read = self.on(move |platform| platform.reminders(start, end)).await?;
        Ok(read.into_iter().map(|reminder| reminder_records::reminder_in(reminder, &local)).collect())
    }

    async fn write(&self, reminder: &cera_calendar::reminders::Reminder, _before: &cera_calendar::reminders::Reminder) -> Result<(), String> {
        let out = reminder_records::reminder_out(reminder);
        self.on(move |platform| platform.write(out)).await
    }

    async fn make(&self, reminder: &cera_calendar::reminders::Reminder) -> Result<String, String> {
        let out = reminder_records::reminder_out(reminder);
        self.on(move |platform| platform.make(out)).await
    }

    async fn remove(&self, id: &str) -> Result<(), String> {
        let id = id.to_owned();
        self.on(move |platform| platform.remove(id)).await
    }

    async fn show(&self, id: &str) -> Result<(), String> {
        let id = id.to_owned();
        self.on(move |platform| platform.show(id)).await
    }

    fn app(&self) -> Option<String> {
        Some("Reminders".to_owned())
    }

    fn place(&self) -> &'static str {
        "On My Mac"
    }

    fn refused(&self) -> &'static str {
        cera_core::reminders::MAC_REFUSED
    }
}

/// A peer's check, as the platform answers it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PeerAnswer {
    Passed { identifier: String },
    Refused { why: String },
}

/// Why the core process did not start.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum BridgeError {
    /// Another core holds `core.lock`: this one ends at once, having opened nothing.
    #[error("another core of Cera's is running")]
    AnotherCore,
    #[error("{said}")]
    Failed { said: String },
}

/// Where the core process stands, for the menu bar item.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum CoreStanding {
    Starting,
    Open,
    Held,
    /// The Keychain would not give the key: its page shows in every app.
    Trouble { problem: String },
    Ended,
}

/// One of the three apps, for a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AppKind {
    Mail,
    Calendar,
    Contacts,
}

impl AppKind {
    /// The app, where it is one of the three (not a tool, which no notification opens).
    fn of(app: cera_wire::hello::App) -> Option<Self> {
        match app {
            cera_wire::hello::App::Mail => Some(Self::Mail),
            cera_wire::hello::App::Calendar => Some(Self::Calendar),
            cera_wire::hello::App::Contacts => Some(Self::Contacts),
            cera_wire::hello::App::Tool => None,
        }
    }
}

impl From<AppKind> for cera_wire::hello::App {
    fn from(kind: AppKind) -> Self {
        match kind {
            AppKind::Mail => Self::Mail,
            AppKind::Calendar => Self::Calendar,
            AppKind::Contacts => Self::Contacts,
        }
    }
}

/// Open at Login as `SMAppService.mainApp` reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LoginStatus {
    Enabled,
    NotRegistered,
    /// Registered, and switched off by the person under Background App Activity in System Settings, or not yet
    /// allowed there (mac-process-model.md, section 11, row 6).
    RequiresApproval,
    /// Never registered.
    NotFound,
}

/// What Open at Login is, as Cera says it and switches it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LoginSwitch {
    /// On only where macOS opens the core at login: "requires approval" is off, as System Settings shows it.
    pub on: bool,
    /// The switch's words beside its title.
    pub words: String,
    /// Turning it on is the person's in System Settings, Login Items, which the core opens for them.
    pub approve_in_settings: bool,
}

/// Open at Login as `status` reads.
#[uniffi::export]
pub fn open_at_login(status: LoginStatus) -> LoginSwitch {
    match status {
        LoginStatus::Enabled => LoginSwitch { on: true, words: "on".to_owned(), approve_in_settings: false },
        LoginStatus::RequiresApproval => {
            LoginSwitch { on: false, words: "off in System Settings".to_owned(), approve_in_settings: true }
        }
        LoginStatus::NotRegistered | LoginStatus::NotFound => {
            LoginSwitch { on: false, words: "off".to_owned(), approve_in_settings: false }
        }
    }
}

/// A version and its build number as About and Sparkle's window show them: `0.2.0 (build 202701051230)`.
#[uniffi::export]
pub fn update_shown(version: String, build: String) -> String {
    cera_core::updates::Found { version, build }.shown()
}

/// Whether the core may start from the tree at `path`, its volume `read_only` or not: from `/Applications` alone
/// (`cera_wire::tree`); elsewhere it ends at once and the apps say Move to Applications.
#[uniffi::export]
pub fn runs_from_applications(path: String, read_only: bool) -> bool {
    cera_wire::tree::placement(&path, read_only) == cera_wire::tree::Placement::Applications
}

/// The Keychain as the core's keyring: an empty item is taken for a locked one, as every keyring's is
/// (`keyring::kept`).
struct KeychainKeyring(Arc<dyn Keychain>);

fn keyring_error(name: &str, error: KeychainError) -> KeyringError {
    match error {
        KeychainError::Locked => KeyringError::locked(name),
        KeychainError::Failed { said } => KeyringError::failed(said),
    }
}

impl Keyring for KeychainKeyring {
    fn load(&self, name: &str) -> Result<Option<Secret>, KeyringError> {
        let loaded = self.0.load(name.to_owned()).map_err(|error| keyring_error(name, error))?;
        cera_core::keyring::kept(name, loaded.map(Secret::from))
    }

    fn store(&self, name: &str, secret: Secret) -> Result<(), KeyringError> {
        self.0.store(name.to_owned(), secret.expose_secret().to_owned()).map_err(|error| keyring_error(name, error))
    }

    fn delete(&self, name: &str) -> Result<(), KeyringError> {
        self.0.delete(name.to_owned()).map_err(|error| keyring_error(name, error))
    }
}

/// The platform's check of each app, for the service.
struct Peers(Arc<dyn Platform>);

impl PeerCheck for Peers {
    fn check(&self, socket: std::os::fd::RawFd) -> Result<String, String> {
        match self.0.check_peer(socket) {
            PeerAnswer::Passed { identifier } => Ok(identifier),
            PeerAnswer::Refused { why } => Err(why),
        }
    }
}

/// The platform's check of the stdio tool at the AI agents' socket.
struct AgentPeers(Arc<dyn Platform>);

impl PeerCheck for AgentPeers {
    fn check(&self, socket: std::os::fd::RawFd) -> Result<String, String> {
        match self.0.check_agent(socket) {
            PeerAnswer::Passed { identifier } => Ok(identifier),
            PeerAnswer::Refused { why } => Err(why),
        }
    }
}

/// Open at Login, as the platform keeps it: Settings' switch and the offer after the first sign-in.
struct Login(Arc<dyn Platform>);

fn state_of(status: LoginStatus) -> LoginState {
    let switch = open_at_login(status);
    LoginState { on: switch.on, words: switch.words, approve_in_settings: switch.approve_in_settings }
}

impl LoginItem for Login {
    fn state(&self) -> LoginState {
        state_of(self.0.login_status())
    }

    fn set(&self, on: bool) -> LoginState {
        state_of(self.0.set_login(on))
    }
}

/// What holds the background back, as the platform says.
struct Held(Arc<dyn Platform>);

impl Conditions for Held {
    fn held_back(&self) -> bool {
        self.0.held_back()
    }
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Cera's core process on the Mac: made with `core.lock` taken, started once, ended by Quit Cera or by the last app
/// going with Keep Running in the Background off.
#[derive(uniffi::Object)]
pub struct CoreProcess {
    runtime: tokio::runtime::Runtime,
    platform: Arc<dyn Platform>,
    opening: Mutex<Option<Opening>>,
    lock: Mutex<Option<Lock>>,
    quit: Arc<Notify>,
    standing: Arc<Mutex<CoreStanding>>,
    present: mpsc::UnboundedSender<AppKind>,
    presenting: Mutex<Option<mpsc::UnboundedReceiver<AppKind>>>,
    /// The preferences' file, for the menu bar item's own switches (`-showInMenuBar` at the start).
    settings: PathBuf,
    switches: mpsc::UnboundedSender<Switch>,
    switching: Mutex<Option<mpsc::UnboundedReceiver<Switch>>>,
    /// What the menu bar item says, and the routes a row chosen carries to an app (`menu_bar`).
    menu: Arc<menu_bar::Menu>,
    routes: mpsc::UnboundedSender<(cera_wire::hello::App, cera_wire::messages::Route)>,
    routing: Mutex<Option<mpsc::UnboundedReceiver<(cera_wire::hello::App, cera_wire::messages::Route)>>>,
    answers: mpsc::UnboundedSender<cera_core::notify::notice::Target>,
    answering: Mutex<Option<mpsc::UnboundedReceiver<cera_core::notify::notice::Target>>>,
    updates: mpsc::UnboundedSender<Updating>,
    updating: Mutex<Option<mpsc::UnboundedReceiver<Updating>>>,
    /// Cera's Meet window is offered (this build opens meetings), and where the meetings find the accounts served.
    meet_window: bool,
    meet_accounts: MeetAccounts,
    /// This computer's reminders (D-0082), rung as EventKit's store changes.
    reminders: Option<Arc<cera_core::reminders::Reminders>>,
}

/// Where the meetings find the accounts the core serves, once its service has started.
type MeetAccounts = meet::Accounts;

impl CoreProcess {
    /// Where `href` goes, by the core's route for Proton Meet links; where that is Cera's window, the meeting is
    /// carried to Mail (held for its hello while it is not running), which Swift opens.
    fn route_link(&self, href: &str) -> Routed {
        let routed = routed(&self.settings, &*self.platform, self.meet_window, href);
        if routed.meeting {
            let route = cera_wire::messages::Route::Meeting { account: None, href: routed.href.clone() };
            let _ = self.routes.send((cera_wire::hello::App::Mail, route));
        }
        routed
    }
}

/// What Sparkle tells the running core process.
enum Updating {
    /// An update found and not installed, or none.
    Found(Option<cera_core::updates::Found>),
    /// An update is ready to install: restart every app as the new version.
    Restart,
}

/// What Swift switches in the running core process.
enum Switch {
    /// A setting the menu bar item shows changed: it reads again at once.
    MenuBar,
    /// The core was started at login: no window is open.
    AtLogin,
    /// The system is powering off or logging out: the apps going are not the person closing them.
    PoweringOff,
    /// Go To from Anywhere's key was pressed, with this app of Cera's in front (none: another app).
    GoToPressed(Option<cera_wire::hello::App>),
}

#[uniffi::export]
impl CoreProcess {
    /// The core process of the bundle tree `tree`, its files in `folders`, with `core.lock` taken first: another core
    /// holding it is [`BridgeError::AnotherCore`], and nothing is opened.
    #[uniffi::constructor]
    #[allow(clippy::too_many_arguments, reason = "the platform's adapters, each given once by the core process's Swift")]
    pub fn new(
        folders: Folders,
        tree: Option<String>,
        keychain: Arc<dyn Keychain>,
        platform: Arc<dyn Platform>,
        notifications: Arc<dyn Notifications>,
        spotlight: Arc<dyn Spotlight>,
        system_contacts: Arc<dyn SystemContacts>,
        system_calendars: Arc<dyn SystemCalendars>,
        system_reminders: Arc<dyn SystemReminders>,
        agent_command: Option<String>,
        call_devices: Arc<dyn CallDevices>,
    ) -> Result<Arc<Self>, BridgeError> {
        let paths = Paths { data: PathBuf::from(&folders.data), cache: PathBuf::from(&folders.cache) };
        std::fs::create_dir_all(&paths.data).map_err(|error| BridgeError::Failed { said: error.to_string() })?;
        let lock = match Lock::take(&paths.data) {
            Ok(lock) => lock,
            Err(LockError::Held(_)) => return Err(BridgeError::AnotherCore),
            Err(error) => return Err(BridgeError::Failed { said: error.to_string() }),
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("cera-core")
            .build()
            .map_err(|error| BridgeError::Failed { said: error.to_string() })?;
        let clock: cera_core::remote::Clock = {
            let platform = Arc::clone(&platform);
            Arc::new(move |time: &jiff::Zoned| platform.time_words(time.timestamp().as_second()))
        };
        let keyring: Arc<dyn Keyring> =
            Arc::new(Timed::new(Arc::new(KeychainKeyring(keychain)), cera_core::keyring::LIMITS));
        // The local DAV server and contacts from the system (cera_core::remote::system), once the accounts are open.
        let system = cera_core::remote::system::System::with_reminders(
            &paths.data,
            Arc::clone(&keyring),
            Some(Arc::new(Books(system_contacts))),
            Some(Arc::new(Events(system_calendars))),
            Some(Arc::new(Reminding(system_reminders))),
        );
        let reminders = system.reminders.clone();
        let settings = paths.data.join(cera_core::preferences::FILE);
        let (present, presenting) = mpsc::unbounded_channel();
        let (switches, switching) = mpsc::unbounded_channel();
        let (routes, routing) = mpsc::unbounded_channel();
        let meet_accounts: MeetAccounts = Arc::default();
        let menu = Arc::new(menu_bar::Menu::new(cera_core::remote::menu_bar::View::bare(
            &Preferences::load(&settings),
            &jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::system()),
            &*clock,
        )));
        let (answers, answering) = mpsc::unbounded_channel();
        let (updates, updating) = mpsc::unbounded_channel();
        let meetings = meet::meetings(&paths.cache, &settings, call_devices, Arc::clone(&meet_accounts), runtime.handle().clone());
        let opening = Opening {
            paths,
            keyring,
            server: Server::Proton,
            socket: PathBuf::from(&folders.group).join(SOCKET),
            // The group's container is macOS's, made for the group; the socket is the core's own (0600).
            own_folder: false,
            identity: Identity::this(tree),
            clock,
            peer: Some(Arc::new(Peers(Arc::clone(&platform)))),
            keeper: Keeper::Keychain,
            background: Some((Arc::new(Held(Arc::clone(&platform))), Pacing::START_UP)),
            // mcp.sock beside core.sock, served while Allow AI Agents is on; the stdio tool is checked as an app is.
            agents: Some(AgentsSocket {
                path: PathBuf::from(&folders.group).join(cera_core::mcp::server::SOCKET),
                own_folder: false,
                peer: Some(Arc::new(AgentPeers(Arc::clone(&platform)))),
            }),
            notices: Some(Arc::new(Poster(notifications))),
            spotlight: Some(Arc::new(Indexer(spotlight))),
            login: Some(Arc::new(Login(Arc::clone(&platform)))),
            meet_app: Some(meet_app_finder(Arc::clone(&platform))),
            agent_command,
            names: platform.date_words().names(),
            meetings,
            system: Some(system),
        };
        let meet_window = opening.meetings.built();
        Ok(Arc::new(Self {
            runtime,
            platform,
            opening: Mutex::new(Some(opening)),
            lock: Mutex::new(Some(lock)),
            quit: Arc::new(Notify::new()),
            standing: Arc::new(Mutex::new(CoreStanding::Starting)),
            present,
            presenting: Mutex::new(Some(presenting)),
            settings,
            switches,
            switching: Mutex::new(Some(switching)),
            menu,
            routes,
            routing: Mutex::new(Some(routing)),
            answers,
            answering: Mutex::new(Some(answering)),
            updates,
            updating: Mutex::new(Some(updating)),
            meet_window,
            meet_accounts,
            reminders,
        }))
    }

    /// EventKit says its store changed (`EKEventStoreChanged`): the Calendar windows read the reminders again (D-0082).
    pub fn reminders_changed(&self) {
        if let Some(reminders) = &self.reminders {
            reminders.changed();
        }
    }

    /// Starts the core process on the bridge's runtime: its log, its start noted, the accounts opened and served (or
    /// the page of a held start or of the Keychain's trouble), and the background work. A second call does nothing.
    pub fn start(&self) {
        let (Some(opening), Some(presenting), Some(switching), Some(routing), Some(answering), Some(updating)) = (
            locked(&self.opening).take(),
            locked(&self.presenting).take(),
            locked(&self.switching).take(),
            locked(&self.routing).take(),
            locked(&self.answering).take(),
            locked(&self.updating).take(),
        ) else {
            return;
        };
        let (platform, quit, standing) = (Arc::clone(&self.platform), Arc::clone(&self.quit), Arc::clone(&self.standing));
        let menu = Arc::clone(&self.menu);
        let settings = self.settings.clone();
        let meet_accounts = Arc::clone(&self.meet_accounts);
        self.runtime.spawn(drive(
            opening,
            platform,
            Ends { quit, presenting, switching, routing, menu, answering, updating, settings, meet_accounts },
            standing,
        ));
    }

    /// A notification clicked (`key` the click's, [`click_key`]) or one of its buttons, its `answers` as it was posted
    /// with them: what the platform does at once (the app to open, the link), the rest queued for the core, which
    /// does it once it is open (a click or an answer that started it). Unknown answers come to nothing.
    pub fn answer(&self, answers: String, key: String) -> Answering {
        let Some(target) = cera_core::notify::notice::answered(&answers, &key) else {
            tracing::info!(key, "a notification's answer the core does not know");
            return Answering { open: None, link: None };
        };
        // A reminder's Join goes by the core's route for Proton Meet links (`cera_core::meet::route`): Cera's window
        // is Mail's, which opens.
        let link = target.link().map(|link| self.route_link(link));
        let (open, link) = match link {
            Some(routed) if routed.meeting => (Some(AppKind::Mail), None),
            link => (target.app().and_then(AppKind::of), link),
        };
        let answering = Answering { open, link };
        let _ = self.answers.send(target);
        answering
    }

    /// A click on a Spotlight result, `id` its item's identifier ([`Indexed::id`]): its place is carried to the app it
    /// opens (held for the app's hello while it is not running), and that app is given back for the platform to open;
    /// none for an identifier Cera did not give. Reads nothing and asks nothing.
    pub fn spotlight_opened(&self, id: String) -> Option<AppKind> {
        let (app, route) = cera_core::remote::spotlight::route_of(&id)?;
        let _ = self.routes.send((app, route));
        AppKind::of(app)
    }

    /// Present to `app`: its window brought forward (the menu bar item's rows, a notification's click), held for its
    /// hello when it is not running yet (mac-process-model.md, 4).
    pub fn present(&self, app: AppKind) {
        let _ = self.present.send(app);
    }

    /// What the menu bar item says now (`cera_core::remote::menu_bar`): its rows, icon state, tooltip and the next
    /// event's words. Told again, as it changes, to the listener.
    pub fn menu_bar(&self) -> MenuBarView {
        self.menu.view()
    }

    pub fn set_menu_bar_listener(&self, listener: Arc<dyn MenuBarListener>) {
        self.menu.listen(listener);
    }

    /// A row of the menu chosen by its key: its place is carried to the app it opens (held for the app's hello while it
    /// is not running), and what Swift does is answered: open that app, open an address, quit, or nothing.
    pub fn choose_menu_item(&self, key: String) -> Chosen {
        let (chosen, route) = self.menu.choose(&key);
        if let Some(route) = route {
            let _ = self.routes.send(route);
        }
        match chosen {
            // The next event's Join goes by the core's route for Proton Meet links (`cera_core::meet::route`).
            Chosen::Link { url, .. } => {
                let routed = self.route_link(&url);
                if routed.meeting { Chosen::Open { app: AppKind::Mail } } else { Chosen::Link { url: routed.href, app: routed.app } }
            }
            chosen => chosen,
        }
    }

    /// Where a link the core process was given goes, by the core's route for Proton Meet links
    /// (`cera_core::meet::route`): a `proton-meet:` link from outside (Meet's "Join from Proton Meet app") to the browser
    /// as Meet's own address, or to Proton's Meet app where Open Meet Links In chose it (never back to Cera); anything
    /// else as it is. Asks nothing.
    pub fn link_route(&self, href: String) -> Routed {
        self.route_link(&href)
    }

    /// The app that came to the front last, none when it is something else (the rows that go "to the app in front":
    /// Settings…, an account to sign in again).
    pub fn set_app_in_front(&self, app: Option<AppKind>) {
        self.menu.in_front(app.map(Into::into));
    }

    /// Show in Menu Bar (Settings, General; `Preferences::show_in_top_bar`, on by default): off, the item is not in
    /// the menu bar and the core runs on.
    pub fn show_in_menu_bar(&self) -> bool {
        Preferences::load(&self.settings).show_in_top_bar
    }

    pub fn set_show_in_menu_bar(&self, on: bool) -> Result<(), BridgeError> {
        let preferences = Preferences { show_in_top_bar: on, ..Preferences::load(&self.settings) };
        preferences.save(&self.settings).map_err(|error| BridgeError::Failed { said: error.to_string() })?;
        let _ = self.switches.send(Switch::MenuBar);
        Ok(())
    }

    /// Show Next Event in Menu Bar (`Preferences::next_event_in_menu_bar`, off by default).
    pub fn next_event_in_menu_bar(&self) -> bool {
        Preferences::load(&self.settings).next_event_in_menu_bar
    }

    pub fn set_next_event_in_menu_bar(&self, on: bool) -> Result<(), BridgeError> {
        let preferences = Preferences { next_event_in_menu_bar: on, ..Preferences::load(&self.settings) };
        preferences.save(&self.settings).map_err(|error| BridgeError::Failed { said: error.to_string() })?;
        let _ = self.switches.send(Switch::MenuBar);
        Ok(())
    }

    /// Sparkle found an update, `version` (`sparkle:shortVersionString`) of `build` (`sparkle:version`), and has not
    /// installed it: every app's window says so with Update Cera…, and so does the menu bar item (Sparkle's gentle
    /// reminder, since the core has no Dock icon and its window would open behind).
    pub fn update_found(&self, version: String, build: String) {
        let _ = self.updates.send(Updating::Found(Some(cera_core::updates::Found { version, build })));
    }

    /// The update found is gone (installed, skipped, dismissed in Sparkle's window): nothing says it any more.
    pub fn update_gone(&self) {
        let _ = self.updates.send(Updating::Found(None));
    }

    /// Sparkle has an update ready to install: the core restarts every app as the new version, at once or once no
    /// message is on its way and no event or contact is being edited (`cera_core::update_restart`), and calls
    /// [`Platform::install_update`] once the apps have quit.
    pub fn restart_for_update(&self) {
        let _ = self.updates.send(Updating::Restart);
    }

    /// Get Beta Versions (Settings, General): none until decided, the first time the feed is read.
    pub fn get_beta_versions(&self) -> Option<bool> {
        Preferences::load(&self.settings).get_beta_versions
    }

    /// The feed's channels Sparkle takes besides its releases (`allowedChannels`).
    pub fn update_channels(&self) -> Vec<String> {
        cera_core::updates::channels(self.get_beta_versions())
    }

    /// Sparkle has read the feed, the build running numbered `running`: where Get Beta Versions is not decided, it is
    /// now, from the feed's newest release (`updates::beta_by_default`), and kept. Says what it is.
    pub fn feed_read(&self, running: String, items: Vec<FeedItem>) -> bool {
        let now = Preferences::load(&self.settings);
        if let Some(chosen) = now.get_beta_versions {
            return chosen;
        }
        let newest = cera_core::updates::newest_release(items.iter().map(|item| (item.build.as_str(), item.channel.as_deref())));
        let on = cera_core::updates::beta_by_default(&running, newest);
        tracing::info!(on, running, newest = newest.unwrap_or("none"), "Get Beta Versions decided by the feed's first reading");
        if let Err(error) = (Preferences { get_beta_versions: Some(on), ..now }).save(&self.settings) {
            tracing::warn!(%error, "Get Beta Versions could not be kept");
        }
        on
    }

    /// The core was started at login, with no app (`keyAELaunchedAsLogInItem`): no window is open, and what is kept
    /// says so.
    pub fn started_at_login(&self) {
        let _ = self.switches.send(Switch::AtLogin);
    }

    /// The system is powering off or logging out: the apps going are not the person closing their windows.
    pub fn powering_off(&self) {
        let _ = self.switches.send(Switch::PoweringOff);
    }

    /// Go To from Anywhere's key as it is kept (empty: none), for the process to register once the core has started.
    pub fn go_to_key(&self) -> String {
        Preferences::load(&self.settings).go_to_key
    }

    /// The key Go To from Anywhere has was pressed, `front` the app of Cera's in front (none: another app's window, or
    /// none): the core says which app shows Go To, and how (`cera_core::remote::go_to_anywhere`).
    pub fn go_to_pressed(&self, front: Option<AppKind>) {
        let _ = self.switches.send(Switch::GoToPressed(front.map(Into::into)));
    }

    /// Quit Cera: every app is asked to quit, and once they have gone (or [`QUIT_PATIENCE`] has passed) the core
    /// closes, notes a clean end and says it has ended.
    pub fn quit_cera(&self) {
        self.quit.notify_one();
    }

    pub fn standing(&self) -> CoreStanding {
        locked(&self.standing).clone()
    }
}

impl Drop for CoreProcess {
    fn drop(&mut self) {
        // The lock last, once nothing of the core is left.
        locked(&self.lock).take();
    }
}

fn standing_of(process: &Process) -> CoreStanding {
    match process.standing() {
        Standing::Open => CoreStanding::Open,
        Standing::Held => CoreStanding::Held,
        Standing::Trouble { problem, .. } => CoreStanding::Trouble { problem: problem.clone() },
    }
}

/// What Swift asks of the running core process: Quit Cera, an app's window presented, a notification answered.
struct Ends {
    quit: Arc<Notify>,
    presenting: mpsc::UnboundedReceiver<AppKind>,
    switching: mpsc::UnboundedReceiver<Switch>,
    routing: mpsc::UnboundedReceiver<(cera_wire::hello::App, cera_wire::messages::Route)>,
    menu: Arc<menu_bar::Menu>,
    answering: mpsc::UnboundedReceiver<cera_core::notify::notice::Target>,
    updating: mpsc::UnboundedReceiver<Updating>,
    /// The settings' file, for Keep Running in the Background.
    settings: PathBuf,
    /// Where the meetings find the accounts served, set once the service has started.
    meet_accounts: MeetAccounts,
}

/// The restart for an update, now: every app quit and what to open again kept, then Sparkle installs.
async fn restart_now(process: &Process, platform: &Arc<dyn Platform>) {
    process.prepare_restart().await;
    tracing::info!("the apps have quit for the update: Sparkle installs it");
    platform.install_update();
}

/// The core process from its start to its end.
async fn drive(opening: Opening, platform: Arc<dyn Platform>, mut asks: Ends, standing: Arc<Mutex<CoreStanding>>) {
    let mut process = match Process::start(opening).await {
        Ok(process) => process,
        Err(error) => {
            tracing::error!(%error, "Cera's core process could not start");
            *locked(&standing) = CoreStanding::Ended;
            platform.ended();
            return;
        }
    };
    *locked(&standing) = standing_of(&process);
    *locked(&asks.meet_accounts) = Some(process.service().accounts());
    // A restart for an update: the apps that had a window shown open again, each composer on its draft.
    let reopen: Vec<AppKind> = process.reopened().into_iter().filter_map(AppKind::of).collect();
    if !reopen.is_empty() {
        platform.reopen(reopen);
    }
    // The menu bar item's words, told to Swift as the core says them.
    let mut said = process.menu_bar().subscribe();
    let menu = Arc::clone(&asks.menu);
    let following = tokio::spawn(async move {
        loop {
            let view = Arc::clone(&said.borrow_and_update());
            menu.said(view);
            if said.changed().await.is_err() {
                return;
            }
        }
    });
    let why = loop {
        let alone = process.alone_and_not_kept();
        let (busy, waiting) = (process.busy_changed(), process.restart_waiting());
        tokio::select! {
            asked = process.asked() => {
                let done = match asked {
                    Asked::TryAgain => process.try_again().await,
                    Asked::RemoveKeptAccounts => process.remove_kept_accounts().await,
                    Asked::QuitCera => break "an app asked to Quit Cera",
                    // A setting the menu bar item shows changed in the Settings window: it reads again at once.
                    Asked::MenuBar => {
                        process.menu_bar().refresh();
                        Ok(())
                    }
                    // Calendar Reminders or New Invitations, switched in Settings: the notifications running are told.
                    Asked::Notifications { reminders, invitations } => {
                        process.want_notifications(reminders, invitations);
                        Ok(())
                    }
                    // New Mail, chosen for an account in Settings: its notifications follow the choice.
                    Asked::NewMail(user_id) => {
                        process.new_mail_changed(&user_id);
                        Ok(())
                    }
                    // Allow AI Agents, switched in Settings: the server on mcp.sock starts, or stops with its agents.
                    Asked::AiAgents(on) => {
                        process.set_agents(on);
                        Ok(())
                    }
                    // Check for Updates… or Update Cera… in an app: Sparkle's window, from the core.
                    Asked::CheckForUpdates => {
                        platform.check_for_updates();
                        Ok(())
                    }
                    // A plain start of one app: the others that were open when Cera quit open again, behind it.
                    // Go To from Anywhere's key changed in Settings: the process registers what is kept.
                    Asked::GoToKey => {
                        platform.set_go_to_key(Preferences::load(&asks.settings).go_to_key);
                        Ok(())
                    }
                    Asked::OpenApps(apps) => {
                        platform.reopen(apps.into_iter().filter_map(AppKind::of).collect());
                        Ok(())
                    }
                };
                if let Err(error) = done {
                    tracing::error!(%error, "Cera's core process could not open again");
                }
                *locked(&standing) = standing_of(&process);
            }
            () = alone => break "the last app quit",
            Some(update) = asks.updating.recv() => match update {
                Updating::Found(found) => process.update_found(found),
                Updating::Restart => match process.restart_asked() {
                    Answer::Now(_) => restart_now(&process, &platform).await,
                    Answer::Waiting(wait) => tracing::info!(?wait, "the restart for the update waits for what is in flight"),
                },
            },
            // What held the restart changed: once nothing does, it goes.
            () = busy, if waiting => {
                if process.restart_changed().is_some() {
                    restart_now(&process, &platform).await;
                }
            }
            () = asks.quit.notified() => break "Quit Cera",
            Some(app) = asks.presenting.recv() => {
                process.service().route(app.into(), cera_wire::messages::Route::Present);
            }
            Some((app, route)) = asks.routing.recv() => process.service().route(app, route),
            Some(switch) = asks.switching.recv() => match switch {
                Switch::MenuBar => process.menu_bar().refresh(),
                Switch::AtLogin => process.started_at_login(),
                Switch::PoweringOff => process.powering_off(),
                Switch::GoToPressed(front) => {
                    if let cera_core::remote::go_to_anywhere::Pressed::Start(app) = process.go_to_pressed(front)
                        && let Some(app) = AppKind::of(app)
                    {
                        platform.open_for_go_to(app);
                    }
                }
            },
            Some(target) = asks.answering.recv() => {
                let work = process.answer(target);
                // Started for an answer with no app and Keep Running in the Background off: it quits again once the
                // answer is done (mac-process-model.md, 5).
                if let Some(work) = work
                    && process.service().connected() == 0
                    && !Preferences::load(&asks.settings).run_in_background
                {
                    let _ = work.await;
                    if process.service().connected() == 0 {
                        break "a notification answered with no app, and Keep Running in the Background off";
                    }
                }
            }
        }
    };
    tracing::info!(why, "the core process ends: any app still open is asked to quit first");
    process.service().quit_apps(QUIT_PATIENCE).await;
    following.abort();
    process.quit();
    *locked(&standing) = CoreStanding::Ended;
    platform.ended();
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_platforms_date_words_become_the_cores_names_and_a_bad_list_keeps_english() {
        let list = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>();
        let danish = super::DateWords {
            months: list(&["januar", "februar", "marts", "april", "maj", "juni", "juli", "august", "september", "oktober", "november", "december"]),
            short_months: list(&["jan.", "feb."]),
            short_weekdays: list(&["man.", "tirs.", "ons.", "tors.", "fre.", "lør.", "søn."]),
            weekdays: list(&["mandag", "tirsdag", "onsdag", "torsdag", "fredag", "lørdag", " "]),
        };
        let names = danish.names();
        assert_eq!(names.months[2], "marts");
        assert_eq!(names.short_weekdays[6], "søn.");
        assert_eq!(names.short_months[0], "Jan", "a list of the wrong length keeps the English names");
        assert_eq!((names.weekdays[0].as_str(), names.weekdays[6].as_str()), ("mandag", "Sunday"), "a name left empty keeps its English one");
    }

    use super::*;

    struct NoKeychain;

    impl Keychain for NoKeychain {
        fn load(&self, _name: String) -> Result<Option<String>, KeychainError> {
            Err(KeychainError::Locked)
        }
        fn store(&self, _name: String, _secret: String) -> Result<(), KeychainError> {
            Err(KeychainError::Locked)
        }
        fn delete(&self, _name: String) -> Result<(), KeychainError> {
            Err(KeychainError::Failed { said: "no".to_owned() })
        }
    }

    struct Quiet;

    impl Platform for Quiet {
        fn time_words(&self, _unix: i64) -> String {
            String::new()
        }
        fn date_words(&self) -> DateWords {
            DateWords { months: Vec::new(), short_months: Vec::new(), short_weekdays: Vec::new(), weekdays: Vec::new() }
        }
        fn check_peer(&self, _fd: i32) -> PeerAnswer {
            PeerAnswer::Refused { why: "a test".to_owned() }
        }
        fn check_agent(&self, _fd: i32) -> PeerAnswer {
            PeerAnswer::Refused { why: "a test".to_owned() }
        }
        fn held_back(&self) -> bool {
            true
        }
        fn ended(&self) {}
        fn login_status(&self) -> LoginStatus {
            LoginStatus::NotRegistered
        }
        fn set_login(&self, _on: bool) -> LoginStatus {
            LoginStatus::NotRegistered
        }
        fn check_for_updates(&self) {}
        fn install_update(&self) {}
        fn reopen(&self, _apps: Vec<AppKind>) {}
        fn set_go_to_key(&self, _key: String) {}
        fn open_for_go_to(&self, _app: AppKind) {}
        fn meet_app(&self) -> Option<FoundApp> {
            None
        }
    }

    struct Unindexed;

    struct NoBooks;

    /// A reminder of EventKit's reads into the core's and back: its time in its zone, a day's with no time, the rule.
    #[test]
    fn a_reminder_of_eventkits_reads_into_the_cores_and_back() {
        use cera_calendar::reminders::{Due, Priority, Repeat};
        let timed = SystemReminder {
            id: "x".into(),
            list: "l".into(),
            title: "Call".into(),
            due_day: Some("2027-01-02".into()),
            due_time: Some("14:30".into()),
            zone: Some("Europe/Copenhagen".into()),
            done: false,
            priority: 1,
            notes: String::new(),
            url: String::new(),
            rules: vec![EventRule {
                frequency: RuleFrequency::Weekly,
                interval: 1,
                count: None,
                until: None,
                days_of_week: Vec::new(),
                days_of_month: Vec::new(),
                months: Vec::new(),
                weeks_of_year: Vec::new(),
                days_of_year: Vec::new(),
                set_positions: Vec::new(),
                first_weekday: 0,
            }],
            keep_rules: false,
        };
        let read = reminder_records::reminder_in(timed.clone(), &jiff::tz::TimeZone::UTC);
        let copenhagen = jiff::tz::TimeZone::get("Europe/Copenhagen").expect("a zone");
        assert_eq!(read.due, Some(Due::Timed(jiff::civil::date(2027, 1, 2).at(14, 30, 0, 0).to_zoned(copenhagen).expect("a time"))));
        assert_eq!((read.priority, read.repeat), (Priority::High, Repeat::Weekly));
        assert_eq!(reminder_records::reminder_out(&read), timed);
        let mut fortnightly = timed.rules[0].clone();
        fortnightly.interval = 2;
        let day = SystemReminder { due_time: None, zone: None, rules: vec![fortnightly], ..timed };
        let read = reminder_records::reminder_in(day.clone(), &jiff::tz::TimeZone::UTC);
        assert_eq!((read.due.clone(), read.repeat), (Some(Due::Day(jiff::civil::date(2027, 1, 2))), Repeat::Custom), "every two weeks is a rule of its own");
        let written = reminder_records::reminder_out(&read);
        assert!(written.keep_rules && written.rules.is_empty(), "a rule of its own is never written");
    }

    struct NoReminders;

    impl SystemReminders for NoReminders {
        fn access(&self) -> CalendarAccess {
            CalendarAccess::NotAsked
        }
        fn ask(&self) -> CalendarAccess {
            CalendarAccess::Denied
        }
        fn lists(&self) -> Result<Vec<ReminderList>, SystemError> {
            Ok(Vec::new())
        }
        fn reminders(&self, _: i64, _: i64) -> Result<Vec<SystemReminder>, SystemError> {
            Ok(Vec::new())
        }
        fn write(&self, _: SystemReminder) -> Result<(), SystemError> {
            Err(SystemError::Refused { said: "none".into() })
        }
        fn make(&self, _: SystemReminder) -> Result<String, SystemError> {
            Err(SystemError::Refused { said: "none".into() })
        }
        fn remove(&self, _: String) -> Result<(), SystemError> {
            Ok(())
        }
        fn show(&self, _: String) -> Result<(), SystemError> {
            Ok(())
        }
    }

    struct NoCalendars;

    /// No microphone, speakers or camera: no meeting is joined here.
    struct NoDevices;

    impl CallDevices for NoDevices {
        fn watch(&self, _watch: Arc<CallWatch>) {}
        fn unwatch(&self) {}
        fn start(&self, _feed: Arc<CallFeed>, _voice_processing: bool) {}
        fn microphone(&self, _id: Option<String>) {}
        fn speakers(&self, _id: Option<String>) {}
        fn camera(&self, _on: bool, _id: Option<String>) {}
        fn share(&self, _on: bool) {}
        fn stop(&self) {}
    }

    impl SystemCalendars for NoCalendars {
        fn access(&self) -> CalendarAccess {
            CalendarAccess::NotAsked
        }
        fn ask(&self) -> CalendarAccess {
            CalendarAccess::Denied
        }
        fn local_zone(&self) -> String {
            "UTC".to_owned()
        }
        fn local_source(&self) -> bool {
            false
        }
        fn calendars(&self) -> Result<Vec<EventCalendar>, SystemError> {
            Ok(Vec::new())
        }
        fn make_calendar(&self, _name: String, _red: f64, _green: f64, _blue: f64) -> Result<String, SystemError> {
            Err(SystemError::Refused { said: "none".to_owned() })
        }
        fn style_calendar(&self, _id: String, _name: String, _red: f64, _green: f64, _blue: f64) -> Result<bool, SystemError> {
            Ok(false)
        }
        fn remove_calendar(&self, _id: String) -> Result<(), SystemError> {
            Ok(())
        }
        fn present(&self, _calendar: String, _items: Vec<String>) -> Result<Vec<String>, SystemError> {
            Ok(Vec::new())
        }
        fn stage(&self, _calendar: String, _writes: Vec<EventWrite>, _removes: Vec<String>) -> Result<Vec<String>, SystemError> {
            Ok(Vec::new())
        }
        fn commit(&self) -> Result<Vec<String>, SystemError> {
            Ok(Vec::new())
        }
        fn reset(&self) {}
        fn amend(&self, _calendar: String, _item: String, _exceptions: Vec<i64>, _changed: Vec<ChangedOccurrence>) -> Result<(), SystemError> {
            Ok(())
        }
        fn occurrences(&self, _calendar: String, _from: i64, _to: i64) -> Result<Vec<ListedOccurrence>, SystemError> {
            Ok(Vec::new())
        }
        fn masters(&self, _items: Vec<String>) -> Result<Vec<EventMaster>, SystemError> {
            Ok(Vec::new())
        }
    }

    impl SystemContacts for NoBooks {
        fn access(&self) -> ContactsAccess {
            ContactsAccess::NotAsked
        }
        fn ask(&self) -> ContactsAccess {
            ContactsAccess::Denied
        }
        fn books(&self) -> Result<Vec<AddressBook>, SystemError> {
            Ok(Vec::new())
        }
        fn cards(&self, _id: String) -> Result<Vec<AddressCard>, SystemError> {
            Ok(Vec::new())
        }
    }

    impl Spotlight for Unindexed {
        fn replace(&self, _kind: IndexKind, _items: Vec<Indexed>) {}
        fn remove(&self, _kind: IndexKind) {}
    }

    struct Unposted;

    impl Notifications for Unposted {
        fn post(&self, _notice: Posted) {}
        fn withdraw(&self, _ids: Vec<String>) {}
        fn hand_ahead(&self, _account: String, _notices: Vec<Posted>) {}
        fn shown(&self) -> Vec<String> {
            Vec::new()
        }
        fn allow(&self) {}
    }

    #[test]
    fn every_kind_is_registered_with_its_buttons_and_a_click_is_answered() {
        let kinds = categories();
        let message = kinds.iter().find(|kind| kind.id == "message").expect("mail's");
        let titles: Vec<&str> = message.buttons.iter().map(|button| button.title.as_str()).collect();
        assert_eq!(titles, ["Mark as Read", "Archive", "Trash"]);
        assert!(message.buttons.iter().all(|button| !button.opens), "none of the three opens an app");
        assert_eq!(message.hidden_words, "New Mail");
        let folder = tempfile::tempdir().expect("a folder");
        let core = CoreProcess::new(folders(&folder), None, Arc::new(NoKeychain), Arc::new(Quiet), Arc::new(Unposted), Arc::new(Unindexed), Arc::new(NoBooks), Arc::new(NoCalendars), Arc::new(NoReminders), None, Arc::new(NoDevices)).expect("a core");
        let answers = r#"{"click":{"do":"event","account":"u1","calendar":"c","event":"e","start":5,"all_day":false},"join":{"do":"join","link":"https://meet.proton.me/x"}}"#;
        assert_eq!(core.answer(answers.into(), click_key()), Answering { open: Some(AppKind::Calendar), link: None });
        assert_eq!(core.answer(answers.into(), "join".into()), Answering { open: None, link: Some(Routed { href: "https://meet.proton.me/x".into(), app: None, meeting: false }) });
        assert_eq!(core.answer("{}".into(), click_key()), Answering { open: None, link: None });
    }

    fn folders(folder: &tempfile::TempDir) -> Folders {
        let at = |name: &str| folder.path().join(name).to_string_lossy().into_owned();
        Folders { data: at("data"), cache: at("cache"), group: at("group") }
    }

    #[test]
    fn requires_approval_is_off_as_system_settings_shows_it() {
        assert!(open_at_login(LoginStatus::Enabled).on);
        let waiting = open_at_login(LoginStatus::RequiresApproval);
        assert!(!waiting.on && waiting.approve_in_settings);
        assert!(!open_at_login(LoginStatus::NotFound).on, "never registered is off");
        assert!(runs_from_applications("/Applications/Cera Mail.app".into(), false));
        assert!(!runs_from_applications("/Users/a/Applications/Cera Mail.app".into(), false));
    }

    #[test]
    fn get_beta_versions_is_decided_once_by_the_feeds_first_reading() {
        let folder = tempfile::tempdir().expect("a folder");
        let core = CoreProcess::new(folders(&folder), None, Arc::new(NoKeychain), Arc::new(Quiet), Arc::new(Unposted), Arc::new(Unindexed), Arc::new(NoBooks), Arc::new(NoCalendars), Arc::new(NoReminders), None, Arc::new(NoDevices)).expect("a core");
        assert_eq!(core.get_beta_versions(), None, "undecided");
        assert!(core.update_channels().is_empty(), "the releases alone until then");
        let feed = vec![
            FeedItem { build: "202612261800".into(), channel: None },
            FeedItem { build: "202701051230".into(), channel: Some("beta".into()) },
        ];
        assert!(core.feed_read("202701051230".into(), feed.clone()), "a beta installed: on");
        assert_eq!(core.update_channels(), ["beta"]);
        assert!(core.feed_read("202612261800".into(), feed), "kept: the next reading does not decide again");
        assert_eq!(core.get_beta_versions(), Some(true));
    }

    #[test]
    fn one_core_at_a_time() {
        let folder = tempfile::tempdir().expect("a folder");
        let first = CoreProcess::new(folders(&folder), None, Arc::new(NoKeychain), Arc::new(Quiet), Arc::new(Unposted), Arc::new(Unindexed), Arc::new(NoBooks), Arc::new(NoCalendars), Arc::new(NoReminders), None, Arc::new(NoDevices)).expect("the first");
        let second = CoreProcess::new(folders(&folder), None, Arc::new(NoKeychain), Arc::new(Quiet), Arc::new(Unposted), Arc::new(Unindexed), Arc::new(NoBooks), Arc::new(NoCalendars), Arc::new(NoReminders), None, Arc::new(NoDevices));
        assert_eq!(second.err(), Some(BridgeError::AnotherCore));
        drop(first);
        assert!(CoreProcess::new(folders(&folder), None, Arc::new(NoKeychain), Arc::new(Quiet), Arc::new(Unposted), Arc::new(Unindexed), Arc::new(NoBooks), Arc::new(NoCalendars), Arc::new(NoReminders), None, Arc::new(NoDevices)).is_ok(), "taken again");
    }

    #[test]
    fn the_keychain_locked_or_empty_is_the_keyrings_locked() {
        use cera_core::keyring::Trouble;
        struct Empty;
        impl Keychain for Empty {
            fn load(&self, _name: String) -> Result<Option<String>, KeychainError> {
                Ok(Some(String::new()))
            }
            fn store(&self, _name: String, _secret: String) -> Result<(), KeychainError> {
                Ok(())
            }
            fn delete(&self, _name: String) -> Result<(), KeychainError> {
                Ok(())
            }
        }
        for keychain in [Arc::new(NoKeychain) as Arc<dyn Keychain>, Arc::new(Empty)] {
            let error = KeychainKeyring(keychain).load("session-key").expect_err("refused");
            assert_eq!(error.trouble(), Trouble::Locked);
        }
        let failed = KeychainKeyring(Arc::new(NoKeychain)).delete("session-key").expect_err("refused");
        assert_eq!(failed.trouble(), Trouble::Failed);
    }
}

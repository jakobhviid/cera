//! The views an app subscribes to and their rows (ARCHITECTURE.md, "How state reaches the windows"): a snapshot, then
//! changes by stable key, ready for a list that applies diffs. Every word a row carries is the core's: the app draws
//! a row, it never words one.
//!
//! The views so far: the accounts and their standing, the sidebar's places with their counts, the pages an app shows
//! in a window's place or its sign-in window, the app's menus, read from the core's command tables, the Settings
//! window's rows, a mailbox's rows (the Mail list), the Contacts window's, and the Calendar window's
//! (`crate::calendar`).

use serde::{Deserialize, Serialize};

use crate::messages::Page;

/// What an app opens.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum View {
    /// Every account, in the person's order, with its label and its standing.
    Accounts,
    /// The sidebar's places: those merged across accounts first, then each account's folders and labels.
    Places,
    /// The window-level pages and notices an app shows ([`PageRow`]).
    Pages,
    /// The app's menu bar and its Dock menu, from the core's command tables, for the app that opens it.
    Menus,
    /// The Settings window's pages ([`SettingsRow`]): Cera's own settings, Proton's of each account, the accounts and
    /// the AI agents' switches. Opening it reads the accounts' settings from the store, and from Proton what the store
    /// lacks, as GNOME's Preferences does when it opens; open only while the window shows.
    Settings,
    /// Cera's own settings alone ([`SettingsRow`]), for what follows them outside the window (the style, a list's
    /// density): the file on this computer, nothing from Proton.
    Preferences,
    /// One of an account's Mail Rules forms, as rows ([`SettingsRow`], answered as [`Rows::Settings`]): `what` is
    /// `blocked` (Blocked Senders), `signatures`, `signature` (one address's, `id` its Proton ID), `auto-reply`,
    /// `filters`, `filter` (`id` none for a new one) or `sieve` (`id` none for a new one); `account` Proton's user ID.
    /// `session` is the app's own number for the form, which every change of its rows names (`rules/<session>/<key>`,
    /// `cera_core::rules`); the core keeps the form's state until the view closes. Opening it reads the store and, for
    /// the filters and the auto-reply, Proton once as GNOME's Preferences does.
    Rules { session: u64, what: String, account: String, id: Option<String> },
    /// The Mail list of a sidebar row, `place` its key ([`PlaceRow::key`]): its messages or conversations as the
    /// store has them, in the place's kept filter and order, and the notes over them ([`MailRow`]). Opening it reads
    /// the store, and asks Proton only for the first page where the store lacks it, as GNOME's list does; more comes
    /// as the person scrolls ([`crate::messages::ToCore::More`]).
    Mailbox { place: String },
    /// The Contacts window's sidebar ([`SidebarRow`]): All Contacts, then each account's groups, from the stores.
    ContactsSidebar,
    /// The contacts the list shows ([`ContactRow`]): those of `place` (`all`, or a group's key from the sidebar) that
    /// `find` finds, sorted by `order` and written in `style`, under their letter headings. From the stores alone.
    Contacts { place: String, find: String, order: ListOrder, style: NameStyle },
    /// One contact's card ([`CardRow`]), by the key of its row in the list: from the store, and fetched from Proton
    /// once if the store lacks it, when the person's selection has rested (the core's `contacts::Reads::SETTLE`).
    Card { key: String },
    /// A conversation or a message read ([`ReadingRow`]), by the key of its row in a mailbox
    /// ([`MessageLine::key`]): its messages as the store has them, followed as it changes, those of the place it is
    /// read in unless `whole` (Show Messages). Opening it asks Proton for the thread where the store lacks it, as
    /// GNOME's pane does; the bodies are asked for one by one ([`crate::messages::ReadingRequest::Body`]).
    Conversation { key: String, whole: bool },
    /// The Calendar window's sidebar ([`crate::calendar::CalendarRow`]): each open account's calendars with their
    /// checks, from the list the core keeps (asked of Proton as GNOME's window asks it, once in a few minutes).
    CalendarSidebar,
    /// A period of the Calendar window laid out ([`crate::calendar::PeriodRow`]): `view` holding `date` (`YYYY-MM-DD`),
    /// the sidebar's mini month at `mini`'s month, an hour of the time grid `hour` points tall as the app draws
    /// it (so its shortest tile counts as tall as it is drawn, `cera_core::calendar_zoom::least_minutes`), and the room
    /// Month's weeks have for bars and dot rows, in the app's points (`month`), and the height of a line of a tile's
    /// title and of its time (`font`), for the lines each tile holds. Its events are
    /// read as GNOME's window reads them (the store, and Proton for what the store lacks of the days shown), once for
    /// every app with the same days open, again a moment after the store rings.
    CalendarPeriod {
        view: crate::calendar::CalendarView,
        date: String,
        mini: String,
        hour: u32,
        month: crate::calendar::MonthRoom,
        #[serde(default)]
        font: crate::calendar::TileFont,
        /// Week's first day shown, where the Mac's Week was scrolled sideways to start on any day (`YYYY-MM-DD`); none
        /// for the week from the week start holding `date`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        first: Option<String>,
        /// The days laid out before and after Week's seven as well, so a sideways scroll has them drawn as it goes.
        #[serde(default)]
        lead: u32,
    },
    /// Search Events' finds for the line `find` ([`crate::calendar::PeriodRow`]: notes, sections, days and events),
    /// from what the store holds of the shown calendars, as GNOME's search reads it: no request to Proton.
    CalendarSearch { find: String },
    /// Settings' search field (DESIGN.md, "Settings and Preferences", D-0059): the pages and settings the words `find`
    /// find ([`SettingsFound`]), by the one filter GNOME's Preferences uses too (`cera_core::settings_rows::find`), the
    /// best match first. From the catalog and the open accounts' labels alone: no store, no request.
    SettingsSearch { find: String },
    /// Every result of a search, as Mail's list draws a place's ([`MailRow`]): the head ("Search", and under it what
    /// was asked and where), the note on what was searched, and the messages this computer's content index and Proton
    /// found, each once and newest first, each saying where it was found (`cera_core::searching`). `scope` is the
    /// sidebar row searched ([`PlaceRow::key`]), none for every mailbox; a Folder or Label token names its own place.
    /// Opening it asks Proton what GNOME's search list asks (one page per account searched), more as the person scrolls
    /// ([`crate::messages::ToCore::More`]).
    MailSearch {
        query: SearchQuery,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope: Option<String>,
    },
    /// A Proton Meet meeting ([`crate::meeting::MeetingRow`]), by the key [`crate::meeting::MeetingAnswer::Opened`]
    /// gave: its head, its lobby or waiting room, the people in it and asking to come in, and its chat, as the core
    /// keeps them. Opening it asks Proton nothing; joining is the person's act ([`crate::meeting::MeetingRequest`]).
    Meeting { meeting: String },
    /// What the app's frame says outside its windows' content ([`FrameRow`]): whether "Updating…" shows, the Dock's
    /// badge and the Dock's date. From the core's own reading of the store and of what it is asking: no request.
    Frame,
}

/// A search as the core keeps it (`cera_core::finding::Query`): its words and its tokens. The app never makes one: it
/// echoes the one the core gave ([`crate::messages::Suggestions::query`], [`crate::messages::SearchListing::query`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SearchQuery {
    pub words: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tokens: Vec<SearchToken>,
}

/// A token of a search (`cera_core::finding::Token`), as the core gave it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "token", rename_all = "kebab-case")]
pub enum SearchToken {
    From { name: String, address: String },
    To { name: String, address: String },
    Subject { words: String },
    Folder { name: String },
    Label { name: String },
    Attachments,
    /// A period by its id: `today`, `this-week`, `last-month`, a year's number.
    Date { period: String },
    Account { user_id: String, name: String },
}

/// Which name the contacts list sorts by (the View menu's Sort by First Name and Sort by Surname).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ListOrder {
    #[default]
    FirstName,
    Surname,
}

/// How the contacts list writes a name (the View menu's First Last and Last, First).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NameStyle {
    #[default]
    FirstLast,
    LastFirst,
}

/// A contact's form as the person types it: every field as text (`cera_core::contacts::form` fills it from a card and
/// reads it back, ROADMAP.md, "What GNOME's windows still decide": the form read back).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactForm {
    /// The name shown; empty while the parts make it.
    pub name: String,
    pub prefix: String,
    pub first: String,
    pub middle: String,
    pub last: String,
    pub suffix: String,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    pub addresses: Vec<AddressForm>,
    /// "1815-12-10", "12-10" with no year, "10 December 1815", or words.
    pub birthday: String,
    pub title: String,
    pub role: String,
    pub organization: String,
    pub department: String,
    /// The organisations after the first.
    pub more_organizations: Vec<OrganizationForm>,
    pub notes: String,
    pub nicknames: Vec<String>,
    pub websites: Vec<String>,
    pub anniversary: String,
    pub gender: String,
    pub languages: Vec<String>,
    pub time_zones: Vec<String>,
    /// The picture as a `data:` URI (a JPEG of at most 180 pixels), or the address a card names on the web; none for none.
    pub picture: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressForm {
    pub street: String,
    pub postal_code: String,
    pub city: String,
    pub region: String,
    pub country: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrganizationForm {
    pub name: String,
    pub department: String,
}

/// A row with a stable key, by which its changes are said.
pub trait Keyed {
    fn key(&self) -> &str;
}

/// What changed in a view's rows since the rows last sent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes<R> {
    /// The keys of rows that went.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    /// Rows that came or changed, whole.
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub set: Vec<R>,
    /// Every key in its order now, where a row came, went or moved; none where only rows' contents changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
}

/// The changes from `before` to `after`; none when nothing changed.
pub fn changes<R: Keyed + PartialEq + Clone>(before: &[R], after: &[R]) -> Option<Changes<R>> {
    use std::collections::HashMap;
    let was: HashMap<&str, &R> = before.iter().map(|row| (row.key(), row)).collect();
    let now: std::collections::HashSet<&str> = after.iter().map(Keyed::key).collect();
    let removed: Vec<String> = before.iter().map(Keyed::key).filter(|key| !now.contains(key)).map(str::to_owned).collect();
    let set: Vec<R> = after.iter().filter(|row| was.get(row.key()).is_none_or(|old| *old != *row)).cloned().collect();
    let same_order = before.len() == after.len() && before.iter().zip(after).all(|(old, new)| old.key() == new.key());
    let order = (!same_order).then(|| after.iter().map(|row| row.key().to_owned()).collect());
    (!removed.is_empty() || !set.is_empty() || order.is_some()).then_some(Changes { removed, set, order })
}

/// Applies `changes` to `rows`, as an app keeps a view: the rows afterwards are the core's.
pub fn apply<R: Keyed + Clone>(rows: &mut Vec<R>, changes: Changes<R>) {
    rows.retain(|row| !changes.removed.iter().any(|key| key == row.key()));
    let mut new = Vec::new();
    for row in changes.set {
        match rows.iter_mut().find(|old| old.key() == row.key()) {
            Some(old) => *old = row,
            None => new.push(row),
        }
    }
    rows.extend(new);
    if let Some(order) = changes.order {
        let at: std::collections::HashMap<&str, usize> = order.iter().enumerate().map(|(at, key)| (key.as_str(), at)).collect();
        rows.sort_by_key(|row| at.get(row.key()).copied().unwrap_or(usize::MAX));
    }
}

/// A view's rows, whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "rows", rename_all = "kebab-case")]
pub enum Rows {
    Accounts(Vec<AccountRow>),
    Places(Vec<PlaceRow>),
    Pages(Vec<PageRow>),
    Menus(Vec<MenuRow>),
    Settings(Vec<SettingsRow>),
    Preferences(Vec<SettingsRow>),
    ContactsSidebar(Vec<SidebarRow>),
    Contacts(Vec<ContactRow>),
    Card(Vec<CardRow>),
    Mailbox(Vec<MailRow>),
    Conversation(Vec<ReadingRow>),
    CalendarSidebar(Vec<crate::calendar::CalendarRow>),
    CalendarPeriod(Vec<crate::calendar::PeriodRow>),
    CalendarSearch(Vec<crate::calendar::PeriodRow>),
    SettingsSearch(Vec<SettingsFound>),
    Meeting(Vec<crate::meeting::MeetingRow>),
    Frame(Vec<FrameRow>),
}

/// A view's changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "changes", rename_all = "kebab-case")]
pub enum ViewChanges {
    Accounts(Changes<AccountRow>),
    Places(Changes<PlaceRow>),
    Pages(Changes<PageRow>),
    Menus(Changes<MenuRow>),
    Settings(Changes<SettingsRow>),
    Preferences(Changes<SettingsRow>),
    ContactsSidebar(Changes<SidebarRow>),
    Contacts(Changes<ContactRow>),
    Card(Changes<CardRow>),
    Mailbox(Changes<MailRow>),
    Conversation(Changes<ReadingRow>),
    CalendarSidebar(Changes<crate::calendar::CalendarRow>),
    CalendarPeriod(Changes<crate::calendar::PeriodRow>),
    CalendarSearch(Changes<crate::calendar::PeriodRow>),
    SettingsSearch(Changes<SettingsFound>),
    Meeting(Changes<crate::meeting::MeetingRow>),
    Frame(Changes<FrameRow>),
}

impl Rows {
    /// The kind of view the rows are of; a mailbox's without its place.
    pub fn view(&self) -> View {
        match self {
            Self::Mailbox(_) => View::Mailbox { place: String::new() },
            Self::Conversation(_) => View::Conversation { key: String::new(), whole: false },
            Self::Accounts(_) => View::Accounts,
            Self::Places(_) => View::Places,
            Self::Pages(_) => View::Pages,
            Self::Menus(_) => View::Menus,
            Self::Settings(_) => View::Settings,
            Self::Preferences(_) => View::Preferences,
            Self::ContactsSidebar(_) => View::ContactsSidebar,
            // The rows do not say which place, find or card they are of: the app that opened the view knows.
            Self::Contacts(_) => View::Contacts { place: String::new(), find: String::new(), order: ListOrder::FirstName, style: NameStyle::FirstLast },
            Self::Card(_) => View::Card { key: String::new() },
            Self::CalendarSidebar(_) => View::CalendarSidebar,
            Self::CalendarSearch(_) => View::CalendarSearch { find: String::new() },
            Self::SettingsSearch(_) => View::SettingsSearch { find: String::new() },
            Self::Meeting(_) => View::Meeting { meeting: String::new() },
            Self::Frame(_) => View::Frame,
            Self::CalendarPeriod(_) => {
                View::CalendarPeriod {
                    view: crate::calendar::CalendarView::Week,
                    date: String::new(),
                    mini: String::new(),
                    hour: 0,
                    month: crate::calendar::MonthRoom::default(),
                    font: crate::calendar::TileFont::default(),
                    first: None,
                    lead: 0,
                }
            }
        }
    }

    /// The rows after `changes`; a change of another view's rows leaves them as they are.
    pub fn apply(&mut self, changes: ViewChanges) -> bool {
        match (self, changes) {
            (Self::Accounts(rows), ViewChanges::Accounts(changes)) => apply(rows, changes),
            (Self::Places(rows), ViewChanges::Places(changes)) => apply(rows, changes),
            (Self::Pages(rows), ViewChanges::Pages(changes)) => apply(rows, changes),
            (Self::Menus(rows), ViewChanges::Menus(changes)) => apply(rows, changes),
            (Self::Settings(rows), ViewChanges::Settings(changes)) => apply(rows, changes),
            (Self::Preferences(rows), ViewChanges::Preferences(changes)) => apply(rows, changes),
            (Self::ContactsSidebar(rows), ViewChanges::ContactsSidebar(changes)) => apply(rows, changes),
            (Self::Contacts(rows), ViewChanges::Contacts(changes)) => apply(rows, changes),
            (Self::Card(rows), ViewChanges::Card(changes)) => apply(rows, changes),
            (Self::Mailbox(rows), ViewChanges::Mailbox(changes)) => apply(rows, changes),
            (Self::Conversation(rows), ViewChanges::Conversation(changes)) => apply(rows, changes),
            (Self::CalendarSidebar(rows), ViewChanges::CalendarSidebar(changes)) => apply(rows, changes),
            (Self::CalendarPeriod(rows), ViewChanges::CalendarPeriod(changes)) => apply(rows, changes),
            (Self::CalendarSearch(rows), ViewChanges::CalendarSearch(changes)) => apply(rows, changes),
            (Self::SettingsSearch(rows), ViewChanges::SettingsSearch(changes)) => apply(rows, changes),
            (Self::Meeting(rows), ViewChanges::Meeting(changes)) => apply(rows, changes),
            (Self::Frame(rows), ViewChanges::Frame(changes)) => apply(rows, changes),
            _ => return false,
        }
        true
    }
}

/// One result of Settings' search field (DESIGN.md, "Settings and Preferences"): a page whose title the words find, or
/// a setting, in the order the core ranks them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsFound {
    /// `page:<page>` for a page, else Go To's id of the setting (`set:<setting>`, `set:<setting>:<user id>`).
    pub key: String,
    /// The page it is on (`general`, `mail`…), whose tile the row draws.
    pub page: String,
    pub title: String,
    /// The second line, where it is on the page ("Mail · Reading"; "Accounts · Work · Blocked Senders"); empty for a
    /// page.
    pub place: String,
    /// Where choosing it goes, as Go To's setting rows say it: `page|setting|account` (the setting and the account empty
    /// for a page).
    pub target: String,
}

impl Keyed for SettingsFound {
    fn key(&self) -> &str {
        &self.key
    }
}

/// Settings' search field's words, the same on both platforms but for the window's name.
pub mod settings_search {
    /// The field's placeholder on the Mac, whose window is Settings.
    pub const PLACEHOLDER_MAC: &str = "Search Settings";
    /// The field's placeholder on GNOME, whose window is Preferences.
    pub const PLACEHOLDER_LINUX: &str = "Search Preferences";
    /// The empty state's title where nothing matches.
    pub const NO_RESULTS: &str = "No Results";

    /// The empty state's line where nothing matches the words typed.
    pub fn no_results_words(typed: &str) -> String {
        format!("No setting matches “{}”.", typed.trim())
    }
}

/// An account, as every window that names accounts shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRow {
    /// Proton's user ID: the key every other row names its account by.
    pub key: String,
    /// What the person calls it ("Work"), else its primary address.
    pub label: String,
    pub address: Option<String>,
    /// The tint the person gave it, as `#rrggbb`, for the mark that stands for it.
    pub tint: Option<String>,
    pub standing: Standing,
}

impl Keyed for AccountRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// How an account stands, as its windows say it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Standing {
    /// Open: its mail, calendars and contacts are served. A notice while something is true of it.
    Open { notice: Option<NoticeRow> },
    /// Proton ended its session: it stays listed, for Sign In Again.
    SignedOut {
        /// "Jane Doe Must Sign In Again…".
        words: String,
    },
}

/// A window-level notice of an account (`cera_core::states::Notice`), worded for the app it is sent to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticeRow {
    /// What it is, for its icon: `offline`, `stopped`, `proton-waiting`, `unavailable`, `version-refused`,
    /// `auto-reply`.
    pub kind: String,
    /// The line over the window's content.
    pub words: String,
    /// The account's problem, short, beside its name in the sidebar; none for what is not a problem.
    pub problem: Option<String>,
    /// The button beside the words ("Update"), if one helps.
    pub offer: Option<String>,
    /// The window shows what it has while it stands (offline, stopped).
    pub holds: bool,
    /// How pressing: the smaller the more. A window over several accounts says the most pressing.
    pub rank: u8,
}

/// One row of the sidebar's places, in the order drawn. A tree is told by `parent`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceRow {
    /// `all:inbox` for a place merged across accounts, `all:inbox:<account>` for one account's row under it,
    /// `account:<account>` for an account's section, `place:<account>:<id>` for its folder or label.
    pub key: String,
    /// The row it is under: an account's row under its merged place, a folder under its folder or its section.
    pub parent: Option<String>,
    /// What it is, for its icon: `inbox`, `snoozed`, `scheduled`, `drafts`, `outbox`, `sent`, `starred`, `archive`,
    /// `spam`, `trash`, `all-mail`, `folder`, `label`, or `account` for an account's section.
    pub kind: String,
    /// The row's words: a system place in Cera's words by kind, a folder or label by its name, an account's section
    /// or its row under a merged place by the account's label.
    pub name: String,
    /// The number beside it: its unread messages (Drafts, Scheduled and Outbox all of theirs); an account's section
    /// its folders' unread, shown while it is closed.
    pub count: u64,
    /// The account it is of; none for a place merged across two or more accounts.
    pub account: Option<String>,
    /// The place's ID in that account, for the commands and views that name a place.
    pub id: Option<u64>,
    /// The colour it is drawn in, as `#rrggbb`: a label's dot, a folder's icon where Proton's folder colours show.
    pub colour: Option<String>,
    /// The row whose list this row opens, where it is not its own: a pinned row's (`favorite:<key>`) is its place's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opens: Option<String>,
    /// What is said after the name, drawn apart so a narrow row cuts the name and never this (the Next event row's
    /// ", 14:00").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What a screen reader says of the row where it is not the name and the count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoken: Option<String>,
    /// The row's tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip: Option<String>,
    /// The number of the key that goes to the row, 1 to 9 (a pinned row on ⌘1 to ⌘9, `cera_core::favorites`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorite: Option<u8>,
    /// On the More row: whether the places the person hid show now (it then reads Less); choosing it sends the opposite
    /// (`PlaceAct::More`). None on every other row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<bool>,
    /// Where the row goes where it opens another app's window instead of a list (the Next event row: the event in Cera
    /// Calendar).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<crate::messages::Route>,
}

impl Keyed for PlaceRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// A window-level page, by its key: `sign-in` (the sign-in window's first page, also a window's content while no
/// account is kept), `signed-out` (the notice naming the accounts Proton signed out, while there are some), `notice`
/// (the window's one notice, the most pressing of the accounts', its kind for its symbol, while there is one).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRow {
    pub key: String,
    pub page: Page,
}

impl Keyed for PageRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// One thing the app's frame says, by its key (`updating`, `badge`, `date`): `on` where it shows, `text` what it says.
/// Every word and number is the core's: the app puts `badge` on its Dock tile and draws `date` in it, and shows
/// "Updating…" while `updating` is on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameRow {
    pub key: String,
    /// Whether it shows: the indicator is on; a badge or a date has something to say.
    pub on: bool,
    /// The badge's count as a label ("12"), or the date's day of the month ("31"); empty where `on` is false.
    pub text: String,
    /// The date's weekday in short form, the badge's spoken form ("12 unread messages"); empty where none.
    pub words: String,
}

impl Keyed for FrameRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// One menu of the app's menu bar, in order, or its Dock menu (`dock`): `app` (the app's own menu, its name the
/// system's), `file`, `edit`, `view`, `mailbox`, `message`, `event`, `card`, `window`, `help`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuRow {
    pub key: String,
    /// The menu's title ("Mailbox"); the app's own menu's is the app's name, which the system draws.
    pub title: String,
    pub items: Vec<MenuItem>,
}

impl Keyed for MenuRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// One item of a menu: one of the core's commands by its name, an act of the app's own by its name, or a separator.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuItem {
    /// Its title, as the Mac's menus write it; empty for a separator.
    pub title: String,
    /// Its key, as the Mac's menus draw it (`⇧⌘R`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The core's command it sends, by its name in the tables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The act the app does itself, by its name: `add-account`, `about`, `quit-cera`, `show-mail`, `show-calendar`,
    /// `show-contacts`, `sign-in-again`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub act: Option<String>,
    /// The account it is for (Sign In Again…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// It can be done from this build's apps; dimmed until its window comes, never hidden.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub served: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub separator: bool,
    /// What the app asks before it sends the command, where it cannot be taken back (Delete Forever…): the core's
    /// words for the rows it is on, drawn as the system's alert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<crate::messages::Question>,
}

/// One row of the Settings window, in the order drawn: a page's head (`head`), then its settings and, on the Accounts
/// page, each account's. The window groups them by `page` and `group`; every word is the core's
/// (`cera_core::settings_page`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsRow {
    /// `page:<page>` for a page's head, `set:<setting>` for a setting, `account:<account>:<setting>` for what the
    /// Accounts page holds of one account.
    pub key: String,
    /// The page's name (`general`, `accounts`, `appearance`, `notifications`, `mail`, `calendar`, `contacts`,
    /// `privacy`, `agents`), which Go To's setting rows open the window at.
    pub page: String,
    /// A page's head says the page's title; a setting its group's.
    pub head: bool,
    /// The group on its page, as the window titles it; on the Accounts page the group on an account's own page (empty
    /// for its first, untitled), the account being the one in the key. A page's head: the run of pages it is in, by the
    /// run's first page (`accounts`, `appearance`, `mail`, `privacy`, `shortcuts`), which the sidebar spaces apart.
    pub group: String,
    pub title: String,
    /// The name a [`Change`](crate::messages::Change) of this row is made by; empty where nothing is changed (a page's
    /// head, a note, a button that does an act of the window's own).
    pub setting: String,
    /// The line under the row, saying what it changes.
    pub meaning: String,
    /// "Your setting in Proton, the same on every device", where the setting is Proton's.
    pub proton: Option<String>,
    /// A mark drawn beside the title ("Beta"), for what is offered before it is finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    /// One control, or one for each account where the setting is Proton's and there are two or more.
    pub slots: Vec<Slot>,
}

impl Keyed for SettingsRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// One control of a setting, and the account it is for where the setting is each account's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    pub account: Option<String>,
    /// The account's label, said beside the control where a setting has one for each.
    pub label: Option<String>,
    pub control: Control,
}

/// What a setting is drawn as, and its value now. The window sends a [`Change`] named by the row's setting, the
/// slot's account and a [`Value`] of the control's kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "control", rename_all = "kebab-case")]
pub enum Control {
    Switch { on: bool, words: Option<String> },
    Choice { options: Vec<Choice>, selected: String },
    /// A number in whole steps, with its unit after it ("hours", "%").
    Stepper { value: i64, min: i64, max: i64, step: i64, unit: String },
    /// A name typed, `placeholder` shown while it is empty.
    Text { value: String, placeholder: String },
    /// A button: a [`Value::Press`] of the row's setting, or the act the window does itself (`act`, by its name:
    /// `open-url` with `url`, `copy-command`, `add-account`, `sign-in-again`, `open-login-items`), asking first where
    /// the core says to.
    Button { title: String, act: Option<String>, url: Option<String>, words: Option<String>, destructive: bool, asks: Option<crate::messages::Question> },
    /// Words alone, where the setting cannot be changed now.
    Note { words: String },
    /// A key the person records, written as the Mac writes a key (`⌃⌥Space`, `cera_core::hotkey`), none (empty) until
    /// they do: Go To from Anywhere. `words` is what the row shows ("Not Set" or the key). The window records the key
    /// pressed and sends it as a [`Value::Text`]; an empty text takes the key away. The core refuses a key it may not
    /// be, in its words.
    Hotkey { key: String, words: String },
    /// A choice among pictures, each drawn as the app has it: the App Icon's grounds. `selected` is a [`ChoicePicture`]'s key.
    Pictures { options: Vec<ChoicePicture>, selected: String },
    /// Several lines of text, as typed (a filter's Sieve script, an auto-reply's message, a signature): `mono` in a
    /// monospaced face; `placeholder` shown while it is empty. A [`Value::Text`] of the whole text.
    Area { value: String, placeholder: String, mono: bool },
    /// A day, `value` as `YYYY-MM-DD`: a [`Value::Text`] of the day chosen.
    Date { value: String },
    /// A button that opens a menu of acts (a filter's Edit, Move Up, Delete…): each item presses the setting `setting`
    /// of the item (a [`Value::Press`] of it), asking first where it has a question.
    Menu { title: String, items: Vec<MenuAct> },
    /// A time zone, chosen in Go To's zone picker (`cera_core::zone_picker`): `zone` as Proton keeps it (the picker's
    /// `current`), `words` what the row shows for it ("New York (UTC-05:00)"), `change` the button's words. The picker's
    /// purpose is `setting:` followed by the row's setting and, where it has one, `|` and the slot's account; what it
    /// picks comes back as a `Value::Choice` of the zone.
    Zone { zone: String, words: String, change: String },
    /// The accounts drawn as boxes, the main one first, an arrow and each follower (Sync, Between Your Accounts): a
    /// picture to look at, nothing to change. `arrow` is its words, drawn whether or not the arrow itself is
    /// (`arrow_shown`: only while a copy is on).
    Drawing { main: AccountBox, followers: Vec<AccountBox>, arrow: String, arrow_shown: bool },
}

/// One account drawn as a box in a [`Control::Drawing`]: its name, a small tag beside it ("copies" on a follower the
/// copies are on) and a line under it ("main · 400 contacts").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountBox {
    pub name: String,
    pub tag: Option<String>,
    pub detail: String,
}

/// One picture of a [`Control::Pictures`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoicePicture {
    pub key: String,
    pub title: String,
    /// The release build's picture, by the name the app's assets give it.
    pub image: String,
    /// The Dev build's picture (its own dot), by the name the app's assets give it.
    pub dev_image: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub key: String,
    pub title: String,
}

/// One item of a [`Control::Menu`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuAct {
    pub title: String,
    /// The setting a press of this item changes.
    pub setting: String,
    /// What the window does itself instead of a press (`open:<what>:<id>`, another form).
    pub act: Option<String>,
    pub enabled: bool,
    pub destructive: bool,
    pub asks: Option<crate::messages::Question>,
    /// A line after this one, between the groups of a menu.
    pub separator: bool,
}

/// One line of the Contacts window's sidebar, in the order drawn (`cera_core::contacts::sidebar`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidebarRow {
    /// `all` for All Contacts, `group:<account>/<id>` for a group and `only:<account>` for what is only in a follower
    /// (the `place` a [`View::Contacts`] is opened with), `heading:<n>`, `account:<account>`, `note:<n>`,
    /// `new-group:<account>` and `copies:<n>` for the rest.
    pub key: String,
    /// `all`, `heading`, `account` (an account's heading when there are two or more: contacts dropped on it are
    /// copied there), `note`, `group`, `new-group`, `only-in` (a follower's own contacts while copies are on: "Only in
    /// Work (3)") or `copies` (the dim line at the foot while copies are on, "Copied to Work", which opens Settings at
    /// Copy Contacts To).
    pub kind: String,
    /// The line's words: "All Contacts", "Groups", "Work: Groups", a group's name, "New Group…", or a note's.
    pub name: String,
    /// How many addresses are in a group.
    pub count: Option<u64>,
    /// The account a heading, group or New Group… is of.
    pub account: Option<String>,
    /// A group's colour as `#rrggbb`.
    pub colour: Option<String>,
    /// The row's context menu: the window's commands by name in order, an empty name between two groups
    /// (`cera_core::contacts::window::group_menu`); their titles are [`crate::messages::ContactsWords::commands`]'. None
    /// for a row with no menu.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<String>,
    /// Where activating the row opens Settings, as `page|setting|account` (`cera_core::settings_page::go_to_target`):
    /// the `copies` line's, at Copy Contacts To.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<String>,
    /// On the `all` row: whether the sidebar shows when the window opens, until the person shows or hides it
    /// (`cera_core::contacts::sidebar::starts_open`: collapsed with one account or bound ones).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_at_first: Option<bool>,
}

impl Keyed for SidebarRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// One row of the contacts list, in order, under its letter heading (`cera_core::contacts`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactRow {
    /// `<account>/<id>`: the key a [`View::Card`] is opened with, and a command names the contact by.
    pub key: String,
    /// `contact`; `note` where the list has none to show (`title` then holds the words, "No Contacts"); `duplicates`
    /// first in All Contacts when there are sets of duplicates (`title` holds the banner's words); or `only-in` first
    /// in "Only in Work" (`title` holds the notice's words, over Bring In and Delete…, which act on the contacts
    /// selected: [`crate::messages::ContactsRequest::OnlyIn`]).
    pub kind: String,
    pub account: String,
    pub id: u64,
    /// The letter heading it is under ("A", "Æ", "#").
    pub heading: String,
    /// What the list calls it, in the name style Settings gives; "No Name" for a card with neither.
    pub title: String,
    /// The contact's first address where the title is a name.
    pub detail: Option<String>,
    /// The account's label, with two accounts or more.
    pub whose: Option<String>,
    /// What a screen reader says for it.
    pub spoken: String,
    /// The initials the avatar shows where the contact has no picture (the core's rule, as the card's head).
    pub initials: Option<String>,
    /// The row's context menu with this contact alone chosen: the window's commands by name in order, an empty name
    /// between two groups (`cera_core::contacts::window::row_menu`); with several chosen,
    /// [`crate::messages::ContactsRequest::Menu`] gives it. Their titles are
    /// [`crate::messages::ContactsWords::commands`]'.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<String>,
}

impl Keyed for ContactRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// One row of a contact's card, in the order drawn (`cera_core::contacts::page`): the words are the core's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardRow {
    /// `notice`, `head`, `actions`, `line:<section>:<n>`, `groups`, `notes`, `signed`, `gone`.
    pub key: String,
    /// The same, its kind: `notice`, `head`, `action`, `line`, `group`, `add-group`, `group-note`, `notes`, `signed`,
    /// `gone`; the Encryption section's `encryption`, `key`, `switch`, `scheme` and `import-key`; the lists' `recent-mail`,
    /// `upcoming-event`, `list-empty` (the words a list says when it has none) and `list-act` (Show All Mail).
    pub kind: String,
    /// The section's heading ("Email", "Work", "Groups"), for a line, a group and what follows it.
    pub section: String,
    /// A line's kind of thing ("Job Title"), an action's title, a group's name.
    pub label: String,
    /// A line's value, the name on the head, a notice's words.
    pub value: String,
    /// The head's job title and organisation; a line's `link` is its web address to open.
    pub detail: Option<String>,
    /// What a line can do beyond copying: `new-message` (an address), `open-link` (a website, `link` its address),
    /// `show-mail`, `new-event-with`, `copy-address`, `try-again`, `leave-group`, `join-group`.
    pub acts: Vec<String>,
    /// What each of `acts` is called where it is a button of a line (its tooltip, what VoiceOver says), in `acts`'
    /// order: "Copy Address" on an address's line, "Copy" on another's, "New Message", "Open Website", "Remove from
    /// Group".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub helps: Vec<String>,
    pub link: Option<String>,
    /// The id a group's act names (a group's Proton ID).
    pub group: Option<String>,
    /// The head's initials for a card with no picture, and the account's label for the head.
    pub initials: Option<String>,
    pub whose: Option<String>,
    /// The head's picture, base64 of its bytes (a JPEG of at most 180 pixels as Proton keeps it), the logo's on its line.
    pub picture: Option<String>,
    /// The act is offered but dimmed (a free plan's Add to Group), `detail` saying why.
    pub dimmed: bool,
    /// An Encryption row's address (what `Encryption`'s requests name), and a switch's state: on, or the address's
    /// messages are end-to-end encrypted for the `encryption` row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// A Recent Mail or Upcoming Events line's place to open (`Route::Message`, `Route::Event`): the app carries it to
    /// the window that shows it (`cera_core::person_lists`). On a `recent-mail` or `upcoming-event` row; `on` says
    /// whether the mail is unread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<crate::messages::Route>,
}

impl Keyed for CardRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// One row of the Mail list, in its order: the list's head (its title, the window's), a note over the rows, the line
/// a list held says, the empty page or the spinner, and the messages or conversations. Every word is the core's
/// (`cera_core::mail_window`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "row", rename_all = "kebab-case")]
#[allow(clippy::large_enum_variant, reason = "the apps' bindings mirror the enum as it is; nearly every row is a message")]
pub enum MailRow {
    Message(MessageLine),
    Note(NoteLine),
}

impl Keyed for MailRow {
    fn key(&self) -> &str {
        match self {
            Self::Message(line) => &line.key,
            Self::Note(line) => &line.key,
        }
    }
}

/// A message, or a conversation (Proton's conversation mode), as its row shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageLine {
    /// `<account>/<place>/c<id>` for a conversation, `<account>/<place>/m<id>` for a message: what a command names it
    /// by ([`crate::messages::Command::rows`]).
    pub key: String,
    /// Proton's user ID.
    pub account: String,
    /// The store's ID of the message or conversation, and the place it is listed in.
    pub id: u64,
    pub conversation: bool,
    pub place: u64,
    /// Who it is from (in Sent and Drafts, to), as `cera_core::mail_window::row_words` names them.
    pub person: String,
    /// The first person alone, for the picture's initials; empty where the row names no one.
    pub first: String,
    /// The picture's initials (`cera_core::initials`); empty where the row names no one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub initials: String,
    /// The address beside the name, for the pointer, where a name shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub subject: String,
    /// Its time as the list words it: "09:05", "Yesterday", "Saturday", "3 Mar", "3 Mar 2025".
    pub time: String,
    /// The messages in a conversation, where more than one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    pub unread: bool,
    pub starred: bool,
    pub attachments: bool,
    /// Its labels' chips: the first two, then "+N".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chips: Vec<Chip>,
    /// The account's label, where the list mixes accounts, and its tint as `#rrggbb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<String>,
    /// The buttons the pointer's hover shows at its trailing edge, in order (`cera_core::hover`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hover: Vec<RowAct>,
    /// What a trackpad's swipe does: to the right (leading), to the left (trailing), as Settings, Reading says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leading: Option<RowAct>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trailing: Option<RowAct>,
    /// What a screen reader says for it.
    pub spoken: String,
    /// Where a search's row was found, said in its tooltip, never as a mark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<String>,
    /// One line of the message's text under the subject, at Relaxed, where the store holds its body (a conversation's
    /// newest message's): none where it does not, and filled in when the body arrives (`cera_core::previews`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// A label's chip: its name, and its colour as `#rrggbb` (the count of the rest has none).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chip {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
}

/// An act on one row (a hover button, a swipe): its title now, and the core's command it does on that row alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowAct {
    pub title: String,
    pub command: String,
}

/// What a list says beside its rows, by its key and kind: `head` (the list's title, the window's, and under it whose
/// it is and its filter), `note` (still loading an account, sorted from part of the place, what a search searched),
/// `held` (offline, or Proton stopped by Cera's guard: what this computer has is shown), `empty` (nothing here, with
/// why), `loading` (nothing from the store yet, a moment after it was opened), `failed` (the mailbox could not open).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteLine {
    pub key: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// The head's filter and sort menu, in order (`cera_core::list_views::menu`); none on another note.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<ShapeChoice>,
    /// The head's list is filtered or not in its default order: the menu's button is drawn as active.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shaped: bool,
    /// The head's measures of a row at the person's List Density (`cera_core::preferences::Density`), in points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<ListMetrics>,
    /// What the empty page offers instead: "Search All Mailboxes" where a narrow search found nothing (its act
    /// `search-all-mailboxes`, the window's own: the same search over every mailbox).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<crate::messages::Offer>,
}

/// How big a Mail list's rows are at the density chosen: the same numbers on both platforms (DESIGN.md, "The list").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListMetrics {
    /// A row of two lines, and one with a line of label chips under them (the same where the chips are inline).
    pub row: i32,
    pub row_with_chips: i32,
    pub picture: i32,
    pub padding: i32,
    pub gap: i32,
    pub inset: i32,
    /// Each line of text.
    pub line: i32,
    /// The verified mark on the picture's corner, which grows with the picture.
    pub mark: i32,
    /// The preview line under the subject, whose place the row holds: a line high at Relaxed, else none.
    #[serde(default)]
    pub preview: i32,
}

/// One line of a list's filter and sort menu: a heading, a separator, or a choice with its command, and `to` where the
/// command takes an account (`filter-account`; empty for all accounts), checked while it is on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShapeChoice {
    /// The words drawn; for a heading, its words; empty for a separator.
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub checked: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub heading: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub separator: bool,
}

/// One row of a conversation read, in the order drawn (`cera_core::remote::conversation`; DESIGN.md, "The
/// conversation"): its head (the subject, the window's title), a note (`loading` a moment after it opened, `failed`
/// with why and Try Again, `gone` deleted elsewhere with the way out, `left-out` with Show or Hide Messages), the row
/// that opens the folded unread messages (`more`), and each message (`message`). Every word is the core's
/// (`cera_core::reading`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingRow {
    /// `head`, `note`, `left-out`, `more`, or the message's own key.
    pub key: String,
    /// `head`, `loading`, `failed`, `gone`, `left-out`, `more`, `message`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// Its buttons: Try Again (`act` `try-again`), the way out (`back`, `close`), Show or Hide Messages (`whole`,
    /// `in-place`), the folded unread opened (`unfold`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<crate::messages::Offer>,
    /// What a screen reader says beside the words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoken: Option<String>,
    /// The messages the `more` row opens, by their keys.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unfolds: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<MessageCard>,
    /// On the head: the person's message text size in percent, which bodies are drawn at (`zoom-in`, `zoom-out` and
    /// `zoom-reset` change it, in every window at once), and the steps' words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<i32>,
    /// On the head: the message backgrounds' switcher is offered (the dark style only, which the window knows).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backgrounds: Option<Backgrounds>,
}

/// The switcher of a message's background (`cera_core::bodies::Background`): its tooltip and the three choices in the
/// order they are offered, each by the key the wire carries and the title it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backgrounds {
    pub tooltip: String,
    pub choices: Vec<BackgroundChoice>,
}

/// One of the three: `standard`, `light` or `dark`, and its title.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundChoice {
    pub key: String,
    pub title: String,
}

impl Keyed for ReadingRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// A message of a conversation read, as its card shows it: its head, and what it opens with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageCard {
    /// `<account>/<place>/m<id>`, as a mailbox's row key: the rows a command on this message alone names.
    pub key: String,
    pub account: String,
    pub id: u64,
    /// The sender by a card's name where their address is on one, else by the name the message gives, else the address.
    pub sender: String,
    /// The sender's initials, for their picture.
    pub initials: String,
    /// The address beside a name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// "to Anna Berg, Bob and 4 more"; empty for none.
    pub recipients: String,
    /// Every person it names, the sender first, each by name and address, for the person inspector.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<Person>,
    pub subject: String,
    /// When, as the head words it: "14:05", "3 Dec, 14:05".
    pub time: String,
    /// What a screen reader hears on the head.
    pub spoken: String,
    pub unread: bool,
    pub starred: bool,
    pub draft: bool,
    /// It opens with the conversation (the newest and the newest unread): its body is asked for at once.
    pub opens: bool,
    /// The newest of the conversation, whichever end it is drawn at.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub newest: bool,
    /// It is one of the folded unread that the `more` row opens.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folded_unread: bool,
    /// The account's label where several show, and its tint as `#rrggbb` (a bar at the head's leading edge).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<String>,
    /// Its own Reply, Reply All and Forward (none on a draft), each opening a composer on it; Reply All with why not
    /// where no one else is on it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<MenuItem>,
    /// Reply All's tooltip where it is dimmed for having no one else to reply to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_all_off: Option<String>,
    /// Its "…" menu: its own actions on it alone, then its tools, in the one order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<MenuItem>,
    /// The button under a body that failed where trying again may help.
    pub try_again: String,
    /// Why it is not dragged out (it expires: a copy would outlive it); none where it may be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_in: Option<String>,
}

/// A person a message names: by the name shown, and their address.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub name: String,
    pub address: String,
    /// `from` for the sender, `to` for each recipient.
    pub role: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Row(&'static str, u32);

    impl Keyed for Row {
        fn key(&self) -> &str {
            self.0
        }
    }

    fn after(before: &[Row], now: &[Row]) -> Vec<Row> {
        let mut rows = before.to_vec();
        if let Some(changes) = changes(before, now) {
            apply(&mut rows, changes);
        }
        rows
    }

    #[test]
    fn changes_applied_give_the_rows_now() {
        let before = [Row("a", 1), Row("b", 2), Row("c", 3)];
        for now in [
            vec![Row("a", 1), Row("b", 5), Row("c", 3)],
            vec![Row("c", 3), Row("a", 1)],
            vec![Row("d", 4), Row("a", 1), Row("b", 2), Row("c", 3)],
            vec![],
            vec![Row("b", 2), Row("a", 9), Row("e", 0)],
        ] {
            assert_eq!(after(&before, &now), now);
        }
    }

    #[test]
    fn a_count_changed_sends_its_row_alone_and_no_order() {
        let before = [Row("a", 1), Row("b", 2)];
        let found = changes(&before, &[Row("a", 1), Row("b", 3)]).expect("a change");
        assert_eq!(found, Changes { removed: vec![], set: vec![Row("b", 3)], order: None });
        assert!(changes(&before, &before).is_none(), "nothing changed: nothing sent");
    }

    #[test]
    fn a_view_reads_as_its_kind_and_rows() {
        let rows = Rows::Accounts(vec![AccountRow {
            key: "u1".into(),
            label: "Work".into(),
            address: Some("jane@example.com".into()),
            tint: None,
            standing: Standing::Open { notice: None },
        }]);
        let json = serde_json::to_value(&rows).expect("JSON");
        assert_eq!(json["kind"], "accounts");
        assert_eq!(json["rows"][0]["standing"]["state"], "open");
        assert_eq!(serde_json::from_value::<Rows>(json).expect("read"), rows);
        assert_eq!(serde_json::to_value(View::Places).expect("JSON"), serde_json::json!({ "kind": "places" }));
        assert_eq!(
            serde_json::to_value(View::Mailbox { place: "all:inbox".into() }).expect("JSON"),
            serde_json::json!({ "kind": "mailbox", "place": "all:inbox" })
        );
    }

    #[test]
    fn a_mailboxs_rows_are_keyed_messages_and_notes() {
        let rows = Rows::Mailbox(vec![
            MailRow::Note(NoteLine { key: "head".into(), kind: "head".into(), title: Some("Inbox".into()), words: None, ..NoteLine::default() }),
            MailRow::Message(MessageLine { key: "u1/1/c9".into(), account: "u1".into(), id: 9, conversation: true, ..MessageLine::default() }),
        ]);
        let json = serde_json::to_value(&rows).expect("JSON");
        assert_eq!(json["rows"][0]["row"], "note");
        assert_eq!(json["rows"][1]["row"], "message");
        assert_eq!(serde_json::from_value::<Rows>(json).expect("read"), rows);
        let Rows::Mailbox(rows) = rows else { unreachable!() };
        assert_eq!(rows.iter().map(Keyed::key).collect::<Vec<_>>(), ["head", "u1/1/c9"]);
    }
}

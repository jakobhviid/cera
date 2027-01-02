//! The Settings window's pages as the core says them (DESIGN.md, "Settings and Preferences"; docs/design/mac.md, 3.6):
//! which pages show on a platform, their order, each setting's control, its choices and its value now, and what a
//! change of one does. Every title, line and choice is `settings_rows`' catalog or `preferences`' own words, so the
//! Mac's tabs are GNOME's pages by name and an app decides nothing: it draws a [`SettingsRow`] and sends a
//! [`Change`] back.
//!
//! Cera's own settings are kept in `settings.json` ([`Preferences`]); Proton's are each account's own at Proton and are
//! written there ([`proton_setting`], `OpenAccount::set_proton`), marked in their line. The Accounts page holds
//! each account's name and tint (this computer's), Proton's pages for its password and recovery, and Sign Out.
//!
//! Nothing here asks Proton: the rows are made from what the caller read ([`Accounts`]).

use cera_wire::messages::{Question, Value};
use cera_wire::views::{Choice, Control, ChoicePicture, SettingsRow, Slot};
use crate::app_icon::{AppIcon, Ground, Wax};
use serde::Serialize;

use crate::account_names::Tint;
use crate::account_pages::AccountPage;
use crate::commands::Platform;
use crate::preferences::{self as pref, Preferences, ZOOM_STEPS};
use crate::settings::{ProtonSetting, ProtonSettings, UNDO_SEND_CHOICES};
use crate::settings_rows::{COPY_CONTACTS_TO, Owner, Page, ROWS, SERVE_TO_OTHER_APPS, SettingId, SettingRow};

/// What a Proton setting's line says, where the setting is Proton's and not Cera's.
pub const PROTON_NOTE: &str = "Your setting in Proton, the same on every device";

/// Said in place of a Proton setting the account's settings have not given yet.
pub const NOT_READ: &str = "Not read from Proton yet";

/// An account's Mail Rules on its page (`rules`), each opening a form of its own: the form (`View::Rules`' `what`), the
/// setting Go To finds it by, its title and what it says under it (GNOME's Preferences, Accounts, Mail Rules).
pub const MAIL_RULES: [(&str, &str, &str, &str); 5] = [
    ("auto-reply", "auto-reply", "Auto-Reply", "Answers mail while you are away"),
    ("filters", "filters", "Filters", "Sort mail as it arrives"),
    ("folders", "folders-and-labels", "Folders and Labels", "Where messages are kept, and the tags that find them"),
    ("blocked", "blocked-senders", "Blocked Senders", "Addresses whose mail Proton deletes"),
    ("signatures", "signatures", "Signatures", "Added to the end of a new message from each address"),
];

/// The account-level changes the Accounts page and the offer make, beside the catalog's settings.
pub mod names {
    pub const ACCOUNT_NAME: &str = "account-name";
    pub const ACCOUNT_TINT: &str = "account-tint";
    pub const SIGN_OUT: &str = "sign-out";
    pub const REMOVE_ACCOUNT: &str = "remove-account";
    /// Which accounts an AI agent sees, one switch for each.
    pub const AGENT_SEES: &str = "agent-sees";
    /// The answer to Open at Login's offer: `Choice("accept")` or `Choice("decline")`.
    pub const LOGIN_OFFER: &str = "open-at-login-offer";
    /// A folder or label's switch under an account's New Mail: the setting is this followed by the place's local ID.
    pub const NEW_MAIL_PLACE: &str = "new-mail-place:";
    /// Pause or Resume of an account's content search fill, whichever it is now.
    pub const SEARCH_PAUSE: &str = "search-content-pause";
    /// Move to the main account what was added outside Cera in a follower: this, the follower's user ID, `:`, and the
    /// local IDs of the contacts (comma between), as the page showed them.
    pub const BOND_MOVE: &str = "bond-move:";
    /// Delete what was added outside Cera in a follower: as [`BOND_MOVE`].
    pub const BOND_DELETE: &str = "bond-delete:";
    /// Restore a backup: this and the file's name.
    pub const BOND_RESTORE: &str = "bond-restore:";
    /// Remove a backup: this and the file's name.
    pub const BOND_REMOVE: &str = "bond-remove:";
    /// The form that turns Copy Contacts To on (`View::Rules`' `what`), for the follower the form is opened for.
    pub const COPY_ON: &str = "copy";
    /// The form that turns Copy Contacts To off.
    pub const COPY_OFF: &str = "copy-off";
}

/// An account as the page needs it, read by the caller from what the core serves and the store.
#[derive(Clone, Debug)]
pub struct AccountInput {
    /// Proton's user ID.
    pub key: String,
    /// What the window calls it now.
    pub label: String,
    /// The name the person gave it, empty where it has none.
    pub name: String,
    pub tint: Option<Tint>,
    /// The address the label falls back to, as a placeholder for the name.
    pub address: String,
    /// Proton ended its session: it is listed for Sign In Again, or Remove from This Computer.
    pub signed_out: bool,
    /// Its settings at Proton, as the store has them; none while signed out or not read.
    pub proton: Option<ProtonSettings>,
    /// An AI agent sees it (`mcp::accounts`).
    pub agents_see: bool,
    /// Its New Mail choice and the places it may follow, from its store; none while signed out or not read.
    pub new_mail: Option<NewMailInput>,
    /// The addresses it sends from, from its store; none read while signed out.
    pub addresses: Vec<String>,
    /// Its plan and storage, from its store; none while signed out or not read.
    pub plan: Option<crate::plan::Plan>,
    /// The calendars it may write to, by ID and name, where Default Calendar chooses among them (`OpenAccount::calendars`,
    /// kept a few minutes: one request in that time for the Settings window and the Calendar window alike).
    pub calendars: Vec<(String, String)>,
    /// Its content search as its store says it (no request); none while signed out or not read.
    pub content: Option<crate::content_search::ContentState>,
}

/// An account's New Mail notifications as its store keeps them, and the folders and labels they may follow
/// ([`crate::notify::choosable`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewMailInput {
    pub choices: crate::notify::Choices,
    pub places: Vec<(u64, String)>,
}

/// Open at Login as the platform says it: switched on, its words, and whether turning it on is the person's in System
/// Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginState {
    pub on: bool,
    pub words: String,
    pub approve_in_settings: bool,
}

/// What the pages are made from.
pub struct Inputs<'a> {
    pub platform: Platform,
    pub preferences: &'a Preferences,
    /// The platform's Open at Login; none where it has none to show.
    pub login: Option<LoginState>,
    pub accounts: &'a [AccountInput],
    /// How many AI agents are connected now.
    pub agents_connected: usize,
    /// Whether to include the settings that are Proton's and the pages of the accounts (a window that shows only Cera's
    /// own settings asks for none).
    pub proton: bool,
    /// An hour's words in the person's clock ("08:00", "8:00 AM"), and 24 as "Midnight".
    pub hour: &'a dyn Fn(u8) -> String,
    /// The tool's command an AI agent is given, for the page to copy (none: the page says so).
    pub agent_command: Option<&'a str>,
    /// The Sync page's Copy Contacts To, read from the stores; none before it is read, or with fewer than two accounts.
    pub sync: Option<&'a crate::contacts::bond::page::SyncPage>,
    /// The Sync page's Serve to Other Apps and Contacts from the System, where the process runs them (the Mac's core
    /// process; GNOME's Preferences draws its own).
    pub system: Option<&'a SystemPage>,
    /// What the platform has for Meet links (Cera's Meet window, Proton's Meet app), for Open Meet Links In's choices.
    pub meet: crate::meet::Offered,
}

/// Serve to Other Apps and Contacts from the System as the process that runs them reads them
/// (`remote::system::System::page`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemPage {
    /// Each open account's Serve to Other Apps.
    pub serve: Vec<ServeAccount>,
    /// What the Server row says: the URL while the server listens, else why not.
    pub server_line: String,
    pub url: Option<String>,
    /// The system's address books with each one's account and state, or why none can be read; none where the
    /// platform reads no books.
    pub books: Option<BooksShown>,
    /// The open accounts a book may go into: user ID and label.
    pub accounts: Vec<(String, String)>,
    /// Show Events in the System Calendar; none where the platform has no calendar store (`calendar_rows`).
    pub mirror: Option<MirrorPage>,
    /// The system's calendars with each one's Proton calendar and state, or why none can be read; none where the
    /// platform reads no calendars.
    pub calendars: Option<CalendarsShown>,
    /// The open accounts' calendars a system calendar may sync into.
    pub calendar_targets: Vec<CalendarTarget>,
}

mod calendar_rows;
pub use calendar_rows::{CalendarRow, CalendarTarget, CalendarsShown, Into as CalendarInto, MirrorAccount, MirrorPage, calendar_settings};

/// An account's Serve to Other Apps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServeAccount {
    pub user_id: String,
    pub label: String,
    pub on: bool,
    /// Its username and password, while it is on.
    pub credentials: Option<(String, String)>,
}

/// The system's address books as Settings can show them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BooksShown {
    /// The person has not been asked: Show Address Books… asks.
    Ask,
    /// None can be read, and why.
    Refused(String),
    Read(Vec<BookRow>),
}

/// An address book of the system's: the account it goes into (user ID and label), and its state there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookRow {
    pub book: crate::system_contacts::SystemBook,
    pub into: Option<(String, String)>,
    pub state: crate::system_contacts::State,
    /// It synced into the account it syncs into now at an earlier start.
    pub synced_before: bool,
}

/// The settings a Sync page's row of these parts is changed by: each with its book's ID after it where it is a book's
/// (`system-book:choose:<book>`), a conflict's system ID after a `|`.
pub mod system_settings {
    pub const NEW_PASSWORD: &str = "serve-new-password";
    pub const BOOKS_ASK: &str = "system-book:ask";
    pub const BOOK_CHOOSE: &str = "system-book:choose:";
    pub const BOOK_STOP: &str = "system-book:stop:";
    pub const BOOK_DELETE: &str = "system-book:delete:";
    pub const BOOK_RESOLVE: &str = "system-book:resolve:";
}

/// The pages shown on `platform`, in GNOME's order: those with a setting that is built there.
pub fn pages(platform: Platform) -> Vec<Page> {
    Page::ALL
        .into_iter()
        .filter(|page| {
            *page == Page::Accounts
                || ROWS.iter().any(|row| row.page == *page && row.is_on(platform) && controlled(platform, row.id))
        })
        .collect()
}

/// Whether a setting has a control on `platform`: what is catalogued but built later, or left to the platform's own
/// settings, has none, and no row shows for it. GNOME's window makes its own rows, so every setting is "controlled"
/// there.
fn controlled(platform: Platform, id: SettingId) -> bool {
    use SettingId::*;
    // The blocked senders are a list with Unblock on each (`blocked_rows`), on the accounts' page and not in the catalog's
    // pages.
    platform != Platform::Mac || !matches!(id, BlockedSenders)
}

/// Where the Settings window goes for a Go To row `set:<key>` or `set:<key>:<user id>`: the page, the setting and the
/// account it is for, as `page|setting|account` (the account empty where the setting is not an account's). The window
/// shows that page and brings the row of that setting (and account) into view.
pub fn go_to_target(row_id: &str) -> Option<String> {
    let id = crate::settings_rows::of_row(row_id)?;
    let account = crate::settings_rows::account_of_row(row_id).unwrap_or_default();
    Some(format!("{}|{}|{}", SettingRow::of(id).page.key(), id.key(), account))
}

/// The zone this computer is in, as Proton keeps it; none where it has no name.
pub fn system_zone() -> Option<String> {
    jiff::tz::TimeZone::system().iana_name().map(|name| cera_calendar::zones::proton_zone(name).to_owned())
}

/// A choice's key as the setting is kept, so a change names the value the way the file does.
fn key_of<T: Serialize>(value: T) -> String {
    serde_json::to_value(value).ok().and_then(|value| value.as_str().map(str::to_owned)).unwrap_or_default()
}

fn choice_of<T: Serialize + Copy + PartialEq>(all: &[T], title: fn(T) -> &'static str, current: T) -> Control {
    Control::Choice {
        options: all.iter().map(|value| Choice { key: key_of(*value), title: title(*value).to_owned() }).collect(),
        selected: key_of(current),
    }
}

fn switch(on: bool) -> Control {
    Control::Switch { on, words: None }
}

fn parse<T: serde::de::DeserializeOwned>(key: &str) -> Result<T, String> {
    serde_json::from_value(serde_json::Value::String(key.to_owned())).map_err(|_| format!("Cera has no choice {key}."))
}

fn head(page: Page) -> SettingsRow {
    // The run of pages it is in, by its first page's key: the sidebar leaves a space between runs (GNOME's, the Mac's).
    let run = Page::GROUPS.iter().find(|run| run.contains(&page)).and_then(|run| run.first()).copied().unwrap_or(page);
    SettingsRow {
        key: format!("page:{}", page.key()),
        page: page.key().to_owned(),
        head: true,
        group: run.key().to_owned(),
        title: page.title().to_owned(),
        setting: String::new(),
        meaning: String::new(),
        proton: None,
        mark: None,
        slots: Vec::new(),
    }
}

fn row_of(id: SettingId, slots: Vec<Slot>) -> SettingsRow {
    let row = SettingRow::of(id);
    SettingsRow {
        key: format!("set:{}", id.key()),
        page: row.page.key().to_owned(),
        head: false,
        group: row.group.to_owned(),
        title: row.title.to_owned(),
        setting: id.key().to_owned(),
        meaning: row.meaning.to_owned(),
        proton: (row.owner == Owner::Proton).then(|| PROTON_NOTE.to_owned()),
        mark: row.mark.map(str::to_owned),
        slots,
    }
}

fn alone(control: Control) -> Vec<Slot> {
    vec![Slot { account: None, label: None, control }]
}

/// The hours Day Starts (0 to 23) and Day Ends (1 to 24) choose among.
fn hours(from: u8, to: u8, current: u8, hour: &dyn Fn(u8) -> String) -> Control {
    Control::Choice {
        options: (from..=to).map(|at| Choice { key: at.to_string(), title: hour(at) }).collect(),
        selected: current.to_string(),
    }
}

fn zoom(current: i32) -> Control {
    let mut steps = ZOOM_STEPS.to_vec();
    if !steps.contains(&current) {
        steps.push(current);
        steps.sort_unstable();
    }
    Control::Choice {
        options: steps.iter().map(|step| Choice { key: step.to_string(), title: format!("{step}%") }).collect(),
        selected: current.to_string(),
    }
}

fn seconds_words(seconds: u32) -> String {
    match seconds {
        0 => "Off".to_owned(),
        1 => "1 Second".to_owned(),
        seconds => format!("{seconds} Seconds"),
    }
}

fn week_start_key(day: Option<jiff::civil::Weekday>) -> &'static str {
    use jiff::civil::Weekday;
    match day {
        None => "system",
        Some(Weekday::Monday) => "monday",
        Some(Weekday::Saturday) => "saturday",
        _ => "sunday",
    }
}

fn week_start_of(key: &str) -> Option<jiff::civil::Weekday> {
    use jiff::civil::Weekday;
    match key {
        "monday" => Some(Weekday::Monday),
        "saturday" => Some(Weekday::Saturday),
        "sunday" => Some(Weekday::Sunday),
        _ => None,
    }
}

/// A Proton setting's control for one account's settings; none where the setting is not one of Proton's.
fn proton_control(id: SettingId, now: &ProtonSettings, account: &AccountInput) -> Option<Control> {
    use SettingId::*;
    let missing = |value: Option<bool>| match value {
        Some(on) => switch(on),
        None => Control::Note { words: NOT_READ.to_owned() },
    };
    Some(match id {
        Conversations => switch(now.conversations),
        SenderImages => switch(now.sender_images),
        UndoSend => {
            let mut seconds = UNDO_SEND_CHOICES.to_vec();
            if !seconds.contains(&now.undo_send_seconds) {
                seconds.push(now.undo_send_seconds);
                seconds.sort_unstable();
            }
            Control::Choice {
                options: seconds.iter().map(|seconds| Choice { key: seconds.to_string(), title: seconds_words(*seconds) }).collect(),
                selected: now.undo_send_seconds.to_string(),
            }
        }
        SignExternal => switch(now.sign_external),
        AttachPublicKey => switch(now.attach_public_key),
        NewMessageFormat => Control::Choice {
            options: vec![
                Choice { key: "rich".to_owned(), title: "Rich Text".to_owned() },
                Choice { key: "plain".to_owned(), title: "Plain Text".to_owned() },
            ],
            selected: if now.plain_text { "plain" } else { "rich" }.to_owned(),
        },
        RemoteContent => switch(now.remote_content),
        EmbeddedImages => switch(now.embedded_images),
        BlockTrackers => switch(now.block_trackers),
        UsageDiagnostics => switch(now.usage_diagnostics),
        WeekNumbers => missing(now.week_numbers),
        WeekStart => Control::Choice {
            options: [("system", "System Default"), ("monday", "Monday"), ("saturday", "Saturday"), ("sunday", "Sunday")]
                .into_iter()
                .map(|(key, title)| Choice { key: key.to_owned(), title: title.to_owned() })
                .collect(),
            selected: week_start_key(now.week_start).to_owned(),
        },
        SecondaryZoneShown => missing(now.secondary_zone_shown),
        SecondaryZone => {
            // The zone kept at Proton, else the one this computer is in, as GNOME's row shows it.
            let zone = now.secondary_zone.clone().or_else(system_zone).unwrap_or_else(|| "UTC".to_owned());
            Control::Zone { words: crate::zone_picker::label(&zone, jiff::Timestamp::now()), zone, change: "Change…".to_owned() }
        }
        DefaultCalendar if account.calendars.is_empty() => Control::Note { words: NOT_READ.to_owned() },
        DefaultCalendar => {
            // Among the calendars the person may write to; where the account has chosen none, the one new events go to now.
            let chosen = now.default_calendar.as_deref().filter(|id| account.calendars.iter().any(|(own, _)| own == id));
            let selected = chosen.or_else(|| account.calendars.first().map(|(id, _)| id.as_str())).unwrap_or_default().to_owned();
            Control::Choice { options: account.calendars.iter().map(|(key, title)| Choice { key: key.clone(), title: title.clone() }).collect(), selected }
        }
        InvitationsAutomatically => missing(now.invitations_automatically),
        MeetLinksAutomatically => missing(now.meet_links_automatically),
        _ => return None,
    })
}

/// Cera's own setting's control; none where the setting is Proton's or not Cera's to show here.
fn cera_control(id: SettingId, now: &Preferences, hour: &dyn Fn(u8) -> String) -> Option<Control> {
    use SettingId::*;
    Some(match id {
        KeepRunning => switch(now.run_in_background),
        GoToKey => Control::Hotkey { key: now.go_to_key.clone(), words: crate::hotkey::words(&now.go_to_key) },
        // Off until it is decided, the first time Sparkle reads the feed (`updates::beta_by_default`).
        GetBetaVersions => switch(now.get_beta_versions.unwrap_or(false)),
        AppIconLight | AppIconDark => {
            let dark = id == AppIconDark;
            let look = now.app_icon(Platform::Mac, dark);
            Control::Pictures {
                options: Ground::ALL
                    .iter()
                    .map(|ground| {
                        let each = AppIcon { ground: *ground, ..look };
                        ChoicePicture { key: ground.key().to_owned(), title: ground.title().to_owned(), image: each.mac_image(), dev_image: each.mac_dev_image() }
                    })
                    .collect(),
                selected: look.ground.key().to_owned(),
            }
        }
        SealWax => choice_of(&Wax::ALL, Wax::title, now.seal_wax),
        ShowInMenuBar => switch(now.show_in_top_bar),
        ShowNextEventInMenuBar => switch(now.next_event_in_menu_bar),
        Style => choice_of(&pref::Style::ALL, pref::Style::title, now.style),
        Colours => choice_of(&pref::Colours::ALL, pref::Colours::title, now.colours),
        NewestFirst => switch(now.newest_first),
        MeetEchoCancellation => switch(now.meet_echo_cancellation),
        MeetNoiseSuppression => switch(now.meet_noise_suppression),
        AfterMove => choice_of(&pref::AfterMove::ALL, pref::AfterMove::title, now.after_move),
        MarkRead => choice_of(&pref::MarkRead::ALL, pref::MarkRead::title, now.mark_read),
        MessageBackgrounds => choice_of(&pref::MessageBackgrounds::ALL, pref::MessageBackgrounds::title, now.message_backgrounds),
        MessageZoom => zoom(now.message_zoom),
        ListDensity => choice_of(&pref::Density::ALL, pref::Density::title, now.list_density),
        HoverActions => switch(now.hover_actions),
        DefaultReply => choice_of(&pref::DefaultReply::ALL, pref::DefaultReply::title, now.default_reply),
        ReplyInWindow => switch(now.reply_in_window),
        SignatureInReplies => switch(now.signature_in_replies),
        AskLinks => choice_of(&pref::AskLinks::ALL, pref::AskLinks::title, now.ask_links),
        SenderAvatars => switch(now.sender_avatars),
        WebsiteIcons => switch(now.website_icons),
        SpotlightContacts => switch(now.spotlight_contacts),
        SpotlightEvents => switch(now.spotlight_events),
        SpotlightMessages => switch(now.spotlight_messages),
        ShowDeclined => switch(now.show_declined),
        ShowUpNext => switch(now.show_up_next),
        CalendarsOnEveryDevice => switch(now.calendars_on_every_device),
        DaysPerWeek => Control::Choice {
            options: [5u8, 7].iter().map(|days| Choice { key: days.to_string(), title: format!("{days} Days") }).collect(),
            selected: now.days_per_week.to_string(),
        },
        DayStarts => hours(0, 23, now.day_starts, hour),
        DayEnds => hours(1, 24, now.day_ends, hour),
        AiAgents => switch(now.ai_agents),
        ForgetGoTo => {
            use crate::goto::learned as learned;
            Control::Button {
                title: learned::FORGET_BUTTON.to_owned(),
                act: None,
                url: None,
                words: None,
                destructive: true,
                asks: Some(Question {
                    title: learned::FORGET_TITLE.to_owned(),
                    words: learned::FORGET_WORDS.to_owned(),
                    confirm: learned::FORGET_CONFIRM.to_owned(),
                    cancel: learned::FORGET_CANCEL.to_owned(),
                    destructive: true,
                }),
            }
        }
        RemindersNotify => switch(now.notify_reminders),
        InvitationsNotify => switch(now.notify_invitations),
        _ => return None,
    })
}

/// A Proton setting's row: one control with one account, one for each with two or more, labelled by account.
fn proton_row(id: SettingId, accounts: &[&AccountInput]) -> Option<SettingsRow> {
    let several = accounts.len() > 1;
    let mut slots = Vec::new();
    for account in accounts {
        let control = match &account.proton {
            Some(now) => proton_control(id, now, account)?,
            None => Control::Note { words: NOT_READ.to_owned() },
        };
        slots.push(Slot { account: Some(account.key.clone()), label: several.then(|| account.label.clone()), control });
    }
    (!slots.is_empty()).then(|| row_of(id, slots))
}

/// Copy Contacts To on the Sync page: each account that may copy the main account's contacts with the core's words for
/// where it stands (`contacts::bond::page`) and the button that turns it on or off (each opens a form of its own,
/// [`crate::rules::copy`]), what was added or changed outside Cera with Move to the main account and Delete, what Proton
/// refused, the last result, and, while a copy is on, What happens to a contact added outside Cera and whether the copies
/// carry the encryption keys; then the backups, each with Restore and Remove.
fn copy_contacts_rows(id: SettingId, inputs: &Inputs<'_>) -> Vec<SettingsRow> {
    use crate::contacts::bond::{OutsideContact, page::State, say};
    let Some(sync) = inputs.sync else { return Vec::new() };
    let Some(between) = sync.between.as_ref() else { return Vec::new() };
    let doing = &sync.doing;
    match id {
        SettingId::CopyContactsTo => {
            let main = between.main.as_ref();
            let main_label = main.map_or("the main account", |main| main.label.as_str());
            let mut rows = Vec::new();
            let mut about = plain_row("copy-about", COPY_CONTACTS_TO, "", Vec::new());
            about.meaning = between.copy_about();
            rows.push(about);
            let account_slot = |user_id: &str, control: Control| vec![Slot { account: Some(user_id.to_owned()), label: None, control }];
            let mut first = true;
            for follower in &between.followers {
                // With no main account, only a follower still bound is shown, to be turned off.
                if main.is_none() && !follower.is_on() {
                    continue;
                }
                let busy = doing.busy.get(&follower.user_id);
                let control = match busy {
                    Some(words) => Control::Note { words: words.clone() },
                    None if follower.is_on() => button("Turn Off…", Some(&format!("open:{}", names::COPY_OFF)), None, false, None),
                    None => button("Turn On…", Some(&format!("open:{}", names::COPY_ON)), None, false, None),
                };
                let mut row = row_of(SettingId::CopyContactsTo, account_slot(&follower.user_id, control));
                row.title = follower.label.clone();
                row.meaning = follower.line(main);
                if !first {
                    row.key = format!("set:copy-contacts-to:{}", follower.user_id);
                }
                first = false;
                rows.push(row);
                let State::On(on) = &follower.state else { continue };
                if let Some(line) = &on.added_line {
                    let ids = on.added.iter().map(|contact| contact.id.to_string()).collect::<Vec<_>>().join(",");
                    let [move_words, delete_words] = OutsideContact::actions(main_label);
                    let mut moving = plain_row(&format!("bond-added:{}", follower.user_id), COPY_CONTACTS_TO, line, alone(button(&move_words, None, None, false, None)));
                    moving.meaning = say::names(&on.added);
                    moving.setting = format!("{}{}:{ids}", names::BOND_MOVE, follower.user_id);
                    rows.push(moving);
                    let ask = Question {
                        title: say::delete_heading(&follower.label, on.added.len()),
                        words: say::DELETE_BODY.to_owned(),
                        confirm: delete_words.clone(),
                        cancel: "Cancel".to_owned(),
                        destructive: true,
                    };
                    let mut deleting = plain_row(&format!("bond-delete:{}", follower.user_id), COPY_CONTACTS_TO, "", Vec::new());
                    deleting.setting = format!("{}{}:{ids}", names::BOND_DELETE, follower.user_id);
                    deleting.slots = alone(button(&delete_words, None, None, true, Some(ask)));
                    rows.push(deleting);
                }
                if let Some(line) = &on.changed_outside {
                    rows.push(plain_row(&format!("bond-changed:{}", follower.user_id), COPY_CONTACTS_TO, line, Vec::new()));
                }
                for (at, (name, why)) in on.refused.iter().enumerate() {
                    let mut refused = plain_row(&format!("bond-refused:{}:{at}", follower.user_id), COPY_CONTACTS_TO, &say::refused_title(name), Vec::new());
                    refused.meaning = why.clone();
                    rows.push(refused);
                }
            }
            if let Some(said) = &doing.said {
                let mut row = plain_row("bond-said", COPY_CONTACTS_TO, "Just Now", alone(Control::Note { words: String::new() }));
                row.meaning = said.clone();
                rows.push(row);
            }
            if !between.backups.is_empty() {
                let group = "Backups";
                let mut about = plain_row("bond-backups-about", group, "", Vec::new());
                about.meaning = say::backups_about(&doing.place);
                rows.push(about);
                for backup in &between.backups {
                    let name = backup.file.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    let made = doing.made.get(&name).cloned().unwrap_or_default();
                    let mut row = plain_row(&format!("bond-backup:{name}"), group, &backup.file.line(), Vec::new());
                    row.meaning = match &backup.restore_waits {
                        Some(waits) => format!("{made}. {waits}"),
                        None => made,
                    };
                    row.setting = format!("{}{name}", names::BOND_RESTORE);
                    row.slots = match (&backup.restore_waits, &backup.file.user_id) {
                        (Some(_), _) | (None, None) => alone(Control::Note { words: String::new() }),
                        (None, Some(_)) => {
                            let label = &backup.file.label;
                            let ask = Question {
                                title: say::restore_heading(label),
                                words: say::restore_body(label),
                                confirm: "Restore".to_owned(),
                                cancel: "Cancel".to_owned(),
                                destructive: true,
                            };
                            alone(button("Restore…", None, None, true, Some(ask)))
                        }
                    };
                    rows.push(row);
                    let ask = Question { title: say::REMOVE_HEADING.to_owned(), words: say::remove_body(&backup.file), confirm: "Remove".to_owned(), cancel: "Cancel".to_owned(), destructive: true };
                    let mut removing = plain_row(&format!("bond-remove:{name}"), group, "", alone(button("Remove", None, None, true, Some(ask))));
                    removing.setting = format!("{}{name}", names::BOND_REMOVE);
                    rows.push(removing);
                }
            }
            rows
        }
        SettingId::ContactsAddedOutside if between.any_on() => {
            let outside = inputs.preferences.contacts_added_outside;
            let keys = ["ask", "move-to-main", "delete"];
            let options = between.outside_choices().into_iter().zip(keys).map(|(title, key)| Choice { key: key.to_owned(), title }).collect();
            vec![row_of(id, alone(Control::Choice { options, selected: key_of(outside) }))]
        }
        SettingId::CopyEncryptionKeys if between.any_on() => vec![row_of(id, alone(switch(inputs.preferences.copy_encryption_keys)))],
        _ => Vec::new(),
    }
}

/// A row of the Sync page that is changed by `setting`, under `group`, keyed by `key`.
fn sync_row(key: &str, group: &str, title: &str, setting: &str, meaning: String, slots: Vec<Slot>) -> SettingsRow {
    SettingsRow {
        key: format!("set:{key}"),
        page: Page::Sync.key().to_owned(),
        head: false,
        group: group.to_owned(),
        title: title.to_owned(),
        setting: setting.to_owned(),
        meaning,
        proton: None,
        mark: None,
        slots,
    }
}

fn copy(words: &str, act: &str) -> Control {
    Control::Button { title: "Copy".to_owned(), act: Some(act.to_owned()), url: None, words: Some(words.to_owned()), destructive: false, asks: None }
}

/// Serve to Other Apps: a switch for each account, and for each account turned on the server's URL, the username and
/// password to copy (the password never shown), and New Password…, which asks first.
fn serve_rows(page: &SystemPage) -> Vec<SettingsRow> {
    use crate::dav::local;
    if page.serve.is_empty() {
        return Vec::new();
    }
    let several = page.serve.len() > 1;
    let slots = page
        .serve
        .iter()
        .map(|account| Slot { account: Some(account.user_id.clone()), label: several.then(|| account.label.clone()), control: switch(account.on) })
        .collect();
    let mut first = row_of(SettingId::ServeToOtherApps, slots);
    first.meaning = local::ABOUT.to_owned();
    let mut rows = vec![first];
    for account in page.serve.iter().filter(|account| account.on) {
        let group = if several { format!("{} · {}", SERVE_TO_OTHER_APPS, account.label) } else { SERVE_TO_OTHER_APPS.to_owned() };
        let one = |control: Control| vec![Slot { account: Some(account.user_id.clone()), label: None, control }];
        let key = |what: &str| format!("serve-{what}:{}", account.user_id);
        let server = match &page.url {
            Some(url) => copy(url, "copy-command"),
            None => Control::Note { words: page.server_line.clone() },
        };
        rows.push(sync_row(&key("server"), &group, "Server", "", String::new(), one(server)));
        if let Some((username, password)) = &account.credentials {
            rows.push(sync_row(&key("username"), &group, "Username", "", String::new(), one(copy(username, "copy-command"))));
            rows.push(sync_row(&key("password"), &group, "Password", "", String::new(), one(copy(password, "copy-secret"))));
        }
        let renew = Control::Button {
            title: "New Password…".to_owned(),
            act: None,
            url: None,
            words: None,
            destructive: false,
            asks: Some(Question {
                title: local::NEW_PASSWORD_TITLE.to_owned(),
                words: local::NEW_PASSWORD_WORDS.to_owned(),
                confirm: local::NEW_PASSWORD.to_owned(),
                cancel: "Cancel".to_owned(),
                destructive: false,
            }),
        };
        rows.push(sync_row(&key("new-password"), &group, "", system_settings::NEW_PASSWORD, String::new(), one(renew)));
    }
    rows
}

/// Contacts from the System: what it does, then each address book with where it lives and its state, offered to each
/// account with what it does said first, and what waits for the person (deletions, conflicts, contacts not copied, the
/// backup of the last deletions).
fn book_rows(page: &SystemPage) -> Vec<SettingsRow> {
    use crate::system_contacts as words;
    let Some(books) = &page.books else { return Vec::new() };
    if page.accounts.is_empty() {
        return Vec::new();
    }
    let mut head = row_of(SettingId::SystemContacts, Vec::new());
    head.meaning = words::about(Platform::Mac).to_owned();
    head.setting = String::new();
    let books = match books {
        BooksShown::Ask => {
            head.setting = system_settings::BOOKS_ASK.to_owned();
            head.slots = alone(button(words::SHOW_BOOKS, None, None, false, None));
            return vec![head];
        }
        BooksShown::Refused(why) => {
            head.slots = alone(Control::Note { words: why.clone() });
            return vec![head];
        }
        BooksShown::Read(books) if books.is_empty() => {
            head.slots = alone(Control::Note { words: "There are no address books on this computer".to_owned() });
            return vec![head];
        }
        BooksShown::Read(books) => books,
    };
    let mut rows = vec![head];
    let several = page.accounts.len() > 1;
    for (at, row) in books.iter().enumerate() {
        let book = &row.book;
        let with_place = |line: &str| if book.place.is_empty() { line.to_owned() } else { format!("{} · {line}", book.place) };
        let Some((user_id, _)) = &row.into else {
            let slots = page
                .accounts
                .iter()
                .map(|(user_id, label)| {
                    let into = words::into_words(several.then_some(label.as_str()));
                    Slot {
                        account: Some(user_id.clone()),
                        label: None,
                        control: Control::Button {
                            title: if several { format!("Sync into {label}…") } else { "Sync…".to_owned() },
                            act: None,
                            url: None,
                            words: None,
                            destructive: false,
                            asks: Some(Question {
                                title: words::ask_title(&book.name),
                                words: words::ask_words(&into),
                                confirm: words::SYNC_CONTACTS.to_owned(),
                                cancel: "Cancel".to_owned(),
                                destructive: false,
                            }),
                        },
                    }
                })
                .collect();
            let setting = format!("{}{}", system_settings::BOOK_CHOOSE, book.id);
            rows.push(sync_row(&format!("system-book:{at}"), words::TITLE, &book.name, &setting, with_place("Off"), slots));
            continue;
        };
        let state = &row.state;
        let one = |control: Control| vec![Slot { account: Some(user_id.clone()), label: None, control }];
        let stop = Control::Button { title: "Stop Syncing".to_owned(), act: None, url: None, words: None, destructive: false, asks: None };
        let setting = format!("{}{}", system_settings::BOOK_STOP, book.id);
        let meaning = match &row.into {
            Some((_, label)) if several => with_place(&format!("Into {label} · {}", state.line(row.synced_before))),
            _ => with_place(&state.line(row.synced_before)),
        };
        rows.push(sync_row(&format!("system-book:{at}"), words::TITLE, &book.name, &setting, meaning, one(stop)));
        if !state.held.is_empty() {
            let count = state.held.len();
            let delete = Control::Button {
                title: "Delete…".to_owned(),
                act: None,
                url: None,
                words: None,
                destructive: true,
                asks: Some(Question {
                    title: words::delete_title(count),
                    words: words::delete_words(&book.name),
                    confirm: "Delete".to_owned(),
                    cancel: "Cancel".to_owned(),
                    destructive: true,
                }),
            };
            let setting = format!("{}{}", system_settings::BOOK_DELETE, book.id);
            rows.push(sync_row(&format!("system-book:{at}:held"), words::TITLE, &words::held_title(count), &setting, state.held_line(), one(delete)));
        }
        for (n, conflict) in state.conflicts.iter().enumerate() {
            let choose = Control::Choice {
                options: [("", "Choose…"), ("system", words::USE_THIS_COMPUTERS), ("proton", words::KEEP_PROTONS)]
                    .into_iter()
                    .map(|(key, title)| Choice { key: key.to_owned(), title: title.to_owned() })
                    .collect(),
                selected: String::new(),
            };
            let setting = format!("{}{}|{}", system_settings::BOOK_RESOLVE, book.id, conflict.system_uid);
            rows.push(sync_row(&format!("system-book:{at}:conflict:{n}"), words::TITLE, &conflict.name, &setting, conflict.kind.words().to_owned(), one(choose)));
        }
        if !state.skipped.is_empty() {
            let note = Control::Note { words: String::new() };
            rows.push(sync_row(&format!("system-book:{at}:skipped"), words::TITLE, &words::skipped_title(state.skipped.len()), "", state.skipped_line(), one(note)));
        }
        if let Some(backup) = &state.backup {
            let note = Control::Note { words: String::new() };
            rows.push(sync_row(&format!("system-book:{at}:backup"), words::TITLE, words::BACKED_UP, "", backup.display().to_string(), one(note)));
        }
    }
    rows
}

/// A row of a page that is no setting of the catalog's (a read-out): its own key and title.
fn plain_row(key: &str, group: &str, title: &str, slots: Vec<Slot>) -> SettingsRow {
    SettingsRow {
        key: format!("set:{key}"),
        page: Page::Sync.key().to_owned(),
        head: false,
        group: group.to_owned(),
        title: title.to_owned(),
        setting: String::new(),
        meaning: String::new(),
        proton: None,
        mark: None,
        slots,
    }
}

/// Search Message Content, an account's own: a switch for each account while it is off, and while it is on what it is
/// doing (the core's words, GNOME's), a Pause or Resume while the fill can be paused, and Turn Off… asking first, since
/// turning it off deletes the index.
fn content_rows(accounts: &[&AccountInput]) -> Vec<SettingsRow> {
    use crate::content_search::{OFF_CONFIRM, OFF_TITLE, OFF_WORDS, Phase, status_words};
    let several = accounts.len() > 1;
    let mut slots = Vec::new();
    for account in accounts {
        let control = match &account.content {
            Some(state) if state.on() => Control::Button {
                title: "Turn Off…".to_owned(),
                act: None,
                url: None,
                words: Some("On".to_owned()),
                destructive: true,
                asks: Some(Question { title: OFF_TITLE.to_owned(), words: OFF_WORDS.to_owned(), confirm: OFF_CONFIRM.to_owned(), cancel: "Cancel".to_owned(), destructive: true }),
            },
            Some(_) => Control::Switch { on: false, words: None },
            None => Control::Note { words: NOT_READ.to_owned() },
        };
        slots.push(Slot { account: Some(account.key.clone()), label: several.then(|| account.label.clone()), control });
    }
    if slots.is_empty() {
        return Vec::new();
    }
    let mut rows = vec![row_of(SettingId::SearchContent, slots)];
    let (page, group) = (rows[0].page.clone(), rows[0].group.clone());
    for account in accounts {
        let Some(state) = account.content.as_ref().filter(|state| state.on()) else { continue };
        let (title, subtitle) = status_words(state);
        let label = |words: &str| if several { format!("{}: {words}", account.label) } else { words.to_owned() };
        rows.push(SettingsRow {
            key: format!("account:{}:search-content-status", account.key),
            page: page.clone(),
            head: false,
            group: group.clone(),
            title: label(&title),
            setting: String::new(),
            meaning: subtitle,
            proton: None,
            mark: None,
            slots: alone(Control::Note { words: String::new() }),
        });
        if state.pausable() {
            rows.push(SettingsRow {
                key: format!("account:{}:{}", account.key, names::SEARCH_PAUSE),
                page: page.clone(),
                head: false,
                group: group.clone(),
                title: String::new(),
                setting: names::SEARCH_PAUSE.to_owned(),
                meaning: String::new(),
                proton: None,
                mark: None,
                slots: vec![Slot {
                    account: Some(account.key.clone()),
                    label: None,
                    control: button(if state.phase == Phase::Paused { "Resume" } else { "Pause" }, None, None, false, None),
                }],
            });
        }
    }
    rows
}

/// New Mail, an account's own: a choice for each account (labelled where there are several), and for each account that
/// chose Inbox and Chosen Folders a switch for each of its folders and labels, under "Chosen Folders".
fn new_mail_rows(accounts: &[&AccountInput]) -> Vec<SettingsRow> {
    use crate::notify::NewMail;
    let several = accounts.len() > 1;
    let mut slots = Vec::new();
    for account in accounts {
        let control = match &account.new_mail {
            Some(now) => Control::Choice {
                options: NewMail::ALL.iter().map(|each| Choice { key: each.key().to_owned(), title: each.title().to_owned() }).collect(),
                selected: now.choices.new_mail.key().to_owned(),
            },
            None => Control::Note { words: "Not read yet".to_owned() },
        };
        slots.push(Slot { account: Some(account.key.clone()), label: several.then(|| account.label.clone()), control });
    }
    if slots.is_empty() {
        return Vec::new();
    }
    let mut rows = vec![row_of(SettingId::NewMailNotifies, slots)];
    for account in accounts {
        let Some(now) = &account.new_mail else { continue };
        if now.choices.new_mail != NewMail::InboxAndChosen {
            continue;
        }
        let group = if several { format!("Chosen Folders · {}", account.label) } else { "Chosen Folders".to_owned() };
        if now.places.is_empty() {
            rows.push(SettingsRow {
                key: format!("account:{}:new-mail-none", account.key),
                page: Page::Notifications.key().to_owned(),
                head: false,
                group,
                title: "Folders and Labels".to_owned(),
                setting: String::new(),
                meaning: String::new(),
                proton: None,
                mark: None,
                slots: vec![Slot { account: None, label: None, control: Control::Note { words: "None yet".to_owned() } }],
            });
            continue;
        }
        for (id, name) in &now.places {
            let setting = format!("{}{id}", names::NEW_MAIL_PLACE);
            rows.push(SettingsRow {
                key: format!("account:{}:{setting}", account.key),
                page: Page::Notifications.key().to_owned(),
                head: false,
                group: group.clone(),
                title: name.clone(),
                meaning: String::new(),
                proton: None,
                mark: None,
                slots: vec![Slot {
                    account: Some(account.key.clone()),
                    label: None,
                    control: switch(now.choices.chosen.contains(id)),
                }],
                setting,
            });
        }
    }
    rows
}

fn question_sign_out(who: &str) -> Question {
    let (title, words, confirm, cancel) = crate::account_pages::sign_out_question(who);
    Question { title, words, confirm, cancel, destructive: true }
}

fn question_remove(who: &str) -> Question {
    let (title, words, confirm, cancel) = crate::account_pages::remove_question(who);
    Question { title, words, confirm, cancel, destructive: true }
}

/// The last `count` rows put in `group` on the account's page.
fn in_group(rows: &mut [SettingsRow], count: usize, group: &str) {
    let from = rows.len().saturating_sub(count);
    for row in &mut rows[from..] {
        row.group = group.to_owned();
    }
}

fn account_row(account: &AccountInput, setting: &str, title: &str, meaning: &str, control: Control) -> SettingsRow {
    SettingsRow {
        key: format!("account:{}:{setting}", account.key),
        page: Page::Accounts.key().to_owned(),
        head: false,
        group: String::new(),
        title: title.to_owned(),
        setting: setting.to_owned(),
        meaning: meaning.to_owned(),
        proton: None,
        mark: None,
        slots: vec![Slot { account: Some(account.key.clone()), label: None, control }],
    }
}

fn button(title: &str, act: Option<&str>, url: Option<&str>, destructive: bool, asks: Option<Question>) -> Control {
    Control::Button { title: title.to_owned(), act: act.map(str::to_owned), url: url.map(str::to_owned), words: None, destructive, asks }
}

/// The Accounts page: Add Account…, then each account with its name and tint, Proton's pages for its password and
/// recovery, and Sign Out… last and apart (an account Proton signed out has Sign In Again… and Remove from This
/// Computer… instead). An account's rows are named by its key (`account:<key>:<setting>`) and grouped as the account's
/// own page shows them, GNOME's groups: its own (no title), Plan and Storage, Mail Rules, Security, and Sign Out… apart.
fn accounts_page(accounts: &[AccountInput]) -> Vec<SettingsRow> {
    let mut rows = vec![SettingsRow {
        key: "set:add-account".to_owned(),
        page: Page::Accounts.key().to_owned(),
        head: false,
        group: "Accounts".to_owned(),
        title: "Add Account…".to_owned(),
        setting: String::new(),
        meaning: "Sign in to another Proton account; its mail, calendars and contacts join this one".to_owned(),
        proton: None,
        mark: None,
        slots: alone(button("Add Account…", Some("add-account"), None, false, None)),
    }];
    for account in accounts {
        if account.signed_out {
            let (title, meaning) = crate::account_pages::SIGNED_OUT;
            rows.push(account_row(
                account,
                "sign-in-again",
                title,
                meaning,
                button("Sign In Again…", Some("sign-in-again"), None, false, None),
            ));
            rows.push(account_row(
                account,
                names::REMOVE_ACCOUNT,
                "Remove from This Computer…",
                "Its files and keys leave this computer",
                button("Remove from This Computer…", None, None, true, Some(question_remove(&account.label))),
            ));
            continue;
        }
        rows.push(account_row(
            account,
            names::ACCOUNT_NAME,
            "Name",
            "How lists and the sidebar call this account. Empty, it is called by its address",
            Control::Text { value: account.name.clone(), placeholder: account.address.clone() },
        ));
        let mut options = vec![Choice { key: String::new(), title: "No Tint".to_owned() }];
        options.extend(Tint::ALL.iter().map(|tint| Choice { key: key_of(tint), title: tint.title().to_owned() }));
        rows.push(account_row(
            account,
            names::ACCOUNT_TINT,
            "Tint",
            "Marks its messages with a bar where accounts mix. Off unless you choose one",
            Control::Choice { options, selected: account.tint.as_ref().map(key_of).unwrap_or_default() },
        ));
        for address in &account.addresses {
            rows.push(account_row(account, "address", "Address", "An address it sends from", Control::Note { words: address.clone() }));
        }
        if let Some(plan) = account.plan {
            rows.push(account_row(account, "plan", "Plan", "Kept in your Proton account", Control::Note { words: plan.plan_words().to_owned() }));
            rows.push(account_row(account, "storage", "Storage", "Kept in your Proton account", Control::Note { words: plan.storage_words() }));
            in_group(&mut rows, 2, "Plan and Storage");
        }
        for (what, setting, title, meaning) in MAIL_RULES {
            let mut row = account_row(
                account,
                setting,
                title,
                meaning,
                Control::Button { title: format!("{title}…"), act: Some(format!("open:rules:{what}")), url: None, words: None, destructive: false, asks: None },
            );
            row.proton = Some(PROTON_NOTE.to_owned());
            row.group = "Mail Rules".to_owned();
            rows.push(row);
        }
        for page in AccountPage::SECURITY {
            rows.push(account_row(
                account,
                &format!("page-{}", page_name(page)),
                page.title(),
                page.meaning(),
                button(page.title(), Some("open-url"), Some(page.url()), false, None),
            ));
        }
        in_group(&mut rows, AccountPage::SECURITY.len(), "Security");
        rows.push(account_row(
            account,
            names::SIGN_OUT,
            "Sign Out…",
            "Its mail, drafts not yet saved to Proton, and its keys leave this computer",
            button("Sign Out…", None, None, true, Some(question_sign_out(&account.label))),
        ));
    }
    rows
}

fn page_name(page: AccountPage) -> &'static str {
    match page {
        AccountPage::Password => "password",
        AccountPage::Recovery => "recovery",
        AccountPage::Addresses => "addresses",
    }
}

/// The AI Agents page's rows beyond the switch: how many agents are connected, which accounts they see, and the tool's
/// command.
fn agents_rows(inputs: &Inputs<'_>) -> Vec<SettingsRow> {
    let page = Page::Agents.key().to_owned();
    let mut rows = Vec::new();
    let connected = inputs.agents_connected;
    let words = match (inputs.preferences.ai_agents, connected) {
        (false, _) => "AI agents are not allowed in.".to_owned(),
        (true, 0) => "No agent is connected.".to_owned(),
        (true, 1) => "1 agent is connected.".to_owned(),
        (true, count) => format!("{count} agents are connected."),
    };
    rows.push(SettingsRow {
        key: "agents:connected".to_owned(),
        page: page.clone(),
        head: false,
        group: "Access".to_owned(),
        title: "Connected".to_owned(),
        setting: String::new(),
        meaning: String::new(),
        proton: None,
        mark: None,
        slots: alone(Control::Note { words }),
    });
    if inputs.preferences.ai_agents && inputs.proton {
        for account in inputs.accounts.iter().filter(|account| !account.signed_out) {
            rows.push(SettingsRow {
                key: format!("agents:{}", account.key),
                page: page.clone(),
                head: false,
                group: "Accounts an Agent Sees".to_owned(),
                title: account.label.clone(),
                setting: names::AGENT_SEES.to_owned(),
                meaning: "An agent may read this account's mail, calendar and contacts, and act on them within its limits".to_owned(),
                proton: None,
                mark: None,
                slots: vec![Slot { account: Some(account.key.clone()), label: None, control: switch(account.agents_see) }],
            });
        }
    }
    if let Some(command) = inputs.agent_command {
        rows.push(SettingsRow {
            key: "agents:command".to_owned(),
            page,
            head: false,
            group: "Tool".to_owned(),
            title: "Command".to_owned(),
            setting: String::new(),
            meaning: "What an AI agent runs to reach Cera, as its tool's command".to_owned(),
            proton: None,
            mark: None,
            slots: alone(Control::Button {
                title: "Copy Command".to_owned(),
                act: Some("copy-command".to_owned()),
                url: None,
                words: Some(command.to_owned()),
                destructive: false,
                asks: None,
            }),
        });
    }
    rows
}

/// Open at Login's row: the switch, or where turning it on is the person's in System Settings, the words and the button
/// that opens them.
fn login_row(login: &LoginState) -> SettingsRow {
    let control = if login.approve_in_settings {
        Control::Button {
            title: "Open Login Items Settings…".to_owned(),
            act: Some("open-login-items".to_owned()),
            url: None,
            words: Some(format!("Open at Login is {}", login.words)),
            destructive: false,
            asks: None,
        }
    } else {
        Control::Switch { on: login.on, words: None }
    };
    row_of(SettingId::OpenAtLogin, alone(control))
}

/// The row whose presence in Cera's own settings is Open at Login's offer being due: an app shows it after a
/// sign-in (`login::offer_due`; the words are `login`'s), and answers it with a `Choice` of the pressed button's act
/// (`accept` or `decline`) as `names::LOGIN_OFFER`.
pub fn login_offer_row() -> SettingsRow {
    let button = |title: &str, act: &str| Slot {
        account: None,
        label: None,
        control: Control::Button { title: title.to_owned(), act: Some(act.to_owned()), url: None, words: None, destructive: false, asks: None },
    };
    SettingsRow {
        key: names::LOGIN_OFFER.to_owned(),
        page: String::new(),
        head: false,
        group: String::new(),
        title: crate::login::OFFER_TITLE.to_owned(),
        setting: names::LOGIN_OFFER.to_owned(),
        meaning: crate::login::OFFER_BODY.to_owned(),
        proton: None,
        mark: None,
        slots: vec![button(crate::login::OFFER_DECLINE, "decline"), button(crate::login::OFFER_ACCEPT, "accept")],
    }
}

/// Main Contacts Account's (Save Contacts In's) control: "The Account in Use" and each account by its label, shown only with two or more
/// accounts (`crate::save_in::offered`).
/// The drawing of the accounts as a control: the core's words, the window's boxes.
fn drawing_control(drawing: &crate::contacts::bond::page::Drawing) -> Control {
    let boxed = |drawn: &crate::contacts::bond::page::Drawn| cera_wire::views::AccountBox {
        name: drawn.name.clone(),
        tag: drawn.tag.map(str::to_owned),
        detail: drawn.detail.clone(),
    };
    Control::Drawing {
        main: boxed(&drawing.main),
        followers: drawing.followers.iter().map(boxed).collect(),
        arrow: drawing.arrow.to_owned(),
        arrow_shown: drawing.arrow_shown,
    }
}

fn save_contacts_in_control(inputs: &Inputs<'_>) -> Option<Control> {
    let accounts: Vec<(String, String, bool)> =
        inputs.accounts.iter().map(|account| (account.key.clone(), account.label.clone(), account.signed_out)).collect();
    let (options, selected) = crate::save_in::offered(&accounts, inputs.preferences.save_contacts_in.as_deref())?;
    let selected = options[selected].0.clone();
    Some(Control::Choice { options: options.into_iter().map(|(key, title)| Choice { key, title }).collect(), selected })
}

/// Open Meet Links In's control: the choices the platform offers now (`crate::meet::choices`), the one chosen being
/// where a link goes now (the browser where the person's choice is not offered).
fn meet_links_control(inputs: &Inputs<'_>) -> Control {
    let options = crate::meet::choices(&inputs.meet).into_iter().map(|(choice, title)| Choice { key: key_of(choice), title }).collect();
    Control::Choice { options, selected: key_of(crate::meet::chosen(inputs.preferences, &inputs.meet)) }
}

/// The Settings window's rows: the pages in order, each a head and its settings.
pub fn rows(inputs: &Inputs<'_>) -> Vec<SettingsRow> {
    let proton_accounts: Vec<&AccountInput> = inputs.accounts.iter().filter(|account| !account.signed_out).collect();
    let mut rows = Vec::new();
    for page in pages(inputs.platform) {
        if page == Page::Accounts && !inputs.proton {
            continue;
        }
        let start = rows.len();
        rows.push(head(page));
        if page == Page::Accounts {
            rows.extend(accounts_page(inputs.accounts));
            continue;
        }
        for row in ROWS {
            let id = row.id;
            if row.page != page || !row.is_on(inputs.platform) || !controlled(inputs.platform, id) {
                continue;
            }
            if id == SettingId::OpenAtLogin {
                if let Some(login) = &inputs.login {
                    rows.push(login_row(login));
                }
                continue;
            }
            if matches!(id, SettingId::CopyContactsTo | SettingId::ContactsAddedOutside | SettingId::CopyEncryptionKeys) {
                rows.extend(copy_contacts_rows(id, inputs));
                continue;
            }
            if id == SettingId::NewMailNotifies {
                rows.extend(new_mail_rows(&proton_accounts));
                continue;
            }
            if id == SettingId::SearchContent {
                rows.extend(content_rows(&proton_accounts));
                continue;
            }
            if id == SettingId::ServeToOtherApps {
                rows.extend(inputs.system.map(serve_rows).unwrap_or_default());
                continue;
            }
            if id == SettingId::SystemContacts {
                rows.extend(inputs.system.map(book_rows).unwrap_or_default());
                continue;
            }
            if id == SettingId::SystemCalendar {
                rows.extend(inputs.system.map(calendar_rows::mirror_rows).unwrap_or_default());
                continue;
            }
            if id == SettingId::SystemCalendars {
                rows.extend(inputs.system.map(calendar_rows::calendar_rows).unwrap_or_default());
                continue;
            }
            if id == SettingId::MeetLinks {
                rows.push(row_of(id, alone(meet_links_control(inputs))));
                continue;
            }
            if id == SettingId::SaveContactsIn {
                if let Some(control) = save_contacts_in_control(inputs) {
                    rows.push(row_of(id, alone(control)));
                    // The accounts drawn as boxes with the arrow between them (the same drawing GNOME's Preferences make).
                    if let Some(drawing) = inputs.sync.and_then(|sync| sync.between.as_ref()).and_then(|between| between.drawing()) {
                        let mut row = plain_row("bond-drawing", crate::settings_rows::BETWEEN_YOUR_ACCOUNTS, "", alone(drawing_control(&drawing)));
                        row.key = "set:bond-drawing".to_owned();
                        rows.push(row);
                    }
                }
                continue;
            }
            if row.owner == Owner::Proton {
                if inputs.proton
                    && let Some(row) = proton_row(id, &proton_accounts)
                {
                    rows.push(row);
                }
                continue;
            }
            if let Some(control) = cera_control(id, inputs.preferences, inputs.hour) {
                rows.push(row_of(id, alone(control)));
            }
        }
        if page == Page::Agents {
            rows.extend(agents_rows(inputs));
        }
        // A page with nothing to show now (Sync with one account: it is about telling accounts apart) is no tab.
        if rows.len() == start + 1 {
            rows.pop();
        }
    }
    rows
}

/// What a Cera setting's change does beyond being kept, which the owner of the process carries out
/// ([`follow`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Follow {
    /// Allow AI Agents turned on or off.
    pub agents: Option<bool>,
    /// Pictures from Gravatar and Libravatar turned on or off (`crate::avatars`).
    pub avatars: Option<bool>,
    /// Website icons turned on or off (`crate::site_icons`).
    pub site_icons: Option<bool>,
    /// Save Contacts In changed: what reads a card (the person card, a sender's name and picture, the suggestions and
    /// Go To's people) reads again in the new order, from the stores.
    pub contacts_first: bool,
    /// What the Mac's menu bar item shows changed (it, or its next event's words).
    pub menu_bar: bool,
    /// Go To from Anywhere's key was set, changed or taken away: the process that registers it does so again.
    pub go_to_key: bool,
    /// Calendar Reminders or New Invitations changed: what the notifications running are to post now (reminders,
    /// invitations).
    pub notifications: Option<(bool, bool)>,
}

impl Follow {
    pub fn is_none(&self) -> bool {
        *self == Follow::default()
    }
}

/// What the change from `before` to `after` asks of what runs: the effect each setting has beyond its file, as
/// GNOME's `settings::change` carries them out. A setting only read where it is used (what is selected after a move,
/// when a message is marked read, whether a link asks) has none here.
pub fn follow(before: &Preferences, after: &Preferences) -> Follow {
    let changed = |was: bool, now: bool| (was != now).then_some(now);
    Follow {
        agents: changed(before.ai_agents, after.ai_agents),
        avatars: changed(before.sender_avatars, after.sender_avatars),
        site_icons: changed(before.website_icons, after.website_icons),
        contacts_first: before.save_contacts_in != after.save_contacts_in,
        menu_bar: before.show_in_top_bar != after.show_in_top_bar || before.next_event_in_menu_bar != after.next_event_in_menu_bar,
        go_to_key: before.go_to_key != after.go_to_key,
        notifications: (before.notify_reminders != after.notify_reminders || before.notify_invitations != after.notify_invitations)
            .then_some((after.notify_reminders, after.notify_invitations)),
    }
}

/// The settings after Cera's own setting `id` is set to `value`, or why not. Open at Login is the platform's and is
/// not set here (`login`).
pub fn set(now: &Preferences, id: SettingId, value: &Value) -> Result<Preferences, String> {
    use SettingId::*;
    let mut after = now.clone();
    let on = |value: &Value| match value {
        Value::Switch(on) => Ok(*on),
        _ => Err("That setting is a switch.".to_owned()),
    };
    let chosen = |value: &Value| match value {
        Value::Choice(key) => Ok(key.clone()),
        _ => Err("That setting is a choice.".to_owned()),
    };
    let number = |value: &Value, key: &str| chosen(value).and_then(|chosen| chosen.parse::<i64>().map_err(|_| format!("Cera has no choice {key}.")));
    match id {
        KeepRunning => after.run_in_background = on(value)?,
        GoToKey => {
            let Value::Text(key) = value else { return Err("That setting is a key.".to_owned()) };
            // Empty takes the key away (Go To from Anywhere is off); any other must be a key Go To may have.
            after.go_to_key = if key.trim().is_empty() { String::new() } else { crate::hotkey::check(key).map_err(|refused| refused.words())? };
        }
        GetBetaVersions => after.get_beta_versions = Some(on(value)?),
        ShowInMenuBar => after.show_in_top_bar = on(value)?,
        ShowNextEventInMenuBar => after.next_event_in_menu_bar = on(value)?,
        Style => after.style = parse(&chosen(value)?)?,
        Colours => after.colours = parse(&chosen(value)?)?,
        AppIconLight | AppIconDark => {
            let key = chosen(value)?;
            let ground = Ground::parse(&key).ok_or_else(|| format!("Cera has no icon {key}."))?;
            if id == AppIconDark { after.app_icon_dark = Some(ground) } else { after.app_icon_light = Some(ground) }
        }
        SealWax => after.seal_wax = parse(&chosen(value)?)?,
        NewestFirst => after.newest_first = on(value)?,
        AfterMove => after.after_move = parse(&chosen(value)?)?,
        MarkRead => after.mark_read = parse(&chosen(value)?)?,
        MessageBackgrounds => after.message_backgrounds = parse(&chosen(value)?)?,
        MessageZoom => {
            let zoom = number(value, "message zoom")?;
            after.message_zoom = i32::try_from(zoom).map_err(|_| "That text size is not one Cera offers.".to_owned())?;
        }
        ListDensity => after.list_density = parse(&chosen(value)?)?,
        HoverActions => after.hover_actions = on(value)?,
        DefaultReply => after.default_reply = parse(&chosen(value)?)?,
        ReplyInWindow => after.reply_in_window = on(value)?,
        SignatureInReplies => after.signature_in_replies = on(value)?,
        SaveContactsIn => after.save_contacts_in = Some(chosen(value)?).filter(|user_id| !user_id.is_empty()),
        AskLinks => after.ask_links = parse(&chosen(value)?)?,
        SenderAvatars => after.sender_avatars = on(value)?,
        WebsiteIcons => after.website_icons = on(value)?,
        SpotlightContacts => after.spotlight_contacts = on(value)?,
        SpotlightEvents => after.spotlight_events = on(value)?,
        SpotlightMessages => after.spotlight_messages = on(value)?,
        ShowDeclined => after.show_declined = on(value)?,
        ShowUpNext => after.show_up_next = on(value)?,
        CalendarsOnEveryDevice => after.calendars_on_every_device = on(value)?,
        DaysPerWeek => {
            let days = number(value, "days per week")?;
            if ![5, 7].contains(&days) {
                return Err("A week shows 5 or 7 days.".to_owned());
            }
            after.days_per_week = days as u8;
        }
        DayStarts => {
            let hour = number(value, "hour")?;
            if !(0..=23).contains(&hour) {
                return Err("The day starts at an hour from 0 to 23.".to_owned());
            }
            after.day_starts = hour as u8;
            after.day_ends = after.day_ends.max(after.day_starts + 1);
        }
        DayEnds => {
            let hour = number(value, "hour")?;
            if !(1..=24).contains(&hour) {
                return Err("The day ends at an hour from 1 to 24.".to_owned());
            }
            after.day_ends = hour as u8;
            after.day_starts = after.day_starts.min(after.day_ends - 1);
        }
        ContactsAddedOutside => after.contacts_added_outside = parse(&chosen(value)?)?,
        CopyEncryptionKeys => after.copy_encryption_keys = on(value)?,
        AiAgents => after.ai_agents = on(value)?,
        MeetLinks => after.meet_links = parse(&chosen(value)?)?,
        MeetEchoCancellation => after.meet_echo_cancellation = on(value)?,
        MeetNoiseSuppression => after.meet_noise_suppression = on(value)?,
        RemindersNotify => after.notify_reminders = on(value)?,
        InvitationsNotify => after.notify_invitations = on(value)?,
        _ => return Err("That setting is not one Cera keeps here.".to_owned()),
    }
    Ok(after)
}

/// Proton's setting `id` set to `value`, as the account's settings change it; none where the value does not suit it.
pub fn proton_setting(id: SettingId, value: &Value) -> Option<ProtonSetting> {
    use SettingId::*;
    let on = || match value {
        Value::Switch(on) => Some(*on),
        _ => None,
    };
    let chosen = || match value {
        Value::Choice(key) => Some(key.as_str()),
        _ => None,
    };
    Some(match id {
        Conversations => ProtonSetting::Conversations(on()?),
        SenderImages => ProtonSetting::SenderImages(on()?),
        UndoSend => ProtonSetting::UndoSendSeconds(chosen()?.parse().ok()?),
        SignExternal => ProtonSetting::SignExternal(on()?),
        AttachPublicKey => ProtonSetting::AttachPublicKey(on()?),
        NewMessageFormat => ProtonSetting::PlainText(chosen()? == "plain"),
        RemoteContent => ProtonSetting::RemoteContent(on()?),
        EmbeddedImages => ProtonSetting::EmbeddedImages(on()?),
        BlockTrackers => ProtonSetting::BlockTrackers(on()?),
        UsageDiagnostics => ProtonSetting::UsageDiagnostics(on()?),
        WeekNumbers => ProtonSetting::WeekNumbers(on()?),
        WeekStart => ProtonSetting::WeekStart(week_start_of(chosen()?)),
        SecondaryZoneShown => ProtonSetting::SecondaryZoneShown(on()?),
        SecondaryZone => ProtonSetting::SecondaryZone(cera_calendar::zones::proton_zone(chosen()?).to_owned()),
        DefaultCalendar => ProtonSetting::DefaultCalendar(chosen()?.to_owned()),
        InvitationsAutomatically => ProtonSetting::InvitationsAutomatically(on()?),
        MeetLinksAutomatically => ProtonSetting::MeetLinksAutomatically(on()?),
        _ => return None,
    })
}

/// Whether `id` is one of Proton's settings.
pub fn is_proton(id: SettingId) -> bool {
    SettingRow::of(id).owner == Owner::Proton
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hour(at: u8) -> String {
        if at == 24 { "Midnight".to_owned() } else { format!("{at:02}:00") }
    }

    fn settings() -> ProtonSettings {
        ProtonSettings {
            conversations: true,
            sender_images: true,
            undo_send_seconds: 10,
            sign_external: false,
            attach_public_key: false,
            plain_text: false,
            remote_content: false,
            embedded_images: true,
            block_trackers: true,
            usage_diagnostics: false,
            week_numbers: Some(true),
            week_start: None,
            default_calendar: None,
            secondary_zone_shown: None,
            secondary_zone: None,
            invitations_automatically: Some(false),
            meet_links_automatically: None,
        }
    }

    fn account(key: &str, label: &str, signed_out: bool) -> AccountInput {
        AccountInput {
            key: key.to_owned(),
            label: label.to_owned(),
            name: String::new(),
            tint: None,
            address: format!("{key}@example.com"),
            signed_out,
            proton: (!signed_out).then(settings),
            agents_see: false,
            new_mail: None,
            addresses: Vec::new(),
            plan: None,
            calendars: Vec::new(),
            content: None,
        }
    }

    fn made(preferences: &Preferences, accounts: &[AccountInput]) -> Vec<SettingsRow> {
        rows(&Inputs {
            platform: Platform::Mac,
            preferences,
            login: Some(LoginState { on: false, words: "off".to_owned(), approve_in_settings: false }),
            accounts,
            agents_connected: 0,
            proton: true,
            hour: &hour,
            agent_command: Some("/Applications/Cera Mail.app/Contents/MacOS/Cera --mcp"),
            sync: None,
            system: None,
            meet: Default::default(),
        })
    }

    #[test]
    fn the_pages_are_gnomes_by_name_in_gnomes_order() {
        let titles: Vec<&str> = pages(Platform::Mac).into_iter().map(Page::title).collect();
        assert_eq!(titles, ["Accounts", "General", "Appearance", "Notifications", "Mail", "Calendar", "Sync", "Privacy and Security", "AI Agents"]);
        let all = made(&Preferences::default(), &[account("u1", "Work", false), account("u2", "Home", false)]);
        let heads: Vec<&str> = all.iter().filter(|row| row.head).map(|row| row.title.as_str()).collect();
        assert_eq!(heads, titles);
        let alone = made(&Preferences::default(), &[account("u1", "Work", false)]);
        let heads: Vec<&str> = alone.iter().filter(|row| row.head).map(|row| row.title.as_str()).collect();
        assert!(!heads.contains(&"Sync"), "Sync tells accounts apart: with one account it has nothing, and is no tab");
    }

    #[test]
    fn default_calendar_chooses_among_the_calendars_it_may_write_to_and_secondary_zone_is_a_picker() {
        let mut work = account("u1", "Work", false);
        work.calendars = vec![("c1".to_owned(), "Personal".to_owned()), ("c2".to_owned(), "Family".to_owned())];
        let mut settings = settings();
        settings.default_calendar = Some("c2".to_owned());
        settings.secondary_zone = Some("America/New_York".to_owned());
        work.proton = Some(settings);
        let all = made(&Preferences::default(), &[work.clone()]);
        let calendar = all.iter().find(|row| row.key == "set:default-calendar").expect("Default Calendar is on the Mac's Calendar page");
        assert_eq!((calendar.page.as_str(), calendar.group.as_str()), ("calendar", "Calendars"));
        let Control::Choice { options, selected } = &calendar.slots[0].control else { panic!("a choice") };
        assert_eq!(options.iter().map(|each| each.title.as_str()).collect::<Vec<_>>(), ["Personal", "Family"]);
        assert_eq!(selected, "c2");
        // No calendar chosen at Proton, or one the person may no longer write to: the first, where new events go now.
        work.proton.as_mut().expect("read").default_calendar = Some("gone".to_owned());
        let all = made(&Preferences::default(), &[work.clone()]);
        let Control::Choice { selected, .. } = &all.iter().find(|row| row.key == "set:default-calendar").expect("row").slots[0].control else {
            panic!("a choice")
        };
        assert_eq!(selected, "c1");
        // None listed (not read): the row says so, as any Proton setting not read yet.
        work.calendars.clear();
        let all = made(&Preferences::default(), &[work.clone()]);
        assert_eq!(all.iter().find(|row| row.key == "set:default-calendar").expect("row").slots[0].control, Control::Note { words: NOT_READ.to_owned() });

        let zone = all.iter().find(|row| row.key == "set:secondary-zone").expect("Secondary Time Zone is on the Mac's Calendar page");
        let Control::Zone { zone, words, change } = &zone.slots[0].control else { panic!("a zone") };
        assert_eq!((zone.as_str(), change.as_str()), ("America/New_York", "Change…"));
        assert!(words.starts_with("New York · UTC-0"), "{words}");
    }

    #[test]
    fn a_zone_or_a_calendar_chosen_is_written_to_proton_as_its_setting() {
        assert_eq!(proton_setting(SettingId::DefaultCalendar, &Value::Choice("c2".to_owned())), Some(ProtonSetting::DefaultCalendar("c2".to_owned())));
        // Proton keeps a zone under its own name: the web calendar's list has no "Etc/UTC".
        assert_eq!(proton_setting(SettingId::SecondaryZone, &Value::Choice("Europe/Copenhagen".to_owned())), Some(ProtonSetting::SecondaryZone("Europe/Copenhagen".to_owned())));
        assert_eq!(proton_setting(SettingId::SecondaryZone, &Value::Switch(true)), None);
    }

    #[test]
    fn go_to_names_the_page_the_setting_and_the_account() {
        assert_eq!(go_to_target("set:forget-go-to").as_deref(), Some("privacy|forget-go-to|"));
        assert_eq!(go_to_target("set:default-calendar:u1").as_deref(), Some("calendar|default-calendar|u1"));
        assert_eq!(go_to_target("cmd:archive"), None);
    }

    #[test]
    fn forget_what_go_to_has_learned_asks_first_on_the_mac_too() {
        let all = made(&Preferences::default(), &[account("u1", "Work", false)]);
        let forget = all.iter().find(|row| row.key == "set:forget-go-to").expect("on the Mac's Privacy page");
        assert_eq!((forget.page.as_str(), forget.group.as_str()), ("privacy", "Go To"));
        let Control::Button { title, destructive, asks: Some(question), .. } = &forget.slots[0].control else { panic!("a button that asks") };
        assert_eq!((title.as_str(), *destructive), ("Forget…", true));
        assert_eq!((question.title.as_str(), question.confirm.as_str(), question.cancel.as_str()), ("Forget What Go To Has Learned?", "Forget", "Cancel"));
    }

    #[test]
    fn every_row_is_a_page_head_or_has_a_control_and_a_known_page() {
        let all = made(&Preferences::default(), &[account("u1", "Work", false), account("u2", "Home", true)]);
        let known: Vec<&str> = Page::ALL.iter().map(|page| page.key()).collect();
        for row in &all {
            assert!(known.contains(&row.page.as_str()), "{}", row.key);
            assert_eq!(row.head, row.slots.is_empty(), "{}: a head has no control, a setting has one", row.key);
        }
        let mut keys: Vec<&str> = all.iter().map(|row| row.key.as_str()).collect();
        keys.sort_unstable();
        let before = keys.len();
        keys.dedup();
        assert_eq!(before, keys.len(), "every row's key is its own");
    }

    #[test]
    fn a_setting_is_titled_by_the_catalog_and_proton_ones_say_so() {
        let all = made(&Preferences::default(), &[account("u1", "Work", false)]);
        let find = |key: &str| all.iter().find(|row| row.key == key).unwrap_or_else(|| panic!("{key}"));
        let reading = find("set:newest-first");
        assert_eq!(reading.title, "Show Newest Message at the Top");
        assert_eq!(reading.group, "Reading");
        assert_eq!(reading.proton, None, "Cera's own: nothing said");
        let conversations = find("set:conversations");
        assert_eq!(conversations.proton.as_deref(), Some(PROTON_NOTE));
        assert_eq!(conversations.slots.len(), 1);
        assert_eq!(conversations.slots[0].account.as_deref(), Some("u1"));
        assert_eq!(conversations.slots[0].label, None, "one account: no label to tell it from another");
    }

    #[test]
    fn with_two_accounts_a_proton_setting_has_a_control_for_each_labelled() {
        let all = made(&Preferences::default(), &[account("u1", "Work", false), account("u2", "Home", false)]);
        let row = all.iter().find(|row| row.key == "set:undo-send").expect("Undo Send");
        let labels: Vec<_> = row.slots.iter().map(|slot| slot.label.as_deref()).collect();
        assert_eq!(labels, [Some("Work"), Some("Home")]);
        assert!(matches!(&row.slots[0].control, Control::Choice { selected, .. } if selected == "10"));
    }

    #[test]
    fn a_signed_out_account_has_no_proton_settings_and_is_offered_its_way_out() {
        let all = made(&Preferences::default(), &[account("u1", "Work", false), account("u2", "Home", true)]);
        let row = all.iter().find(|row| row.key == "set:conversations").expect("a setting");
        assert_eq!(row.slots.len(), 1, "only the account that is open");
        let titles: Vec<&str> = all.iter().filter(|row| row.key.starts_with("account:u2:")).map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["Signed Out", "Remove from This Computer…"]);
        let work: Vec<&SettingsRow> = all.iter().filter(|row| row.key.starts_with("account:u1:")).collect();
        assert_eq!(work.last().map(|row| row.title.as_str()), Some("Sign Out…"), "Sign Out… last and apart");
        // The account's page in GNOME's groups: its own rows untitled, then Mail Rules and Security, Sign Out… apart.
        let groups: Vec<&str> = work.iter().map(|row| row.group.as_str()).fold(Vec::new(), |mut runs, group| {
            if runs.last() != Some(&group) {
                runs.push(group);
            }
            runs
        });
        assert_eq!(groups, ["", "Mail Rules", "Security", ""]);
        // Each page's head names its run in the sidebar, the runs spaced apart.
        let runs: Vec<(&str, &str)> = all.iter().filter(|row| row.head).map(|row| (row.page.as_str(), row.group.as_str())).collect();
        assert!(runs.contains(&("accounts", "accounts")) && runs.contains(&("general", "accounts")) && runs.contains(&("mail", "mail")));
    }

    fn made_on_linux(preferences: &Preferences, accounts: &[AccountInput]) -> Vec<SettingsRow> {
        rows(&Inputs { platform: Platform::Linux, preferences, login: None, accounts, agents_connected: 0, proton: true, hour: &hour, agent_command: None, sync: None, system: None, meet: Default::default() })
    }

    /// Main Contacts Account (Preferences, Sync) shows with two accounts or more only, offers "The Account in Use" and
    /// each account by its label, and a change of it is kept as the account's key (none for "The Account in Use").
    #[test]
    fn save_contacts_in_shows_with_two_accounts_and_is_kept_by_account() {
        let one = made_on_linux(&Preferences::default(), &[account("u1", "Work", false)]);
        assert!(one.iter().all(|row| row.key != "set:save-contacts-in"), "one account: nothing to choose");
        let accounts = [account("u1", "Work", false), account("u2", "Private", false)];
        let two = made_on_linux(&Preferences::default(), &accounts);
        let row = two.iter().find(|row| row.key == "set:save-contacts-in").expect("the row");
        assert_eq!((row.page.as_str(), row.group.as_str(), row.title.as_str()), ("sync", "Between Your Accounts", "Main Contacts Account"));
        let Control::Choice { options, selected } = &row.slots[0].control else { panic!("a choice") };
        assert_eq!(options.iter().map(|choice| choice.title.as_str()).collect::<Vec<_>>(), ["The Account in Use", "Work", "Private"]);
        assert_eq!(selected, "", "The Account in Use until one is chosen");

        let chosen = set(&Preferences::default(), SettingId::SaveContactsIn, &Value::Choice("u2".to_owned())).expect("kept");
        assert_eq!(chosen.save_contacts_in.as_deref(), Some("u2"));
        let again = made_on_linux(&chosen, &accounts);
        let row = again.iter().find(|row| row.key == "set:save-contacts-in").expect("the row");
        assert!(matches!(&row.slots[0].control, Control::Choice { selected, .. } if selected == "u2"));
        let back = set(&chosen, SettingId::SaveContactsIn, &Value::Choice(String::new())).expect("kept");
        assert_eq!(back.save_contacts_in, None);
        assert!(follow(&Preferences::default(), &chosen).contacts_first && follow(&chosen, &back).contacts_first);
        assert!(!follow(&chosen, &chosen).contacts_first);
        // Go To finds it by name only where it shows.
        let named = |accounts: &[(String, String)]| crate::settings_rows::goto_rows_for(Platform::Linux, accounts).iter().any(|row| row.id == "set:save-contacts-in");
        assert!(named(&[("u1".to_owned(), "Work".to_owned()), ("u2".to_owned(), "Private".to_owned())]));
        assert!(!named(&[("u1".to_owned(), "Work".to_owned())]));
    }

    /// Signature in Replies and Forwards is a switch in Mail's Composing, on until turned off.
    #[test]
    fn the_signature_in_replies_is_a_switch_that_is_on() {
        let all = made_on_linux(&Preferences::default(), &[account("u1", "Work", false)]);
        let row = all.iter().find(|row| row.key == "set:signature-in-replies").expect("the row");
        assert_eq!((row.page.as_str(), row.group.as_str(), row.title.as_str()), ("mail", "Composing", "Signature in Replies and Forwards"));
        assert!(matches!(row.slots[0].control, Control::Switch { on: true, .. }));
        let off = set(&Preferences::default(), SettingId::SignatureInReplies, &Value::Switch(false)).expect("kept");
        assert!(!off.signature_in_replies);
    }

    #[test]
    fn sign_out_asks_with_the_default_on_cancel() {
        let all = made(&Preferences::default(), &[account("u1", "Work", false)]);
        let row = all.iter().find(|row| row.key == "account:u1:sign-out").expect("Sign Out…");
        let Control::Button { destructive, asks: Some(question), .. } = &row.slots[0].control else { panic!("a button that asks") };
        assert!(destructive);
        assert_eq!(question.title, "Sign out of Work?");
        assert_eq!(question.words, "Its mail, drafts not yet saved to Proton, and its keys leave this computer.");
        assert_eq!((question.confirm.as_str(), question.cancel.as_str()), ("Sign Out", "Cancel"));
    }

    #[test]
    fn a_proton_setting_not_read_says_so_rather_than_showing_a_value() {
        let all = made(&Preferences::default(), &[account("u1", "Work", false)]);
        let row = all.iter().find(|row| row.key == "set:meet-links-automatically").expect("a calendar setting");
        assert!(matches!(&row.slots[0].control, Control::Note { words } if words == NOT_READ));
    }

    #[test]
    fn open_at_login_is_the_platforms_and_where_approval_is_the_persons_it_says_so() {
        let mut inputs = Inputs {
            platform: Platform::Mac,
            preferences: &Preferences::default(),
            login: Some(LoginState { on: false, words: "off in System Settings".to_owned(), approve_in_settings: true }),
            accounts: &[],
            agents_connected: 0,
            proton: true,
            hour: &hour,
            agent_command: None,
            sync: None,
            system: None,
            meet: Default::default(),
        };
        let row = rows(&inputs).into_iter().find(|row| row.key == "set:open-at-login").expect("the row");
        let Control::Button { act, words, .. } = &row.slots[0].control else { panic!("a button") };
        assert_eq!(act.as_deref(), Some("open-login-items"));
        assert_eq!(words.as_deref(), Some("Open at Login is off in System Settings"));
        inputs.login = None;
        assert!(rows(&inputs).iter().all(|row| row.key != "set:open-at-login"), "no platform switch: no row");
    }

    fn with_system(system: &SystemPage) -> Vec<SettingsRow> {
        let accounts = [account("u1", "Work", false)];
        rows(&Inputs {
            platform: Platform::Mac,
            preferences: &Preferences::default(),
            login: None,
            accounts: &accounts,
            agents_connected: 0,
            proton: true,
            hour: &hour,
            agent_command: None,
            sync: None,
            system: Some(system),
            meet: Default::default(),
        })
    }

    /// Serve to Other Apps on the Mac: a switch, then for an account turned on the URL and username to copy, the
    /// password copied and never drawn, and New Password…, which asks first. The Sync page shows with one account.
    #[test]
    fn serve_to_other_apps_shows_what_to_give_an_app_and_never_draws_the_password() {
        let mut page = SystemPage {
            serve: vec![ServeAccount { user_id: "u1".into(), label: "Work".into(), on: false, credentials: None }],
            server_line: "Not running".into(),
            url: None,
            books: None,
            accounts: vec![("u1".into(), "Work".into())],
            ..SystemPage::default()
        };
        let off = with_system(&page);
        assert!(off.iter().any(|row| row.key == "page:sync"), "the page shows with one account");
        let switch = off.iter().find(|row| row.key == "set:serve-to-other-apps").expect("the switch");
        assert_eq!(switch.slots[0].control, Control::Switch { on: false, words: None });
        assert_eq!(switch.meaning, crate::dav::local::ABOUT);
        assert!(off.iter().all(|row| !row.key.starts_with("set:serve-server")), "nothing more while off");

        page.serve[0].on = true;
        page.serve[0].credentials = Some(("cera-abc".into(), "abcd-efgh".into()));
        page.url = Some("http://localhost:8232/dav/".into());
        let on = with_system(&page);
        let find = |key: &str| on.iter().find(|row| row.key == key).unwrap_or_else(|| panic!("{key}"));
        let Control::Button { act, words, .. } = &find("set:serve-server:u1").slots[0].control else { panic!("a copy") };
        assert_eq!((act.as_deref(), words.as_deref()), (Some("copy-command"), Some("http://localhost:8232/dav/")));
        let Control::Button { act, words, .. } = &find("set:serve-password:u1").slots[0].control else { panic!("a copy") };
        assert_eq!((act.as_deref(), words.as_deref()), (Some("copy-secret"), Some("abcd-efgh")), "copied, never drawn");
        let renew = find("set:serve-new-password:u1");
        assert_eq!(renew.setting, system_settings::NEW_PASSWORD);
        let Control::Button { asks: Some(question), .. } = &renew.slots[0].control else { panic!("asks first") };
        assert_eq!(question.title, crate::dav::local::NEW_PASSWORD_TITLE);

        page.url = None;
        page.server_line = "Another program holds port 8232".into();
        let held = with_system(&page);
        let server = held.iter().find(|row| row.key == "set:serve-server:u1").expect("the server row");
        assert_eq!(server.slots[0].control, Control::Note { words: "Another program holds port 8232".into() });
    }

    /// Contacts from the System on the Mac: the person is asked only by Show Address Books…; a book off is offered with
    /// what it does said first; a book synced says its line and holds what waits for the person.
    #[test]
    fn contacts_from_the_system_ask_first_and_show_what_waits() {
        use crate::system_contacts::{State, SystemBook};
        let mut page = SystemPage { books: Some(BooksShown::Ask), accounts: vec![("u1".into(), "Work".into())], ..SystemPage::default() };
        let asking = with_system(&page);
        let head = asking.iter().find(|row| row.key == "set:system-contacts").expect("the group's row");
        assert_eq!(head.setting, system_settings::BOOKS_ASK);
        assert!(matches!(&head.slots[0].control, Control::Button { title, .. } if title == crate::system_contacts::SHOW_BOOKS));

        let book = |id: &str, name: &str| SystemBook { id: id.into(), name: name.into(), place: String::new() };
        let conflict_state = State {
            held: (1..=6).map(|n| (format!("c{n}"), format!("Person {n}"))).collect(),
            line: Some("In step: 3 contacts".into()),
            ..State::default()
        };
        page.books = Some(BooksShown::Read(vec![
            BookRow { book: book("_local", "On My Mac"), into: None, state: State::default(), synced_before: false },
            BookRow { book: book("icloud", "iCloud"), into: Some(("u1".into(), "Work".into())), state: conflict_state, synced_before: false },
            BookRow { book: book("work", "Work"), into: Some(("u1".into(), "Work".into())), state: State::default(), synced_before: false },
            BookRow { book: book("home", "Home"), into: Some(("u1".into(), "Work".into())), state: State::default(), synced_before: true },
        ]));
        let read = with_system(&page);
        let off = read.iter().find(|row| row.key == "set:system-book:0").expect("the first book");
        assert_eq!(off.setting, "system-book:choose:_local");
        assert_eq!(off.meaning, "Off");
        let Control::Button { title, asks: Some(question), .. } = &off.slots[0].control else { panic!("asks first") };
        assert_eq!(title, "Sync…");
        assert_eq!(question.title, "Sync “On My Mac” into Proton?");
        assert_eq!(question.confirm, crate::system_contacts::SYNC_CONTACTS);

        let on = read.iter().find(|row| row.key == "set:system-book:1").expect("the second book");
        assert_eq!((on.setting.as_str(), on.meaning.as_str()), ("system-book:stop:icloud", "In step: 3 contacts"));
        // After a start with no run yet, a book that synced at an earlier start waits for its next sync, not its first.
        let waiting = |at: usize| read.iter().find(|row| row.key == format!("set:system-book:{at}")).expect("the book").meaning.clone();
        assert_eq!(waiting(2), "Waiting for the first sync");
        assert_eq!(waiting(3), "Waiting for the next sync");
        let held = read.iter().find(|row| row.key == "set:system-book:1:held").expect("the deletions waiting");
        assert_eq!(held.title, "6 contacts were deleted from this address book");
        let Control::Button { destructive: true, asks: Some(question), .. } = &held.slots[0].control else { panic!("Delete… asks") };
        assert_eq!(question.title, "Delete 6 Contacts from Proton?");
    }

    #[test]
    fn keep_running_is_the_macs_title_and_follows_the_setting() {
        let off = Preferences { run_in_background: false, ..Preferences::default() };
        let all = made(&off, &[]);
        let row = all.iter().find(|row| row.key == "set:keep-running").expect("the row");
        assert_eq!(row.title, "Keep Running in the Background");
        assert_eq!(row.slots[0].control, Control::Switch { on: false, words: None });
        assert!(all.iter().all(|row| row.key != "set:run-in-background"), "GNOME's title is GNOME's");
    }

    #[test]
    fn ai_agents_says_how_many_are_connected_and_which_accounts_they_see() {
        let on = Preferences { ai_agents: true, ..Preferences::default() };
        let accounts = [account("u1", "Work", false), AccountInput { agents_see: true, ..account("u2", "Home", false) }];
        let mut inputs = Inputs {
            platform: Platform::Mac,
            preferences: &on,
            login: None,
            accounts: &accounts,
            agents_connected: 2,
            proton: true,
            hour: &hour,
            agent_command: Some("tool --mcp"),
            sync: None,
            system: None,
            meet: Default::default(),
        };
        let all = rows(&inputs);
        let note = |key: &str| match &all.iter().find(|row| row.key == key).expect(key).slots[0].control {
            Control::Note { words } => words.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(note("agents:connected"), "2 agents are connected.");
        assert_eq!(all.iter().find(|row| row.key == "agents:u2").map(|row| row.slots[0].control.clone()), Some(switch(true)));
        assert_eq!(all.iter().find(|row| row.key == "agents:u1").map(|row| row.slots[0].control.clone()), Some(switch(false)));
        assert!(all.iter().any(|row| row.key == "agents:command"));
        let off = Preferences::default();
        inputs.preferences = &off;
        let all = rows(&inputs);
        assert!(all.iter().all(|row| !row.key.starts_with("agents:u")), "no accounts to choose while agents are not allowed in");
    }

    #[test]
    fn a_cera_setting_changes_the_file_and_names_what_follows() {
        let now = Preferences::default();
        let after = set(&now, SettingId::AiAgents, &Value::Switch(true)).expect("a switch");
        assert!(after.ai_agents);
        assert_eq!(follow(&now, &after), Follow { agents: Some(true), ..Follow::default() });
        let after = set(&now, SettingId::SenderAvatars, &Value::Switch(true)).expect("a switch");
        assert_eq!(follow(&now, &after), Follow { avatars: Some(true), ..Follow::default() });
        let after = set(&now, SettingId::AfterMove, &Value::Choice("previous".to_owned())).expect("a choice");
        assert_eq!(after.after_move, pref::AfterMove::Previous);
        assert!(follow(&now, &after).is_none(), "read where it is used");
        assert!(set(&now, SettingId::AfterMove, &Value::Choice("sideways".to_owned())).is_err());
        assert!(set(&now, SettingId::AfterMove, &Value::Switch(true)).is_err(), "a value of another kind");
        assert!(set(&now, SettingId::Conversations, &Value::Switch(true)).is_err(), "Proton's is not set here");
    }

    #[test]
    fn the_day_keeps_its_start_before_its_end() {
        let now = Preferences::default();
        let later = set(&now, SettingId::DayStarts, &Value::Choice("20".to_owned())).expect("an hour");
        assert_eq!((later.day_starts, later.day_ends), (20, 21), "the end moves past the start");
        let earlier = set(&now, SettingId::DayEnds, &Value::Choice("6".to_owned())).expect("an hour");
        assert_eq!((earlier.day_starts, earlier.day_ends), (5, 6), "the start moves before the end");
        assert!(set(&now, SettingId::DayStarts, &Value::Choice("24".to_owned())).is_err());
        assert!(set(&now, SettingId::DaysPerWeek, &Value::Choice("6".to_owned())).is_err());
    }

    #[test]
    fn every_choice_the_rows_offer_is_one_the_setting_takes() {
        let now = Preferences::default();
        let all = made(&now, &[]);
        let mut tried = 0;
        for row in &all {
            let Some(key) = row.key.strip_prefix("set:") else { continue };
            let Some(id) = SettingId::parse(key) else { continue };
            let Some(Slot { control: Control::Choice { options, selected }, .. }) = row.slots.first() else { continue };
            assert!(options.iter().any(|choice| &choice.key == selected), "{key}: the value now is one of its choices");
            for choice in options {
                set(&now, id, &Value::Choice(choice.key.clone())).unwrap_or_else(|why| panic!("{key} {}: {why}", choice.key));
                tried += 1;
            }
        }
        assert!(tried > 20, "choices were tried: {tried}");
    }

    #[test]
    fn a_proton_setting_is_set_to_what_the_control_says() {
        assert_eq!(proton_setting(SettingId::UndoSend, &Value::Choice("20".to_owned())), Some(ProtonSetting::UndoSendSeconds(20)));
        assert_eq!(proton_setting(SettingId::NewMessageFormat, &Value::Choice("plain".to_owned())), Some(ProtonSetting::PlainText(true)));
        assert_eq!(
            proton_setting(SettingId::WeekStart, &Value::Choice("monday".to_owned())),
            Some(ProtonSetting::WeekStart(Some(jiff::civil::Weekday::Monday)))
        );
        assert_eq!(proton_setting(SettingId::WeekStart, &Value::Choice("system".to_owned())), Some(ProtonSetting::WeekStart(None)));
        assert_eq!(proton_setting(SettingId::BlockTrackers, &Value::Switch(true)), Some(ProtonSetting::BlockTrackers(true)));
        assert_eq!(proton_setting(SettingId::BlockTrackers, &Value::Choice("x".to_owned())), None);
        assert_eq!(proton_setting(SettingId::KeepRunning, &Value::Switch(true)), None);
    }

    #[test]
    fn a_page_with_nothing_built_on_the_platform_is_left_out() {
        let linux: Vec<&str> = pages(Platform::Linux).into_iter().map(Page::key).collect();
        assert!(!linux.is_empty());
        assert!(pages(Platform::Mac).contains(&Page::Notifications), "the Mac's reminders and invitations are on it");
        assert!(!pages(Platform::Mac).contains(&Page::Shortcuts), "Shortcuts Outside Cera is GNOME's");
    }

    #[test]
    fn the_macs_app_icon_is_three_pictures_for_each_style_and_a_wax_kept_as_chosen() {
        let rows = made(&Preferences::default(), &[]);
        let light = rows.iter().find(|row| row.key == "set:app-icon-light").expect("App Icon in the Light Style");
        let Control::Pictures { options, selected } = &light.slots[0].control else { panic!("pictures: {light:?}") };
        assert_eq!(selected, "ivory", "Ivory until chosen");
        let images: Vec<(&str, &str)> = options.iter().map(|each| (each.image.as_str(), each.dev_image.as_str())).collect();
        assert_eq!(
            images,
            [("AppIconImage-ivory", "AppIconImageDev-ivory"), ("AppIconImage-ink", "AppIconImageDev-ink"), ("AppIconImage-red", "AppIconImageDev-red")]
        );
        assert!(rows.iter().any(|row| row.key == "set:seal-wax") && rows.iter().all(|row| row.key != "set:app-icon-frame"), "the Mac keeps the rounded square");

        // A violet wax shows on the grounds that take it, and a choice is kept for its style alone.
        let after = set(&Preferences::default(), SettingId::SealWax, &Value::Choice("violet".into())).expect("a wax");
        let after = set(&after, SettingId::AppIconDark, &Value::Choice("ink".into())).expect("a ground");
        let rows = made(&after, &[]);
        let Control::Pictures { options, selected } = &rows.iter().find(|row| row.key == "set:app-icon-dark").expect("dark").slots[0].control else { panic!("pictures") };
        assert_eq!(selected, "ink");
        assert_eq!(options.iter().map(|each| each.image.as_str()).collect::<Vec<_>>(), ["AppIconImage-ivory-violet", "AppIconImage-ink-violet", "AppIconImage-red"]);
        let Control::Pictures { selected, .. } = &rows.iter().find(|row| row.key == "set:app-icon-light").expect("light").slots[0].control else { panic!("pictures") };
        assert_eq!(selected, "ivory");
        assert!(set(&after, SettingId::AppIconLight, &Value::Choice("green".into())).is_err());
    }

    #[test]
    fn new_mail_has_a_choice_for_each_account_and_folder_switches_only_for_inbox_and_chosen_folders() {
        use crate::notify::{Choices, NewMail};
        let mut work = account("u1", "Work", false);
        work.new_mail = Some(NewMailInput { choices: Choices::default(), places: vec![(7, "Receipts".into()), (9, "Work / Clients".into())] });
        let mut home = account("u2", "Home", false);
        home.new_mail = Some(NewMailInput {
            choices: Choices { new_mail: NewMail::InboxAndChosen, chosen: [9].into() },
            places: vec![(9, "Family".into())],
        });
        let rows = made(&Preferences::default(), &[work, home]);
        let new_mail = rows.iter().find(|row| row.key == "set:new-mail-notifies").expect("New Mail");
        assert_eq!(new_mail.slots.iter().map(|slot| slot.label.as_deref()).collect::<Vec<_>>(), [Some("Work"), Some("Home")]);
        let places: Vec<(&str, &str, bool)> = rows
            .iter()
            .filter(|row| row.group.starts_with("Chosen Folders"))
            .map(|row| (row.group.as_str(), row.title.as_str(), matches!(row.slots[0].control, Control::Switch { on: true, .. })))
            .collect();
        assert_eq!(places, [("Chosen Folders · Home", "Family", true)], "only Home chose folders");
    }

    #[test]
    fn copy_contacts_to_says_where_each_account_stands_and_its_options_show_only_while_a_copy_is_on() {
        use crate::contacts::bond::page::{Between, Follower, Main, On, State, SyncPage};
        use crate::contacts::bond::{Phase, Progress};
        let page = |state: State| SyncPage {
            between: Some(Between {
                main: Some(Main { user_id: "u1".into(), label: "Private".into(), contacts: 400 }),
                followers: vec![Follower { user_id: "u2".into(), label: "Work".into(), contacts: 12, own: 12, state }],
                backups: Vec::new(),
            }),
            doing: Default::default(),
        };
        let rows_of = |sync: &SyncPage| {
            let accounts = [account("u1", "Private", false), account("u2", "Work", false)];
            rows(&Inputs {
                platform: Platform::Mac,
                preferences: &Preferences::default(),
                login: None,
                accounts: &accounts,
                agents_connected: 0,
                proton: true,
                hour: &hour,
                agent_command: None,
                sync: Some(sync),
                system: None,
                meet: Default::default(),
            })
        };
        let off = rows_of(&page(State::Off { copies_found: 0 }));
        let copy = off.iter().find(|row| row.key == "set:copy-contacts-to").expect("Copy Contacts To");
        assert_eq!((copy.title.as_str(), copy.meaning.as_str()), ("Work", "Off"));
        assert!(matches!(&copy.slots[0].control, Control::Button { title, act: Some(act), .. } if title == "Turn On…" && act == "open:copy"), "{copy:?}");
        assert_eq!(copy.slots[0].account.as_deref(), Some("u2"), "the form is opened for the follower");
        assert!(off.iter().all(|row| row.key != "set:contacts-added-outside" && row.key != "set:copy-encryption-keys"), "options only while a copy is on");

        let progress = Progress { phase: Some(Phase::Following), copied: 400, total: 400, brought: 0, to_bring: 0, changed_outside: Vec::new(), refused: Vec::new() };
        let on = State::On(Box::new(On {
            phase: Phase::Following,
            progress,
            line: "In step: 400 contacts".into(),
            fraction: None,
            changed_outside: None,
            added: Vec::new(),
            added_line: None,
            refused: Vec::new(),
        }));
        let on = rows_of(&page(on));
        let outside = on.iter().find(|row| row.key == "set:contacts-added-outside").expect("When a Contact Is Added Outside Cera");
        let Control::Choice { options, selected } = &outside.slots[0].control else { panic!("a choice") };
        assert_eq!(options.iter().map(|each| each.title.as_str()).collect::<Vec<_>>(), ["Ask", "Move to Private", "Delete"]);
        assert_eq!(selected, "ask");
        assert!(on.iter().any(|row| row.key == "set:copy-encryption-keys"));
        let copy = on.iter().find(|row| row.key == "set:copy-contacts-to").expect("Copy Contacts To");
        assert_eq!(copy.meaning, "In step: 400 contacts");
        assert!(matches!(&copy.slots[0].control, Control::Button { title, act: Some(act), .. } if title == "Turn Off…" && act == "open:copy-off"), "{copy:?}");
        let after = set(&Preferences::default(), SettingId::ContactsAddedOutside, &Value::Choice("move-to-main".into())).expect("kept");
        assert_eq!(after.contacts_added_outside, crate::contacts::bond::Outside::MoveToMain);
    }
    #[test]
    fn search_message_content_is_a_switch_while_off_and_while_on_says_how_far_with_pause_and_asks_before_turning_off() {
        use crate::content_search::{ContentState, Phase};
        let state = |phase, fetched| ContentState { phase, fetched, total: Some(10_000), indexed: fetched, size: 12_400_000, stopped: None };
        let mut work = account("a", "Work", false);
        let preferences = Preferences::default();
        work.content = Some(state(Phase::Off, 0));
        let off = made(&preferences, std::slice::from_ref(&work));
        let row = off.iter().find(|row| row.key == "set:search-content").expect("Search Message Content");
        assert!(matches!(row.slots[0].control, Control::Switch { on: false, .. }));
        assert!(!off.iter().any(|row| row.key.ends_with("search-content-status")), "nothing to say while off");

        work.content = Some(state(Phase::Downloading, 4_210));
        let on = made(&preferences, std::slice::from_ref(&work));
        let row = on.iter().find(|row| row.key == "set:search-content").expect("row");
        match &row.slots[0].control {
            Control::Button { title, destructive, asks, .. } => {
                assert_eq!(title, "Turn Off…");
                assert!(*destructive);
                assert_eq!(asks.as_ref().map(|asks| asks.title.as_str()), Some("Delete the Index?"));
            }
            other => panic!("not a button: {other:?}"),
        }
        let status = on.iter().find(|row| row.key == "account:a:search-content-status").expect("status");
        assert_eq!(status.title, "Downloading messages: 4,210 of 10,000");
        assert!(status.meaning.ends_with("12.4 MB"), "{}", status.meaning);
        let pause = on.iter().find(|row| row.key == "account:a:search-content-pause").expect("pause");
        assert!(matches!(&pause.slots[0].control, Control::Button { title, .. } if title == "Pause"));

        work.content = Some(state(Phase::Paused, 4_210));
        let paused = made(&preferences, std::slice::from_ref(&work));
        let pause = paused.iter().find(|row| row.key == "account:a:search-content-pause").expect("pause");
        assert!(matches!(&pause.slots[0].control, Control::Button { title, .. } if title == "Resume"));

        work.content = Some(state(Phase::Done, 10_000));
        let done = made(&preferences, std::slice::from_ref(&work));
        assert!(!done.iter().any(|row| row.key.ends_with("search-content-pause")), "nothing to pause when done");
    }

}

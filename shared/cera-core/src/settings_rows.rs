//! The settings Go To finds by name (DESIGN.md, "Go To and the keyboard": "Settings are found by name and open their
//! page with the row highlighted"), as Vox Nubis's catalog of the same name: one row per setting a person would look
//! for in Preferences (GNOME) or Settings (the Mac), with its page, its group, its title as the row shows it, a few
//! keywords, whose it is (Cera's own, kept on this computer, or Proton's, kept in each account at Proton) and the
//! platforms it is on. Data only: each app names its window's rows by these ids and opens its window at one.
//!
//! Keywords follow Go To's rules for aliases: words people use for the setting, at most three, none shorter than three
//! letters, never another row's title or keyword nor a command's title (`cera_core::commands`).

use crate::commands::Platform;
use crate::goto::{Row, RowKind};

const LINUX: &[Platform] = &[Platform::Linux];
const MAC: &[Platform] = &[Platform::Mac];
const BOTH: &[Platform] = &[Platform::Linux, Platform::Mac];

/// A page of Preferences, in the GNOME sidebar's order (DESIGN.md, "Settings and Preferences"). A page shows only
/// once it holds something built; [`Page::shown_on_linux`] says which do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Accounts,
    General,
    Mail,
    Calendar,
    Notifications,
    Privacy,
    Appearance,
    Agents,
}

impl Page {
    pub const ALL: [Page; 8] =
        [Page::Accounts, Page::General, Page::Mail, Page::Calendar, Page::Notifications, Page::Privacy, Page::Appearance, Page::Agents];

    /// Its stable name: the window's page, and where Go To opens it.
    pub fn key(self) -> &'static str {
        match self {
            Page::Accounts => "accounts",
            Page::General => "general",
            Page::Mail => "mail",
            Page::Calendar => "calendar",
            Page::Notifications => "notifications",
            Page::Privacy => "privacy",
            Page::Appearance => "appearance",
            Page::Agents => "agents",
        }
    }

    /// Its title in GNOME's sidebar.
    pub fn title(self) -> &'static str {
        match self {
            Page::Accounts => "Accounts",
            Page::General => "General",
            Page::Mail => "Mail",
            Page::Calendar => "Calendar",
            Page::Notifications => "Notifications",
            Page::Privacy => "Privacy and Security",
            Page::Appearance => "Appearance",
            Page::Agents => "AI Agents",
        }
    }

    /// Whether GNOME's window shows it in this build: Accounts (the accounts, Add Account…), General (Run in
    /// Background, Open at Login and the top bar's icon), Mail, Calendar, Notifications and Privacy and Security. The
    /// others wait for what they hold: Appearance for App Icon, AI Agents for the MCP server.
    pub fn shown_on_linux(self) -> bool {
        matches!(self, Page::Accounts | Page::General | Page::Mail | Page::Calendar | Page::Notifications | Page::Privacy)
    }
}

/// Whose a setting is (DESIGN.md, principle 4): Cera's own, kept on this computer (`cera_core::preferences`), or
/// Proton's, read from and written to each account at Proton (`cera_core::settings`), the same on every device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Cera,
    Proton,
}

macro_rules! setting_ids {
    ($($variant:ident = $key:literal,)*) => {
        /// A setting's stable id. Its [`key`](SettingId::key) names the row's widget and is Go To's row id
        /// (`set:<key>`), so it never changes once released.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum SettingId {
            $($variant,)*
        }

        impl SettingId {
            pub const ALL: &'static [SettingId] = &[$(SettingId::$variant,)*];

            pub fn key(self) -> &'static str {
                match self {
                    $(SettingId::$variant => $key,)*
                }
            }

            pub fn parse(key: &str) -> Option<SettingId> {
                match key {
                    $($key => Some(SettingId::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

setting_ids! {
    GetBetaVersions = "get-beta-versions",
    RunInBackground = "run-in-background",
    ShowInTopBar = "show-in-top-bar",
    OpenAtLogin = "open-at-login",
    UnreadCount = "unread-count",
    TopBarColour = "top-bar-colour",
    NewestFirst = "newest-first",
    AfterMove = "after-move",
    MarkRead = "mark-read",
    DarkBackgrounds = "dark-backgrounds",
    MessageZoom = "message-zoom",
    ListDensity = "list-density",
    HoverActions = "hover-actions",
    Conversations = "conversations",
    SenderImages = "sender-images",
    DefaultReply = "default-reply",
    ReplyInWindow = "reply-in-window",
    UndoSend = "undo-send",
    SignExternal = "sign-external",
    AttachPublicKey = "attach-public-key",
    NewMessageFormat = "new-message-format",
    RemoteContent = "remote-content",
    EmbeddedImages = "embedded-images",
    BlockTrackers = "block-trackers",
    AskLinks = "ask-links",
    UsageDiagnostics = "usage-diagnostics",
    ForgetGoTo = "forget-go-to",
    SearchContent = "search-content",
    WeekNumbers = "week-numbers",
    CalendarsOnEveryDevice = "calendars-on-every-device",
    ShowDeclined = "show-declined",
    DefaultCalendar = "default-calendar",
    WeekStart = "week-start",
    DaysPerWeek = "days-per-week",
    DayStarts = "day-starts",
    DayEnds = "day-ends",
    SecondaryZoneShown = "secondary-zone-shown",
    SecondaryZone = "secondary-zone",
    InvitationsAutomatically = "invitations-automatically",
    MeetLinksAutomatically = "meet-links-automatically",
    BlockedSenders = "blocked-senders",
    NewMailNotifies = "new-mail-notifies",
    RemindersNotify = "reminders-notify",
    InvitationsNotify = "invitations-notify",
}

/// A setting Go To finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingRow {
    pub id: SettingId,
    pub page: Page,
    /// The group on its page, as the window titles it.
    pub group: &'static str,
    /// The row's title, the same in the window and in Go To.
    pub title: &'static str,
    /// What it means, for the window's second line.
    pub meaning: &'static str,
    /// Words that find it, comma separated.
    pub keywords: &'static str,
    pub owner: Owner,
    pub platforms: &'static [Platform],
}

/// The groups, as the window titles them.
pub const READING: &str = "Reading";
pub const COMPOSING: &str = "Composing";
pub const LIST: &str = "List";
pub const MESSAGES: &str = "Messages";
pub const LINKS: &str = "Links";
pub const PROTON: &str = "Proton";
pub const GO_TO: &str = "Go To";
pub const MESSAGE_CONTENT: &str = "Message Content";
pub const UPDATES: &str = "Updates";
pub const VIEW: &str = "View";
pub const CALENDARS: &str = "Calendars";
pub const TIME_ZONE: &str = "Time Zone";
pub const INVITATIONS: &str = "Invitations";
pub const BACKGROUND: &str = "Background";
pub const TOP_BAR: &str = "Top Bar";
pub const BLOCKED_SENDERS: &str = "Blocked Senders";
pub const MAIL: &str = "Mail";
pub const CALENDAR: &str = "Calendar";

const fn row(id: SettingId, page: Page, group: &'static str, title: &'static str, owner: Owner) -> SettingRow {
    SettingRow { id, page, group, title, meaning: "", keywords: "", owner, platforms: BOTH }
}

/// Every setting Go To finds, page by page in GNOME's order.
pub const ROWS: &[SettingRow] = &[
    SettingRow {
        meaning: "New builds before they are released, as they are tested",
        keywords: "beta, prerelease, channel",
        platforms: MAC,
        ..row(SettingId::GetBetaVersions, Page::General, UPDATES, "Get Beta Versions", Owner::Cera)
    },
    SettingRow {
        meaning: "Closing the last window keeps Cera running, for its notifications and the top bar icon",
        keywords: "background, close, keep running",
        platforms: LINUX,
        ..row(SettingId::RunInBackground, Page::General, BACKGROUND, "Run in Background", Owner::Cera)
    },
    SettingRow {
        meaning: "The icon with your next event, unread mail and the windows; the desktop needs a tray for it",
        keywords: "tray, status icon, indicator",
        platforms: LINUX,
        ..row(SettingId::ShowInTopBar, Page::General, TOP_BAR, "Show in Top Bar", Owner::Cera)
    },
    SettingRow {
        meaning: "Cera opens when you log in, with no window, and keeps checking your mail and calendar",
        keywords: "autostart, startup, login items",
        ..row(SettingId::OpenAtLogin, Page::General, BACKGROUND, "Open at Login", Owner::Cera)
    },
    SettingRow {
        meaning: "Which unread mail the top bar icon counts; the menu's Inbox line always says the Inbox's",
        keywords: "badge, dot, unread dot",
        platforms: LINUX,
        ..row(SettingId::UnreadCount, Page::General, TOP_BAR, "Unread Count", Owner::Cera)
    },
    SettingRow {
        meaning: "The envelope with its seal in colour, rather than the top bar's own colour",
        keywords: "color, symbolic, tint",
        platforms: LINUX,
        ..row(SettingId::TopBarColour, Page::General, TOP_BAR, "Colour Icon", Owner::Cera)
    },
    SettingRow {
        meaning: "Off, a conversation reads oldest first, from its first unread message",
        keywords: "order, oldest, chronological",
        ..row(SettingId::NewestFirst, Page::Mail, READING, "Show Newest Message at the Top", Owner::Cera)
    },
    SettingRow {
        meaning: "What is selected once messages leave the list",
        keywords: "after move, selection",
        ..row(SettingId::AfterMove, Page::Mail, READING, "After Archiving or Deleting", Owner::Cera)
    },
    SettingRow {
        meaning: "When a message opened is marked read",
        keywords: "unread, opened",
        ..row(SettingId::MarkRead, Page::Mail, READING, "Mark Messages as Read", Owner::Cera)
    },
    SettingRow {
        meaning: "In the dark style; off, messages keep their own light colours",
        keywords: "dark mode, night, colours",
        ..row(SettingId::DarkBackgrounds, Page::Mail, READING, "Use Dark Backgrounds for Messages", Owner::Cera)
    },
    SettingRow {
        meaning: "The size of message text, from 50% to 300%",
        keywords: "text size, font size, magnification",
        ..row(SettingId::MessageZoom, Page::Mail, READING, "Message Text Size", Owner::Cera)
    },
    SettingRow {
        meaning: "How tall the list's rows are: Comfortable has air and a larger picture, Compact fits more",
        keywords: "density, row height, spacing",
        ..row(SettingId::ListDensity, Page::Mail, LIST, "List Density", Owner::Cera)
    },
    SettingRow {
        meaning: "Buttons at a row's top right while the pointer is on it, up to three, always in the same order",
        keywords: "row buttons, quick actions, pointer",
        ..row(SettingId::HoverActions, Page::Mail, LIST, "Hover Actions", Owner::Cera)
    },
    SettingRow {
        meaning: "Off, each message is its own row; Snooze needs conversations",
        keywords: "conversation mode, threads, threading",
        ..row(SettingId::Conversations, Page::Mail, READING, "Group Messages into Conversations", Owner::Proton)
    },
    SettingRow {
        meaning: "Logos and website icons of senders checked as genuine; contacts' photos always show",
        keywords: "avatars, logos, pictures",
        ..row(SettingId::SenderImages, Page::Mail, READING, "Show Sender Images", Owner::Proton)
    },
    SettingRow {
        meaning: "What the conversation's Reply button does; the keys stay as they are",
        keywords: "reply button",
        ..row(SettingId::DefaultReply, Page::Mail, COMPOSING, "Default Reply", Owner::Cera)
    },
    SettingRow {
        meaning: "Off, a reply is written at the top of its conversation",
        keywords: "inline, pop out, separate",
        ..row(SettingId::ReplyInWindow, Page::Mail, COMPOSING, "Reply in a New Window", Owner::Cera)
    },
    SettingRow {
        meaning: "How long Proton holds a message sent, for Undo",
        keywords: "delay, unsend, take back",
        ..row(SettingId::UndoSend, Page::Mail, COMPOSING, "Undo Send", Owner::Proton)
    },
    SettingRow {
        meaning: "With PGP, so recipients outside Proton can check the message is yours",
        keywords: "pgp, signing",
        ..row(SettingId::SignExternal, Page::Mail, COMPOSING, "Sign Messages to Outside Recipients", Owner::Proton)
    },
    SettingRow {
        meaning: "A new message begins with your public key attached",
        keywords: "pgp key, openpgp",
        ..row(SettingId::AttachPublicKey, Page::Mail, COMPOSING, "Attach Public Key", Owner::Proton)
    },
    SettingRow {
        meaning: "What a new message begins as; the composer's menu switches one message",
        keywords: "plain text, rich text, html",
        ..row(SettingId::NewMessageFormat, Page::Mail, COMPOSING, "Format for New Messages", Owner::Proton)
    },
    SettingRow {
        meaning: "In the mini month, at the start of each week in Month, and in Week's title",
        keywords: "iso week, week number, numbering",
        ..row(SettingId::WeekNumbers, Page::Calendar, VIEW, "Show Week Numbers", Owner::Proton)
    },
    SettingRow {
        meaning: "Invitations you declined stay in the grid, faded; off, they are hidden",
        keywords: "declined invitations, rejected, hidden events",
        ..row(SettingId::ShowDeclined, Page::Calendar, VIEW, "Show Declined Events", Owner::Cera)
    },
    SettingRow {
        meaning: "Off, this computer keeps its own checks; on, a calendar shown or hidden here is shown or hidden in Proton's apps too",
        keywords: "visible calendars, calendar checks, display",
        ..row(SettingId::CalendarsOnEveryDevice, Page::Calendar, CALENDARS, "Show and Hide Calendars on Every Device", Owner::Cera)
    },
    SettingRow {
        meaning: "The day each week of the grids and the mini month begins with; the system's own until you choose",
        keywords: "first day, monday, sunday",
        ..row(SettingId::WeekStart, Page::Calendar, VIEW, "Week Starts On", Owner::Proton)
    },
    SettingRow {
        meaning: "Week shows the working week, Monday to Friday, or all seven days",
        keywords: "work week, five days, weekdays",
        ..row(SettingId::DaysPerWeek, Page::Calendar, VIEW, "Days per Week", Owner::Cera)
    },
    SettingRow {
        meaning: "Day and Week open scrolled to this hour, and the hours before it are tinted",
        keywords: "working hours, morning, first hour",
        ..row(SettingId::DayStarts, Page::Calendar, VIEW, "Day Starts", Owner::Cera)
    },
    SettingRow {
        meaning: "The hours after it are tinted in Day and Week",
        keywords: "evening, last hour, closing",
        ..row(SettingId::DayEnds, Page::Calendar, VIEW, "Day Ends", Owner::Cera)
    },
    SettingRow {
        meaning: "Day and Week add a second column of hours, in another time zone",
        keywords: "second clock, second ruler, two zones",
        ..row(SettingId::SecondaryZoneShown, Page::Calendar, TIME_ZONE, "Show a Secondary Time Zone", Owner::Proton)
    },
    SettingRow {
        meaning: "The zone of the second column of hours",
        keywords: "other zone, abroad, travel",
        ..row(SettingId::SecondaryZone, Page::Calendar, TIME_ZONE, "Secondary Time Zone", Owner::Proton)
    },
    SettingRow {
        meaning: "Where an event made without choosing a calendar goes",
        keywords: "new events, primary calendar, where events go",
        ..row(SettingId::DefaultCalendar, Page::Calendar, CALENDARS, "Default Calendar", Owner::Proton)
    },
    SettingRow {
        meaning: "An invitation is added to your calendar, marked as pending, rather than waiting in your mail",
        keywords: "auto add, pending, auto import",
        ..row(SettingId::InvitationsAutomatically, Page::Calendar, INVITATIONS, "Add Invitations Automatically", Owner::Proton)
    },
    SettingRow {
        meaning: "An event you make with guests gets a Proton Meet link when it is saved",
        keywords: "video call, meet link, conference",
        ..row(SettingId::MeetLinksAutomatically, Page::Calendar, INVITATIONS, "Add Proton Meet Links Automatically", Owner::Proton)
    },
    SettingRow {
        meaning: "Addresses Proton deletes the mail of before it reaches any mailbox; Unblock lets one write to you again",
        keywords: "blocklist, unblock, banned",
        ..row(SettingId::BlockedSenders, Page::Accounts, BLOCKED_SENDERS, "Blocked Senders", Owner::Proton)
    },
    SettingRow {
        meaning: "Which new mail shows a notification: the Inbox's, the Inbox's and chosen folders', or none",
        keywords: "notify, banner, popup",
        platforms: LINUX,
        ..row(SettingId::NewMailNotifies, Page::Notifications, MAIL, "New Mail", Owner::Cera)
    },
    SettingRow {
        meaning: "A notification at each reminder's time, with Join and Snooze, while Cera runs",
        keywords: "alarm, remind",
        platforms: LINUX,
        ..row(SettingId::RemindersNotify, Page::Notifications, CALENDAR, "Calendar Reminders", Owner::Cera)
    },
    SettingRow {
        meaning: "A notification when someone invites you to an event, with Accept, Maybe and Decline",
        keywords: "invite, rsvp",
        platforms: LINUX,
        ..row(SettingId::InvitationsNotify, Page::Notifications, CALENDAR, "New Invitations", Owner::Cera)
    },
    SettingRow {
        meaning: "Pictures and other content from the web, loaded as a message opens",
        keywords: "remote images, external images",
        ..row(SettingId::RemoteContent, Page::Privacy, MESSAGES, "Load Remote Content", Owner::Proton)
    },
    SettingRow {
        meaning: "Pictures sent inside a message, shown as it opens",
        keywords: "inline images, attached images",
        ..row(SettingId::EmbeddedImages, Page::Privacy, MESSAGES, "Load Embedded Images", Owner::Proton)
    },
    SettingRow {
        meaning: "Remote content comes through Proton's proxy, so senders cannot see if or when you opened their mail",
        keywords: "tracking, spy pixels, proxy",
        ..row(SettingId::BlockTrackers, Page::Privacy, MESSAGES, "Block Email Trackers", Owner::Proton)
    },
    SettingRow {
        meaning: "A suspicious link always asks, saying why",
        keywords: "phishing, url, confirm",
        ..row(SettingId::AskLinks, Page::Privacy, LINKS, "Ask Before Opening Links", Owner::Cera)
    },
    SettingRow {
        meaning: "Proton's reports from its apps, Cera included",
        keywords: "telemetry, crash reports, statistics",
        ..row(SettingId::UsageDiagnostics, Page::Privacy, PROTON, "Collect Usage Diagnostics", Owner::Proton)
    },
    SettingRow {
        meaning: "The order Go To and Move to… learned from what you picked, kept only on this computer",
        keywords: "history, ranking, learned",
        platforms: LINUX,
        ..row(SettingId::ForgetGoTo, Page::Privacy, GO_TO, "Forget What Go To Has Learned", Owner::Cera)
    },
    SettingRow {
        // What Cera does, on by default (docs/design/caching.md, step 5), in the plain words of Proton's web app's switch.
        meaning: "Cera keeps a copy of your messages on this computer so search can find their content. Turn this off to delete it",
        keywords: "body, full text, index",
        platforms: LINUX,
        ..row(SettingId::SearchContent, Page::Privacy, MESSAGE_CONTENT, "Search Message Content", Owner::Cera)
    },
];

impl SettingRow {
    pub fn of(id: SettingId) -> &'static SettingRow {
        ROWS.iter().find(|row| row.id == id).expect("every id has a row (`every_id_has_one_row`)")
    }

    pub fn keywords(&self) -> impl Iterator<Item = &'static str> {
        self.keywords.split(',').map(str::trim).filter(|word| !word.is_empty())
    }

    pub fn is_on(&self, platform: Platform) -> bool {
        self.platforms.contains(&platform)
    }

    /// Its row in Go To (rule 2): kind Setting, its place in Preferences on the second line (and "Proton" for a
    /// setting kept at Proton); Enter opens Preferences there, the row highlighted, and changes nothing.
    pub fn goto_row(&self) -> Row {
        let place = format!("{} · {}", self.page.title(), self.group);
        let detail = match self.owner {
            Owner::Cera => place,
            Owner::Proton => format!("{place} · Proton"),
        };
        Row::new(format!("set:{}", self.id.key()), RowKind::Setting, self.title).detail(Some(detail)).aliases(self.keywords())
    }
}

/// Go To's setting rows on `platform`, in the catalog's order: those on a page the platform's window shows.
pub fn goto_rows(platform: Platform) -> Vec<Row> {
    ROWS.iter()
        .filter(|row| row.is_on(platform) && (platform == Platform::Mac || row.page.shown_on_linux()))
        .map(SettingRow::goto_row)
        .collect()
}

/// The setting a Go To row names (`set:<key>`).
pub fn of_row(id: &str) -> Option<SettingId> {
    id.strip_prefix("set:").and_then(SettingId::parse)
}

/// What one of Proton's settings says over several accounts, for its row's second line: "On for every account", "Off
/// for every account", or each account's own ("On for Work, off for Private"), so a row never speaks as if there were
/// one account. `each` is each account's label with its value's words.
pub fn per_account(each: &[(String, String)]) -> String {
    let Some((_, first)) = each.first() else { return String::new() };
    if each.len() > 1 && each.iter().all(|(_, value)| value == first) {
        return format!("{first} for every account");
    }
    let parts: Vec<String> = each
        .iter()
        .enumerate()
        .map(|(at, (label, value))| {
            let value = if at == 0 { value.clone() } else { lowercase_first(value) };
            format!("{value} for {label}")
        })
        .collect();
    parts.join(", ")
}

/// A value's words in the middle of a line: "On" as "on", "10 Seconds" as it is.
fn lowercase_first(value: &str) -> String {
    let mut letters = value.chars();
    match letters.next() {
        Some(first) if first.is_alphabetic() && letters.clone().all(|letter| !letter.is_uppercase()) => {
            first.to_lowercase().chain(letters).collect()
        }
        _ => value.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::COMMANDS;

    #[test]
    fn every_id_has_one_row() {
        for id in SettingId::ALL {
            assert_eq!(ROWS.iter().filter(|row| row.id == *id).count(), 1, "{id:?}");
            assert_eq!(SettingId::parse(id.key()), Some(*id));
            assert_eq!(of_row(&format!("set:{}", id.key())), Some(*id));
        }
        assert_eq!(ROWS.len(), SettingId::ALL.len());
        assert_eq!(of_row("cmd:archive"), None);
    }

    /// No row shares a title with another or with a command, and its keywords follow the aliases' rules.
    #[test]
    fn titles_and_keywords_find_one_row_each() {
        let mut titles: Vec<&str> = ROWS.iter().map(|row| row.title).collect();
        titles.extend(COMMANDS.iter().map(|command| command.title));
        let count = titles.len();
        titles.sort_unstable();
        titles.dedup();
        assert_eq!(titles.len(), count, "a title twice");
        let lower: Vec<String> = titles.iter().map(|title| title.to_lowercase()).collect();
        let mut keywords: Vec<&str> = COMMANDS.iter().flat_map(|command| command.aliases.split(',').map(str::trim)).collect();
        for row in ROWS {
            let words: Vec<&str> = row.keywords().collect();
            assert!(!words.is_empty() && words.len() <= 3, "{:?}: one to three keywords", row.id);
            for word in words {
                assert!(word.len() >= 3, "{word}");
                assert!(!lower.contains(&word.to_lowercase()), "{word} is a title");
                assert!(!keywords.contains(&word), "{word} twice, or a command's");
                keywords.push(word);
            }
            assert!(!row.meaning.is_empty(), "{:?} says what it means", row.id);
        }
    }

    #[test]
    fn go_to_lists_the_settings_the_window_shows_and_says_where() {
        let rows = goto_rows(Platform::Linux);
        let row = |key: &str| rows.iter().find(|row| row.id == format!("set:{key}"));
        assert!(row("get-beta-versions").is_none(), "the Mac's alone");
        let order = row("newest-first").expect("the order");
        assert_eq!(order.kind, RowKind::Setting);
        assert_eq!(order.detail.as_deref(), Some("Mail · Reading"));
        assert!(!order.opens && !order.title.ends_with('…'), "Enter opens Preferences there, nothing more to ask");
        assert_eq!(row("sender-images").and_then(|row| row.detail.as_deref()), Some("Mail · Reading · Proton"));
        assert_eq!(row("forget-go-to").and_then(|row| row.detail.as_deref()), Some("Privacy and Security · Go To"));
        assert!(goto_rows(Platform::Mac).iter().any(|row| row.id == "set:get-beta-versions"));
        assert!(ROWS.iter().filter(|row| row.is_on(Platform::Linux)).all(|row| row.page.shown_on_linux()));
    }

    /// Typed as people name them, the settings come first among Go To's rows, the commands beside them.
    #[test]
    fn typed_words_find_the_setting() {
        use quickpick::{Candidate, Query, Ranker, Store};
        let mut rows = goto_rows(Platform::Linux);
        rows.extend(crate::commands::rows(Platform::Linux, &crate::commands::Context::default()));
        let candidates: Vec<Candidate> = rows.iter().map(|row| Candidate::new(row.entry())).collect();
        let store = Store::new();
        let ranker = Ranker::new(&store, std::time::SystemTime::UNIX_EPOCH);
        for (typed, wanted) in [
            ("newest", "newest-first"),
            ("oldest", "newest-first"),
            ("trackers", "block-trackers"),
            ("telemetry", "usage-diagnostics"),
            ("undo send", "undo-send"),
            ("sender images", "sender-images"),
            ("dark", "dark-backgrounds"),
            ("forget", "forget-go-to"),
            ("conversation mode", "conversations"),
            ("reply in", "reply-in-window"),
            ("plain text", "new-message-format"),
            ("week numbers", "week-numbers"),
            ("display", "calendars-on-every-device"),
        ] {
            let hits = ranker.rank(&Query::parse(typed), &candidates);
            assert_eq!(hits.first().map(|hit| hit.id()), Some(format!("set:{wanted}").as_str()), "{typed}");
        }
    }

    /// One of Proton's settings over several accounts says each account's value, never one for all unless it is.
    #[test]
    fn a_proton_setting_speaks_for_each_account() {
        let each = |values: &[(&str, &str)]| {
            per_account(&values.iter().map(|(label, value)| ((*label).to_owned(), (*value).to_owned())).collect::<Vec<_>>())
        };
        assert_eq!(each(&[("Work", "On"), ("Private", "On")]), "On for every account");
        assert_eq!(each(&[("Work", "On"), ("Private", "Off")]), "On for Work, off for Private");
        assert_eq!(each(&[("Work", "10 Seconds"), ("Private", "Off")]), "10 Seconds for Work, off for Private");
        assert_eq!(each(&[("Work", "Off"), ("Private", "20 Seconds")]), "Off for Work, 20 Seconds for Private");
        assert_eq!(each(&[("Work", "On")]), "On for Work");
        assert_eq!(each(&[]), "");
    }

    #[test]
    fn setting_ids_round_trip_through_keys_and_go_to_rows() {
        for &id in SettingId::ALL {
            assert_eq!(SettingId::parse(id.key()), Some(id), "{id:?}");
            let row = SettingRow::of(id).goto_row();
            assert_eq!(of_row(&row.id), Some(id), "{id:?}");
        }
        assert_eq!(SettingId::parse("not-a-setting"), None);
    }

    #[test]
    fn every_setting_has_a_title_keywords_and_a_unique_title() {
        let mut titles = Vec::new();
        for &id in SettingId::ALL {
            let row = SettingRow::of(id);
            assert!(!row.title.is_empty(), "{id:?}");
            assert!(row.keywords().next().is_some(), "{id:?}");
            titles.push(row.title);
        }
        let count = titles.len();
        titles.sort_unstable();
        titles.dedup();
        assert_eq!(titles.len(), count, "two settings share a title");
    }

    #[test]
    fn per_account_describes_one_two_and_three_accounts() {
        let each = |values: &[(&str, &str)]| {
            per_account(
                &values
                    .iter()
                    .map(|(label, value)| ((*label).to_owned(), (*value).to_owned()))
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(each(&[("Work", "On")]), "On for Work");
        assert_eq!(
            each(&[("Work", "On"), ("Private", "On")]),
            "On for every account"
        );
        assert_eq!(
            each(&[("Work", "On"), ("Private", "Off")]),
            "On for Work, off for Private"
        );
        assert_eq!(
            each(&[("Work", "On"), ("Private", "On"), ("Personal", "Off")]),
            "On for Work, on for Private, off for Personal"
        );
    }

    #[test]
    fn the_tray_settings_are_found_on_general() {
        for (id, title, group) in [(SettingId::RunInBackground, "Run in Background", BACKGROUND), (SettingId::ShowInTopBar, "Show in Top Bar", TOP_BAR)] {
            let row = SettingRow::of(id);
            assert_eq!((row.title, row.page, row.group), (title, Page::General, group));
        }
        let rows = goto_rows(Platform::Linux);
        assert!(rows.iter().any(|row| row.id == "set:run-in-background") && rows.iter().any(|row| row.id == "set:show-in-top-bar"));
        for (id, title, group) in [
            (SettingId::OpenAtLogin, "Open at Login", BACKGROUND),
            (SettingId::UnreadCount, "Unread Count", TOP_BAR),
            (SettingId::TopBarColour, "Colour Icon", TOP_BAR),
        ] {
            let row = SettingRow::of(id);
            assert_eq!((row.title, row.page, row.group), (title, Page::General, group), "{title}");
            assert!(rows.iter().any(|found| found.id == format!("set:{}", id.key())), "Go To finds {title}");
        }
        assert!(!goto_rows(Platform::Mac).iter().any(|row| row.id == "set:show-in-top-bar"), "the Mac's is the menu bar's, its own row");
    }

    #[test]
    fn message_text_size_is_found_in_reading() {
        let row = SettingRow::of(SettingId::MessageZoom);
        assert_eq!(row.title, "Message Text Size");
        assert_eq!(row.page, Page::Mail);
        assert_eq!(row.group, READING);
        assert!(goto_rows(Platform::Linux).iter().any(|row| row.id == "set:message-zoom"));
    }
}

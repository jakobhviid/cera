//! The settings Go To finds by name (DESIGN.md, "Go To and the keyboard": "Settings are found by name and open their
//! page with the row highlighted"), as Vox Nubis's catalog of the same name: one row per setting a person would look
//! for in Preferences (GNOME) or Settings (the Mac), with its page, its group, its title as the row shows it, a few
//! keywords, whose it is (Cera's own, kept on this computer, or Proton's, kept in each account at Proton) and the
//! platforms it is on. Data only: each app names its window's rows by these ids and opens its window at one.
//!
//! Keywords follow Go To's rules for aliases: words people use for the setting, at most three, none shorter than three
//! letters, never another row's title or keyword nor a command's title (`cera_core::commands`).

use std::sync::atomic::{AtomicBool, Ordering};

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
    Appearance,
    Notifications,
    Mail,
    Calendar,
    /// Everything that moves data between places: the accounts' contacts, and the other apps on this computer
    /// (`crate::contacts::bond::page`; DESIGN.md, "Sync").
    Sync,
    Privacy,
    /// Shortcuts Outside Cera: keys of the desktop's own that start Go To and the rest from anywhere
    /// (`crate::outside_shortcuts`).
    Shortcuts,
    Agents,
}

impl Page {
    pub const ALL: [Page; 10] = [
        Page::Accounts,
        Page::General,
        Page::Appearance,
        Page::Notifications,
        Page::Mail,
        Page::Calendar,
        Page::Sync,
        Page::Privacy,
        Page::Shortcuts,
        Page::Agents,
    ];

    /// The sidebar's groups, in order, each a run of [`Page::ALL`] with a little space before the next, as GNOME's
    /// Settings spaces its own: who (Accounts, General), how it looks and speaks (Appearance, Notifications), each
    /// app in the windows' order, trust, and the advanced.
    pub const GROUPS: [&'static [Page]; 5] = [
        &[Page::Accounts, Page::General],
        &[Page::Appearance, Page::Notifications],
        &[Page::Mail, Page::Calendar, Page::Sync],
        &[Page::Privacy],
        &[Page::Shortcuts, Page::Agents],
    ];

    /// Whether the sidebar leaves a space above this page: it is the first of a group other than the first.
    pub fn starts_group(self) -> bool {
        Page::GROUPS.iter().skip(1).any(|group| group.first() == Some(&self))
    }

    /// Its stable name: the window's page, and where Go To opens it.
    pub fn key(self) -> &'static str {
        match self {
            Page::Accounts => "accounts",
            Page::General => "general",
            Page::Appearance => "appearance",
            Page::Notifications => "notifications",
            Page::Mail => "mail",
            Page::Calendar => "calendar",
            Page::Sync => "sync",
            Page::Privacy => "privacy",
            Page::Shortcuts => "shortcuts",
            Page::Agents => "agents",
        }
    }

    /// Its title in GNOME's sidebar.
    pub fn title(self) -> &'static str {
        match self {
            Page::Accounts => "Accounts",
            Page::General => "General",
            Page::Appearance => "Appearance",
            Page::Notifications => "Notifications",
            Page::Mail => "Mail",
            Page::Calendar => "Calendar",
            Page::Sync => "Sync",
            Page::Privacy => "Privacy and Security",
            Page::Shortcuts => "Shortcuts Outside Cera",
            Page::Agents => "AI Agents",
        }
    }

    /// Whether GNOME's window shows it in this build: every page. In a Flatpak, Appearance shows Style alone: App Icon
    /// is hidden there, since a sandbox cannot change the launcher entry it exports ([`set_sandboxed`]).
    pub fn shown_on_linux(self) -> bool {
        self.shown_on_linux_in(sandboxed())
    }

    /// [`shown_on_linux`](Self::shown_on_linux) in a Flatpak (`sandboxed`) or outside one.
    pub fn shown_on_linux_in(self, _sandboxed: bool) -> bool {
        true
    }
}

static SANDBOXED: AtomicBool = AtomicBool::new(false);

/// Says once, as the app starts, that it runs in a Flatpak: the rows only a launcher entry of its own can show (App Icon)
/// are then left out of the window and of Go To.
pub fn set_sandboxed(sandboxed: bool) {
    SANDBOXED.store(sandboxed, Ordering::Relaxed);
}

fn sandboxed() -> bool {
    SANDBOXED.load(Ordering::Relaxed)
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
    KeepRunning = "keep-running",
    ShowInTopBar = "show-in-top-bar",
    // The Mac's name for the same setting (`Preferences::show_in_top_bar`), and the Mac's alone beside it.
    ShowInMenuBar = "show-in-menu-bar",
    ShowNextEventInMenuBar = "show-next-event-in-menu-bar",
    OpenAtLogin = "open-at-login",
    GoToKey = "go-to-key",
    UnreadCount = "unread-count",
    TopBarColour = "top-bar-colour",
    NewestFirst = "newest-first",
    AfterMove = "after-move",
    MarkRead = "mark-read",
    // Its key from when it was a switch, "Use Dark Backgrounds for Messages": a row's id never changes.
    MessageBackgrounds = "dark-backgrounds",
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
    Style = "style",
    Colours = "colours",
    AppIconLight = "app-icon-light",
    AppIconDark = "app-icon-dark",
    SealWax = "seal-wax",
    AppIconFrame = "app-icon-frame",
    AiAgents = "ai-agents",
    ForgetGoTo = "forget-go-to",
    SearchContent = "search-content",
    SpotlightContacts = "spotlight-contacts",
    SpotlightEvents = "spotlight-events",
    SpotlightMessages = "spotlight-messages",
    SenderAvatars = "sender-avatars",
    WebsiteIcons = "website-icons",
    WeekNumbers = "week-numbers",
    CalendarsOnEveryDevice = "calendars-on-every-device",
    ShowDeclined = "show-declined",
    ShowUpNext = "show-up-next",
    DefaultCalendar = "default-calendar",
    WeekStart = "week-start",
    DaysPerWeek = "days-per-week",
    DayStarts = "day-starts",
    DayEnds = "day-ends",
    SecondaryZoneShown = "secondary-zone-shown",
    SecondaryZone = "secondary-zone",
    InvitationsAutomatically = "invitations-automatically",
    MeetLinksAutomatically = "meet-links-automatically",
    SystemCalendar = "system-calendar",
    BlockedSenders = "blocked-senders",
    SystemContacts = "system-contacts",
    SaveContactsIn = "save-contacts-in",
    SignatureInReplies = "signature-in-replies",
    SystemCalendars = "system-calendars",
    NewMailNotifies = "new-mail-notifies",
    RemindersNotify = "reminders-notify",
    InvitationsNotify = "invitations-notify",
    GoToShortcut = "go-to-shortcut",
    CopyContactsTo = "copy-contacts-to",
    ContactsAddedOutside = "contacts-added-outside",
    CopyEncryptionKeys = "copy-encryption-keys",
    ServeToOtherApps = "serve-to-other-apps",
    MeetLinks = "meet-links",
    MeetEchoCancellation = "meet-echo-cancellation",
    MeetNoiseSuppression = "meet-noise-suppression",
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
    /// Shown only outside a Flatpak, which cannot do what it asks (App Icon).
    pub unsandboxed_only: bool,
    /// A mark beside its title, wherever it shows: "Beta" for what is offered before it is finished (Proton Meet in
    /// Cera, maintainer, 2026-12-31), even in a stable release.
    pub mark: Option<&'static str>,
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
pub const SPOTLIGHT: &str = "Show in Spotlight";
pub const SENDER_PICTURES: &str = "Sender Pictures";
pub const UPDATES: &str = "Updates";
pub const VIEW: &str = "View";
pub const CALENDARS: &str = "Calendars";
pub const TIME_ZONE: &str = "Time Zone";
pub const INVITATIONS: &str = "Invitations";
pub const SYSTEM_CALENDAR: &str = "System Calendar";
pub const BACKGROUND: &str = "Background";
pub const TOP_BAR: &str = "Top Bar";
pub const MENU_BAR: &str = "Menu Bar";
pub const GO_TO_ANYWHERE: &str = "Outside Cera";
pub const BLOCKED_SENDERS: &str = "Blocked Senders";
pub const MAIL: &str = "Mail";
pub const APP_ICON: &str = "App Icon";
pub const STYLE: &str = "Style";
pub const COLOURS: &str = "Colours";
pub const ACCESS: &str = "Access";
pub const WITH_THE_DESKTOP: &str = "With the Desktop";
pub const CALENDAR: &str = "Calendar";
pub const BETWEEN_YOUR_ACCOUNTS: &str = "Between Your Accounts";
pub const COPY_CONTACTS_TO: &str = "Copy Contacts To";
pub const WITH_OTHER_APPS: &str = "With Other Apps on This Computer";
pub const SERVE_TO_OTHER_APPS: &str = "Serve to Other Apps";
pub const CONTACTS_FROM_THE_SYSTEM: &str = "Contacts from the System";
pub const CALENDARS_FROM_THE_SYSTEM: &str = "Calendars from the System";
pub const PROTON_MEET: &str = "Proton Meet";

const fn row(id: SettingId, page: Page, group: &'static str, title: &'static str, owner: Owner) -> SettingRow {
    SettingRow { id, page, group, title, meaning: "", keywords: "", owner, platforms: BOTH, unsandboxed_only: false, mark: None }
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
        meaning: "The icon with your next event, unread mail and the apps, in the menu bar",
        keywords: "menu extra, status item",
        platforms: MAC,
        ..row(SettingId::ShowInMenuBar, Page::General, MENU_BAR, "Show in Menu Bar", Owner::Cera)
    },
    SettingRow {
        meaning: "Your next event's title and time beside the icon in the menu bar",
        keywords: "upcoming, headline, bar title",
        platforms: MAC,
        ..row(SettingId::ShowNextEventInMenuBar, Page::General, MENU_BAR, "Show Next Event in Menu Bar", Owner::Cera)
    },
    SettingRow {
        meaning: "Cera's core keeps checking your mail and calendar and sending notifications after every Cera app is quit; off, it ends with the last app",
        keywords: "quit, stay open, core",
        platforms: MAC,
        ..row(SettingId::KeepRunning, Page::General, BACKGROUND, "Keep Running in the Background", Owner::Cera)
    },
    SettingRow {
        meaning: "A key that opens Go To from any app, in a window of its own. Off until you press a key for it; Cera has none of its own",
        keywords: "global key, anywhere, from any app",
        platforms: MAC,
        ..row(SettingId::GoToKey, Page::General, GO_TO_ANYWHERE, "Go To from Anywhere", Owner::Cera)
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
        // Short, so the chosen value beside it is never cut ("Cera (Beta)" keeps its mark on GNOME's row).
        meaning: "Where a Proton Meet link opens",
        keywords: "meeting window, proton meet app, video meeting",
        ..row(SettingId::MeetLinks, Page::General, PROTON_MEET, "Open Meet Links In", Owner::Cera)
    },
    SettingRow {
        // Vox Nubis's words for its calls (its Preferences, Calls). GNOME's is AEC3, the Mac's macOS's voice processing.
        meaning: "Removes your speakers' sound from the microphone",
        keywords: "echo, feedback, aec",
        ..row(SettingId::MeetEchoCancellation, Page::General, PROTON_MEET, "Echo Cancellation", Owner::Cera)
    },
    SettingRow {
        meaning: "Cleans the microphone before it is sent",
        keywords: "denoise, background noise, rnnoise",
        ..row(SettingId::MeetNoiseSuppression, Page::General, PROTON_MEET, "Noise Suppression", Owner::Cera)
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
        keywords: "opened, read delay, auto read",
        ..row(SettingId::MarkRead, Page::Mail, READING, "Mark Messages as Read", Owner::Cera)
    },
    SettingRow {
        meaning: "In the dark style, what Standard is on each message's own switch",
        keywords: "dark messages, light messages, white background",
        ..row(SettingId::MessageBackgrounds, Page::Mail, READING, "Message Backgrounds", Owner::Cera)
    },
    SettingRow {
        meaning: "The size of message text, from 50% to 300%",
        keywords: "text size, font size, magnification",
        ..row(SettingId::MessageZoom, Page::Mail, READING, "Message Text Size", Owner::Cera)
    },
    SettingRow {
        meaning: "How tall the list's rows are: Comfortable has air and a larger picture, Relaxed more of both, Compact fits more",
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
        meaning: "Logos, website icons and pictures from Gravatar and Libravatar of senders checked as genuine; contacts' photos always show",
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
        meaning: "A message you begin, a reply and a forward too, starts with the signature of its From address, below the place to write",
        keywords: "reply signature, forward signature, sign off",
        platforms: BOTH,
        ..row(SettingId::SignatureInReplies, Page::Mail, COMPOSING, "Signature in Replies and Forwards", Owner::Cera)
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
        meaning: "Invitations you declined stay in the grid, struck through; off, they are hidden",
        keywords: "declined invitations, rejected, hidden events",
        ..row(SettingId::ShowDeclined, Page::Calendar, VIEW, "Show Declined Events", Owner::Cera)
    },
    SettingRow {
        meaning: "A list in the sidebar of today's events still to come, with Join where an event has a meeting link; off until you turn it on",
        keywords: "next meeting, todays events, coming up",
        ..row(SettingId::ShowUpNext, Page::Calendar, VIEW, "Show Up Next", Owner::Cera)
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
        meaning: "Copies the events of the calendars you choose into this computer's calendar, for the desktop's clock and other apps",
        keywords: "evolution, top bar clock, on my mac",
        platforms: BOTH,
        ..row(SettingId::SystemCalendar, Page::Sync, SYSTEM_CALENDAR, "Show Events in the System Calendar", Owner::Cera)
    },
    SettingRow {
        meaning: "Addresses Proton deletes the mail of before it reaches any mailbox; Unblock lets one write to you again",
        keywords: "blocklist, unblock, banned",
        ..row(SettingId::BlockedSenders, Page::Accounts, BLOCKED_SENDERS, "Blocked Senders", Owner::Proton)
    },
    SettingRow {
        meaning: "Where a new contact goes, and whose card is read first: the account in use, or always one account; the others' cards are read only where it has none. It is also the account the others may copy",
        keywords: "save contacts in, default account, new contacts",
        platforms: BOTH,
        ..row(SettingId::SaveContactsIn, Page::Sync, BETWEEN_YOUR_ACCOUNTS, "Main Contacts Account", Owner::Cera)
    },
    SettingRow {
        meaning: "Lets another account hold a copy of the main account's contacts, for its own web interface; one way, never back",
        keywords: "follow, mirror, duplicate",
        ..row(SettingId::CopyContactsTo, Page::Sync, COPY_CONTACTS_TO, "Copy Contacts To", Owner::Cera)
    },
    SettingRow {
        meaning: "What happens to a contact added to a copy's account outside Cera: asked about, moved into the main account, or deleted",
        keywords: "outside, web interface, added elsewhere",
        ..row(SettingId::ContactsAddedOutside, Page::Sync, COPY_CONTACTS_TO, "When a Contact Is Added Outside Cera", Owner::Cera)
    },
    SettingRow {
        meaning: "Off: a copy carries the details only, and the other account keeps its own keys and trust for each address",
        keywords: "keys, trust, copy keys",
        ..row(SettingId::CopyEncryptionKeys, Page::Sync, COPY_CONTACTS_TO, "Copy Encryption Keys Too", Owner::Cera)
    },
    SettingRow {
        meaning: "Copies the contacts of an address book on this computer into a Proton account and keeps them in step",
        keywords: "gnome contacts, carddav, icloud",
        platforms: BOTH,
        ..row(SettingId::SystemContacts, Page::Sync, CONTACTS_FROM_THE_SYSTEM, "Sync Contacts from the System", Owner::Cera)
    },
    SettingRow {
        meaning: "Copies the events of a calendar on this computer into a Proton calendar and keeps them in step",
        keywords: "caldav, google calendar, sync events",
        platforms: BOTH,
        ..row(SettingId::SystemCalendars, Page::Sync, CALENDARS_FROM_THE_SYSTEM, "Sync Calendars from the System", Owner::Cera)
    },
    SettingRow {
        meaning: "Thunderbird, Evolution and other apps on this computer read and change this account's calendars and contacts through Cera",
        keywords: "thunderbird, local server, other apps",
        platforms: BOTH,
        ..row(SettingId::ServeToOtherApps, Page::Sync, SERVE_TO_OTHER_APPS, "Serve to Other Apps", Owner::Cera)
    },
    SettingRow {
        meaning: "Which new mail shows a notification: the Inbox's, the Inbox's and chosen folders', or none",
        keywords: "notify, banner, popup",
        ..row(SettingId::NewMailNotifies, Page::Notifications, MAIL, "New Mail", Owner::Cera)
    },
    SettingRow {
        meaning: "A notification at each reminder's time, with Join and Snooze, while Cera runs",
        keywords: "alarm, remind",
        ..row(SettingId::RemindersNotify, Page::Notifications, CALENDAR, "Calendar Reminders", Owner::Cera)
    },
    SettingRow {
        meaning: "A notification when someone invites you to an event, with Accept, Maybe and Decline",
        keywords: "invite, rsvp",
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
        ..row(SettingId::ForgetGoTo, Page::Privacy, GO_TO, "Forget What Go To Has Learned", Owner::Cera)
    },
    SettingRow {
        // What Cera does, on by default (docs/design/caching.md, step 5), in the plain words of Proton's web app's switch.
        meaning: "Cera keeps a copy of your messages on this computer so search can find their content. Turn this off to delete it",
        keywords: "body, full text, index",
        ..row(SettingId::SearchContent, Page::Privacy, MESSAGE_CONTENT, "Search Message Content", Owner::Cera)
    },
    SettingRow {
        // Off until turned on, the index's cost said plainly: it lives outside Cera's encrypted store (maintainer, 2026-12-26).
        meaning: "Your contacts' names and addresses, searched from Spotlight. The index lives outside Cera's encrypted store, where other apps on this Mac can read it. Turn this off to remove them",
        keywords: "spotlight, contact index",
        platforms: MAC,
        ..row(SettingId::SpotlightContacts, Page::Privacy, SPOTLIGHT, "Contacts", Owner::Cera)
    },
    SettingRow {
        meaning: "Your events' titles, days and places, searched from Spotlight. The index lives outside Cera's encrypted store, where other apps on this Mac can read it. Turn this off to remove them",
        keywords: "event index, calendar index",
        platforms: MAC,
        ..row(SettingId::SpotlightEvents, Page::Privacy, SPOTLIGHT, "Events", Owner::Cera)
    },
    SettingRow {
        meaning: "Your messages' subjects and senders, never what they say, searched from Spotlight. The index lives outside Cera's encrypted store, where other apps on this Mac can read it. Turn this off to remove them",
        keywords: "mail index, message index",
        platforms: MAC,
        ..row(SettingId::SpotlightMessages, Page::Privacy, SPOTLIGHT, "Messages", Owner::Cera)
    },
    SettingRow {
        // Off until turned on (the maintainer's decision, 2026-12-29), its cost said plainly (`crate::avatars`).
        meaning: "A sender's own picture, where they keep one. Cera sends a hash of each sender's address to Libravatar, which asks Gravatar too, so the service can tell whom you correspond with",
        keywords: "profile photos, portraits, faces",
        ..row(SettingId::SenderAvatars, Page::Privacy, SENDER_PICTURES, "Pictures From Gravatar and Libravatar", Owner::Cera)
    },
    SettingRow {
        // On until turned off (the maintainer's decision, 2026-12-29), what it asks said plainly (`crate::site_icons`).
        meaning: "The icon of a sender you know, from their website. Cera asks the sender's own website, and DuckDuckGo through Proton when the website refuses",
        keywords: "favicons, site icons, brand icons",
        ..row(SettingId::WebsiteIcons, Page::Privacy, SENDER_PICTURES, "Website Icons", Owner::Cera)
    },
    SettingRow {
        meaning: "Follow System, Light or Dark: Cera's windows as the desktop's style says, or always light or always dark",
        keywords: "dark mode, light mode, theme",
        ..row(SettingId::Style, Page::Appearance, STYLE, "Style", Owner::Cera)
    },
    SettingRow {
        meaning: "Soft or Vivid: calendars' events and labels' chips in a light tint of their colour, or filled with the colour itself and white or black text",
        keywords: "vivid, bright colours, colors",
        ..row(SettingId::Colours, Page::Appearance, COLOURS, "Colours", Owner::Cera)
    },
    SettingRow {
        meaning: "Ivory, Ink or Red, for the desktop's light style",
        keywords: "icon, logo, launcher",
        unsandboxed_only: true,
        ..row(SettingId::AppIconLight, Page::Appearance, APP_ICON, "App Icon in the Light Style", Owner::Cera)
    },
    SettingRow {
        meaning: "Ivory, Ink or Red, for the desktop's dark style",
        keywords: "night icon, ivory, ink",
        unsandboxed_only: true,
        ..row(SettingId::AppIconDark, Page::Appearance, APP_ICON, "App Icon in the Dark Style", Owner::Cera)
    },
    SettingRow {
        meaning: "The dot's wax on Ivory and Ink: red, or violet; on Red it is ivory",
        keywords: "violet, wax, seal",
        unsandboxed_only: true,
        ..row(SettingId::SealWax, Page::Appearance, APP_ICON, "Seal Wax", Owner::Cera)
    },
    SettingRow {
        meaning: "A letter, a page and a card in shapes of their own, or all three in the Mac's rounded square",
        keywords: "shape, rounded square, squircle",
        platforms: LINUX,
        unsandboxed_only: true,
        ..row(SettingId::AppIconFrame, Page::Appearance, APP_ICON, "Frame", Owner::Cera)
    },
    SettingRow {
        meaning: "A key of the desktop's that opens Go To from anywhere, Super+K suggested; the desktop asks for the key",
        keywords: "global shortcut, hotkey, super k",
        platforms: LINUX,
        ..row(SettingId::GoToShortcut, Page::Shortcuts, WITH_THE_DESKTOP, "Go To Shortcut", Owner::Cera)
    },
    SettingRow {
        meaning: "Off until switched on; lets an AI agent on this computer read the accounts chosen under it, and look at Cera's windows",
        keywords: "mcp, assistant, llm",
        ..row(SettingId::AiAgents, Page::Agents, ACCESS, "Allow AI Agents", Owner::Cera)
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
        self.goto_row_of(None)
    }

    /// [`goto_row`](Self::goto_row) for one account's own setting (`account`: its user id and label), where several
    /// accounts each have one: the id ends with the account's, and its place names the account ("Accounts · Work ·
    /// Blocked Senders · Proton"), so from the list alone a person can tell which one Enter opens.
    pub fn goto_row_of(&self, account: Option<(&str, &str)>) -> Row {
        let place = match account {
            Some((_, label)) => format!("{} · {} · {}", self.page.title(), label, self.group),
            None => format!("{} · {}", self.page.title(), self.group),
        };
        let detail = match self.owner {
            Owner::Cera => place,
            Owner::Proton => format!("{place} · Proton"),
        };
        let detail = match self.mark {
            Some(mark) => format!("{detail} · {mark}"),
            None => detail,
        };
        let id = match account {
            Some((user_id, _)) => format!("set:{}:{user_id}", self.id.key()),
            None => format!("set:{}", self.id.key()),
        };
        Row::new(id, RowKind::Setting, self.title).detail(Some(detail)).aliases(self.keywords())
    }

    /// Whether each account has its own row where there are several: the setting is the account's own page's
    /// (Blocked Senders), not one of the app's.
    pub fn per_account(&self) -> bool {
        self.id == SettingId::BlockedSenders
    }

    /// Whether the setting is about telling accounts apart, so it shows (in the window and in Go To) only with two or
    /// more accounts.
    pub fn needs_several_accounts(&self) -> bool {
        matches!(self.id, SettingId::SaveContactsIn | SettingId::CopyContactsTo | SettingId::ContactsAddedOutside | SettingId::CopyEncryptionKeys)
    }
}

/// Go To's setting rows on `platform`, in the catalog's order: those on a page the platform's window shows.
pub fn goto_rows(platform: Platform) -> Vec<Row> {
    goto_rows_in(platform, sandboxed())
}

/// [`goto_rows`] in a Flatpak (`sandboxed`) or outside one.
pub fn goto_rows_in(platform: Platform, sandboxed: bool) -> Vec<Row> {
    goto_rows_for_in(platform, sandboxed, &[])
}

/// [`goto_rows`] with the open accounts (user id and label, in the core's order): a setting that is each account's
/// own (Blocked Senders, on the account's page) has one row per account where there are several, its second line
/// naming the account and Enter opening that account's; with one account, one row as any other.
pub fn goto_rows_for(platform: Platform, accounts: &[(String, String)]) -> Vec<Row> {
    goto_rows_for_in(platform, sandboxed(), accounts)
}

/// [`goto_rows_for`] in a Flatpak (`sandboxed`) or outside one.
pub fn goto_rows_for_in(platform: Platform, sandboxed: bool, accounts: &[(String, String)]) -> Vec<Row> {
    ROWS.iter()
        .filter(|row| row.is_on(platform) && !(sandboxed && row.unsandboxed_only))
        .filter(|row| platform == Platform::Mac || row.page.shown_on_linux_in(sandboxed))
        .filter(|row| !row.needs_several_accounts() || accounts.len() > 1)
        .flat_map(|row| {
            if row.per_account() && accounts.len() > 1 {
                accounts.iter().map(|(user_id, label)| row.goto_row_of(Some((user_id, label)))).collect()
            } else {
                vec![row.goto_row()]
            }
        })
        .collect()
}

/// The setting a Go To row names (`set:<key>`, or `set:<key>:<user id>` for one account's).
pub fn of_row(id: &str) -> Option<SettingId> {
    let rest = id.strip_prefix("set:")?;
    SettingId::parse(rest.split_once(':').map_or(rest, |(key, _)| key))
}

/// The account a Go To row names, if it is one account's own (`set:<key>:<user id>`): its user id.
pub fn account_of_row(id: &str) -> Option<&str> {
    id.strip_prefix("set:")?.split_once(':').map(|(_, user_id)| user_id)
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

/// Settings' search field's words (its placeholders, No Results), the wire's, so the Mac's and GNOME's say the same.
pub use cera_wire::views::settings_search as search_words;

/// One result of Settings' search field (DESIGN.md, "Settings and Preferences", D-0059): a page whose title the words
/// find, or a setting, with the second line that says where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// `page:<page>` for a page, else Go To's id of the setting (`set:<setting>`, `set:<setting>:<user id>`).
    pub key: String,
    pub page: Page,
    pub title: String,
    /// Where it is ("Mail · Reading", Go To's second line); empty for a page.
    pub place: String,
    /// The setting it opens at, and the account it is one account's own for, none for a page.
    pub setting: Option<(SettingId, Option<String>)>,
}

impl Found {
    /// Where choosing it goes, as Go To's setting rows say it to the Mac's Settings: `page|setting|account`.
    pub fn target(&self) -> String {
        match &self.setting {
            Some((id, account)) => format!("{}|{}|{}", self.page.key(), id.key(), account.as_deref().unwrap_or_default()),
            None => format!("{}||", self.page.key()),
        }
    }
}

/// What Settings' search field finds for `typed` on `platform`, with the open accounts (user id and label, in the core's
/// order), the best first: the pages whose titles match, then the settings by how well the words match their title,
/// their keywords, their group or their page's title (Go To's tiers, `quickpick`), the catalog's order among equals. The
/// one filter both platforms draw (GNOME's Preferences, the Mac's Settings); Go To's settings rows are the same rows,
/// so what the field finds Go To finds too. Nothing typed finds nothing: the sidebar shows its pages.
pub fn find(typed: &str, platform: Platform, accounts: &[(String, String)]) -> Vec<Found> {
    find_in(typed, platform, sandboxed(), accounts)
}

/// [`find`] in a Flatpak (`sandboxed`) or outside one.
pub fn find_in(typed: &str, platform: Platform, sandboxed: bool, accounts: &[(String, String)]) -> Vec<Found> {
    let pattern = quickpick::Pattern::new(typed);
    if pattern.is_empty() {
        return Vec::new();
    }
    let pages = Page::ALL.into_iter().filter(|page| platform == Platform::Mac || page.shown_on_linux_in(sandboxed));
    let mut found: Vec<(u8, u8, std::cmp::Reverse<u32>, usize, Found)> = Vec::new();
    for (at, page) in pages.enumerate() {
        let candidate = quickpick::Candidate::new(quickpick::Entry::new(format!("page:{}", page.key()), quickpick::Kind::Place, page.title()));
        if let Some(matched) = pattern.matches(&candidate) {
            let page_found = Found { key: format!("page:{}", page.key()), page, title: page.title().to_owned(), place: String::new(), setting: None };
            found.push((0, matched.tier.rank(), std::cmp::Reverse(matched.score), at, page_found));
        }
    }
    for (at, row) in goto_rows_for_in(platform, sandboxed, accounts).into_iter().enumerate() {
        let Some(id) = of_row(&row.id) else { continue };
        let setting = SettingRow::of(id);
        // Its group's and its page's words find it too ("reading", "privacy"), a step below its own title's.
        let entry = row.entry().keywords([setting.group, setting.page.title()].into_iter().filter(|words| !words.is_empty()));
        let Some(matched) = pattern.matches(&quickpick::Candidate::new(entry)) else { continue };
        let account = account_of_row(&row.id).map(str::to_owned);
        let place = row.detail.clone().unwrap_or_default();
        found.push((1, matched.tier.rank(), std::cmp::Reverse(matched.score), at, Found { key: row.id, page: setting.page, title: row.title, place, setting: Some((id, account)) }));
    }
    found.sort_by_key(|one| (one.0, one.1, one.2, one.3));
    found.into_iter().map(|(.., one)| one).collect()
}

/// [`find`]'s results as the wire carries them to the Mac's Settings.
pub fn found_rows(typed: &str, platform: Platform, accounts: &[(String, String)]) -> Vec<cera_wire::views::SettingsFound> {
    find(typed, platform, accounts)
        .into_iter()
        .map(|one| cera_wire::views::SettingsFound { target: one.target(), key: one.key, page: one.page.key().to_owned(), title: one.title, place: one.place })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::COMMANDS;

    #[test]
    fn the_search_field_finds_pages_by_title_then_settings_by_their_words_the_best_first() {
        assert!(find_in("", Platform::Mac, false, &[]).is_empty(), "nothing typed, the pages show");
        assert!(find_in("   ", Platform::Linux, false, &[]).is_empty());
        let found = find_in("privacy", Platform::Linux, false, &[]);
        assert_eq!(found.first().map(|one| one.key.as_str()), Some("page:privacy"), "the page first");
        assert_eq!(found[0].target(), "privacy||");
        assert!(found.iter().skip(1).all(|one| one.page == Page::Privacy && one.setting.is_some()), "then its settings, by its page's words");
        // A setting's own title before what only its group or page's words find.
        let zoom = find_in("text size", Platform::Linux, false, &[]);
        assert_eq!(zoom.first().map(|one| one.key.as_str()), Some("set:message-zoom"));
        assert_eq!(zoom[0].place, "Mail · Reading");
        assert_eq!(zoom[0].target(), "mail|message-zoom|");
        assert!(find_in("zzzqx", Platform::Mac, false, &[]).is_empty(), "nothing matches: No Results");
    }

    #[test]
    fn the_search_field_finds_what_go_to_finds_and_names_each_account_s_own_row() {
        let accounts = [("u1".to_owned(), "Work".to_owned()), ("u2".to_owned(), "Private".to_owned())];
        let found = find_in("blocked", Platform::Mac, false, &accounts);
        let blocked: Vec<(&str, &str, String)> =
            found.iter().filter(|one| one.setting.as_ref().is_some_and(|(id, _)| *id == SettingId::BlockedSenders)).map(|one| (one.key.as_str(), one.place.as_str(), one.target())).collect();
        assert_eq!(blocked.len(), 2, "one row per account");
        assert!(blocked[0].1.contains("Work") && blocked[1].1.contains("Private"), "each names its account: {blocked:?}");
        assert_eq!(blocked[0].2, "accounts|blocked-senders|u1");
        // Every setting the field can find is one of Go To's rows.
        let goto: Vec<String> = goto_rows_for_in(Platform::Mac, false, &accounts).into_iter().map(|row| row.id).collect();
        for one in find_in("e", Platform::Mac, false, &accounts).into_iter().chain(find_in("mail", Platform::Mac, false, &accounts)) {
            assert!(one.key.starts_with("page:") || goto.contains(&one.key), "{}", one.key);
        }
    }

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
        assert!(ROWS.iter().filter(|row| row.is_on(Platform::Linux) && !row.unsandboxed_only).all(|row| row.page.shown_on_linux_in(true)));
    }

    /// The pages in the order a person looks for them (maintainer, 2026-12-29): who, the app as a whole, each app in
    /// the windows' order, trust, the advanced; the groups are runs of that order, spaced apart in the sidebar.
    #[test]
    fn the_pages_are_in_the_order_a_person_looks_for_them() {
        let titles: Vec<&str> = Page::ALL.iter().map(|page| page.title()).collect();
        assert_eq!(
            titles,
            [
                "Accounts",
                "General",
                "Appearance",
                "Notifications",
                "Mail",
                "Calendar",
                "Sync",
                "Privacy and Security",
                "Shortcuts Outside Cera",
                "AI Agents"
            ]
        );
        let grouped: Vec<Page> = Page::GROUPS.iter().flat_map(|group| group.iter().copied()).collect();
        assert_eq!(grouped, Page::ALL, "the groups are the pages in order, none twice");
        let spaced: Vec<&str> = Page::ALL.iter().filter(|page| page.starts_group()).map(|page| page.title()).collect();
        assert_eq!(spaced, ["Appearance", "Mail", "Privacy and Security", "Shortcuts Outside Cera"]);
        let mut keys: Vec<&str> = Page::ALL.iter().map(|page| page.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Page::ALL.len());
    }

    /// Blocked Senders is each account's own list: with several accounts Go To has a row for each, naming the account and
    /// opening that account's; with one (or none open), the one row.
    #[test]
    fn blocked_senders_has_a_row_for_each_account_when_there_are_several() {
        let blocked = |rows: &[Row]| rows.iter().filter(|row| of_row(&row.id) == Some(SettingId::BlockedSenders)).cloned().collect::<Vec<_>>();
        let one = [("u1".to_owned(), "Work".to_owned())];
        let two = [("u1".to_owned(), "Work".to_owned()), ("u2".to_owned(), "Private".to_owned())];
        for accounts in [&[][..], &one[..]] {
            let rows = blocked(&goto_rows_for(Platform::Linux, accounts));
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, "set:blocked-senders");
            assert_eq!(rows[0].detail.as_deref(), Some("Accounts · Blocked Senders · Proton"));
            assert_eq!(account_of_row(&rows[0].id), None);
        }
        let rows = blocked(&goto_rows_for(Platform::Linux, &two));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "set:blocked-senders:u1");
        assert_eq!(rows[1].id, "set:blocked-senders:u2");
        assert_eq!(rows[0].detail.as_deref(), Some("Accounts · Work · Blocked Senders · Proton"));
        assert_eq!(rows[1].detail.as_deref(), Some("Accounts · Private · Blocked Senders · Proton"));
        assert_eq!(rows[0].title, rows[1].title);
        assert_eq!(account_of_row(&rows[1].id), Some("u2"));
        // No other row changes with the accounts but those that need several (one more Blocked Senders, and Main
        // Contacts Account with Copy Contacts To and its two options), and the rows without accounts are as before.
        assert_eq!(goto_rows_for(Platform::Linux, &two).len(), goto_rows(Platform::Linux).len() + 1 + 4);
        assert_eq!(goto_rows_for(Platform::Linux, &one).len(), goto_rows(Platform::Linux).len());
        assert_eq!(goto_rows(Platform::Linux).iter().filter(|row| of_row(&row.id) == Some(SettingId::BlockedSenders)).count(), 1);
    }

    /// Sync gathers what moves data between places: the accounts' contacts and the other apps on this computer; Accounts
    /// keeps the accounts, and no page is left with Contacts alone.
    #[test]
    fn what_moves_data_is_on_the_sync_page() {
        for id in [
            SettingId::SaveContactsIn,
            SettingId::CopyContactsTo,
            SettingId::ContactsAddedOutside,
            SettingId::CopyEncryptionKeys,
            SettingId::SystemContacts,
            SettingId::SystemCalendar,
            SettingId::SystemCalendars,
            SettingId::ServeToOtherApps,
        ] {
            assert_eq!(SettingRow::of(id).page, Page::Sync, "{id:?}");
        }
        assert_eq!(SettingRow::of(SettingId::SaveContactsIn).title, "Main Contacts Account");
        let rows = goto_rows(Platform::Linux);
        let contacts = rows.iter().find(|row| row.id == "set:system-contacts").expect("found by name");
        assert_eq!(contacts.detail.as_deref(), Some("Sync · Contacts from the System"));
        assert!(ROWS.iter().filter(|row| row.page == Page::Accounts).all(|row| row.id == SettingId::BlockedSenders), "Accounts holds the accounts alone");
        assert!(SettingRow::of(SettingId::SaveContactsIn).keywords().any(|word| word == "save contacts in"), "the old name still finds it");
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
            ("dark messages", "dark-backgrounds"),
            ("light messages", "dark-backgrounds"),
            ("message background", "dark-backgrounds"),
            ("vivid", "colours"),
            ("bright colours", "colours"),
            ("colours", "colours"),
            ("dark mode", "style"),
            ("light mode", "style"),
            ("theme", "style"),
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
    fn app_icon_is_left_out_of_a_flatpak() {
        let found = |rows: &[Row], key: &str| rows.iter().any(|row| row.id == format!("set:{key}"));
        let outside = goto_rows_in(Platform::Linux, false);
        let inside = goto_rows_in(Platform::Linux, true);
        for key in ["app-icon-light", "app-icon-dark", "seal-wax", "app-icon-frame"] {
            assert!(found(&outside, key), "{key} is found outside a sandbox");
            assert!(!found(&inside, key), "{key} cannot be applied by a Flatpak, so it is not offered");
        }
        assert!(found(&inside, "ai-agents") && found(&inside, "style"), "the rest is the same in a Flatpak");
        assert!(found(&inside, "style") && Page::Appearance.shown_on_linux_in(true), "Style is the app's own, so a Flatpak shows it");
        for row in ROWS.iter().filter(|row| row.page == Page::Appearance && row.group == APP_ICON) {
            assert!(row.unsandboxed_only, "{:?}: App Icon's rows hide in a Flatpak", row.id);
        }
    }

    #[test]
    fn the_new_pages_are_found_by_name() {
        use quickpick::{Candidate, Query, Ranker, Store};
        let rows = goto_rows_in(Platform::Linux, false);
        let candidates: Vec<Candidate> = rows.iter().map(|row| Candidate::new(row.entry())).collect();
        let store = Store::new();
        let ranker = Ranker::new(&store, std::time::SystemTime::UNIX_EPOCH);
        for (typed, wanted) in [
            ("app icon in the dark", "app-icon-dark"),
            ("app icon in the light", "app-icon-light"),
            ("seal wax", "seal-wax"),
            ("violet", "seal-wax"),
            ("rounded square", "app-icon-frame"),
            ("mcp", "ai-agents"),
            ("allow ai", "ai-agents"),
            ("global shortcut", "go-to-shortcut"),
            ("hotkey", "go-to-shortcut"),
        ] {
            let hits = ranker.rank(&Query::parse(typed), &candidates);
            assert_eq!(hits.first().map(|hit| hit.id()), Some(format!("set:{wanted}").as_str()), "{typed}");
        }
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

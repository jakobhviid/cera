//! Cera's own settings (DESIGN.md, "Settings and Preferences"): how this computer's windows behave, kept in one file in
//! the app's data folder (`settings.json`), never at Proton. They pass ARCHITECTURE.md's test, "What Cera may keep
//! itself": each is a view of mail Proton keeps (the order a conversation reads in, what is selected after a move,
//! when a message opened is marked read), so nothing is lost if the file is. A setting Proton keeps is never here:
//! it is read from and written to the account at Proton (`cera_core::settings`), one value per account.
//!
//! Every account is a key (AGENTS.md): none of these speaks of an account, so one file serves them all.

use std::io;
use std::path::Path;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::app_icon::{AppIcon, Frame, Ground, Wax};
use crate::commands::Platform;
use crate::hover::HoverActions;

/// The file's name in the data folder.
pub const FILE: &str = "settings.json";

/// What is selected once the rows selected leave the list (archived, deleted, moved; DESIGN.md, the triage flow).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AfterMove {
    /// The row after them, or the one before when none is after: a run of messages is worked down the list.
    #[default]
    Next,
    /// The row before them, or the one after when none is before.
    Previous,
    /// None: the list shows, with nothing selected.
    List,
}

impl AfterMove {
    pub const ALL: [AfterMove; 3] = [AfterMove::Next, AfterMove::Previous, AfterMove::List];

    /// Its words in Preferences.
    pub fn title(self) -> &'static str {
        match self {
            AfterMove::Next => "Next Message",
            AfterMove::Previous => "Previous Message",
            AfterMove::List => "Back to the List",
        }
    }

    /// Which of `count` rows to select once the rows at `leaving` (the list's places, any order) have gone: its place
    /// in the list as it is now, none to select nothing.
    pub fn pick(self, count: usize, leaving: &[usize]) -> Option<usize> {
        let first = *leaving.iter().min()?;
        let last = *leaving.iter().max()?;
        let staying = |at: &usize| !leaving.contains(at);
        let after = || (last + 1..count).find(staying);
        let before = || (0..first).rev().find(staying);
        match self {
            AfterMove::Next => after().or_else(before),
            AfterMove::Previous => before().or_else(after),
            AfterMove::List => None,
        }
    }
}

/// When a message opened is marked read (DESIGN.md, "Reading"). Cera marks it itself, as Proton's apps do, so the
/// timing is Cera's own: after three seconds unless the person chose otherwise (maintainer, 2026-12-29), so a message
/// passed over with the arrow keys stays unread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MarkRead {
    /// As it opens, as Proton's apps mark it.
    AtOnce,
    /// Once it has been shown for three seconds, so a message passed over on the way to another stays unread. An
    /// earlier Cera's After 2 Seconds reads as this.
    #[default]
    #[serde(alias = "after-two-seconds")]
    AfterThreeSeconds,
    /// Only with Mark as Read.
    Manually,
}

impl MarkRead {
    pub const ALL: [MarkRead; 3] = [MarkRead::AtOnce, MarkRead::AfterThreeSeconds, MarkRead::Manually];

    pub fn title(self) -> &'static str {
        match self {
            MarkRead::AtOnce => "When Opened",
            MarkRead::AfterThreeSeconds => "After 3 Seconds",
            MarkRead::Manually => "Manually",
        }
    }

    /// How long a message is shown before it is marked read; none when it is not marked by opening it.
    pub fn delay(self) -> Option<Duration> {
        match self {
            MarkRead::AtOnce => Some(Duration::ZERO),
            MarkRead::AfterThreeSeconds => Some(Duration::from_secs(3)),
            MarkRead::Manually => None,
        }
    }
}

/// The style Cera's windows take (Preferences, Appearance: Style): the desktop's, whatever it says, or always light or
/// always dark. Every window follows a change at once, and a start takes it before its first window shows. A message's
/// Standard background follows the style shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Style {
    #[default]
    FollowSystem,
    Light,
    Dark,
}

impl Style {
    pub const ALL: [Style; 3] = [Style::FollowSystem, Style::Light, Style::Dark];

    /// Its words under its picture in Preferences, as GNOME's apps name the three.
    pub fn title(self) -> &'static str {
        match self {
            Style::FollowSystem => "Follow System",
            Style::Light => "Light",
            Style::Dark => "Dark",
        }
    }
}

/// What a message's Standard background is in the dark style (Preferences, Mail: Message Backgrounds; DESIGN.md, "Message
/// backgrounds"). Each message's own switch (Standard, Light, Dark; `cera_core::bodies::Background`) starts at Standard,
/// or at what the person last chose for its sender.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MessageBackgrounds {
    /// As Cera judges each body (`cera_core::backgrounds`): a mail that paints a background of its own on its own light
    /// page, one that does not (plain text, most replies) on the window's background.
    #[default]
    Automatic,
    /// Every message on a white page as it was made: plain text and replies with no background of their own too.
    EveryLight,
    /// Every message dark: a mail with a background of its own in Proton's dark colours, the rest on the window.
    EveryDark,
}

impl MessageBackgrounds {
    pub const ALL: [MessageBackgrounds; 3] = [MessageBackgrounds::Automatic, MessageBackgrounds::EveryLight, MessageBackgrounds::EveryDark];

    /// Its words in Preferences.
    pub fn title(self) -> &'static str {
        match self {
            MessageBackgrounds::Automatic => "Automatic",
            MessageBackgrounds::EveryLight => "Every Message Light",
            MessageBackgrounds::EveryDark => "Every Message Dark",
        }
    }
}

/// How calendars' and labels' colours are drawn (Preferences, Appearance: Colours). Soft, the default, is a light tint
/// of the colour with a strong edge; Vivid fills with the colour itself and sets its text white or black, whichever
/// reads (`cera_core::colours`). Every open window follows a change at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Colours {
    #[default]
    Soft,
    Vivid,
}

impl Colours {
    pub const ALL: [Colours; 2] = [Colours::Soft, Colours::Vivid];

    /// Its words in Preferences.
    pub fn title(self) -> &'static str {
        match self {
            Colours::Soft => "Soft",
            Colours::Vivid => "Vivid",
        }
    }
}

/// What the conversation's Reply button does (DESIGN.md, "Composing"). The keys never change with it: Ctrl+R or ⌘R is
/// Reply and Ctrl+Shift+R or ⇧⌘R Reply All, always.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DefaultReply {
    #[default]
    Reply,
    ReplyAll,
}

impl DefaultReply {
    pub const ALL: [DefaultReply; 2] = [DefaultReply::Reply, DefaultReply::ReplyAll];

    pub fn title(self) -> &'static str {
        match self {
            DefaultReply::Reply => "Reply",
            DefaultReply::ReplyAll => "Reply All",
        }
    }
}

/// When a link in a message asks before it opens (DESIGN.md, "Links"; `cera_core::links`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AskLinks {
    /// Only with a reason, which the question says: asking every time trains people to click through it.
    #[default]
    OnlyWhenSuspicious,
    /// Every web link asks first.
    Always,
}

impl AskLinks {
    pub const ALL: [AskLinks; 2] = [AskLinks::OnlyWhenSuspicious, AskLinks::Always];

    pub fn title(self) -> &'static str {
        match self {
            AskLinks::OnlyWhenSuspicious => "Only When Suspicious",
            AskLinks::Always => "Always",
        }
    }
}

/// Which unread mail the top bar icon counts (Preferences, General: Unread Count; DESIGN.md, "The tray and the menu bar
/// item"): the Inbox's, all mail's, or none. It sets the icon's dot and the count in its status line; the menu's Inbox
/// line always says the Inbox's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UnreadCount {
    #[default]
    InboxOnly,
    AllUnread,
    NoCount,
}

impl UnreadCount {
    pub const ALL: [UnreadCount; 3] = [UnreadCount::InboxOnly, UnreadCount::AllUnread, UnreadCount::NoCount];

    pub fn title(self) -> &'static str {
        match self {
            UnreadCount::InboxOnly => "Inbox Only",
            UnreadCount::AllUnread => "All Unread",
            UnreadCount::NoCount => "None",
        }
    }
}

/// Where a Proton Meet link opens (Settings, General on the Mac and Preferences, General on GNOME: Open Meet Links In;
/// `crate::meet::route`; maintainer, 2026-12-31): the default browser, the default; Cera's own Meet window, marked Beta,
/// offered where the platform has one; or Proton's Meet app, offered where the system has one that opens
/// `proton-meet:` links. A choice not offered now (the app removed) goes to the browser, and the row says so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MeetLinks {
    #[default]
    Browser,
    Cera,
    MeetApp,
}

/// How tall the Mail list's rows are (Preferences, Mail: List Density; DESIGN.md, "The list"): Comfortable, the default,
/// has air between the lines and a 40 pixel picture; Compact is the denser list with a 32 pixel picture; Relaxed has
/// more air still, with a 48 pixel picture (maintainer, 2026-12-29). The numbers
/// are the same on both platforms (points on the Mac). A view, like the sort order, so Cera's own: a merged list spans
/// accounts whose Proton settings may differ.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
    Relaxed,
}

/// The verified mark's size for a picture, by the core's rule: 14 at 48, 12 at 40, 10 below that.
pub fn verified_mark_at(picture: i32) -> i32 {
    match picture {
        48.. => 14,
        40.. => 12,
        _ => 10,
    }
}

impl Density {
    pub const ALL: [Density; 3] = [Density::Comfortable, Density::Compact, Density::Relaxed];

    pub fn title(self) -> &'static str {
        match self {
            Density::Comfortable => "Comfortable",
            Density::Compact => "Compact",
            Density::Relaxed => "Relaxed",
        }
    }

    /// A row of two lines: 72 high or 56; Relaxed's three (the subject's line, then the preview's place, held whether
    /// the message has a line or not) 112. A line of label chips adds a line and a gap: Comfortable 96, Relaxed 138.
    pub fn row_height(self) -> i32 {
        match self {
            Density::Comfortable => 72,
            Density::Compact => 56,
            Density::Relaxed => 112,
        }
    }

    /// The height of the preview line under the subject, whose place is held, or none: Relaxed's one line of the
    /// message's text where the store holds its body (`crate::previews`), never a body fetched for it.
    pub fn preview(self) -> i32 {
        if self == Density::Relaxed { Self::LINE } else { 0 }
    }

    /// The sender's picture's size.
    pub fn picture(self) -> i32 {
        match self {
            Density::Comfortable => 40,
            Density::Compact => 32,
            Density::Relaxed => 48,
        }
    }

    /// The space above and below the two lines.
    pub fn padding(self) -> i32 {
        match self {
            Density::Comfortable => 14,
            Density::Compact => 6,
            Density::Relaxed => 20,
        }
    }

    /// The space between the lines.
    pub fn gap(self) -> i32 {
        match self {
            Density::Comfortable | Density::Compact => 4,
            Density::Relaxed => 6,
        }
    }

    /// The space at the row's start and between the picture and the text.
    pub fn inset(self) -> i32 {
        match self {
            Density::Comfortable | Density::Compact => 12,
            Density::Relaxed => 16,
        }
    }

    /// Each line of text is this high, in every density.
    pub const LINE: i32 = 20;

    /// The verified mark on a sender's picture, sized by the core's `verified_mark_at` rule.
    pub fn verified_mark(self) -> i32 {
        verified_mark_at(self.picture())
    }

    /// Whether label chips are a line under the subject (Comfortable and Relaxed), else inline at its end (Compact).
    pub fn chips_below(self) -> bool {
        self != Density::Compact
    }

    /// How many label chips show before "+N": two under the subject, one inline.
    pub fn chips_shown(self) -> usize {
        if self.chips_below() { 2 } else { 1 }
    }

    /// A row with label chips: a line and a gap taller where the chips are a line of their own (96, 112), else the same.
    pub fn row_with_chips(self) -> i32 {
        if self.chips_below() { self.row_height() + self.gap() + Self::LINE } else { self.row_height() }
    }

    /// The measures a list is drawn with, as the apps have them over the wire.
    pub fn metrics(self) -> cera_wire::views::ListMetrics {
        cera_wire::views::ListMetrics {
            row: self.row_height(),
            row_with_chips: self.row_with_chips(),
            picture: self.picture(),
            padding: self.padding(),
            gap: self.gap(),
            inset: self.inset(),
            line: Self::LINE,
            mark: self.verified_mark(),
            preview: self.preview(),
        }
    }
}

/// The message text sizes, as percentages. The first and last are the limits for a value kept on this computer.
pub const ZOOM_STEPS: &[i32] = &[50, 67, 80, 90, 100, 110, 120, 133, 150, 170, 200, 240, 300];
pub const MIN_MESSAGE_ZOOM: i32 = 50;
pub const MAX_MESSAGE_ZOOM: i32 = cera_wire::reading::MAX_MESSAGE_ZOOM;
pub const DEFAULT_MESSAGE_ZOOM: i32 = 100;

const fn default_calendar_hours() -> i32 {
    crate::calendar_zoom::DEFAULT_HOURS
}

const fn default_message_zoom() -> i32 {
    DEFAULT_MESSAGE_ZOOM
}

/// The next size above `current`, or the largest size at the upper end. Between steps, the next size above is used.
pub fn zoom_in(current: i32) -> i32 {
    if current < MIN_MESSAGE_ZOOM {
        return MIN_MESSAGE_ZOOM;
    }
    if current >= MAX_MESSAGE_ZOOM {
        return MAX_MESSAGE_ZOOM;
    }
    ZOOM_STEPS.iter().copied().find(|step| *step > current).unwrap_or(MAX_MESSAGE_ZOOM)
}

/// The next size below `current`, or the smallest size at the lower end. Between steps, the next size below is used.
pub fn zoom_out(current: i32) -> i32 {
    if current > MAX_MESSAGE_ZOOM {
        return MAX_MESSAGE_ZOOM;
    }
    if current <= MIN_MESSAGE_ZOOM {
        return MIN_MESSAGE_ZOOM;
    }
    ZOOM_STEPS.iter().copied().rev().find(|step| *step < current).unwrap_or(MIN_MESSAGE_ZOOM)
}

/// Cera's own settings, each with the default DESIGN.md decided.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    /// A conversation reads newest first, the view starting at the top (maintainer, 2026-12-26); off gives Proton's
    /// order, oldest first, the view going to the first unread.
    pub newest_first: bool,
    pub after_move: AfterMove,
    pub mark_read: MarkRead,
    /// Follow System, Light or Dark (Preferences, Appearance: Style).
    #[serde(default)]
    pub style: Style,
    /// Calendars' and labels' colours soft or vivid (Preferences, Appearance: Colours).
    #[serde(default)]
    pub colours: Colours,
    /// What a message's Standard background is in the dark style (Preferences, Mail: Message Backgrounds).
    #[serde(default)]
    pub message_backgrounds: MessageBackgrounds,
    pub default_reply: DefaultReply,
    /// Reply, Reply All and Forward open in a window of their own, Mail's habit, rather than inline.
    pub reply_in_window: bool,
    pub ask_links: AskLinks,
    /// The Calendar window's checks are kept in step with Proton ("Show and Hide Calendars on Every Device"): a
    /// calendar shown or hidden here is shown or hidden at Proton (the member's `Display`), and read from there. Off
    /// (the maintainer's decision, 2026-12-27), they are this computer's, a calendar not yet chosen following Proton.
    pub calendars_on_every_device: bool,
    /// Invitations the person declined show in the Calendar window, faded; off (as DESIGN.md has it), they are hidden.
    /// Cera's own: Proton's web calendar keeps no such setting.
    pub show_declined: bool,
    /// Up Next in the Calendar's sidebar: today's events still to come, Join where there is a link (D-0072). Off until
    /// the person turns it on, from View or Settings; Cera's own, on this computer.
    pub show_up_next: bool,
    /// This computer's reminders in the Calendar window (D-0082): Apple's Reminders, on the Mac only (D-0130; GNOME
    /// reads and ignores it). Off until the person turns them on (the sidebar's Scheduled Reminders); Cera's own, on this computer.
    #[serde(default)]
    pub show_reminders: bool,
    /// Days a week shows in Week: 5 (the working week, Monday to Friday) or 7 (Cera's own; Proton's `WeekLength` is
    /// the web calendar's and not followed).
    pub days_per_week: u8,
    /// The hours a day's grid starts and ends at, in whole hours: the grid opens scrolled to the start, and the hours
    /// outside them are tinted. Cera's own (the web calendar keeps no working hours).
    pub day_starts: u8,
    pub day_ends: u8,
    /// The Mail list's rows: Comfortable or Compact (Preferences, Mail: List Density).
    #[serde(default)]
    pub list_density: Density,
    /// Buttons at a row's top right while the pointer is on it (Preferences, Mail: Hover Actions), and which: up to
    /// three of `crate::hover::HoverAction::ALL`, shown in its one order.
    #[serde(default = "on")]
    pub hover_actions: bool,
    #[serde(default)]
    pub hover_choice: HoverActions,
    /// The message bodies' text size, as a percentage. The list, headers and window never zoom with it.
    #[serde(default = "default_message_zoom")]
    pub message_zoom: i32,
    /// How many hours of the day Calendar's Day and Week show at once (`crate::calendar_zoom`), one of its steps.
    #[serde(default = "default_calendar_hours")]
    pub calendar_hours: i32,
    /// Closing the last window leaves Cera running, for its notifications and the tray (DESIGN.md, "The tray and the
    /// menu bar item"; Preferences, General). Off, closing the last window quits.
    #[serde(default = "on")]
    pub run_in_background: bool,
    /// The tray's icon shows where the desktop has a tray (Preferences, General: Show in Top Bar); off, the item
    /// says it is passive and the desktop hides it.
    #[serde(default = "on")]
    pub show_in_top_bar: bool,
    /// The next event's title and time beside the Mac's menu bar item (Settings, General: Show Next Event in Menu
    /// Bar), off by default. The Mac's only: GNOME's tray shows icons alone.
    #[serde(default)]
    pub next_event_in_menu_bar: bool,
    /// The one notice "Cera is still running" has been given (DESIGN.md): it is said once, at the first close that
    /// leaves Cera running with no tray to show it. Kept here so it is said once, ever, on this computer.
    #[serde(default)]
    pub told_running: bool,
    /// Which unread mail the top bar icon counts (Preferences, General: Unread Count).
    #[serde(default)]
    pub unread_count: UnreadCount,
    /// The top bar icon in colour, the envelope with its seal, rather than the bar's own colour (Preferences, General:
    /// Colour Icon). Off by default: a symbolic icon follows the bar's colours, light or dark.
    #[serde(default)]
    pub top_bar_colour: bool,
    /// Cera opens when the person logs in, with no window (Preferences, General: Open at Login). The truth is the
    /// autostart entry the platform keeps; this is what was asked, to put the entry right at each start.
    #[serde(default)]
    pub open_at_login: bool,
    /// Open at Login has been offered, once, after the first sign-in (`cera_core::login`), whatever the answer was.
    #[serde(default)]
    pub told_login: bool,
    /// Calendar reminders notify (Preferences, Notifications). Which new mail notifies is each account's own
    /// (`cera_core::notify::Choices`).
    #[serde(default = "on")]
    pub notify_reminders: bool,
    /// Invitations waiting for an answer notify.
    #[serde(default = "on")]
    pub notify_invitations: bool,
    /// The Mac's global key for Go To from Anywhere, as the Mac writes a key (`cera_core::hotkey`); empty until the person
    /// records one in Settings: Cera binds none by itself.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub go_to_key: String,
    /// The App Icon's ground chosen for the desktop's light style and for its dark style (Preferences, Appearance); none
    /// until chosen, which is Ivory ([`Preferences::app_icon`]). A look of an earlier icon reads as none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_icon_light: Option<Ground>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_icon_dark: Option<Ground>,
    /// The dot's wax in every look (Preferences, Appearance: Seal Wax).
    #[serde(default)]
    pub seal_wax: Wax,
    /// The App Icon's frame on Linux (Preferences, Appearance: Frame): GNOME's objects or the Mac's rounded square. The
    /// Mac shows its rounded square whatever this says.
    #[serde(default)]
    pub app_icon_frame: Frame,
    /// Cera serves AI agents (Preferences, AI Agents): off until switched on (ARCHITECTURE.md, "Cera for AI agents").
    /// On, the running app serves the core's MCP server (`crate::mcp::server`); which accounts an agent sees is kept
    /// apart, by account (`crate::mcp::accounts`).
    #[serde(default)]
    pub ai_agents: bool,
    /// Where Proton Meet links open ([`MeetLinks`]): the browser until the person chooses Cera (Beta) or the Meet app.
    /// Kept before as a switch, `meetInCera`, whose on is read as Cera (the person had asked for Cera's window).
    #[serde(default)]
    pub meet_links: MeetLinks,
    /// What each account chose of microphone, camera and speakers for Proton Meet meetings (the meeting window's
    /// pickers, `crate::meeting::Choices`), by the account's user ID. Not a row of Preferences: chosen in the meeting.
    #[serde(default)]
    pub meet_devices: std::collections::BTreeMap<String, crate::meeting::Choices>,
    /// Proton Meet's microphone, as Vox Nubis's calls clean it (Preferences, General, Proton Meet; read as a meeting's
    /// call starts): Echo Cancellation (AEC3, fed what the speakers play) and Noise Suppression (RNNoise), each on by
    /// default, an escape hatch for a speakerphone that cancels its own echo, a studio, or a room where one misbehaves.
    #[serde(default = "on")]
    pub meet_echo_cancellation: bool,
    #[serde(default = "on")]
    pub meet_noise_suppression: bool,
    /// Pictures from Gravatar and Libravatar (Preferences, Privacy and Security): off until the person turns them on
    /// (the maintainer's decision, 2026-12-29), since it sends a hash of each sender's address to Libravatar
    /// (`crate::avatars`).
    #[serde(default)]
    pub sender_avatars: bool,
    /// Website icons (Preferences, Privacy and Security): on until the person turns them off (the maintainer's
    /// decision, 2026-12-29). A known sender's domain's icon, read from its own website by a paced fill, and from
    /// DuckDuckGo through Proton's image proxy when the site refuses (`crate::site_icons`).
    #[serde(default = "on")]
    pub website_icons: bool,
    /// What goes into the Mac's search index (Preferences, Privacy and Security: Show in Spotlight), a switch for each
    /// kind, all off until the person turns one on: the index lives outside Cera's encrypted store, so nothing is
    /// written to it unasked, and never a message's text (`crate::remote::spotlight`).
    #[serde(default)]
    pub spotlight_contacts: bool,
    #[serde(default)]
    pub spotlight_events: bool,
    #[serde(default)]
    pub spotlight_messages: bool,
    /// The account new contacts are saved in, by Proton user ID (Preferences, Contacts: Save Contacts In), and the first
    /// whose card is read; none is "The Account in Use", the rule before the choice (`crate::save_in`). Kept for an
    /// account whatever its state: one signed out is passed over until it is back, never forgotten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_contacts_in: Option<String>,
    /// A message Cera begins as a reply or a forward begins with the From address's signature too (Preferences,
    /// Composing: Signature in Replies and Forwards), between the place to write and the quoted part. A new message
    /// always does.
    #[serde(default = "on")]
    pub signature_in_replies: bool,
    /// Copy Encryption Keys Too (Preferences, Sync: Copy Contacts To): a follower's copies carry the main account's
    /// keys and sending preferences for each address. Off by default: a copy carries the card's ordinary details only,
    /// so a follower's keys and trust are never set by Cera unasked (`crate::contacts::bond`).
    #[serde(default)]
    pub copy_encryption_keys: bool,
    /// What becomes of a contact added in a follower outside Cera: asked about by default.
    #[serde(default)]
    pub contacts_added_outside: crate::contacts::bond::Outside,
    /// Get Beta Versions (Settings, General, the Mac's alone): Sparkle takes the feed's betas as well as its releases
    /// (`crate::updates`). None until it is decided, the first time the feed is read: on where the build running is
    /// newer than the feed's newest release (a beta's tester), off otherwise (`updates::beta_by_default`); kept from
    /// then on, so a beta that becomes the release leaves its testers on betas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub get_beta_versions: Option<bool>,
}

const fn on() -> bool {
    true
}

/// The hours Day starts and ends at, until the person says (a working day, 8 to 18).
pub const DAY_STARTS: u8 = 8;
pub const DAY_ENDS: u8 = 18;

impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            newest_first: true,
            after_move: AfterMove::default(),
            mark_read: MarkRead::default(),
            style: Style::default(),
            colours: Colours::default(),
            message_backgrounds: MessageBackgrounds::Automatic,
            default_reply: DefaultReply::default(),
            reply_in_window: false,
            ask_links: AskLinks::default(),
            calendars_on_every_device: false,
            show_declined: false,
            show_up_next: false,
            show_reminders: false,
            days_per_week: 7,
            day_starts: DAY_STARTS,
            day_ends: DAY_ENDS,
            list_density: Density::default(),
            hover_actions: true,
            hover_choice: HoverActions::default(),
            message_zoom: DEFAULT_MESSAGE_ZOOM,
            calendar_hours: crate::calendar_zoom::DEFAULT_HOURS,
            run_in_background: true,
            show_in_top_bar: true,
            next_event_in_menu_bar: false,
            told_running: false,
            unread_count: UnreadCount::default(),
            top_bar_colour: false,
            open_at_login: false,
            told_login: false,
            notify_reminders: true,
            notify_invitations: true,
            go_to_key: String::new(),
            app_icon_light: None,
            app_icon_dark: None,
            seal_wax: Wax::default(),
            app_icon_frame: Frame::default(),
            ai_agents: false,
            meet_links: MeetLinks::Browser,
            meet_devices: std::collections::BTreeMap::new(),
            meet_echo_cancellation: true,
            meet_noise_suppression: true,
            sender_avatars: false,
            website_icons: true,
            spotlight_contacts: false,
            spotlight_events: false,
            spotlight_messages: false,
            save_contacts_in: None,
            signature_in_replies: true,
            copy_encryption_keys: false,
            contacts_added_outside: crate::contacts::bond::Outside::Ask,
            get_beta_versions: None,
        }
    }
}

impl Preferences {
    /// The settings in `json`, each one that is missing or cannot be read at its default: a value from a newer Cera,
    /// or a file edited by hand, costs that setting alone.
    pub fn from_json(json: &[u8]) -> Self {
        let defaults = Preferences::default();
        let Ok(Value::Object(kept)) = serde_json::from_slice::<Value>(json) else { return defaults };
        fn field<T: DeserializeOwned>(kept: &Map<String, Value>, name: &str, default: T) -> T {
            kept.get(name).and_then(|value| serde_json::from_value(value.clone()).ok()).unwrap_or(default)
        }
        Preferences {
            newest_first: field(&kept, "newestFirst", defaults.newest_first),
            after_move: field(&kept, "afterMove", defaults.after_move),
            mark_read: field(&kept, "markRead", defaults.mark_read),
            style: field(&kept, "style", defaults.style),
            colours: field(&kept, "colours", defaults.colours),
            // Before the choice of three, a switch: "Use Dark Backgrounds for Messages", on meaning every message dark.
            message_backgrounds: field(
                &kept,
                "messageBackgrounds",
                if field(&kept, "darkBackgrounds", false) { MessageBackgrounds::EveryDark } else { defaults.message_backgrounds },
            ),
            default_reply: field(&kept, "defaultReply", defaults.default_reply),
            reply_in_window: field(&kept, "replyInWindow", defaults.reply_in_window),
            ask_links: field(&kept, "askLinks", defaults.ask_links),
            calendars_on_every_device: field(&kept, "calendarsOnEveryDevice", defaults.calendars_on_every_device),
            show_declined: field(&kept, "showDeclined", defaults.show_declined),
            show_up_next: field(&kept, "showUpNext", defaults.show_up_next),
            show_reminders: field(&kept, "showReminders", defaults.show_reminders),
            days_per_week: field(&kept, "daysPerWeek", defaults.days_per_week),
            day_starts: field(&kept, "dayStarts", defaults.day_starts),
            day_ends: field(&kept, "dayEnds", defaults.day_ends),
            list_density: field(&kept, "listDensity", defaults.list_density),
            hover_actions: field(&kept, "hoverActions", defaults.hover_actions),
            hover_choice: field(&kept, "hoverChoice", defaults.hover_choice),
            message_zoom: field(&kept, "messageZoom", defaults.message_zoom)
                .clamp(MIN_MESSAGE_ZOOM, MAX_MESSAGE_ZOOM),
            calendar_hours: crate::calendar_zoom::snap(field(&kept, "calendarHours", defaults.calendar_hours)),
            run_in_background: field(&kept, "runInBackground", defaults.run_in_background),
            show_in_top_bar: field(&kept, "showInTopBar", defaults.show_in_top_bar),
            next_event_in_menu_bar: field(&kept, "nextEventInMenuBar", defaults.next_event_in_menu_bar),
            told_running: field(&kept, "toldRunning", defaults.told_running),
            unread_count: field(&kept, "unreadCount", defaults.unread_count),
            top_bar_colour: field(&kept, "topBarColour", defaults.top_bar_colour),
            open_at_login: field(&kept, "openAtLogin", defaults.open_at_login),
            told_login: field(&kept, "toldLogin", defaults.told_login),
            notify_reminders: field(&kept, "notifyReminders", defaults.notify_reminders),
            notify_invitations: field(&kept, "notifyInvitations", defaults.notify_invitations),
            go_to_key: field(&kept, "goToKey", defaults.go_to_key),
            app_icon_light: field(&kept, "appIconLight", defaults.app_icon_light),
            app_icon_dark: field(&kept, "appIconDark", defaults.app_icon_dark),
            seal_wax: field(&kept, "sealWax", defaults.seal_wax),
            app_icon_frame: field(&kept, "appIconFrame", defaults.app_icon_frame),
            ai_agents: field(&kept, "aiAgents", defaults.ai_agents),
            // Before the choice of three, a switch: "Open Proton Meet in Cera", on meaning Cera's window.
            meet_links: field(
                &kept,
                "meetLinks",
                if field(&kept, "meetInCera", false) { MeetLinks::Cera } else { defaults.meet_links },
            ),
            meet_devices: field(&kept, "meetDevices", defaults.meet_devices),
            meet_echo_cancellation: field(&kept, "meetEchoCancellation", defaults.meet_echo_cancellation),
            meet_noise_suppression: field(&kept, "meetNoiseSuppression", defaults.meet_noise_suppression),
            sender_avatars: field(&kept, "senderAvatars", defaults.sender_avatars),
            website_icons: field(&kept, "websiteIcons", defaults.website_icons),
            spotlight_contacts: field(&kept, "spotlightContacts", defaults.spotlight_contacts),
            spotlight_events: field(&kept, "spotlightEvents", defaults.spotlight_events),
            spotlight_messages: field(&kept, "spotlightMessages", defaults.spotlight_messages),
            save_contacts_in: field(&kept, "saveContactsIn", defaults.save_contacts_in).filter(|user_id| !user_id.is_empty()),
            signature_in_replies: field(&kept, "signatureInReplies", defaults.signature_in_replies),
            copy_encryption_keys: field(&kept, "copyEncryptionKeys", defaults.copy_encryption_keys),
            contacts_added_outside: field(&kept, "contactsAddedOutside", defaults.contacts_added_outside),
            get_beta_versions: field(&kept, "getBetaVersions", defaults.get_beta_versions),
        }
        .sane()
    }

    /// The App Icon look for the light or the dark style: the ground chosen for it (else Ivory), the wax chosen, and
    /// the frame chosen on Linux, the Mac's rounded square on the Mac.
    pub fn app_icon(&self, platform: Platform, dark: bool) -> AppIcon {
        let chosen = if dark { self.app_icon_dark } else { self.app_icon_light };
        let frame = match platform {
            Platform::Linux => self.app_icon_frame,
            Platform::Mac => Frame::default_for(Platform::Mac),
        };
        AppIcon { ground: chosen.unwrap_or_default(), wax: self.seal_wax, frame }
    }

    /// The settings with each value Cera can use: a week of 5 or 7 days, a day that starts before it ends within 24
    /// hours. One that is not (a file edited by hand) goes back to its default.
    fn sane(mut self) -> Self {
        let defaults = Preferences::default();
        if !matches!(self.days_per_week, 5 | 7) {
            self.days_per_week = defaults.days_per_week;
        }
        if self.day_starts >= self.day_ends || self.day_ends > 24 {
            self.day_starts = defaults.day_starts;
            self.day_ends = defaults.day_ends;
        }
        self
    }

    /// The settings kept at `path`; the defaults where there is no file yet.
    pub fn load(path: &Path) -> Self {
        std::fs::read(path).map(|json| Self::from_json(&json)).unwrap_or_default()
    }

    /// Keeps the settings at `path`, whole or not at all: written beside it, then put in its place.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        let beside = path.with_extension("json.new");
        std::fs::write(&beside, json)?;
        std::fs::rename(&beside, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hover::HoverAction;

    #[test]
    fn the_defaults_are_designs() {
        let defaults = Preferences::default();
        assert!(defaults.newest_first, "newest at the top (maintainer, 2026-12-26)");
        assert_eq!(defaults.after_move, AfterMove::Next);
        assert_eq!(defaults.mark_read, MarkRead::AfterThreeSeconds, "after three seconds (maintainer, 2026-12-29)");
        assert_eq!(defaults.style, Style::FollowSystem, "the desktop's style until chosen");
        assert_eq!(
            defaults.message_backgrounds,
            MessageBackgrounds::Automatic,
            "a designed mail light in the dark style until asked (maintainer, 2026-12-27), the rest on the window"
        );
        assert_eq!(defaults.default_reply, DefaultReply::Reply);
        assert!(!defaults.reply_in_window, "inline, at the top of the conversation");
        assert_eq!(defaults.ask_links, AskLinks::OnlyWhenSuspicious);
        assert!(!defaults.calendars_on_every_device, "the checks are this computer's (maintainer, 2026-12-27)");
        assert!(!defaults.show_declined, "declined invitations hidden");
        assert!(!defaults.show_up_next, "Up Next off until turned on (D-0072)");
        assert!(!defaults.show_reminders, "reminders off until turned on (D-0082)");
        assert_eq!((defaults.days_per_week, defaults.day_starts, defaults.day_ends), (7, 8, 18));
        assert!(defaults.run_in_background && defaults.show_in_top_bar, "the tray on, closing the window keeps Cera running");
        assert!(!defaults.told_running, "the one notice not yet given");
        assert_eq!(defaults.unread_count, UnreadCount::InboxOnly, "the Inbox's count, as the dock's badge");
        assert!(!defaults.top_bar_colour, "the symbolic icon, in the bar's own colour");
        assert!(!defaults.open_at_login && !defaults.told_login, "Cera opens at login only when asked, and has not yet asked");
        assert!(defaults.notify_reminders && defaults.notify_invitations, "reminders and invitations notify");
        assert_eq!(defaults.list_density, Density::Comfortable, "the relaxed list is the default (maintainer, 2026-12-28)");
        assert!(defaults.hover_actions, "hover actions on");
        assert_eq!(defaults.hover_choice.chosen(), [HoverAction::Read, HoverAction::Archive, HoverAction::Trash]);
    }

    /// The message backgrounds are read by their words; the switch they replaced, on, is every message dark.
    #[test]
    fn the_message_backgrounds_are_read_and_the_old_switch_too() {
        let read = |json: &str| Preferences::from_json(json.as_bytes()).message_backgrounds;
        assert_eq!(read(r#"{"messageBackgrounds": "every-light"}"#), MessageBackgrounds::EveryLight);
        assert_eq!(read(r#"{"darkBackgrounds": true}"#), MessageBackgrounds::EveryDark);
        assert_eq!(read(r#"{"darkBackgrounds": false}"#), MessageBackgrounds::Automatic);
        assert_eq!(read(r#"{"darkBackgrounds": true, "messageBackgrounds": "automatic"}"#), MessageBackgrounds::Automatic);
        assert_eq!(MessageBackgrounds::ALL.map(MessageBackgrounds::title), ["Automatic", "Every Message Light", "Every Message Dark"]);
    }

    /// Where Meet links open is read by its words; the switch it replaced, on, is Cera's window.
    #[test]
    fn where_meet_links_open_is_read_and_the_old_switch_too() {
        let read = |json: &str| Preferences::from_json(json.as_bytes()).meet_links;
        assert_eq!(read(r#"{"meetLinks": "meet-app"}"#), MeetLinks::MeetApp);
        assert_eq!(read(r#"{"meetInCera": true}"#), MeetLinks::Cera);
        assert_eq!(read(r#"{"meetInCera": false}"#), MeetLinks::Browser);
        assert_eq!(read(r#"{"meetInCera": true, "meetLinks": "browser"}"#), MeetLinks::Browser);
    }

    /// The density is read by its words.
    #[test]
    fn the_lists_density_is_read_by_its_words() {
        assert_eq!(Preferences::from_json(br#"{"listDensity": "compact"}"#).list_density, Density::Compact);
        assert_eq!(Preferences::from_json(br#"{"listDensity": "huge"}"#).list_density, Density::Comfortable);
        let read = Preferences::from_json(br#"{"hoverChoice": ["spam", "trash", "archive", "read"]}"#);
        assert_eq!(read.hover_choice.count(), 3, "at most three, whatever a file says");
        assert_eq!(Density::Comfortable.row_height(), 72);
        assert_eq!(Density::Compact.row_height(), 56);
        assert_eq!(Density::Relaxed.row_height(), 112);
        assert_eq!(Preferences::from_json(br#"{"listDensity": "relaxed"}"#).list_density, Density::Relaxed);
        assert_eq!(Density::ALL.map(Density::title), ["Comfortable", "Compact", "Relaxed"]);
        for density in Density::ALL {
            let lines = if density.preview() > 0 { 3 } else { 2 };
            let text = lines * Density::LINE + (lines - 1) * density.gap();
            assert_eq!(density.row_height(), text.max(density.picture()) + 2 * density.padding(), "the lines (Relaxed's third the preview's place), a gap apart, or the picture, padded");
        }
    }

    /// The verified mark's size is the core's rule at each picture size and for every density.
    #[test]
    fn the_verified_mark_follows_the_cores_rule() {
        assert_eq!(verified_mark_at(48), 14);
        assert_eq!(verified_mark_at(40), 12);
        assert_eq!(verified_mark_at(32), 10);
        for density in Density::ALL {
            assert_eq!(density.verified_mark(), verified_mark_at(density.picture()));
        }
    }

    #[test]
    fn a_week_and_a_day_the_calendar_cannot_use_go_back_to_the_defaults() {
        let read = Preferences::from_json(br#"{"daysPerWeek": 6, "dayStarts": 20, "dayEnds": 9}"#);
        assert_eq!(read, Preferences::default());
        let read = Preferences::from_json(br#"{"daysPerWeek": 5, "dayStarts": 7, "dayEnds": 24}"#);
        assert_eq!((read.days_per_week, read.day_starts, read.day_ends), (5, 7, 24));
        assert_eq!(Preferences::from_json(br#"{"dayStarts": 12}"#).day_starts, 12, "the end stays 18");
    }

    #[test]
    fn kept_and_read_again() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("data").join(FILE);
        assert_eq!(Preferences::load(&path), Preferences::default(), "no file yet");
        let changed = Preferences {
            newest_first: false,
            after_move: AfterMove::List,
            mark_read: MarkRead::Manually,
            style: Style::Dark,
            colours: Colours::Vivid,
            message_backgrounds: MessageBackgrounds::EveryDark,
            default_reply: DefaultReply::ReplyAll,
            reply_in_window: true,
            ask_links: AskLinks::Always,
            calendars_on_every_device: true,
            show_declined: true,
            show_up_next: true,
            show_reminders: true,
            days_per_week: 5,
            day_starts: 9,
            day_ends: 17,
            list_density: Density::Compact,
            hover_actions: false,
            hover_choice: HoverActions::default().with(HoverAction::Read, false).with(HoverAction::Snooze, true),
            message_zoom: 130,
            calendar_hours: 6,
            run_in_background: false,
            show_in_top_bar: false,
            next_event_in_menu_bar: true,
            told_running: true,
            unread_count: UnreadCount::AllUnread,
            top_bar_colour: true,
            open_at_login: true,
            told_login: true,
            notify_reminders: false,
            notify_invitations: false,
            go_to_key: "⌃⌥J".to_owned(),
            app_icon_light: Some(Ground::Red),
            app_icon_dark: Some(Ground::Ink),
            seal_wax: Wax::Violet,
            app_icon_frame: Frame::Rounded,
            ai_agents: true,
            meet_links: MeetLinks::MeetApp,
            meet_devices: Default::default(),
            meet_echo_cancellation: false,
            meet_noise_suppression: false,
            sender_avatars: true,
            website_icons: false,
            spotlight_contacts: true,
            spotlight_events: false,
            spotlight_messages: true,
            save_contacts_in: Some("user-work".to_owned()),
            signature_in_replies: false,
            copy_encryption_keys: true,
            contacts_added_outside: crate::contacts::bond::Outside::MoveToMain,
            get_beta_versions: Some(true),
        };
        changed.save(&path).expect("kept");
        assert_eq!(Preferences::load(&path), changed);
        assert!(!path.with_extension("json.new").exists(), "nothing left beside it");
        let text = std::fs::read_to_string(&path).expect("the file");
        assert!(text.contains("\"afterMove\": \"list\"") && text.contains("\"markRead\": \"manually\""), "{text}");
        assert!(text.contains("\"style\": \"dark\""), "{text}");
        assert!(text.contains("\"unreadCount\": \"allUnread\""), "{text}");
        assert!(text.contains("\"appIconDark\": \"ink\"") && text.contains("\"sealWax\": \"violet\""), "{text}");
        assert!(text.contains("\"appIconFrame\": \"rounded\""), "{text}");
    }

    #[test]
    fn the_app_icon_is_ivory_until_chosen_and_an_old_or_bad_one_costs_itself_alone() {
        let defaults = Preferences::default();
        assert!(!defaults.ai_agents, "AI agents are off until switched on (ROADMAP.md, \"Cera for AI agents\")");
        assert_eq!(defaults.meet_links, MeetLinks::Browser, "Meet links open in the browser until the person chooses (maintainer, 2026-12-31)");
        assert!(defaults.meet_echo_cancellation && defaults.meet_noise_suppression, "both on by default, as Vox Nubis's (D-0136)");
        assert!(!defaults.sender_avatars, "pictures from Gravatar and Libravatar are off until turned on");
        assert!(defaults.website_icons, "website icons are on until turned off");
        assert_eq!(defaults.save_contacts_in, None, "contacts are saved by today's rule until an account is chosen");
        assert!(defaults.signature_in_replies, "a reply and a forward begin with the signature (maintainer, 2026-12-30)");
        assert!(!defaults.copy_encryption_keys, "a copy carries the ordinary details only until Copy Encryption Keys Too");
        assert_eq!(defaults.contacts_added_outside, crate::contacts::bond::Outside::Ask, "a contact added outside Cera is asked about");
        assert_eq!(defaults.app_icon(Platform::Linux, false).key(), "ivory");
        assert_eq!(defaults.app_icon(Platform::Linux, true).key(), "ivory", "Ivory in the dark style too (maintainer, 2026-12-29)");
        assert_eq!(defaults.app_icon(Platform::Mac, true).key(), "ivory-rounded");
        let read = Preferences::from_json(br#"{"appIconLight": "ink", "appIconDark": "sand", "sealWax": "green", "appIconFrame": "tile", "launchWindow": "contacts"}"#);
        assert_eq!(read.app_icon(Platform::Linux, false).key(), "ink");
        assert_eq!(read.app_icon(Platform::Linux, true).key(), "ivory", "a ground that is not one is the default");
        assert_eq!(read.seal_wax, Wax::Red);
        assert_eq!(read.app_icon_frame, Frame::Object);
        assert_eq!(read.go_to_key, "", "no key of Cera's own: none until the person records one");
        // A look of the earlier icon (the tablets and envelopes, before 2026-12-29) is no ground: the default shows.
        let old = Preferences::from_json(br#"{"appIconLight": "tablet-rounded", "appIconDark": "envelope-blue-night", "sealWax": "violet"}"#);
        assert_eq!((old.app_icon_light, old.app_icon_dark), (None, None));
        assert_eq!(old.app_icon(Platform::Linux, true).key(), "ivory-violet", "the wax chosen is kept");
        let rounded = Preferences::from_json(br#"{"appIconDark": "red", "appIconFrame": "rounded"}"#);
        assert_eq!(rounded.app_icon(Platform::Linux, true).key(), "red-rounded");
        assert_eq!(rounded.app_icon(Platform::Mac, false).key(), "ivory-rounded");
        assert_eq!(Preferences { app_icon_frame: Frame::Object, ..rounded }.app_icon(Platform::Mac, true).key(), "red-rounded", "the Mac's frame always");
    }

    #[test]
    fn a_value_that_cannot_be_read_costs_that_setting_alone() {
        let read = Preferences::from_json(br#"{"newestFirst": false, "afterMove": "sideways", "askLinks": 3, "new": 1}"#);
        assert_eq!(read, Preferences { newest_first: false, ..Preferences::default() });
        assert_eq!(Preferences::from_json(b"not json"), Preferences::default());
    }

    /// Next works down the list and turns back at its end; Previous the other way; Back to the List selects nothing.
    #[test]
    fn what_is_selected_after_a_move() {
        // Rows 0 to 4; 2 and 3 leave.
        assert_eq!(AfterMove::Next.pick(5, &[2, 3]), Some(4));
        assert_eq!(AfterMove::Previous.pick(5, &[3, 2]), Some(1));
        assert_eq!(AfterMove::List.pick(5, &[2, 3]), None);
        // At the ends each turns.
        assert_eq!(AfterMove::Next.pick(5, &[4]), Some(3));
        assert_eq!(AfterMove::Previous.pick(5, &[0]), Some(1));
        // Rows apart: the next after the last, the previous before the first.
        assert_eq!(AfterMove::Next.pick(6, &[1, 3]), Some(4));
        assert_eq!(AfterMove::Previous.pick(6, &[1, 3]), Some(0));
        // Everything leaves, or nothing does.
        assert_eq!(AfterMove::Next.pick(2, &[0, 1]), None);
        assert_eq!(AfterMove::Next.pick(2, &[]), None);
    }

    #[test]
    fn marking_read_waits_as_chosen() {
        assert_eq!(MarkRead::AtOnce.delay(), Some(Duration::ZERO));
        assert_eq!(MarkRead::AfterThreeSeconds.delay(), Some(Duration::from_secs(3)));
        assert_eq!(MarkRead::Manually.delay(), None);
    }

    #[test]
    fn an_earlier_after_two_seconds_reads_as_after_three_and_when_opened_stays() {
        let read = |kept: &str| Preferences::from_json(format!(r#"{{"markRead": "{kept}"}}"#).as_bytes()).mark_read;
        assert_eq!(read("after-two-seconds"), MarkRead::AfterThreeSeconds);
        assert_eq!(read("at-once"), MarkRead::AtOnce, "a kept When Opened stays");
        assert_eq!(read("manually"), MarkRead::Manually);
        assert_eq!(Preferences::from_json(b"{}").mark_read, MarkRead::AfterThreeSeconds, "none kept: the default");
        let text = serde_json::to_string(&MarkRead::AfterThreeSeconds).expect("JSON");
        assert_eq!(text, "\"after-three-seconds\"", "kept by its new name");
    }

    #[test]
    fn the_style_is_kept_by_its_name_and_a_bad_one_follows_the_system() {
        let read = |kept: &str| Preferences::from_json(format!(r#"{{"style": "{kept}"}}"#).as_bytes()).style;
        assert_eq!(read("light"), Style::Light);
        assert_eq!(read("dark"), Style::Dark);
        assert_eq!(read("follow-system"), Style::FollowSystem);
        assert_eq!(read("sepia"), Style::FollowSystem);
        assert_eq!(Style::ALL.map(Style::title), ["Follow System", "Light", "Dark"]);
    }

    #[test]
    fn colours_are_soft_until_vivid_is_chosen_and_a_bad_one_is_soft() {
        assert_eq!(Preferences::default().colours, Colours::Soft);
        let read = |kept: &str| Preferences::from_json(format!(r#"{{"colours": "{kept}"}}"#).as_bytes()).colours;
        assert_eq!(read("vivid"), Colours::Vivid);
        assert_eq!(read("soft"), Colours::Soft);
        assert_eq!(read("neon"), Colours::Soft);
        assert_eq!(Colours::ALL.map(Colours::title), ["Soft", "Vivid"]);
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        Preferences { colours: Colours::Vivid, ..Preferences::default() }.save(&path).expect("kept");
        assert!(std::fs::read_to_string(&path).expect("the file").contains("\"colours\": \"vivid\""));
        assert_eq!(Preferences::load(&path).colours, Colours::Vivid);
    }

    #[test]
    fn after_move_pick_handles_each_choice_and_leaving_shape() {
        let cases = [
            (5, &[0][..], Some(1), Some(1), None),
            (5, &[2][..], Some(3), Some(1), None),
            (5, &[4][..], Some(3), Some(3), None),
            (6, &[1, 2][..], Some(3), Some(0), None),
            (6, &[1, 3][..], Some(4), Some(0), None),
            (3, &[0, 1, 2][..], None, None, None),
            (5, &[][..], None, None, None),
        ];
        for &(count, leaving, next, previous, list) in &cases {
            assert_eq!(AfterMove::Next.pick(count, leaving), next, "Next, leaving {leaving:?}");
            assert_eq!(
                AfterMove::Previous.pick(count, leaving),
                previous,
                "Previous, leaving {leaving:?}"
            );
            assert_eq!(AfterMove::List.pick(count, leaving), list, "List, leaving {leaving:?}");
        }
    }

    #[test]
    fn from_json_uses_defaults_for_an_empty_file_or_object() {
        assert_eq!(Preferences::from_json(b""), Preferences::default());
        assert_eq!(Preferences::from_json(b"{}"), Preferences::default());
    }

    #[test]
    fn from_json_ignores_unknown_keys() {
        assert_eq!(
            Preferences::from_json(br#"{"futureSetting": true}"#),
            Preferences::default()
        );
        let read = Preferences::from_json(br#"{"newestFirst": false, "futureSetting": true}"#);
        assert_eq!(read, Preferences { newest_first: false, ..Preferences::default() });
    }

    #[test]
    fn from_json_defaults_only_the_setting_with_the_wrong_type() {
        let read = Preferences::from_json(
            br#"{
                "newestFirst": "yes",
                "afterMove": "previous",
                "markRead": "manually",
                "darkBackgrounds": true,
                "defaultReply": "reply-all",
                "replyInWindow": true,
                "askLinks": "always",
                "calendarsOnEveryDevice": true,
                "showDeclined": true
            }"#,
        );
        assert_eq!(
            read,
            Preferences {
                newest_first: true,
                after_move: AfterMove::Previous,
                mark_read: MarkRead::Manually,
                message_backgrounds: MessageBackgrounds::EveryDark,
                default_reply: DefaultReply::ReplyAll,
                reply_in_window: true,
                ask_links: AskLinks::Always,
                calendars_on_every_device: true,
                show_declined: true,
                message_zoom: 100,
                ..Preferences::default()
            }
        );
    }

    #[test]
    fn save_and_load_round_trip_in_a_temporary_folder() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join(FILE);
        let kept = Preferences {
            newest_first: false,
            after_move: AfterMove::List,
            mark_read: MarkRead::AfterThreeSeconds,
            style: Style::Light,
            message_backgrounds: MessageBackgrounds::EveryDark,
            default_reply: DefaultReply::ReplyAll,
            reply_in_window: true,
            ask_links: AskLinks::Always,
            calendars_on_every_device: true,
            show_declined: true,
            show_up_next: true,
            message_zoom: 130,
            ..Preferences::default()
        };
        kept.save(&path).expect("save settings");
        assert_eq!(Preferences::load(&path), kept);
    }

    #[test]
    fn message_zoom_steps_in_both_directions() {
        for pair in ZOOM_STEPS.windows(2) {
            assert_eq!(zoom_in(pair[0]), pair[1]);
            assert_eq!(zoom_out(pair[1]), pair[0]);
        }
        assert_eq!(zoom_in(300), 300);
        assert_eq!(zoom_out(50), 50);
        assert_eq!(zoom_in(75), 80);
        assert_eq!(zoom_out(75), 67);
        assert_eq!(zoom_in(-10), 50);
        assert_eq!(zoom_out(400), 300);
    }

    #[test]
    fn message_zoom_is_clamped_when_read() {
        assert_eq!(Preferences::default().message_zoom, DEFAULT_MESSAGE_ZOOM);
        assert_eq!(Preferences::from_json(b"{}").message_zoom, 100);
        assert_eq!(Preferences::from_json(br#"{"messageZoom": 20}"#).message_zoom, 50);
        assert_eq!(Preferences::from_json(br#"{"messageZoom": 500}"#).message_zoom, 300);
        assert_eq!(Preferences::from_json(br#"{"messageZoom": "large"}"#).message_zoom, 100);
    }

    #[test]
    fn message_zoom_survives_a_round_trip() {
        let kept = Preferences { message_zoom: 150, ..Preferences::default() };
        let json = serde_json::to_vec(&kept).expect("settings JSON");
        assert_eq!(Preferences::from_json(&json), kept);
    }

    #[test]
    fn calendar_hours_start_at_twelve_and_snap_to_a_step_when_read() {
        assert_eq!(Preferences::default().calendar_hours, 12);
        assert_eq!(Preferences::from_json(b"{}").calendar_hours, 12);
        assert_eq!(Preferences::from_json(br#"{"calendarHours": 8}"#).calendar_hours, 8);
        assert_eq!(Preferences::from_json(br#"{"calendarHours": 1}"#).calendar_hours, 4);
        assert_eq!(Preferences::from_json(br#"{"calendarHours": 90}"#).calendar_hours, 24);
        assert_eq!(Preferences::from_json(br#"{"calendarHours": "all"}"#).calendar_hours, 12);
        let kept = Preferences { calendar_hours: 6, ..Preferences::default() };
        let json = serde_json::to_vec(&kept).expect("settings JSON");
        assert_eq!(Preferences::from_json(&json), kept);
    }
}

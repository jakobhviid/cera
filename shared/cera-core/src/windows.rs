//! Where Cera's windows were, kept across runs (DESIGN.md, "The three windows"): each kind's size and whether it was
//! maximized, which of Mail, Calendar and Contacts were open when Cera quit, so the next plain start opens them
//! again, and the place inside each (the mailbox and message, the view and date, the group and contact). Cera's own,
//! on this computer, in `windows.json` in the app's data folder; never at Proton, and read without asking it
//! anything. An account is only ever a key here (its user ID, AGENTS.md: every account is a key), so a place of an
//! account that is gone is a place that falls back, never one that points at another account.
//!
//! What a platform can restore differs: GNOME's compositor places a window itself, so there a window's size and
//! whether it was maximized are what is kept; the Mac's windows restore their place as well. The platform draws; what
//! is kept and what opens at a start is decided here, so both read the same file's meaning.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};


/// The file's name in the data folder.
pub const FILE: &str = "windows.json";

/// The narrowest and the shortest a window is made (phone width, and the height below which a header bar and a row do
/// not fit): what a window's own minimum is, so a kept size below it is a damaged one.
pub const MIN_WIDTH: i32 = 360;
pub const MIN_HEIGHT: i32 = 294;

/// The largest a kept size is believed: a file edited by hand, or a monitor that went away, never makes a window no
/// screen can show.
pub const MAX_SIZE: i32 = 8192;

/// A kind of window whose place is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Mail,
    Calendar,
    Contacts,
    /// A message opened in a window of its own: one size for them all, since there may be several.
    Viewer,
}

impl Kind {
    /// The three windows that open at a start, in the order Cera opens them.
    pub const MAIN: [Kind; 3] = [Kind::Mail, Kind::Calendar, Kind::Contacts];

    /// The size a window of this kind has until the person changes it (width, height).
    pub fn default_size(self) -> (i32, i32) {
        match self {
            Kind::Mail | Kind::Calendar => (1100, 760),
            Kind::Contacts => (1000, 700),
            Kind::Viewer => (760, 640),
        }
    }

    /// The list column the divider widens in a window of this kind: Mail's message list and Contacts' contacts.
    pub fn column(self) -> Option<Column> {
        match self {
            Kind::Mail => Some(Column { default: 380, min: 320, max: 560, pane_min: 420 }),
            Kind::Contacts => Some(Column { default: 320, min: 260, max: 480, pane_min: 380 }),
            Kind::Calendar | Kind::Viewer => None,
        }
    }

    /// Whether a window of this kind is opened again at the next start: the three windows are; a message opened to be
    /// read, which there may be several of, is not.
    pub fn reopens(self) -> bool {
        self != Kind::Viewer
    }
}

/// A window's size, and whether it was maximized. The size is the one it has when not maximized, so unmaximizing
/// after a restart gives back the size the person had.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    pub width: i32,
    pub height: i32,
    #[serde(default)]
    pub maximized: bool,
}

impl Frame {
    /// The frame of a kind not yet moved or resized.
    pub fn default_of(kind: Kind) -> Self {
        let (width, height) = kind.default_size();
        Frame { width, height, maximized: false }
    }

    /// Whether the size is one a window can have: not below its minimum, not past what a screen shows.
    fn usable(self) -> bool {
        (MIN_WIDTH..=MAX_SIZE).contains(&self.width) && (MIN_HEIGHT..=MAX_SIZE).contains(&self.height)
    }
}

/// A window's list column, the one the divider widens (DESIGN.md, "Layout"): where it starts, the least and the most
/// it is, and the least the pane beside it keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    pub default: u16,
    pub min: u16,
    pub max: u16,
    /// The least the reading pane or the card keeps beside the list, so a wide list never crowds it out.
    pub pane_min: i32,
}

impl Column {
    /// The width the list takes when the person chose `chosen` and the list and the pane have `available` between
    /// them: the choice within the column's limits, and never so wide that the pane keeps less than `pane_min`; when
    /// the window is too small for both, the list holds its least and the pane takes the rest. The choice itself is not
    /// changed by a small window: it comes back when the window grows.
    pub fn width_in(self, chosen: i32, available: i32) -> i32 {
        let (least, most) = (i32::from(self.min), i32::from(self.max));
        chosen.clamp(least, (available - self.pane_min).clamp(least, most))
    }

    fn clamped(self, width: u16) -> u16 {
        width.clamp(self.min, self.max)
    }
}

/// What the person set out in one window, kept beside its size: whether the sidebar shows and how wide the list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    /// What the person chose for the sidebar, shown or hidden; none until they do, when the window's own first
    /// sight holds (shown, except Contacts' with one account or bound ones: [`crate::contacts::sidebar::starts_open`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar: Option<bool>,
    /// The list's width in logical pixels, as dragged; none until dragged.
    #[serde(default)]
    pub list_width: Option<u16>,
    /// The Calendar window's event pane, as the person last left it: in Day (shown until hidden there, the calendar
    /// review's finding 8), and in the other views (hidden until shown). None until they show or hide it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day_pane: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<bool>,
}

impl Layout {
    /// Whether the sidebar shows: as the person chose, else `first` (what the window opens with).
    #[must_use]
    pub fn sidebar_or(self, first: bool) -> bool {
        self.sidebar.unwrap_or(first)
    }
}

impl Default for Layout {
    fn default() -> Self {
        Layout { sidebar: None, list_width: None, day_pane: None, pane: None }
    }
}

/// What is kept of the windows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Windows {
    #[serde(default)]
    frames: BTreeMap<Kind, Frame>,
    /// Which of the three windows are open now, so at quit they are what was open.
    #[serde(default)]
    open: Vec<Kind>,
    /// Where the person was inside each of the three windows.
    #[serde(default)]
    inside: Inside,
    /// How each window was laid out: the sidebar shown or hidden, the list's width.
    #[serde(default)]
    layouts: BTreeMap<Kind, Layout>,
}

/// Where the person was inside each window. Each part is read alone: one that cannot be read is dropped, the rest kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inside {
    #[serde(default)]
    pub mail: Option<MailPlace>,
    #[serde(default)]
    pub calendar: Option<CalendarPlace>,
    #[serde(default)]
    pub contacts: Option<ContactsPlace>,
}

/// Mail's place: the sidebar row whose list showed, and the conversation or message shown beside it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailPlace {
    /// The sidebar row's key, its accounts by user ID ([`kept_key`]); none when no list row was kept.
    #[serde(default)]
    pub list: Option<String>,
    /// What was shown, if anything was.
    #[serde(default)]
    pub shown: Option<Shown>,
}

/// A conversation or a message shown, by the account's user ID and the store's own ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    pub account: String,
    pub id: u64,
    pub conversation: bool,
}

/// The Calendar's place: the view chosen (not the narrow window's Agenda in its place), the day it was on, and when
/// it was last there, so a window opened again soon lands where it was ([`CalendarPlace::opening`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarPlace {
    pub view: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    /// When the window was last on it (its closing, or its last step), in seconds since 1970; none in a file of before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<i64>,
}

/// How soon after the Calendar window closed it opens where it was, rather than on today: a quick restart, or a window
/// closed and opened again, keeps the day (the calendar review's question 3, maintainer, 2026-12-30).
pub const CALENDAR_PLACE_KEPT: std::time::Duration = std::time::Duration::from_secs(60 * 60);

impl CalendarPlace {
    /// The place for `view` on `date`, left `now`.
    pub fn of(view: cera_calendar::view::View, date: jiff::civil::Date, now: jiff::Timestamp) -> Self {
        CalendarPlace { view: view.name().to_owned(), date: date.to_string(), left: Some(now.as_second()) }
    }

    /// The view and the day kept; none when either cannot be read (a name from a newer Cera, a damaged date).
    pub fn read(&self) -> Option<(cera_calendar::view::View, jiff::civil::Date)> {
        Some((cera_calendar::view::View::from_name(&self.view)?, self.date.parse().ok()?))
    }

    /// **Where the Calendar window opens** (DESIGN.md, "Where the window opens"): the view kept (Week where none was,
    /// Agenda being the narrow window's own and never the person's choice), on `today`, unless the window was left
    /// less than [`CALENDAR_PLACE_KEPT`] before `now`, when it opens on the day it was on. A calendar is opened to see
    /// today; Mail keeps its place because a message is where one left off, and a calendar's "where one left off" is
    /// today.
    pub fn opening(kept: Option<&CalendarPlace>, now: jiff::Timestamp, today: jiff::civil::Date) -> (cera_calendar::view::View, jiff::civil::Date) {
        use cera_calendar::view::View;
        let Some((view, date)) = kept.and_then(CalendarPlace::read) else { return (View::Week, today) };
        let view = if view == View::Agenda { View::Week } else { view };
        let kept_for = CALENDAR_PLACE_KEPT.as_secs() as i64;
        let recent = kept.and_then(|kept| kept.left).is_some_and(|left| (0..kept_for).contains(&(now.as_second() - left)));
        (view, if recent { date } else { today })
    }
}

/// Contacts' place: the group whose members were listed (none for All Contacts) and the contact shown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactsPlace {
    #[serde(default)]
    pub group: Option<GroupAt>,
    #[serde(default)]
    pub contact: Option<ContactAt>,
}

/// A contact group, by its account's user ID and its ID at Proton.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupAt {
    pub account: String,
    pub id: String,
}

/// A contact, by its account's user ID, its name and its first address: the store's own ID is renumbered when Proton's
/// refresh stores the contacts again, so it says nothing from one run to the next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactAt {
    pub account: String,
    pub name: String,
    #[serde(default)]
    pub address: Option<String>,
}

/// A sidebar key as it is kept: the accounts named by user ID, not by their place among the accounts open, which
/// changes. None for a key that is not kept: a section's heading (an account's own row, which lists nothing), or one
/// naming an account that is not among `users`.
pub fn kept_key(key: &str, users: &[String]) -> Option<String> {
    let user = |at: &str| users.get(at.parse::<usize>().ok()?).map(|user| user.replace('/', "%2F"));
    match key.split('/').collect::<Vec<_>>().as_slice() {
        ["all", kind] => Some(format!("all/{kind}")),
        ["all", kind, account] => Some(format!("all/{kind}/{}", user(account)?)),
        ["place", account, rest] => Some(format!("place/{}/{rest}", user(account)?)),
        _ => None,
    }
}

/// The sidebar key for a kept one, the accounts as they are now (by their place among the accounts open); none when
/// the account it names is not open, so the list falls back to the first place.
pub fn key_from_kept(kept: &str, users: &[String]) -> Option<String> {
    let at = |user: &str| users.iter().position(|known| known.replace('/', "%2F") == user);
    match kept.split('/').collect::<Vec<_>>().as_slice() {
        ["all", kind] => Some(format!("all/{kind}")),
        ["all", kind, user] => Some(format!("all/{kind}/{}", at(user)?)),
        ["place", user, rest] => Some(format!("place/{}/{rest}", at(user)?)),
        _ => None,
    }
}

/// A sidebar row's key as the Mac's wire words it (`all:inbox`, `all:inbox:<user>`, `place:<user>:<id>`, each account
/// by its user ID) as it is kept: the same form GNOME keeps ([`kept_key`]), so the file means the same on both. None
/// for a row that opens no list the file could find again (a heading, a favorite).
pub fn kept_wire_key(key: &str) -> Option<String> {
    let escaped = |user: &str| user.replace('/', "%2F");
    let parts: Vec<&str> = key.split(':').collect();
    match parts.as_slice() {
        ["all", kind] => Some(format!("all/{kind}")),
        ["all", kind, user] => Some(format!("all/{kind}/{}", escaped(user))),
        ["place", user, id] if id.parse::<u64>().is_ok() => Some(format!("place/{}/{id}", escaped(user))),
        _ => None,
    }
}

/// The wire's key for a kept one ([`kept_wire_key`] the other way round).
pub fn wire_key_from_kept(kept: &str) -> Option<String> {
    let unescaped = |user: &str| user.replace("%2F", "/");
    match kept.split('/').collect::<Vec<_>>().as_slice() {
        ["all", kind] => Some(format!("all:{kind}")),
        ["all", kind, user] => Some(format!("all:{kind}:{}", unescaped(user))),
        ["place", user, id] if id.parse::<u64>().is_ok() => Some(format!("place:{}:{id}", unescaped(user))),
        _ => None,
    }
}

impl Windows {
    /// What is in `json`, each part that cannot be read dropped: a damaged file costs the places, never the start.
    pub fn from_json(json: &[u8]) -> Self {
        let Ok(serde_json::Value::Object(kept)) = serde_json::from_slice::<serde_json::Value>(json) else { return Windows::default() };
        let frames: BTreeMap<String, serde_json::Value> = kept.get("frames").and_then(|frames| serde_json::from_value(frames.clone()).ok()).unwrap_or_default();
        let frames = frames
            .into_iter()
            .filter_map(|(kind, frame)| Some((serde_json::from_value::<Kind>(serde_json::Value::String(kind)).ok()?, serde_json::from_value::<Frame>(frame).ok()?)))
            .filter(|(_, frame)| frame.usable())
            .collect();
        let open: Vec<serde_json::Value> = kept.get("open").and_then(|open| serde_json::from_value(open.clone()).ok()).unwrap_or_default();
        let inside = kept
            .get("inside")
            .and_then(serde_json::Value::as_object)
            .map(|inside| Inside {
                mail: inside.get("mail").and_then(|part| serde_json::from_value(part.clone()).ok()),
                calendar: inside.get("calendar").and_then(|part| serde_json::from_value(part.clone()).ok()),
                contacts: inside.get("contacts").and_then(|part| serde_json::from_value(part.clone()).ok()),
            })
            .unwrap_or_default();
        let layouts: BTreeMap<String, serde_json::Value> = kept.get("layouts").and_then(|layouts| serde_json::from_value(layouts.clone()).ok()).unwrap_or_default();
        let layouts = layouts
            .into_iter()
            .filter_map(|(kind, layout)| {
                let kind = serde_json::from_value::<Kind>(serde_json::Value::String(kind)).ok()?;
                let mut layout = serde_json::from_value::<Layout>(layout).ok()?;
                // A width a hand or a newer Cera wrote outside what the divider allows is brought inside it.
                layout.list_width = layout.list_width.zip(kind.column()).map(|(width, column)| column.clamped(width));
                Some((kind, layout))
            })
            .collect();
        let mut windows = Windows { frames, open: Vec::new(), inside, layouts };
        for kind in open.into_iter().filter_map(|kind| serde_json::from_value::<Kind>(kind).ok()) {
            windows.set_open(kind, true);
        }
        windows
    }

    /// The windows kept at `path`; none where there is no file yet.
    pub fn load(path: &Path) -> Self {
        std::fs::read(path).map(|json| Self::from_json(&json)).unwrap_or_default()
    }

    /// Keeps them at `path`, whole or not at all: written beside it, then put in its place.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        let beside = path.with_extension("json.new");
        std::fs::write(&beside, json)?;
        std::fs::rename(&beside, path)
    }

    /// The frame a window of `kind` opens with: the one kept, else the kind's own.
    pub fn frame(&self, kind: Kind) -> Frame {
        self.frames.get(&kind).copied().unwrap_or_else(|| Frame::default_of(kind))
    }

    /// The frame kept for `kind` when it was kept not maximized: a window of the kind that the desktop maximizes by
    /// itself as it opens is given back this size (GNOME's compositor maximizes a new window that covers most of the
    /// screen; DESIGN.md, "Where the windows were is kept"). None for a kind never resized or kept maximized, whose
    /// window the desktop may maximize as it likes.
    pub fn kept_unmaximized(&self, kind: Kind) -> Option<Frame> {
        self.frames.get(&kind).copied().filter(|frame| !frame.maximized)
    }

    /// A window of `kind` is `width` by `height`, maximized or not. A maximized window keeps the size it had before,
    /// which is what it returns to; a size below the minimum or past the largest is not kept.
    pub fn set_frame(&mut self, kind: Kind, width: i32, height: i32, maximized: bool) {
        let before = self.frame(kind);
        let frame = if maximized { Frame { maximized, ..before } } else { Frame { width, height, maximized } };
        if frame.usable() {
            self.frames.insert(kind, frame);
        }
    }

    /// How the window of `kind` is laid out: the person's choices, or the defaults (the sidebar shown, the list at its
    /// own width).
    pub fn layout(&self, kind: Kind) -> Layout {
        self.layouts.get(&kind).copied().unwrap_or_default()
    }

    /// The width the person gave the list of `kind`'s window, within what its divider allows; the column's own until
    /// dragged, and none for a window with no such list.
    pub fn list_width(&self, kind: Kind) -> Option<u16> {
        let column = kind.column()?;
        Some(self.layout(kind).list_width.map_or(column.default, |width| column.clamped(width)))
    }

    /// The person showed or hid the sidebar of `kind`'s window.
    pub fn set_sidebar(&mut self, kind: Kind, shown: bool) {
        self.layouts.entry(kind).or_default().sidebar = Some(shown);
    }

    /// `kind`'s side pane outside Day as the person last left it: closed until shown (Mail's person pane, the Calendar's
    /// event pane in its other views).
    pub fn pane_of(&self, kind: Kind) -> bool {
        self.layout(kind).pane.unwrap_or(false)
    }

    /// The person showed or hid the event pane of `kind`'s window, in Day (`day`) or the other views.
    pub fn set_pane(&mut self, kind: Kind, day: bool, shown: bool) {
        let layout = self.layouts.entry(kind).or_default();
        if day {
            layout.day_pane = Some(shown);
        } else {
            layout.pane = Some(shown);
        }
    }

    /// The person dragged the list of `kind`'s window to `width`, which is kept within its column's limits; nothing
    /// for a window with no such list.
    pub fn set_list_width(&mut self, kind: Kind, width: u16) {
        if let Some(column) = kind.column() {
            self.layouts.entry(kind).or_default().list_width = Some(column.clamped(width));
        }
    }

    /// A window of `kind` opened or closed. Only the three that reopen are kept.
    pub fn set_open(&mut self, kind: Kind, open: bool) {
        if !kind.reopens() {
            return;
        }
        self.open.retain(|known| *known != kind);
        if open {
            self.open.push(kind);
            self.open.sort();
        }
    }

    /// No window is open: a start with none asked for (a login's) opens none, and what is kept says so.
    pub fn none_open(&mut self) {
        self.open.clear();
    }

    /// Which windows a start with none asked for opens: the ones open when Cera quit, in Mail, Calendar, Contacts
    /// order; with none (a first run, or Cera quit with every window closed), Mail. A kept `launchWindow` (the
    /// setting Window at Launch, gone 2027-01-01) is ignored.
    pub fn at_start(&self) -> Vec<Kind> {
        if self.open.is_empty() { vec![Kind::Mail] } else { self.open.clone() }
    }

    /// The windows open now.
    pub fn open(&self) -> &[Kind] {
        &self.open
    }

    /// The windows open are exactly `kinds` (the Mac's apps with a window shown, as the core last heard them); whether
    /// that changed what was kept.
    pub fn set_open_to(&mut self, kinds: &[Kind]) -> bool {
        let before = self.open.clone();
        self.open.clear();
        for kind in kinds {
            self.set_open(*kind, true);
        }
        before != self.open
    }

    /// What a plain start of the app of `started` opens beside it on the Mac, where each of the three is an app of its
    /// own: the windows open when Cera quit, but the one the person has just opened (DESIGN.md, "Where the windows
    /// were is kept": the windows open at quit come back at the next plain start, as they do on GNOME). The app the
    /// person started always shows its own window, whether or not it was open; with none kept, nothing else opens.
    pub fn also_at_start(&self, started: Kind) -> Vec<Kind> {
        self.open.iter().copied().filter(|kind| *kind != started).collect()
    }

    /// Where the person was inside each window.
    pub fn inside(&self) -> &Inside {
        &self.inside
    }

    /// Mail was showing `place`.
    pub fn set_mail(&mut self, place: Option<MailPlace>) {
        self.inside.mail = place;
    }

    /// The Calendar was on `place`.
    pub fn set_calendar(&mut self, place: Option<CalendarPlace>) {
        self.inside.calendar = place;
    }

    /// Contacts was showing `place`.
    pub fn set_contacts(&mut self, place: Option<ContactsPlace>) {
        self.inside.contacts = place;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wire_key_is_kept_in_the_form_gnome_keeps_and_read_back() {
        for (wire, kept) in [
            ("all:inbox", "all/inbox"),
            ("all:inbox:uA==", "all/inbox/uA=="),
            ("place:uA==:17", "place/uA==/17"),
            ("place:a/b:3", "place/a%2Fb/3"),
        ] {
            assert_eq!(kept_wire_key(wire).as_deref(), Some(kept), "{wire}");
            assert_eq!(wire_key_from_kept(kept).as_deref(), Some(wire), "{kept}");
        }
        for not_kept in ["account:uA==", "favorite:all:inbox", "place:uA==:x", "heading:1"] {
            assert_eq!(kept_wire_key(not_kept), None, "{not_kept}");
        }
        assert_eq!(wire_key_from_kept("nonsense"), None);
    }

    #[test]
    fn a_kind_not_moved_has_its_own_size() {
        let windows = Windows::default();
        assert_eq!(windows.frame(Kind::Mail), Frame { width: 1100, height: 760, maximized: false });
        assert_eq!(windows.frame(Kind::Contacts), Frame { width: 1000, height: 700, maximized: false });
        assert_eq!(windows.frame(Kind::Viewer), Frame { width: 760, height: 640, maximized: false });
    }

    #[test]
    fn each_kind_keeps_its_own_frame() {
        let mut windows = Windows::default();
        windows.set_frame(Kind::Calendar, 1400, 900, false);
        windows.set_frame(Kind::Contacts, 700, 500, false);
        assert_eq!(windows.frame(Kind::Calendar), Frame { width: 1400, height: 900, maximized: false });
        assert_eq!(windows.frame(Kind::Contacts), Frame { width: 700, height: 500, maximized: false });
        assert_eq!(windows.frame(Kind::Mail), Frame::default_of(Kind::Mail), "Mail was not moved");
    }

    #[test]
    fn a_maximized_window_keeps_the_size_it_returns_to() {
        let mut windows = Windows::default();
        windows.set_frame(Kind::Mail, 900, 600, false);
        windows.set_frame(Kind::Mail, 2560, 1400, true);
        assert_eq!(windows.frame(Kind::Mail), Frame { width: 900, height: 600, maximized: true });
        windows.set_frame(Kind::Mail, 950, 620, false);
        assert_eq!(windows.frame(Kind::Mail), Frame { width: 950, height: 620, maximized: false });
    }

    #[test]
    fn only_a_size_kept_unmaximized_is_given_back_after_the_desktop_maximizes() {
        let mut windows = Windows::default();
        assert_eq!(windows.kept_unmaximized(Kind::Mail), None, "never resized: the desktop decides");
        windows.set_frame(Kind::Mail, 1200, 720, false);
        assert_eq!(windows.kept_unmaximized(Kind::Mail), Some(Frame { width: 1200, height: 720, maximized: false }));
        windows.set_frame(Kind::Mail, 1280, 768, true);
        assert_eq!(windows.kept_unmaximized(Kind::Mail), None, "kept maximized: opened maximized");
        assert_eq!(windows.kept_unmaximized(Kind::Calendar), None);
    }

    #[test]
    fn a_size_no_window_can_have_is_not_kept() {
        let mut windows = Windows::default();
        windows.set_frame(Kind::Mail, 100, 100, false);
        windows.set_frame(Kind::Calendar, 90_000, 700, false);
        assert_eq!(windows.frame(Kind::Mail), Frame::default_of(Kind::Mail));
        assert_eq!(windows.frame(Kind::Calendar), Frame::default_of(Kind::Calendar));
    }

    #[test]
    fn the_file_round_trips_and_a_damaged_one_costs_only_what_is_damaged() {
        let mut windows = Windows::default();
        windows.set_frame(Kind::Calendar, 1300, 800, true);
        windows.set_open(Kind::Contacts, true);
        windows.set_open(Kind::Mail, true);
        let json = serde_json::to_vec(&windows).unwrap();
        assert_eq!(Windows::from_json(&json), windows);

        assert_eq!(Windows::from_json(b"not json"), Windows::default());
        assert_eq!(Windows::from_json(b"[1, 2]"), Windows::default());
        let partly = br#"{"frames":{"mail":{"width":800,"height":600},"calendar":{"width":5,"height":5},"fax":{"width":800,"height":600}},"open":["calendar","fax"]}"#;
        let read = Windows::from_json(partly);
        assert_eq!(read.frame(Kind::Mail), Frame { width: 800, height: 600, maximized: false });
        assert_eq!(read.frame(Kind::Calendar), Frame::default_of(Kind::Calendar), "a size under the minimum is dropped");
        assert_eq!(read.open(), [Kind::Calendar], "a window kind from a newer Cera is dropped");
    }

    /// The list keeps what was chosen within its column's limits, leaves the pane its least, and holds its own least in a
    /// window too small for both.
    #[test]
    fn a_list_never_crowds_its_pane_out() {
        let mail = Kind::Mail.column().unwrap();
        assert_eq!(mail.width_in(380, 1000), 380);
        assert_eq!(mail.width_in(560, 1020), 560);
        assert_eq!(mail.width_in(560, 800), 380, "the pane keeps 420");
        assert_eq!(mail.width_in(560, 700), 320, "too small for both: the list holds 320");
        assert_eq!(mail.width_in(100, 1500), 320);
        assert_eq!(mail.width_in(900, 1900), 560);
        let contacts = Kind::Contacts.column().unwrap();
        assert_eq!(contacts.width_in(480, 800), 420, "the card keeps 380");
        assert_eq!(contacts.width_in(100, 800), 260);
        assert_eq!(contacts.width_in(300, 500), 260, "too small for both: the list holds 260");
        assert!(Kind::Calendar.column().is_none() && Kind::Viewer.column().is_none());
    }

    /// A sidebar hidden stays hidden, and a list width dragged stays, after the file is written and read back; each
    /// window has its own, and a width outside the limits is brought inside them.
    #[test]
    fn the_layout_of_each_window_is_kept_and_a_width_stays_in_its_limits() {
        let mut windows = Windows::default();
        assert!(!windows.pane_of(Kind::Mail), "the person pane is closed until shown");
        windows.set_pane(Kind::Mail, false, true);
        assert!(windows.pane_of(Kind::Mail) && !windows.pane_of(Kind::Calendar), "kept for Mail alone");
        windows.set_pane(Kind::Mail, false, false);
        assert!(windows.layout(Kind::Contacts).sidebar_or(true), "shown until hidden");
        assert!(!windows.layout(Kind::Contacts).sidebar_or(false), "the window's own first sight until the person chooses");
        assert_eq!(windows.list_width(Kind::Mail), Some(380));
        assert_eq!(windows.list_width(Kind::Contacts), Some(320));
        assert_eq!(windows.list_width(Kind::Calendar), None);
        windows.set_sidebar(Kind::Contacts, false);
        windows.set_list_width(Kind::Mail, 9999);
        windows.set_list_width(Kind::Contacts, 10);
        windows.set_list_width(Kind::Calendar, 400);
        assert_eq!(windows.list_width(Kind::Mail), Some(560));
        assert_eq!(windows.list_width(Kind::Contacts), Some(260));
        assert_eq!(windows.list_width(Kind::Calendar), None, "no list there");
        windows.set_list_width(Kind::Mail, 450);
        let read = Windows::from_json(&serde_json::to_vec(&windows).unwrap());
        assert_eq!(read, windows);
        assert!(!read.layout(Kind::Contacts).sidebar_or(true), "hidden stays hidden");
        assert!(read.layout(Kind::Mail).sidebar_or(true), "Mail's was never hidden");
        assert_eq!(read.list_width(Kind::Mail), Some(450));
        let edited = br#"{"layouts":{"mail":{"listWidth":50000},"contacts":{"sidebar":false,"listWidth":3},"fax":{"sidebar":false},"calendar":"junk"}}"#;
        let read = Windows::from_json(edited);
        assert_eq!(read.list_width(Kind::Mail), Some(560));
        assert_eq!(read.list_width(Kind::Contacts), Some(260));
        assert!(!read.layout(Kind::Contacts).sidebar_or(true));
        assert!(read.layout(Kind::Calendar).sidebar_or(true), "a part that cannot be read is dropped");
    }

    #[test]
    fn the_file_is_kept_whole_and_read_again() {
        let folder = std::env::temp_dir().join(format!("cera-windows-{}", std::process::id()));
        let path = folder.join(FILE);
        let mut windows = Windows::default();
        windows.set_frame(Kind::Mail, 1234, 765, false);
        windows.save(&path).unwrap();
        assert_eq!(Windows::load(&path), windows);
        assert_eq!(Windows::load(&folder.join("none.json")), Windows::default());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_is_open_is_kept_in_one_order_and_once() {
        let mut windows = Windows::default();
        windows.set_open(Kind::Contacts, true);
        windows.set_open(Kind::Mail, true);
        windows.set_open(Kind::Contacts, true);
        assert_eq!(windows.open(), [Kind::Mail, Kind::Contacts]);
        windows.set_open(Kind::Mail, false);
        assert_eq!(windows.open(), [Kind::Contacts]);
    }

    fn users() -> Vec<String> {
        vec!["jane==".to_owned(), "john/x".to_owned()]
    }

    #[test]
    fn a_sidebar_key_is_kept_by_its_account_and_found_again_where_the_account_now_is() {
        let users = users();
        let kept = kept_key("place/1/42", &users).expect("a folder of the second account");
        assert_eq!(kept, "place/john%2Fx/42", "the account, not its place among those open");
        let swapped = vec!["john/x".to_owned(), "jane==".to_owned()];
        assert_eq!(key_from_kept(&kept, &swapped).as_deref(), Some("place/0/42"), "the account moved to the first place");
        assert_eq!(key_from_kept(&kept, &users[..1]), None, "the account is not open: the first place");
        assert_eq!(kept_key("all/Inbox", &users).as_deref(), Some("all/Inbox"));
        assert_eq!(key_from_kept("all/Inbox", &[]).as_deref(), Some("all/Inbox"), "a merged row names no account");
        assert_eq!(key_from_kept(&kept_key("all/Inbox/0", &users).unwrap(), &swapped).as_deref(), Some("all/Inbox/1"));
        assert_eq!(kept_key("account/0", &users), None, "a section's heading lists nothing");
        assert_eq!(kept_key("place/9/1", &users), None, "an account that is not there");
        assert_eq!(key_from_kept("junk", &users), None);
    }

    #[test]
    fn the_place_inside_each_window_round_trips_and_a_damaged_part_costs_only_itself() {
        let mut windows = Windows::default();
        windows.set_mail(Some(MailPlace {
            list: Some("place/jane==/7".to_owned()),
            shown: Some(Shown { account: "jane==".to_owned(), id: 12, conversation: true }),
        }));
        let date = jiff::civil::Date::constant(2026, 12, 28);
        windows.set_calendar(Some(CalendarPlace::of(cera_calendar::view::View::Month, date, jiff::Timestamp::UNIX_EPOCH)));
        windows.set_contacts(Some(ContactsPlace {
            group: Some(GroupAt { account: "jane==".to_owned(), id: "g1".to_owned() }),
            contact: Some(ContactAt { account: "jane==".to_owned(), name: "Anna Berg".to_owned(), address: Some("anna@example.com".to_owned()) }),
        }));
        let json = serde_json::to_vec(&windows).unwrap();
        assert_eq!(Windows::from_json(&json), windows);
        assert_eq!(windows.inside().calendar.as_ref().and_then(CalendarPlace::read), Some((cera_calendar::view::View::Month, date)));

        let damaged = br#"{"inside":{"mail":{"list":5},"calendar":{"view":"week","date":"2026-12-28"},"contacts":"x"}}"#;
        let read = Windows::from_json(damaged);
        assert_eq!(read.inside().mail, None, "a part that cannot be read is dropped");
        assert_eq!(read.inside().contacts, None);
        assert!(read.inside().calendar.is_some(), "the others are kept");
        let odd = CalendarPlace { view: "fortnight".to_owned(), date: "2026-12-28".to_owned(), left: None };
        assert_eq!(odd.read(), None, "a view from a newer Cera");
        assert_eq!(CalendarPlace { view: "day".to_owned(), date: "32 December".to_owned(), left: None }.read(), None);
        assert_eq!(Windows::from_json(b"{}").inside(), &Inside::default(), "a file of before has no places");
    }

    /// The Calendar opens on today with the view kept, unless it was left less than an hour ago (question 3); the
    /// narrow window's Agenda is never kept as the person's view, and a file of before (no time) opens on today.
    #[test]
    fn the_calendar_opens_on_today_unless_left_within_the_hour() {
        use cera_calendar::view::View;
        let (day, today) = (jiff::civil::Date::constant(2027, 2, 8), jiff::civil::Date::constant(2026, 12, 30));
        let left: jiff::Timestamp = "2026-12-30T09:00:00Z".parse().unwrap();
        let after = |minutes: i64| left.checked_add(jiff::SignedDuration::from_mins(minutes)).unwrap();
        let month = CalendarPlace::of(View::Month, day, left);
        assert_eq!(CalendarPlace::opening(Some(&month), after(5), today), (View::Month, day), "a quick restart lands where it was");
        assert_eq!(CalendarPlace::opening(Some(&month), after(59), today), (View::Month, day));
        assert_eq!(CalendarPlace::opening(Some(&month), after(60), today), (View::Month, today), "an hour on: today, the view kept");
        assert_eq!(CalendarPlace::opening(Some(&month), after(60 * 24 * 9), today), (View::Month, today));
        assert_eq!(CalendarPlace::opening(Some(&month), after(-5), today), (View::Month, today), "a clock set back is no recent leaving");
        let before = CalendarPlace { left: None, ..month.clone() };
        assert_eq!(CalendarPlace::opening(Some(&before), after(1), today), (View::Month, today), "a file of before has no time");
        let agenda = CalendarPlace::of(View::Agenda, day, left);
        assert_eq!(CalendarPlace::opening(Some(&agenda), after(1), today), (View::Week, day), "Agenda is the narrow window's, not the person's");
        assert_eq!(CalendarPlace::opening(None, after(1), today), (View::Week, today), "nothing kept: Week and today");
        let json = serde_json::to_string(&before).unwrap();
        assert!(!json.contains("left"), "a place with no time writes none: {json}");
    }

    #[test]
    fn a_viewer_is_never_reopened() {
        let mut windows = Windows::default();
        windows.set_open(Kind::Viewer, true);
        assert!(windows.open().is_empty());
        assert!(!Kind::Viewer.reopens());
        assert!(Kind::MAIN.iter().all(|kind| kind.reopens()));
    }

    #[test]
    fn a_plain_start_of_one_app_opens_the_others_that_were_open_and_never_the_viewers() {
        let mut windows = Windows::default();
        assert!(windows.also_at_start(Kind::Mail).is_empty(), "nothing kept: only the app started shows a window");
        assert!(windows.set_open_to(&[Kind::Mail, Kind::Contacts, Kind::Viewer]), "a viewer is never kept, the rest are");
        assert_eq!(windows.open(), [Kind::Mail, Kind::Contacts]);
        assert_eq!(windows.also_at_start(Kind::Mail), [Kind::Contacts], "the app started is not opened twice");
        assert_eq!(windows.also_at_start(Kind::Calendar), [Kind::Mail, Kind::Contacts], "Calendar was not open, and is still started");
        assert!(!windows.set_open_to(&[Kind::Contacts, Kind::Mail]), "the same set in another order is no change");
        assert!(windows.set_open_to(&[]));
        assert!(windows.also_at_start(Kind::Calendar).is_empty());
    }

    #[test]
    fn a_start_opens_what_was_open_else_mail() {
        let mut windows = Windows::default();
        assert_eq!(windows.at_start(), [Kind::Mail], "a first run");
        windows.set_open(Kind::Calendar, true);
        windows.set_open(Kind::Mail, true);
        assert_eq!(windows.at_start(), [Kind::Mail, Kind::Calendar], "what was open");
        windows.none_open();
        assert_eq!(windows.at_start(), [Kind::Mail], "none open: Mail");
    }
}

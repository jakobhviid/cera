//! Where Cera's windows were, kept across runs (DESIGN.md, "The three windows"): each kind's size and whether it was
//! maximized, and which of Mail, Calendar and Contacts were open when Cera quit, so the next plain start opens them
//! again. Cera's own, on this computer, in `windows.json` in the app's data folder; never at Proton, and no account
//! comes into it (AGENTS.md: every account is a key, and none of this speaks of one).
//!
//! What a platform can restore differs: GNOME's compositor places a window itself, so there a window's size and
//! whether it was maximized are what is kept; the Mac's windows restore their place as well. The platform draws; what
//! is kept and what opens at a start is decided here, so both read the same file's meaning.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::preferences::LaunchWindow;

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

    /// Whether a window of this kind is opened again at the next start: the three windows are; a message opened to be
    /// read, which there may be several of, is not.
    pub fn reopens(self) -> bool {
        self != Kind::Viewer
    }
}

impl From<LaunchWindow> for Kind {
    fn from(window: LaunchWindow) -> Self {
        match window {
            LaunchWindow::Mail => Kind::Mail,
            LaunchWindow::Calendar => Kind::Calendar,
            LaunchWindow::Contacts => Kind::Contacts,
        }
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

/// What is kept of the windows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Windows {
    #[serde(default)]
    frames: BTreeMap<Kind, Frame>,
    /// Which of the three windows are open now, so at quit they are what was open.
    #[serde(default)]
    open: Vec<Kind>,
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
        let mut windows = Windows { frames, open: Vec::new() };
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

    /// A window of `kind` is `width` by `height`, maximized or not. A maximized window keeps the size it had before,
    /// which is what it returns to; a size below the minimum or past the largest is not kept.
    pub fn set_frame(&mut self, kind: Kind, width: i32, height: i32, maximized: bool) {
        let before = self.frame(kind);
        let frame = if maximized { Frame { maximized, ..before } } else { Frame { width, height, maximized } };
        if frame.usable() {
            self.frames.insert(kind, frame);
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
    /// order; with none (a first run, or Cera quit with every window closed), the one Preferences' Window at Launch
    /// names.
    pub fn at_start(&self, launch: LaunchWindow) -> Vec<Kind> {
        if self.open.is_empty() { vec![launch.into()] } else { self.open.clone() }
    }

    /// The windows open now.
    pub fn open(&self) -> &[Kind] {
        &self.open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn a_viewer_is_never_reopened() {
        let mut windows = Windows::default();
        windows.set_open(Kind::Viewer, true);
        assert!(windows.open().is_empty());
        assert!(!Kind::Viewer.reopens());
        assert!(Kind::MAIN.iter().all(|kind| kind.reopens()));
    }

    #[test]
    fn a_start_opens_what_was_open_else_the_window_at_launch() {
        let mut windows = Windows::default();
        assert_eq!(windows.at_start(LaunchWindow::Mail), [Kind::Mail], "a first run");
        assert_eq!(windows.at_start(LaunchWindow::Calendar), [Kind::Calendar], "Window at Launch decides when none was open");
        windows.set_open(Kind::Calendar, true);
        windows.set_open(Kind::Mail, true);
        assert_eq!(windows.at_start(LaunchWindow::Contacts), [Kind::Mail, Kind::Calendar], "what was open, whatever Window at Launch says");
        windows.none_open();
        assert_eq!(windows.at_start(LaunchWindow::Contacts), [Kind::Contacts]);
    }
}

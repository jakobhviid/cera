//! What an app asks of the sidebar's rows and the core answers (`cera_core::place_menus`, `cera_core::favorites`;
//! DESIGN.md, "The sidebar", "Context menus"): a row's context menu, the dialogs a name and a parent folder are asked in,
//! the question a destroying act asks first, and the act itself. Every title, line, question and result is the core's:
//! the app draws a menu and a dialog and sends the choice back (rule 6, ROADMAP.md, M3, "Nothing in Swift decides").
//!
//! A row is named by its sidebar key (`crate::views::PlaceRow::key`): `all:inbox` (a place merged across accounts, acting
//! in each), `all:inbox:<account>`, `place:<account>:<id>` (a folder or label), `account:<account>` (a section's heading),
//! `favorite:<key>` (a pinned row, which is its place's), `more` (the row that folds the hidden places).

use serde::{Deserialize, Serialize};

use crate::messages::Question;

/// What is asked a name for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Naming {
    /// New Folder…
    Folder,
    /// New Label…
    Label,
    /// New Subfolder…
    Subfolder,
    /// Rename…
    Rename,
}

/// What the person asked to do to a row, once a menu item, a dialog or a question has had its answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "act", rename_all = "kebab-case")]
pub enum PlaceAct {
    /// Mark every unread message of the place read (in each account's, for a merged row); Undo takes it back.
    MarkAllRead,
    /// A new folder, label or subfolder of this name.
    Create { what: Naming, name: String },
    Rename { name: String },
    /// One of Proton's colours, `#rrggbb` (`cera_core::places::palette`).
    Colour { hex: String },
    Delete,
    /// Empty Spam or Empty Trash, for good.
    Empty,
    /// The folder put inside the folder `parent`, or at the top.
    Move { parent: Option<u64> },
    /// Pin the place (Pin in its menu), or take it off (Unpin).
    Favorite,
    Unfavorite,
    /// A place dragged into Pinned, or a pinned row dragged within them: pinned if it is not, and put at position `at`
    /// (from 0) among the pinned rows listed now, before the one there; a position past the last puts it after it.
    /// Local: it asks Proton nothing (`cera_core::favorites::Favorites::place_at`).
    FavoriteAt { at: u32 },
    /// Hide the merged place from the sidebar, under More (Hide from Sidebar), or bring it back (Show in Sidebar).
    /// Local: it asks Proton nothing (`cera_core::favorites::Favorites::hide`).
    Hide,
    Show,
    /// Open More (`open`), which then reads Less, or fold it: a click on the row, or a drag hovering over it. A view
    /// kept while the app runs; the row named is the More row's (`cera_core::favorites::MORE`).
    More { open: bool },
    /// Folder colours turned off again for `account` (the Undo of a colour that turned them on).
    FolderColoursOff { account: String },
    /// The last change that can be taken back, as ⌘Z does.
    Undo,
}

/// What an app asks of a sidebar row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "kebab-case")]
pub enum PlaceRequest {
    /// The row's context menu. Reads the store only.
    Menu { key: String },
    /// The dialog a name is asked in. Reads the store only.
    Prompt { key: String, what: Naming },
    /// Whether `name` can be the name asked for (`what`), and what to say of it. Reads the store only.
    Name { key: String, what: Naming, name: String },
    /// The folders the folder `key` may be put in. Reads the store only.
    Parents { key: String },
    /// What an act asks before it is done, or says instead of asking (Empty Spam… in an empty Spam). Reads the store
    /// only.
    Ask { key: String, act: PlaceAct },
    /// Does the act. It asks Proton what the same choice asks in GNOME's window, once.
    Do { key: String, act: PlaceAct },
}

/// What the core answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
pub enum PlaceAnswer {
    /// The row's menu: its sections in order, the app drawing a separator between them. None for a row with no menu.
    Menu { sections: Vec<Vec<PlaceItem>> },
    Prompt { prompt: NamePrompt },
    /// `ok`: the name can be used; `words`: what to say under the field, empty before anything is typed.
    Name { ok: bool, words: String },
    Parents { heading: String, words: String, choices: Vec<ParentChoice>, current: u32, confirm: String, cancel: String },
    /// The question to ask first, or none and the words to say instead.
    Ask { question: Option<Question>, said: Option<String> },
    /// Done in the store and on its way to Proton (a later [`crate::messages::FromCore::Failed`] says if Proton refuses
    /// it). `said` is the result's words for the sidebar's foot, `undo` the act that takes it back.
    Done { said: Option<String>, undo: Option<PlaceAct> },
    Refused { words: String },
}

/// One entry of a row's menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceItem {
    pub title: String,
    /// Dimmed (Mark All as Read where nothing is unread).
    pub enabled: bool,
    pub then: PlaceThen,
}

/// What choosing an entry leads to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "then", rename_all = "kebab-case")]
pub enum PlaceThen {
    /// Does the act at once.
    Do { act: PlaceAct },
    /// Asks [`PlaceRequest::Ask`] for the act first: a question to confirm, or words said instead.
    Ask { act: PlaceAct },
    /// Asks a name in a dialog ([`PlaceRequest::Prompt`]), then does [`PlaceAct::Create`] or [`PlaceAct::Rename`].
    Name { what: Naming },
    /// Asks which folder to put the folder in ([`PlaceRequest::Parents`]), then does [`PlaceAct::Move`].
    Parents,
    /// A submenu of Proton's colours.
    Colours { menu: ColourMenu },
}

/// The Colour submenu: a line above the colours where a choice does more than colour (folder colours off) or the colour
/// is another folder's, and Proton's colours to choose from (none where the colour is another's).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColourMenu {
    pub note: Option<String>,
    pub swatches: Vec<Swatch>,
}

/// One of Proton's colours.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Swatch {
    pub name: String,
    /// `#rrggbb`.
    pub hex: String,
    /// The folder's or label's colour now.
    pub current: bool,
}

/// A name's dialog: its heading, the line under it, the name it starts with and its button.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamePrompt {
    pub heading: String,
    pub words: String,
    pub initial: String,
    pub button: String,
}

/// A folder another may be put in: `id` none for the top, `words` as the web app's picker says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParentChoice {
    pub id: Option<u64>,
    pub words: String,
}

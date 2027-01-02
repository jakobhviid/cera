//! An account's Folders and Labels as forms (DESIGN.md, "Settings and Preferences", Accounts, Mail Rules): the list
//! with Use Folder Colours and Inherit Colour from Parent Folder (Proton's, one request each), each folder under the
//! one it is in and each label, a row opening the web app's editor (Name, Colour and, for a folder, Folder Location,
//! saved in one request, with Delete… asking first) and New Folder… and New Label… opening it empty. Read from the SDK's
//! store (no request); the acts are `OpenAccount`'s, as the sidebar's menus make them ([`crate::remote`]'s places).
//!
//! The Mac's Settings and GNOME's Preferences (`preferences/forms.rs`) both draw these rows; the acts are `rules::acts`.

use cera_wire::messages::Value;
use cera_wire::views::{Choice, SettingsRow};

use super::Rows;
use crate::commands::Platform;
use crate::pickers::colour_for;
use crate::place_menus::{delete_question, parent_list, spelled};
use crate::places::{Kind, Place, Places, name_problem, nearest_colour, palette};

pub const TITLE: &str = "Folders and Labels";
pub const FOLDERS: &str = "Folders";
pub const LABELS: &str = "Labels";
pub const FOLDERS_ABOUT: &str = "Folders are where your messages are stored. A message can only be in one folder.";
pub const LABELS_ABOUT: &str = "Labels are tags that make your messages easier to search and filter. A message can have several labels.";
pub const USE_COLOURS: &str = "Use Folder Colours";
pub const INHERIT: &str = "Inherit Colour from Parent Folder";
pub const INHERIT_ABOUT: &str = "When enabled, sub-folders inherit the color of the parent folder.";
pub const INHERIT_WAITS: &str = "Turn on Use Folder Colours first";
pub const NO_FOLDERS: &str = "No folders";
pub const NO_LABELS: &str = "No labels";
pub const NEW_FOLDER: &str = "New Folder…";
pub const NEW_LABEL: &str = "New Label…";
pub const SAVE: &str = "Save";

/// The keys of the list's switches.
pub const USE_KEY: &str = "use-colours";
pub const INHERIT_KEY: &str = "inherit-colour";

/// The act of a row that opens the editor for the place `id`, and for a new folder and label.
pub fn open_place(id: u64) -> String {
    format!("open:place:{id}")
}
pub const OPEN_NEW_FOLDER: &str = "open:new-folder";
pub const OPEN_NEW_LABEL: &str = "open:new-label";

pub fn not_read_words(problem: &str) -> String {
    format!("The folders could not be read: {problem}")
}

pub fn not_changed_words(problem: &str) -> String {
    format!("Could not change it: {problem}")
}

pub fn not_saved_words(problem: &str) -> String {
    format!("Could not save it: {problem}")
}

pub fn not_deleted_words(problem: &str) -> String {
    format!("Could not delete it: {problem}")
}

/// The account's folders and labels, and whether its folders are coloured.
#[derive(Clone, Debug)]
pub struct List {
    pub places: Places,
    pub use_colours: bool,
    pub inherit: bool,
    pub platform: Platform,
}

impl List {
    pub fn rows(&self, session: u64) -> Vec<SettingsRow> {
        let said = |words: &str| spelled(self.platform, words);
        let mut rows = Rows::new(session);
        rows.group(FOLDERS);
        rows.said("folders-about", FOLDERS_ABOUT);
        rows.switch(USE_KEY, &said(USE_COLOURS), "", self.use_colours);
        if self.use_colours {
            rows.switch(INHERIT_KEY, &said(INHERIT), INHERIT_ABOUT, self.inherit);
        } else {
            rows.note(INHERIT_KEY, &said(INHERIT), &said(INHERIT_WAITS));
        }
        fn walk(rows: &mut Rows, list: &[Place], level: usize) {
            for place in list {
                let words = place.color.as_deref().map(|hex| colour_words(&nearest_colour(hex))).unwrap_or_default();
                place_row(rows, place, level, &words);
                walk(rows, &place.children, level + 1);
            }
        }
        walk(&mut rows, &self.places.folders, 0);
        if self.places.folders.is_empty() {
            rows.said("no-folders", NO_FOLDERS);
        }
        rows.group(LABELS);
        rows.said("labels-about", LABELS_ABOUT);
        for label in &self.places.labels {
            let words = label.color.as_deref().map(|hex| colour_words(&nearest_colour(hex))).unwrap_or_default();
            place_row(&mut rows, label, 0, &words);
        }
        if self.places.labels.is_empty() {
            rows.said("no-labels", NO_LABELS);
        }
        rows.group("");
        rows.opens("new-folder", "", "", NEW_FOLDER, OPEN_NEW_FOLDER, None);
        rows.opens("new-label", "", "", NEW_LABEL, OPEN_NEW_LABEL, None);
        rows.finish()
    }

    /// A list's switch turned on or off: the colours' setting it is (`inherit`), and whether it is on.
    pub fn switch_of(key: &str, value: &Value) -> Result<(bool, bool), String> {
        let on = super::on_of(value)?;
        match key {
            USE_KEY => Ok((false, on)),
            INHERIT_KEY => Ok((true, on)),
            _ => Err("That is not a control of this form.".to_owned()),
        }
    }
}

/// A place's row: its name, indented by the folders it is inside, in its colour's name, opening its editor.
fn place_row(rows: &mut Rows, place: &Place, level: usize, colour: &str) {
    let title = format!("{}{}", "\u{2003}".repeat(level), place.name);
    rows.opens(&format!("place/{}", place.id), &title, colour, "Edit…", &open_place(place.id), None);
}

/// A colour's name from its hex, as Proton's palette has it.
pub fn colour_words(hex: &str) -> String {
    palette().into_iter().find(|(_, known)| known.eq_ignore_ascii_case(hex)).map(|(name, _)| name.to_owned()).unwrap_or_default()
}

/// The editor of a folder or label, as the web app's (`EditLabelModal`), for one being made or changed.
#[derive(Clone, Debug)]
pub struct Editor {
    pub kind: Kind,
    /// The place being changed; none for a new one.
    pub id: Option<u64>,
    /// The account's places as read when the editor opened, for the name's check and the folders a folder may go in.
    pub places: Places,
    /// How many messages the place holds, for Delete's question.
    pub messages: u64,
    pub name: String,
    /// The colour chosen as `#RRGGBB`; empty for a new place: one of Proton's by its name, as the sidebar makes it.
    pub colour: String,
    pub parent: Option<u64>,
    pub platform: Platform,
}

impl Editor {
    /// A new folder or label.
    pub fn new(kind: Kind, places: Places, platform: Platform) -> Self {
        Self { kind, id: None, places, messages: 0, name: String::new(), colour: String::new(), parent: None, platform }
    }

    /// The folder or label `id` of `places`, as it is now.
    pub fn of(place: &Place, places: Places, messages: u64, platform: Platform) -> Self {
        let parent = crate::places::parent_of(&places, place.id);
        let colour = place.color.as_deref().map(nearest_colour).unwrap_or_default();
        Self { kind: place.kind, id: Some(place.id), places, messages, name: place.name.clone(), colour, parent, platform }
    }

    fn label(&self) -> bool {
        self.kind == Kind::Label
    }

    pub fn title(&self) -> String {
        match (self.label(), self.id) {
            (true, None) => "Create Label".to_owned(),
            (false, None) => "Create Folder".to_owned(),
            (_, Some(_)) => self.name.clone(),
        }
    }

    pub fn rows(&self, session: u64) -> Vec<SettingsRow> {
        let mut rows = Rows::new(session);
        rows.text("name", if self.label() { "Label Name" } else { "Folder Name" }, &self.name, "");
        // The one colour picker's swatches (`crate::colour_picker`): Automatic first where the place is new.
        let colours: Vec<Choice> = crate::colour_picker::swatches(self.id.is_none())
            .into_iter()
            .map(|swatch| Choice { key: swatch.hex.unwrap_or_default(), title: swatch.name })
            .collect();
        let meaning = if self.colour.is_empty() { crate::colour_picker::AUTOMATIC_MEANING } else { "" };
        rows.choice("colour", &spelled(self.platform, "Colour"), meaning, colours, &self.colour);
        if !self.label() {
            let (ids, words, _) = parent_list(&self.places, self.id);
            let options = ids.iter().zip(&words).map(|(id, words)| Choice { key: id.map(|id| id.to_string()).unwrap_or_default(), title: words.clone() }).collect();
            rows.choice("parent", "Folder Location", "", options, &self.parent.map(|id| id.to_string()).unwrap_or_default());
        }
        rows.save(SAVE);
        if self.id.is_some() {
            let (title, words) = delete_question(self.label(), &self.name, self.messages);
            let question = super::question(&title, &words, "Delete").destroying();
            rows.answer_asking("delete", if self.label() { "Delete Label…" } else { "Delete Folder…" }, true, Some(question));
        }
        rows.finish()
    }

    /// A change of one control.
    pub fn set(&mut self, key: &str, value: &Value) -> Result<(), String> {
        match key {
            "name" => self.name = super::text_of(value)?.to_owned(),
            "colour" => {
                let chosen = super::choice_of(value)?;
                if !chosen.is_empty() && !palette().iter().any(|(_, hex)| hex.eq_ignore_ascii_case(chosen)) {
                    return Err("That is not one of Proton's colours.".to_owned());
                }
                if chosen.is_empty() && self.id.is_some() {
                    return Err("That is not one of Proton's colours.".to_owned());
                }
                self.colour = chosen.to_uppercase();
            }
            "parent" if !self.label() => {
                let chosen = super::choice_of(value)?;
                let (ids, _, _) = parent_list(&self.places, self.id);
                let parent = if chosen.is_empty() { None } else { Some(chosen.parse::<u64>().map_err(|_| "That is not a folder.".to_owned())?) };
                if !ids.contains(&parent) {
                    return Err("A folder cannot go there.".to_owned());
                }
                self.parent = parent;
            }
            _ => return Err("That is not a control of this form.".to_owned()),
        }
        Ok(())
    }

    /// Why Save is refused unsent: the name.
    pub fn problem(&self) -> Option<&'static str> {
        name_problem(&self.places, self.kind, self.name.trim(), self.id)
    }

    /// The colour Save sends: the one chosen, else the name's own.
    pub fn colour_hex(&self) -> String {
        if self.colour.is_empty() { colour_for(self.name.trim()).to_owned() } else { self.colour.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::FolderColours;
    use cera_wire::views::Control;

    fn place(id: u64, name: &str, kind: Kind, colour: Option<&str>, children: Vec<Place>) -> Place {
        Place { id, name: name.to_owned(), kind, color: colour.map(str::to_owned), count: 0, children }
    }

    fn places() -> Places {
        Places {
            folders: vec![place(1, "Receipts", Kind::Folder, Some("#273EB2"), vec![place(2, "2026", Kind::Folder, Some("#273EB2"), Vec::new())]), place(3, "Clients", Kind::Folder, None, Vec::new())],
            labels: vec![place(9, "Taxes", Kind::Label, Some("#C44800"), Vec::new())],
            folder_colours: FolderColours { shown: true, inherited: false },
            ..Places::default()
        }
    }

    fn list(use_colours: bool) -> List {
        List { places: places(), use_colours, inherit: false, platform: Platform::Mac }
    }

    #[test]
    fn the_list_has_the_colour_switches_each_folder_under_its_parent_each_label_and_the_two_new_rows() {
        let rows = list(true).rows(4);
        let titles: Vec<&str> = rows.iter().filter(|row| !row.head).map(|row| row.title.as_str()).collect();
        assert_eq!(
            titles,
            ["", "Use Folder Colors", "Inherit Color from Parent Folder", "Receipts", "\u{2003}2026", "Clients", "", "Taxes", "", ""],
            "the Mac's spelling, a subfolder indented"
        );
        assert_eq!(rows.iter().find(|row| row.title == "Receipts").expect("row").slots.len(), 1);
        let taxes = rows.iter().find(|row| row.title == "Taxes").expect("a label");
        assert_eq!(taxes.group, "Labels");
        assert!(matches!(&taxes.slots[0].control, Control::Button { act: Some(act), .. } if act == "open:place:9"));
        let new: Vec<&str> = rows.iter().filter_map(|row| match &row.slots.first()?.control {
            Control::Button { title, act: Some(act), .. } if act.starts_with("open:new-") => Some(title.as_str()),
            _ => None,
        }).collect();
        assert_eq!(new, ["New Folder…", "New Label…"]);
    }

    #[test]
    fn inherit_waits_while_folder_colours_are_off_and_an_empty_account_says_so() {
        let off = list(false).rows(1);
        let inherit = off.iter().find(|row| row.key == "rules:inherit-colour").expect("row");
        assert!(matches!(&inherit.slots[0].control, Control::Note { words } if words == "Turn on Use Folder Colors first"), "{inherit:?}");
        let empty = List { places: Places::default(), use_colours: true, inherit: true, platform: Platform::Linux };
        let rows = empty.rows(1);
        assert!(rows.iter().any(|row| row.meaning == NO_FOLDERS) && rows.iter().any(|row| row.meaning == NO_LABELS));
        assert!(rows.iter().any(|row| row.title == "Use Folder Colours"), "GNOME's spelling");
        assert_eq!(List::switch_of("use-colours", &Value::Switch(true)), Ok((false, true)));
        assert_eq!(List::switch_of("inherit-colour", &Value::Switch(false)), Ok((true, false)));
        assert!(List::switch_of("other", &Value::Switch(true)).is_err());
    }

    #[test]
    fn a_new_folder_is_named_coloured_and_put_in_a_folder_and_a_name_that_exists_is_refused() {
        let mut editor = Editor::new(Kind::Folder, places(), Platform::Linux);
        assert_eq!(editor.title(), "Create Folder");
        let rows = editor.rows(2);
        let keys: Vec<&str> = rows.iter().filter(|row| !row.head).map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["rules:name", "rules:colour", "rules:parent", "rules:save"], "no Delete for a new one");
        let Control::Choice { options, selected } = &rows[1].slots[0].control else { panic!("a choice") };
        assert_eq!((options[0].title.as_str(), selected.as_str()), ("Automatic", ""));
        assert_eq!(options.len(), 21, "Automatic and Proton's twenty");
        assert_eq!(editor.problem(), Some("A name is needed"));
        editor.set("name", &Value::Text("clients".to_owned())).expect("named");
        assert_eq!(editor.problem(), Some("A folder of this name exists"));
        editor.set("name", &Value::Text(" Invoices ".to_owned())).expect("named");
        assert_eq!(editor.problem(), None);
        assert_eq!(editor.colour_hex(), colour_for("Invoices"), "Automatic: the name's own colour, as the sidebar makes one");
        editor.set("colour", &Value::Choice("#C44800".to_owned())).expect("coloured");
        assert_eq!(editor.colour_hex(), "#C44800");
        editor.set("parent", &Value::Choice("1".to_owned())).expect("in Receipts");
        assert_eq!(editor.parent, Some(1));
        editor.set("parent", &Value::Choice("2".to_owned())).expect("in 2026, as the web app's picker allows");
        assert_eq!(editor.parent, Some(2));
        assert!(editor.set("colour", &Value::Choice("#123456".to_owned())).is_err());
        assert!(editor.set("parent", &Value::Choice("99".to_owned())).is_err());
    }

    #[test]
    fn a_place_is_edited_from_what_it_is_and_deleting_it_asks_what_becomes_of_its_messages() {
        let all = places();
        let mut editor = Editor::of(&all.folders[0].children[0], all.clone(), 12, Platform::Mac);
        assert_eq!((editor.title().as_str(), editor.parent), ("2026", Some(1)));
        let rows = editor.rows(8);
        let Control::Choice { selected, .. } = &rows.iter().find(|row| row.key == "rules:parent").expect("Folder Location").slots[0].control else { panic!("a choice") };
        assert_eq!(selected, "1");
        let delete = rows.last().expect("Delete");
        let Control::Button { title, act, destructive, asks, .. } = &delete.slots[0].control else { panic!("a button") };
        assert_eq!((title.as_str(), act.as_deref(), *destructive), ("Delete Folder…", Some("save"), true));
        let asks = asks.as_ref().expect("asks first");
        assert_eq!(asks.title, "Delete the folder “2026”?");
        assert_eq!(asks.words, "The folder and the folders inside it are deleted. Its 12 messages stay in All Mail.");
        assert!(editor.set("colour", &Value::Choice(String::new())).is_err(), "a place made has a colour");
        editor.set("name", &Value::Text("Clients".to_owned())).expect("named");
        assert!(editor.problem().is_some(), "the other folder's name");
        let mut label = Editor::of(&all.labels[0].clone(), all, 3, Platform::Mac);
        assert!(label.set("parent", &Value::Choice(String::new())).is_err(), "a label has no location");
        assert!(label.rows(1).iter().all(|row| row.key != "rules:parent"));
        let delete = label.rows(1).pop().expect("Delete");
        let Control::Button { title, asks, .. } = &delete.slots[0].control else { panic!("a button") };
        assert_eq!(title, "Delete Label…");
        assert_eq!(asks.as_ref().expect("asks").words, "The label is taken off its 3 messages. The messages stay where they are.");
    }
}

//! Preferences, an account's page, Folders and Labels (DESIGN.md, "Settings and Preferences", Accounts): Use Folder
//! Colours and Inherit Colour from Parent Folder (Proton's, one request each), the account's folders, each under
//! the one it is in, and its labels; each opens the web app's editor (Name, Colour, and a folder's Folder Location),
//! saved in one request, with Delete… asking first. New Folder… and New Label… open the same editor. Everything is
//! read from the SDK's store (no request) and written through its queue, as the sidebar's menus write
//! (`place_menus.rs`).
//!
//! The page and the editor are the core's forms (`cera_core::rules::places`), drawn from their rows by `forms.rs` as the
//! Mac's Settings draws them: this file says only what GNOME adds to a place's row (its dot in the colour's glyph class,
//! and its indent) and what opening a row and finishing an editor do.

use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::commands::Platform;
use cera_core::places::{Kind, palette};
use cera_core::rules::places as words;
use cera_core::rules::{Form, acts};
use cera_wire::views::SettingsRow;

use super::forms::Page;
use super::rules::Rules;
use crate::tasks;

/// The list of the account's folders and labels, read from the store and pushed over its page.
pub(super) fn page(rules: &Rules) {
    let held = Arc::clone(&rules.open);
    let rules = rules.clone();
    tasks::run(async move { acts::read_folders(&held, Platform::Linux).await }, move |list| match list {
        Ok(list) => {
            Page::push(&rules, Form::Folders(Box::new(list)), |_| {}, open, Some(Rc::new(decorate)));
        }
        Err(problem) => rules.dialog.add_toast(adw::Toast::new(&problem)),
    });
}

/// A row of the list that opens the editor of a place, or of a new folder or label, over the list.
fn open(list: &Rc<Page>, act: &str) {
    let (id, kind) = match act.strip_prefix("open:place:") {
        Some(id) => match id.parse::<u64>() {
            Ok(id) => (Some(id), Kind::Folder),
            Err(_) => return,
        },
        None if act == words::OPEN_NEW_FOLDER => (None, Kind::Folder),
        None if act == words::OPEN_NEW_LABEL => (None, Kind::Label),
        None => return,
    };
    let (held, list) = (Arc::clone(&list.rules().open), Rc::clone(list));
    tasks::run(async move { acts::read_editor(&held, id, kind, Platform::Linux).await }, move |editor| match editor {
        Ok(editor) => {
            // Saved or deleted: the queue's answer is waited for, the editor goes, and the list, open beneath, reads the
            // store again.
            let behind = Rc::clone(&list);
            Page::push(
                list.rules(),
                Form::Place(Box::new(editor)),
                move |pending| {
                    behind.rules().mail.hear(pending);
                    behind.close();
                    reread(&behind);
                },
                |_, _| {},
                None,
            );
        }
        Err(problem) => list.toast(&problem),
    });
}

/// Reads the places from the store again and shows them.
fn reread(list: &Rc<Page>) {
    let (held, here) = (Arc::clone(&list.rules().open), Rc::clone(list));
    tasks::run(async move { acts::read_folders(&held, Platform::Linux).await }, move |list| {
        if let Ok(list) = list {
            here.replace(Form::Folders(Box::new(list)));
        }
    });
}

/// GNOME's place row: a dot in the place's colour (the name the core says it by, found in Proton's palette), a folder's
/// a square and a label's a circle, indented by the folders it is inside; no colour's name, as GNOME has always shown it.
fn decorate(row: &SettingsRow, action: &adw::ActionRow, level: usize) {
    if !super::forms::key_of(row).starts_with("place/") {
        return;
    }
    let hex = palette().into_iter().find(|(name, _)| *name == row.meaning).map(|(_, hex)| hex);
    let kind = if row.group == words::LABELS { Kind::Label } else { Kind::Folder };
    let mark = dot(hex, kind);
    mark.set_margin_start(i32::try_from(level * 24).unwrap_or(0));
    action.add_prefix(&mark);
    action.set_subtitle("");
}

/// A dot in a place's colour, drawn in the colour's glyph class: lifted to 3:1 on the window in the dark style, as the
/// sidebar's are (`sidebar::colour_glyph`).
fn dot(hex: Option<&str>, kind: Kind) -> gtk::Label {
    let dot = gtk::Label::new(Some(if kind == Kind::Label { "●" } else { "■" }));
    crate::sidebar::colour_glyph(&dot, hex);
    dot
}

#[cfg(test)]
mod tests {
    use gtk::prelude::*;

    /// A place's dot is drawn in its colour's glyph class (lifted to 3:1 on the window in the dark style), never in the
    /// raw colour written into its text; one with no colour has none.
    #[test]
    fn a_places_dot_is_drawn_in_its_colours_glyph_class() {
        crate::gtk_test::run("a_places_dot_is_drawn_in_its_colours_glyph_class", || {
            let dot = super::dot(Some("#273EB2"), super::Kind::Folder);
            assert_eq!(dot.label(), "■");
            assert!(dot.has_css_class("cera-glyph") && dot.has_css_class("cera-cal-273eb2"), "{:?}", dot.css_classes());
            let plain = super::dot(None, super::Kind::Label);
            assert_eq!(plain.label(), "●");
            assert!(!plain.has_css_class("cera-glyph"));
        });
    }
}

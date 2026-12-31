//! Preferences, an account's page, Folders and Labels (DESIGN.md, "Settings and Preferences", Accounts): Use Folder
//! Colours and Inherit Colour from Parent Folder (Proton's, one request each), the account's folders, each under
//! the one it is in, and its labels; each opens the web app's editor (Name, Colour, and a folder's Folder Location),
//! saved in one request, with Delete… asking first. New Folder… and New Label… open the same editor. Everything is
//! read from the SDK's store (no request) and written through its queue, as the sidebar's menus write
//! (`place_menus.rs`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::pickers::colour_for;
use cera_core::places::{Kind, Place, Places, name_problem, palette};
use gtk::glib;

use super::rules::{Rules, push, save_button};
use crate::{place_menus, tasks};

/// What the page holds: the account's places as last read, and the rows shown for them.
struct Page {
    rules: Rules,
    places: RefCell<Places>,
    folders: adw::PreferencesGroup,
    labels: adw::PreferencesGroup,
    rows: RefCell<Vec<(adw::PreferencesGroup, gtk::Widget)>>,
}

pub(super) fn page(rules: &Rules) {
    let held = Arc::clone(&rules.open);
    let rules = rules.clone();
    tasks::run(
        async move {
            let colours = held.folder_colours().await;
            (held.own_places().await, colours)
        },
        move |(places, (use_colours, inherit))| {
            let places = match places {
                Ok(places) => places,
                Err(problem) => {
                    rules.dialog.add_toast(adw::Toast::new(&format!("The folders could not be read: {problem}")));
                    return;
                }
            };
            let content = adw::PreferencesPage::new();
            let folders = adw::PreferencesGroup::builder()
                .title("Folders")
                .description("Folders are where your messages are stored. A message can only be in one folder.")
                .build();
            let use_row = adw::SwitchRow::builder().title("Use Folder Colours").active(use_colours).build();
            let inherit_row = adw::SwitchRow::builder()
                .title("Inherit Colour from Parent Folder")
                .subtitle("When enabled, sub-folders inherit the color of the parent folder.")
                .active(inherit)
                .sensitive(use_colours)
                .build();
            folders.add(&use_row);
            folders.add(&inherit_row);
            content.add(&folders);
            let labels = adw::PreferencesGroup::builder()
                .title("Labels")
                .description("Labels are tags that make your messages easier to search and filter. A message can have several labels.")
                .build();
            content.add(&labels);
            let new = adw::PreferencesGroup::new();
            let new_folder = adw::ButtonRow::builder().title("New Folder…").start_icon_name("list-add-symbolic").build();
            let new_label = adw::ButtonRow::builder().title("New Label…").start_icon_name("list-add-symbolic").build();
            new.add(&new_folder);
            new.add(&new_label);
            content.add(&new);
            let page = Rc::new(Page { rules: rules.clone(), places: RefCell::new(places), folders, labels, rows: RefCell::new(Vec::new()) });
            colour_switch(&page, &use_row, false, Some(&inherit_row));
            colour_switch(&page, &inherit_row, true, None);
            let here = Rc::clone(&page);
            new_folder.connect_activated(move |_| editor(&here, Kind::Folder, None));
            let here = Rc::clone(&page);
            new_label.connect_activated(move |_| editor(&here, Kind::Label, None));
            fill(&page);
            push(&rules.dialog, "Folders and Labels", &content, None);
        },
    );
}

/// A folder colour setting's switch: one request when it changes, back as it was if Proton refuses.
fn colour_switch(page: &Rc<Page>, row: &adw::SwitchRow, inherit: bool, follows: Option<&adw::SwitchRow>) {
    let (here, follows) = (Rc::clone(page), follows.cloned());
    row.connect_active_notify(move |row| {
        let on = row.is_active();
        if let Some(follows) = &follows {
            follows.set_sensitive(on);
        }
        row.set_sensitive(false);
        let (held, here, row) = (Arc::clone(&here.rules.open), Rc::clone(&here), row.clone());
        tasks::run(async move { held.set_folder_colour(inherit, on).await }, move |result| {
            row.set_sensitive(true);
            // The sidebar follows the store's settings at once (`watch_places`).
            if let Err(problem) = result {
                here.rules.dialog.add_toast(adw::Toast::new(&format!("Could not change it: {problem}")));
            }
        });
    });
}

/// Reads the places from the store again and shows them.
fn reread(page: &Rc<Page>) {
    let (held, here) = (Arc::clone(&page.rules.open), Rc::clone(page));
    tasks::run(async move { held.own_places().await }, move |places| {
        if let Ok(places) = places {
            *here.places.borrow_mut() = places;
            fill(&here);
        }
    });
}

fn fill(page: &Rc<Page>) {
    for (group, row) in page.rows.borrow_mut().drain(..) {
        group.remove(&row);
    }
    let places = page.places.borrow().clone();
    let mut rows = Vec::new();
    fn walk(page: &Rc<Page>, list: &[Place], level: usize, rows: &mut Vec<(adw::PreferencesGroup, gtk::Widget)>) {
        for place in list {
            rows.push((page.folders.clone(), place_row(page, place, level).upcast()));
            walk(page, &place.children, level + 1, rows);
        }
    }
    walk(page, &places.folders, 0, &mut rows);
    if places.folders.is_empty() {
        rows.push((page.folders.clone(), adw::ActionRow::builder().title("No folders").css_classes(["dim-label"]).build().upcast()));
    }
    for label in &places.labels {
        rows.push((page.labels.clone(), place_row(page, label, 0).upcast()));
    }
    if places.labels.is_empty() {
        rows.push((page.labels.clone(), adw::ActionRow::builder().title("No labels").css_classes(["dim-label"]).build().upcast()));
    }
    for (group, row) in &rows {
        group.add(row);
    }
    *page.rows.borrow_mut() = rows;
}

/// A dot in a place's colour, drawn in the colour's glyph class: lifted to 3:1 on the window in the dark style, as the
/// sidebar's are (`sidebar::colour_glyph`).
fn dot(hex: Option<&str>, kind: Kind) -> gtk::Label {
    let dot = gtk::Label::new(Some(if kind == Kind::Label { "●" } else { "■" }));
    crate::sidebar::colour_glyph(&dot, hex);
    dot
}

fn place_row(page: &Rc<Page>, place: &Place, level: usize) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(glib::markup_escape_text(&place.name)).activatable(true).build();
    let mark = dot(place.color.as_deref(), place.kind);
    mark.set_margin_start(i32::try_from(level * 24).unwrap_or(0));
    row.add_prefix(&mark);
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let (here, place) = (Rc::clone(page), place.clone());
    row.connect_activated(move |_| editor(&here, place.kind, Some(&place)));
    row
}

/// The web app's editor for a folder or label (`EditLabelModal`): Name, Colour and, for a folder, Folder Location;
/// Save sends it in one request, Delete… asks first. With no `place`, it makes one.
fn editor(page: &Rc<Page>, kind: Kind, place: Option<&Place>) {
    let label = kind == Kind::Label;
    let content = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    let name = adw::EntryRow::builder().title(if label { "Label Name" } else { "Folder Name" }).text(place.map(|place| place.name.as_str()).unwrap_or_default()).build();
    group.add(&name);
    let first = place.and_then(|place| place.color.clone()).map(|hex| cera_core::places::nearest_colour(&hex));
    let chosen = Rc::new(RefCell::new(first.clone()));
    let colour = adw::ActionRow::builder().title("Colour").build();
    let grid = gtk::FlowBox::builder().max_children_per_line(10).min_children_per_line(5).selection_mode(gtk::SelectionMode::None).valign(gtk::Align::Center).build();
    let mut group_of: Option<gtk::ToggleButton> = None;
    for (words, hex) in palette() {
        let dot = gtk::Label::new(None);
        dot.set_markup("<span size=\"large\">●</span>");
        crate::sidebar::colour_glyph(&dot, Some(hex));
        let own = first.as_deref().is_some_and(|first| first.eq_ignore_ascii_case(hex));
        let button = gtk::ToggleButton::builder().child(&dot).tooltip_text(words).active(own).css_classes(["flat", "circular"]).build();
        button.update_property(&[gtk::accessible::Property::Label(words)]);
        match &group_of {
            Some(first) => button.set_group(Some(first)),
            None => group_of = Some(button.clone()),
        }
        let (chosen, hex) = (Rc::clone(&chosen), hex.to_owned());
        button.connect_toggled(move |button| {
            if button.is_active() {
                *chosen.borrow_mut() = Some(hex.clone());
            }
        });
        grid.insert(&button, -1);
    }
    colour.add_suffix(&grid);
    group.add(&colour);
    let places = page.places.borrow().clone();
    let (parents, location) = if label {
        (Vec::new(), None)
    } else {
        let (ids, words, at) = place_menus::parent_list(&places, place.map(|place| place.id));
        let row = adw::ComboRow::builder()
            .title("Folder Location")
            .model(&gtk::StringList::new(&words.iter().map(String::as_str).collect::<Vec<_>>()))
            .selected(at)
            .build();
        group.add(&row);
        (ids, Some(row))
    };
    content.add(&group);
    if let Some(place) = place {
        let removing = adw::PreferencesGroup::new();
        let delete = adw::ButtonRow::builder().title(if label { "Delete Label…" } else { "Delete Folder…" }).css_classes(["destructive-action"]).build();
        let (here, place) = (Rc::clone(page), place.clone());
        delete.connect_activated(move |_| ask_delete(&here, &place));
        removing.add(&delete);
        content.add(&removing);
    }
    let save = save_button();
    let title = match (label, place) {
        (true, None) => "Create Label".to_owned(),
        (false, None) => "Create Folder".to_owned(),
        (_, Some(place)) => place.name.clone(),
    };
    push(&page.rules.dialog, &title, &content, Some(&save));
    let (here, id) = (Rc::clone(page), place.map(|place| place.id));
    save.connect_clicked(move |button| {
        let wanted = name.text().trim().to_owned();
        if let Some(problem) = name_problem(&here.places.borrow(), kind, &wanted, id) {
            here.rules.dialog.add_toast(adw::Toast::new(problem));
            return;
        }
        let hex = chosen.borrow().clone().unwrap_or_else(|| colour_for(&wanted).to_owned());
        let parent = location.as_ref().and_then(|row| parents.get(row.selected() as usize).copied().flatten());
        button.set_sensitive(false);
        let (held, here, button) = (Arc::clone(&here.rules.open), Rc::clone(&here), button.clone());
        tasks::run(
            async move {
                match id {
                    Some(id) => held.change_place(id, &wanted, &hex, parent).await,
                    None if kind == Kind::Label => held.create_label(&wanted, &hex).await.map(|created| Some(created.pending)),
                    None => held.create_folder(&wanted, &hex, parent, true).await.map(|created| Some(created.pending)),
                }
            },
            move |result| {
                button.set_sensitive(true);
                match result {
                    Ok(pending) => {
                        here.rules.mail.hear(pending.into_iter().collect());
                        here.rules.dialog.pop_subpage();
                        reread(&here);
                    }
                    Err(problem) => here.rules.dialog.add_toast(adw::Toast::new(&format!("Could not save it: {problem}"))),
                }
            },
        );
    });
}

/// Delete…: asks first, saying what happens to the messages in it, as the sidebar's Delete… asks.
fn ask_delete(page: &Rc<Page>, place: &Place) {
    let (held, here, place) = (Arc::clone(&page.rules.open), Rc::clone(page), place.clone());
    let id = place.id;
    tasks::run(async move { held.messages_in(id).await.unwrap_or(0) }, move |count| {
        let label = place.kind == Kind::Label;
        let what = if label { "label" } else { "folder" };
        let dialog = adw::AlertDialog::new(Some(&format!("Delete the {what} “{}”?", place.name)), Some(&place_menus::delete_body(label, count)));
        dialog.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete")]);
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let again = Rc::clone(&here);
        dialog.connect_response(Some("delete"), move |_, _| {
            let (held, here) = (Arc::clone(&again.rules.open), Rc::clone(&again));
            tasks::run(async move { held.delete_place(id).await }, move |result| match result {
                Ok(pending) => {
                    here.rules.mail.hear(vec![pending]);
                    here.rules.dialog.pop_subpage();
                    reread(&here);
                }
                Err(problem) => here.rules.dialog.add_toast(adw::Toast::new(&format!("Could not delete it: {problem}"))),
            });
        });
        dialog.present(Some(&here.rules.dialog));
    });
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

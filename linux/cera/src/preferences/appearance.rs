//! Preferences, Appearance (DESIGN.md, "The icon", "Settings and Preferences"): App Icon, the ground of Cera's icon for
//! the desktop's light style and for its dark style (Ivory, Ink or Red), the dot's wax and the frame (GNOME's objects or
//! the Mac's rounded square). A ground is shown beside its name in the wax and frame chosen, and the look chosen drawn
//! for Mail, Calendar and Contacts before its row; the choice is kept at once (`crate::settings`), which names it in the
//! three launcher entries and turns the windows', About's and the sign-in page's icon (`crate::icons`). The page is
//! left out of a Flatpak, which cannot change the entry it exports (`cera_core::settings_rows::Page::shown_on_linux`).
//!
//! The looks, their names and what is chosen by default are the core's (`cera_core::app_icon`); the drawings are
//! `linux/packaging/icons/draw.py`'s, carried in the program (`cera_linux::app_icon`).

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::app_icon::{AppIcon, Frame, Ground, Launcher, Wax};
use cera_core::settings_rows::{APP_ICON, SettingId};

use super::searchable;
use crate::settings;

/// The wax and the frame chosen, which every ground is drawn in.
#[derive(Clone, Copy)]
struct Drawn {
    wax: Wax,
    frame: Frame,
}

impl Drawn {
    fn look(self, ground: Ground) -> AppIcon {
        AppIcon { ground, wax: self.wax, frame: self.frame }
    }
}

/// The page: App Icon's group, with a row for each style's ground, one for the wax and one for the frame.
pub fn page() -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::builder()
        .title(APP_ICON)
        .description(
            "Mail's, Calendar's and Contacts' launchers and windows and About show it, and it follows the desktop's \
             light or dark style. GNOME shows a new icon in the dash and the overview when Cera starts again; KDE \
             Plasma at once.",
        )
        .build();
    let kept = settings::get();
    let drawn = Rc::new(Cell::new(Drawn { wax: kept.seal_wax, frame: kept.app_icon_frame }));
    let styles = [look_row(SettingId::AppIconLight, false, &drawn), look_row(SettingId::AppIconDark, true, &drawn)];
    for style in &styles {
        group.add(&style.row);
    }
    group.add(&wax_row(&drawn, styles.clone()));
    group.add(&frame_row(&drawn, styles));
    page.add(&group);
    page
}

/// One style's row: its ground, and the look chosen drawn before it for each launcher, Mail's, Calendar's and
/// Contacts', which App Icon sets at once.
#[derive(Clone)]
struct Look {
    row: adw::ComboRow,
    preview: [gtk::Image; 3],
    dark: bool,
}

impl Look {
    /// The ground the row shows.
    fn chosen(&self) -> Option<Ground> {
        Ground::ALL.get(self.row.selected() as usize).copied()
    }

    /// Draws the look chosen before the row, for each launcher.
    fn preview(&self, look: AppIcon) {
        for (image, launcher) in self.preview.iter().zip(Launcher::ALL) {
            image.set_icon_name(Some(&look.icon_name_for(launcher, cera_linux::app_icon::DEV)));
        }
    }

    /// Draws everything again in `drawn`: the look chosen before the row and each ground in the list.
    fn drawn_in(&self, drawn: Drawn) {
        if let Some(ground) = self.chosen() {
            self.preview(drawn.look(ground));
        }
        self.row.set_factory(Some(&factory(drawn, false)));
        self.row.set_list_factory(Some(&factory(drawn, true)));
    }
}

fn look_row(id: SettingId, dark: bool, drawn: &Rc<Cell<Drawn>>) -> Look {
    let keys: Vec<&str> = Ground::ALL.iter().map(|ground| ground.key()).collect();
    let current = settings::get().app_icon(cera_core::commands::Platform::Linux, dark).ground;
    let selected = Ground::ALL.iter().position(|ground| *ground == current).unwrap_or(0) as u32;
    let row = searchable(adw::ComboRow::builder().model(&gtk::StringList::new(&keys)).selected(selected).build(), id);
    let preview = Launcher::ALL.map(|_| gtk::Image::builder().pixel_size(40).build());
    let previews = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    for image in &preview {
        previews.append(image);
    }
    row.add_prefix(&previews);
    let look = Look { row, preview, dark };
    look.drawn_in(drawn.get());
    look.row.connect_selected_notify({
        let (look, drawn) = (look.clone(), Rc::clone(drawn));
        move |_| {
            let Some(choice) = look.chosen() else { return };
            look.preview(drawn.get().look(choice));
            let dark = look.dark;
            settings::change(|kept| if dark { kept.app_icon_dark = Some(choice) } else { kept.app_icon_light = Some(choice) });
        }
    });
    look
}

fn wax_row(drawn: &Rc<Cell<Drawn>>, styles: [Look; 2]) -> adw::ComboRow {
    let titles: Vec<&str> = Wax::ALL.iter().map(|wax| wax.title()).collect();
    let selected = Wax::ALL.iter().position(|each| *each == drawn.get().wax).unwrap_or(0) as u32;
    let row = searchable(adw::ComboRow::builder().model(&gtk::StringList::new(&titles)).selected(selected).build(), SettingId::SealWax);
    if cera_linux::app_icon::DEV {
        // The Dev build's dot is blue whichever wax is chosen, so it is never taken for the release.
        row.set_subtitle("The Dev build's dot is always blue, so it is not taken for the release");
        row.set_sensitive(false);
    }
    let drawn = Rc::clone(drawn);
    row.connect_selected_notify(move |row| {
        let Some(choice) = Wax::ALL.get(row.selected() as usize).copied() else { return };
        drawn.set(Drawn { wax: choice, ..drawn.get() });
        for style in &styles {
            style.drawn_in(drawn.get());
        }
        settings::change(|kept| kept.seal_wax = choice);
    });
    row
}

fn frame_row(drawn: &Rc<Cell<Drawn>>, styles: [Look; 2]) -> adw::ComboRow {
    let titles: Vec<&str> = Frame::ALL.iter().map(|frame| frame.title()).collect();
    let selected = Frame::ALL.iter().position(|each| *each == drawn.get().frame).unwrap_or(0) as u32;
    let row = searchable(adw::ComboRow::builder().model(&gtk::StringList::new(&titles)).selected(selected).build(), SettingId::AppIconFrame);
    let drawn = Rc::clone(drawn);
    row.connect_selected_notify(move |row| {
        let Some(choice) = Frame::ALL.get(row.selected() as usize).copied() else { return };
        drawn.set(Drawn { frame: choice, ..drawn.get() });
        for style in &styles {
            style.drawn_in(drawn.get());
        }
        settings::change(|kept| kept.app_icon_frame = choice);
    });
    row
}

/// A combo's rows: the ground drawn in the wax and frame chosen (as large as a row takes) and its name; in the list,
/// with the checkmark the default gives the chosen one.
fn factory(drawn: Drawn, list: bool) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.append(&gtk::Image::builder().pixel_size(32).build());
        row.append(&gtk::Label::builder().xalign(0.0).hexpand(true).build());
        if list {
            let check = gtk::Image::from_icon_name("object-select-symbolic");
            item.bind_property("selected", &check, "opacity").transform_to(|_, chosen: bool| Some(if chosen { 1.0 } else { 0.0 })).sync_create().build();
            row.append(&check);
        }
        item.set_child(Some(&row));
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let Some(ground) = item.item().and_downcast::<gtk::StringObject>().and_then(|key| Ground::parse(&key.string())) else { return };
        let Some(row) = item.child() else { return };
        if let Some(image) = row.first_child().and_downcast::<gtk::Image>() {
            image.set_icon_name(Some(&drawn.look(ground).icon_name(cera_linux::app_icon::DEV)));
        }
        if let Some(label) = row.first_child().and_then(|image| image.next_sibling()).and_downcast::<gtk::Label>() {
            label.set_label(ground.title());
        }
    });
    factory
}


#[cfg(test)]
mod tests {
    use super::*;

    fn rows(page: &adw::PreferencesPage) -> Vec<gtk::Widget> {
        let mut found = Vec::new();
        fn walk(widget: &gtk::Widget, found: &mut Vec<gtk::Widget>) {
            if widget.is::<adw::ComboRow>() {
                found.push(widget.clone());
            }
            let mut child = widget.first_child();
            while let Some(each) = child {
                walk(&each, found);
                child = each.next_sibling();
            }
        }
        walk(page.upcast_ref(), &mut found);
        found
    }

    /// Each style offers the three grounds, the wax red and violet, the frame GNOME's objects and the rounded square;
    /// each row is the one Go To names.
    #[test]
    fn app_icon_offers_three_grounds_to_each_style_two_waxes_and_two_frames() {
        crate::gtk_test::run("app_icon_offers_three_grounds_to_each_style_two_waxes_and_two_frames", || {
            let page = page();
            let combos = rows(&page);
            let names: Vec<String> = combos.iter().map(|row| row.widget_name().to_string()).collect();
            assert_eq!(names, ["app-icon-light", "app-icon-dark", "seal-wax", "app-icon-frame"], "in the order of the window");
            for (row, choices) in combos.iter().zip([3, 3, 2, 2]) {
                let row = row.downcast_ref::<adw::ComboRow>().expect("a combo");
                assert_eq!(row.model().map(|model| model.n_items()), Some(choices), "{}", row.widget_name());
                assert!(!row.title().is_empty(), "{} has its title from the catalog", row.widget_name());
            }
        });
    }
}

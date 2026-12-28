//! Preferences, Appearance (DESIGN.md, "The icon", "Settings and Preferences"): App Icon, one look of Cera's icon for the
//! desktop's light style and one for its dark style, each a design by day or by night, and the seal's wax. A look is
//! shown beside its name, and the one chosen drawn for Mail, Calendar and Contacts before the row; the choice is kept
//! at once (`crate::settings`), which names it in the three launcher entries and turns the windows', About's and the
//! sign-in page's icon (`crate::icons`). The page is left out of a Flatpak, which
//! cannot change the entry it exports (`cera_core::settings_rows::Page::shown_on_linux`).
//!
//! The looks, their names and what is chosen by default are the core's (`cera_core::app_icon`); the drawings are
//! `linux/packaging/icons/draw.py`'s, carried in the program (`cera_linux::app_icon`).

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::app_icon::{AppIcon, Launcher, Wax};
use cera_core::commands::Platform;
use cera_core::settings_rows::{APP_ICON, SettingId};

use super::searchable;
use crate::settings;

/// The page: App Icon's group, with a row for each style and one for the wax.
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
    let wax = Rc::new(Cell::new(settings::get().seal_wax));
    let styles = [look_row(SettingId::AppIconLight, false, &wax), look_row(SettingId::AppIconDark, true, &wax)];
    for style in &styles {
        group.add(&style.row);
    }
    let seal = wax_row(&wax, styles);
    group.add(&seal);
    page.add(&group);
    page
}

/// One style's row: its choice, and the look chosen drawn before it for each launcher, Mail's, Calendar's and
/// Contacts', which App Icon sets at once.
#[derive(Clone)]
struct Look {
    row: adw::ComboRow,
    preview: [gtk::Image; 3],
    dark: bool,
}

impl Look {
    /// The look the row shows.
    fn chosen(&self) -> Option<AppIcon> {
        self.row.selected_item().and_downcast::<gtk::StringObject>().and_then(|item| AppIcon::parse(&item.string()))
    }

    /// Draws the look chosen before the row, for each launcher.
    fn preview(&self, icon: AppIcon, wax: Wax) {
        for (image, launcher) in self.preview.iter().zip(Launcher::ALL) {
            image.set_icon_name(Some(&icon.icon_name_for(launcher, wax, cera_linux::app_icon::DEV)));
        }
    }

    /// Draws everything again in `wax`: the look chosen before the row and each look in the list.
    fn drawn_in(&self, wax: Wax) {
        if let Some(icon) = self.chosen() {
            self.preview(icon, wax);
        }
        self.row.set_factory(Some(&factory(wax, false)));
        self.row.set_list_factory(Some(&factory(wax, true)));
    }
}

fn look_row(id: SettingId, dark: bool, wax: &Rc<Cell<Wax>>) -> Look {
    let keys: Vec<String> = AppIcon::all().map(AppIcon::key).collect();
    let model = gtk::StringList::new(&keys.iter().map(String::as_str).collect::<Vec<_>>());
    let current = settings::get().app_icon(Platform::Linux, dark);
    let selected = AppIcon::all().position(|icon| icon == current).unwrap_or(0) as u32;
    let row = searchable(adw::ComboRow::builder().model(&model).selected(selected).build(), id);
    let preview = Launcher::ALL.map(|_| gtk::Image::builder().pixel_size(40).build());
    let previews = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    for image in &preview {
        previews.append(image);
    }
    row.add_prefix(&previews);
    let look = Look { row, preview, dark };
    look.drawn_in(wax.get());
    look.row.connect_selected_notify({
        let (look, wax) = (look.clone(), Rc::clone(wax));
        move |_| {
            let Some(choice) = look.chosen() else { return };
            look.preview(choice, wax.get());
            let dark = look.dark;
            settings::change(|kept| if dark { kept.app_icon_dark = Some(choice) } else { kept.app_icon_light = Some(choice) });
        }
    });
    look
}

fn wax_row(wax: &Rc<Cell<Wax>>, styles: [Look; 2]) -> adw::ComboRow {
    let titles: Vec<&str> = Wax::ALL.iter().map(|wax| wax.title()).collect();
    let selected = Wax::ALL.iter().position(|each| *each == wax.get()).unwrap_or(0) as u32;
    let row = searchable(adw::ComboRow::builder().model(&gtk::StringList::new(&titles)).selected(selected).build(), SettingId::SealWax);
    if cera_linux::app_icon::DEV {
        // The Dev build's seal is blue whichever wax is chosen, so it is never taken for the release.
        row.set_subtitle("The Dev build's seal is always blue, so it is not taken for the release");
        row.set_sensitive(false);
    }
    let wax = Rc::clone(wax);
    row.connect_selected_notify(move |row| {
        let Some(choice) = Wax::ALL.get(row.selected() as usize).copied() else { return };
        wax.set(choice);
        for style in &styles {
            style.drawn_in(choice);
        }
        settings::change(|kept| kept.seal_wax = choice);
    });
    row
}

/// A combo's rows: the look drawn in `wax` (as large as a row takes) and its name; in the list, with the checkmark the
/// default gives the chosen one.
fn factory(wax: Wax, list: bool) -> gtk::SignalListItemFactory {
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
        let Some(icon) = item.item().and_downcast::<gtk::StringObject>().and_then(|key| AppIcon::parse(&key.string())) else { return };
        let Some(row) = item.child() else { return };
        if let Some(image) = row.first_child().and_downcast::<gtk::Image>() {
            image.set_icon_name(Some(&icon.icon_name(wax, cera_linux::app_icon::DEV)));
        }
        if let Some(label) = row.first_child().and_then(|image| image.next_sibling()).and_downcast::<gtk::Label>() {
            label.set_label(&icon.title());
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

    /// Each style offers all eighteen looks, Rounded Tablet's among them, and the wax offers red and violet; each row
    /// is the one Go To names; the look chosen is drawn for the three launchers.
    #[test]
    fn app_icon_offers_eighteen_looks_to_each_style_and_two_waxes() {
        crate::gtk_test::run("app_icon_offers_eighteen_looks_to_each_style_and_two_waxes", || {
            let page = page();
            let combos = rows(&page);
            let names: Vec<String> = combos.iter().map(|row| row.widget_name().to_string()).collect();
            assert_eq!(names, ["app-icon-light", "app-icon-dark", "seal-wax"], "in the order of the window");
            for (row, choices) in combos.iter().zip([18, 18, 2]) {
                let row = row.downcast_ref::<adw::ComboRow>().expect("a combo");
                assert_eq!(row.model().map(|model| model.n_items()), Some(choices), "{}", row.widget_name());
                assert!(!row.title().is_empty(), "{} has its title from the catalog", row.widget_name());
            }
        });
    }
}

//! Preferences, Appearance (DESIGN.md, "The icon", "Settings and Preferences"): Style, then App Icon.
//!
//! **Style** is Follow System, Light or Dark, three small pictures of a window as GNOME's Settings and apps show the
//! choice (Text Editor's style switcher), the one chosen outlined in the accent colour. It is
//! `adw::StyleManager`'s colour scheme, so every window follows it at once, and [`apply_style`] gives it to a start
//! before its first window shows; a message's Standard background follows the style shown, as the viewer reads it.
//! It is the app's own, so a Flatpak shows it too.
//!
//! **Colours** is Soft or Vivid, two small pictures of events as they are drawn (a light tint with an edge, or the
//! calendar's colour itself with white or black text), the one chosen outlined as Style's is. It is kept at once and
//! rewrites every colour's styles (`crate::calendar::colours_changed`), so Calendar's events and Mail's label chips in
//! every open window follow it together.
//!
//! **App Icon** is the ground of Cera's icon for
//! the desktop's light style and for its dark style (Ivory, Ink or Red), the dot's wax and the frame (GNOME's objects or
//! the Mac's rounded square). A ground is shown beside its name in the wax and frame chosen, and the look chosen drawn
//! for Mail, Calendar and Contacts before its row; the choice is kept at once (`crate::settings`), which names it in the
//! three launcher entries and turns the windows', About's and the sign-in page's icon (`crate::icons`). It is left out
//! of a Flatpak, which cannot change the entry it exports.
//!
//! The looks, their names and what is chosen by default are the core's (`cera_core::app_icon`); the drawings are
//! `linux/packaging/icons/draw.py`'s, carried in the program (`cera_linux::app_icon`).

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::app_icon::{AppIcon, Frame, Ground, Launcher, Wax};
use cera_core::colours::{Fill, Soft};
use cera_core::preferences::{Colours, Style};
use cera_core::settings_rows::{APP_ICON, COLOURS, STYLE, SettingId};
use gtk::cairo;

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

/// The page: Style, Colours, and App Icon's group (outside a Flatpak), with a row for each style's ground, one for the
/// wax and one for the frame.
pub fn page() -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    page.add(&style_group());
    page.add(&colours_group());
    if !cera_linux::portal::sandboxed() {
        page.add(&app_icon_group());
    }
    page
}

/// What `adw::StyleManager` is told for each style.
fn scheme(style: Style) -> adw::ColorScheme {
    match style {
        Style::FollowSystem => adw::ColorScheme::Default,
        Style::Light => adw::ColorScheme::ForceLight,
        Style::Dark => adw::ColorScheme::ForceDark,
    }
}

/// Every window takes `style` at once: at start before the first window shows, and when it is chosen.
pub fn apply_style(style: Style) {
    adw::StyleManager::default().set_color_scheme(scheme(style));
}

/// Style's group: one row, named for Go To, holding the three pictures side by side.
fn style_group() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(STYLE).build();
    let choices = gtk::Box::builder().spacing(18).halign(gtk::Align::Center).margin_top(12).margin_bottom(12).homogeneous(true).build();
    let current = settings::get().style;
    let mut first: Option<gtk::ToggleButton> = None;
    for style in Style::ALL {
        let button = style_choice(style);
        if let Some(first) = &first {
            button.set_group(Some(first));
        }
        button.set_active(style == current);
        button.connect_toggled(move |button| {
            if button.is_active() {
                settings::change(|kept| kept.style = style);
                apply_style(style);
            }
        });
        choices.append(&button);
        first.get_or_insert(button);
    }
    let row = searchable(adw::PreferencesRow::builder().activatable(false).child(&choices).build(), SettingId::Style);
    group.add(&row);
    group
}

/// Colours' group: one row, named for Go To, holding the two pictures side by side.
fn colours_group() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(COLOURS)
        .description("How calendars' events and labels' chips are drawn, in either style: Vivid fills them with their colour and sets their words in white or black, whichever reads.")
        .build();
    let choices = gtk::Box::builder().spacing(18).halign(gtk::Align::Center).margin_top(12).margin_bottom(12).homogeneous(true).build();
    let current = settings::get().colours;
    let mut first: Option<gtk::ToggleButton> = None;
    for how in Colours::ALL {
        let button = colours_choice(how);
        if let Some(first) = &first {
            button.set_group(Some(first));
        }
        button.set_active(how == current);
        button.connect_toggled(move |button| {
            if button.is_active() {
                settings::change(|kept| kept.colours = how);
            }
        });
        choices.append(&button);
        first.get_or_insert(button);
    }
    let row = searchable(adw::PreferencesRow::builder().activatable(false).child(&choices).build(), SettingId::Colours);
    group.add(&row);
    group
}

/// One choice of Colours: its picture of three events over its name.
fn colours_choice(how: Colours) -> gtk::ToggleButton {
    let picture = gtk::DrawingArea::builder().content_width(PREVIEW.0 as i32).content_height(PREVIEW.1 as i32).css_classes(["cera-style-preview"]).build();
    picture.set_draw_func(move |_, cr, width, height| draw_events(cr, f64::from(width), f64::from(height), how, adw::StyleManager::default().is_dark()));
    // The style may turn while the page is open: the picture follows.
    adw::StyleManager::default().connect_dark_notify({
        let picture = picture.downgrade();
        move |_| {
            if let Some(picture) = picture.upgrade() {
                picture.queue_draw();
            }
        }
    });
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    content.append(&picture);
    content.append(&gtk::Label::new(Some(how.title())));
    let button = gtk::ToggleButton::builder().child(&content).css_classes(["flat", "cera-style-choice"]).build();
    button.update_property(&[gtk::accessible::Property::Label(how.title())]);
    button
}

/// Three events as `how` draws them, on the window's ground in the style shown: Soft a tint of the colour (22%, or 32% of
/// the colour lifted in the dark) with a 3 point edge and the theme's lines for words; Vivid the colour with white or black lines; each the grid's tile
/// (DESIGN.md, "The event on the grid"), its title a heavier line over its time, shorter and lighter.
fn draw_events(cr: &cairo::Context, width: f64, height: f64, how: Colours, dark: bool) {
    let look = if dark { &DARK } else { &LIGHT };
    let unit = |rgb: [u8; 3]| (f64::from(rgb[0]) / 255.0, f64::from(rgb[1]) / 255.0, f64::from(rgb[2]) / 255.0);
    let rounded = |cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, radius: f64| {
        cr.new_sub_path();
        cr.arc(x + w - radius, y + radius, radius, -std::f64::consts::FRAC_PI_2, 0.0);
        cr.arc(x + w - radius, y + h - radius, radius, 0.0, std::f64::consts::FRAC_PI_2);
        cr.arc(x + radius, y + h - radius, radius, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
        cr.arc(x + radius, y + radius, radius, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
        cr.close_path();
    };
    cr.save().ok();
    rounded(cr, 0.0, 0.0, width, height, 8.0);
    cr.clip();
    let (r, g, b) = look.view;
    cr.set_source_rgb(r, g, b);
    let _ = cr.paint();
    let (event_height, gap) = (16.0, 6.0);
    for (at, colour) in ["#273eb2", "#e66100", "#26a269"].into_iter().enumerate() {
        let fill = Fill::of(colour);
        let (x, y, w) = (8.0 + at as f64 * 6.0, 8.0 + at as f64 * (event_height + gap), width - 16.0 - at as f64 * 12.0);
        rounded(cr, x, y, w, event_height, 4.0);
        cr.save().ok();
        cr.clip_preserve();
        let words = match how {
            Colours::Soft => {
                // As the grid draws Soft (`cera_core::colours::Soft`): the colour, lifted in the dark style, as the edge and
                // as the tint over the ground.
                let soft = Soft::of(colour, dark);
                // The grid mixes it into the window's ground (`@window_bg_color`), not the content's.
                let window = [(look.window.0 * 255.0).round() as u8, (look.window.1 * 255.0).round() as u8, (look.window.2 * 255.0).round() as u8];
                let (r, g, b) = unit(soft.over(window, soft.fill));
                cr.set_source_rgb(r, g, b);
                let _ = cr.fill();
                let (r, g, b) = unit(soft.edge);
                cr.set_source_rgb(r, g, b);
                cr.rectangle(x, y, 3.0, event_height);
                let _ = cr.fill();
                if dark { (0.9, 0.9, 0.92) } else { (0.2, 0.2, 0.22) }
            }
            Colours::Vivid => {
                let (r, g, b) = unit(fill.fill);
                cr.set_source_rgb(r, g, b);
                let _ = cr.fill();
                unit(fill.text.rgb())
            }
        };
        cr.restore().ok();
        // As the grid draws a tile: the title semibold (a heavier line), the time smaller and lighter under it, dimmed
        // to 80% in Soft and never in Vivid, where a faded word on the fill would drop under AA.
        let (r, g, b) = words;
        cr.set_source_rgb(r, g, b);
        rounded(cr, x + 8.0, y + 3.0, w * 0.5, 4.0, 1.5);
        let _ = cr.fill();
        let time = if how == Colours::Soft { 0.8 } else { 1.0 };
        cr.set_source_rgba(r, g, b, time);
        rounded(cr, x + 8.0, y + 10.0, w * 0.26, 2.0, 1.0);
        let _ = cr.fill();
    }
    cr.restore().ok();
    // A hairline around it, so the light picture shows on a light page.
    rounded(cr, 0.0, 0.0, width, height, 8.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.15);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
}

/// One style's choice: its picture of a window over its name.
fn style_choice(style: Style) -> gtk::ToggleButton {
    let picture = gtk::DrawingArea::builder().content_width(PREVIEW.0 as i32).content_height(PREVIEW.1 as i32).css_classes(["cera-style-preview"]).build();
    picture.set_draw_func(move |_, cr, width, height| draw_window(cr, f64::from(width), f64::from(height), style));
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    content.append(&picture);
    content.append(&gtk::Label::new(Some(style.title())));
    let button = gtk::ToggleButton::builder().child(&content).css_classes(["flat", "cera-style-choice"]).build();
    button.update_property(&[gtk::accessible::Property::Label(style.title())]);
    button
}

/// The pictures' size, in points.
const PREVIEW: (f64, f64) = (112.0, 72.0);

/// A window's colours in one style, as libadwaita draws them: the window, its header bar, its sidebar, the content's
/// view, and the lines of text.
struct WindowLook {
    window: (f64, f64, f64),
    header: (f64, f64, f64),
    sidebar: (f64, f64, f64),
    view: (f64, f64, f64),
    line: (f64, f64, f64),
}

const fn rgb(hex: u32) -> (f64, f64, f64) {
    (((hex >> 16) & 0xff) as f64 / 255.0, ((hex >> 8) & 0xff) as f64 / 255.0, (hex & 0xff) as f64 / 255.0)
}

const LIGHT: WindowLook = WindowLook { window: rgb(0xfafafb), header: rgb(0xffffff), sidebar: rgb(0xebebed), view: rgb(0xffffff), line: rgb(0xd5d5d9) };
const DARK: WindowLook = WindowLook { window: rgb(0x222226), header: rgb(0x2e2e32), sidebar: rgb(0x2e2e32), view: rgb(0x1d1d20), line: rgb(0x4a4a50) };

/// A small window in `style`: Follow System is the light window with its lower right half dark, as GNOME's apps draw
/// it.
fn draw_window(cr: &cairo::Context, width: f64, height: f64, style: Style) {
    let rounded = |cr: &cairo::Context| {
        let radius = 8.0;
        cr.new_sub_path();
        cr.arc(width - radius, radius, radius, -std::f64::consts::FRAC_PI_2, 0.0);
        cr.arc(width - radius, height - radius, radius, 0.0, std::f64::consts::FRAC_PI_2);
        cr.arc(radius, height - radius, radius, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
        cr.arc(radius, radius, radius, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
        cr.close_path();
    };
    let paint = |cr: &cairo::Context, look: &WindowLook| {
        let fill = |cr: &cairo::Context, (r, g, b): (f64, f64, f64), x: f64, y: f64, w: f64, h: f64| {
            cr.set_source_rgb(r, g, b);
            cr.rectangle(x, y, w, h);
            let _ = cr.fill();
        };
        let (header, sidebar) = (height * 0.2, width * 0.3);
        fill(cr, look.window, 0.0, 0.0, width, height);
        fill(cr, look.sidebar, 0.0, 0.0, sidebar, height);
        fill(cr, look.header, sidebar, 0.0, width - sidebar, header);
        fill(cr, look.view, sidebar, header, width - sidebar, height - header);
        for at in 0..3 {
            let y = header + 10.0 + f64::from(at) * 10.0;
            fill(cr, look.line, sidebar + 8.0, y, (width - sidebar - 16.0) * if at == 2 { 0.6 } else { 1.0 }, 4.0);
            fill(cr, look.line, 6.0, y - header + 10.0, sidebar - 12.0, 4.0);
        }
    };
    cr.save().ok();
    rounded(cr);
    cr.clip();
    match style {
        Style::Light => paint(cr, &LIGHT),
        Style::Dark => paint(cr, &DARK),
        Style::FollowSystem => {
            paint(cr, &LIGHT);
            cr.move_to(width, 0.0);
            cr.line_to(width, height);
            cr.line_to(0.0, height);
            cr.close_path();
            cr.clip();
            paint(cr, &DARK);
        }
    }
    cr.restore().ok();
    // A hairline around it, so the light window shows on a light page.
    rounded(cr);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.15);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
}

/// App Icon's group.
fn app_icon_group() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(APP_ICON)
        .description(
            "Mail's, Calendar's and Contacts' launchers and windows and About show it, and it follows the desktop's \
             light or dark style. GNOME shows a new icon in the dash when Cera starts again and in the app grid after the \
             next login; KDE Plasma at once.",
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
    group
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

    /// Style is one row Go To names, with Follow System, Light and Dark as pictures, the one kept chosen.
    #[test]
    fn style_offers_follow_system_light_and_dark_as_pictures() {
        crate::gtk_test::run("style_offers_follow_system_light_and_dark_as_pictures", || {
            let page = page();
            let row = super::super::named(page.upcast_ref(), "style").expect("the row Go To opens at");
            let mut found = Vec::new();
            fn walk(widget: &gtk::Widget, found: &mut Vec<gtk::ToggleButton>) {
                if let Some(button) = widget.downcast_ref::<gtk::ToggleButton>() {
                    found.push(button.clone());
                }
                let mut child = widget.first_child();
                while let Some(each) = child {
                    walk(&each, found);
                    child = each.next_sibling();
                }
            }
            walk(&row, &mut found);
            let words: Vec<String> = found
                .iter()
                .map(|button| {
                    let content = button.child().and_then(|child| child.last_child()).and_downcast::<gtk::Label>().expect("its name");
                    content.text().to_string()
                })
                .collect();
            assert_eq!(words, ["Follow System", "Light", "Dark"]);
            assert_eq!(found.iter().filter(|button| button.is_active()).count(), 1, "one chosen");
            let kept = Style::ALL.iter().position(|style| *style == settings::get().style).expect("a style");
            assert!(found[kept].is_active(), "the one kept");
        });
    }

    /// Colours is one row Go To names, with Soft and Vivid as pictures, the one kept chosen, and choosing one keeps it.
    #[test]
    fn colours_offer_soft_and_vivid_as_pictures_and_keep_the_choice() {
        crate::gtk_test::run("colours_offer_soft_and_vivid_as_pictures_and_keep_the_choice", || {
            let page = page();
            let row = super::super::named(page.upcast_ref(), "colours").expect("the row Go To opens at");
            let mut found = Vec::new();
            fn walk(widget: &gtk::Widget, found: &mut Vec<gtk::ToggleButton>) {
                if let Some(button) = widget.downcast_ref::<gtk::ToggleButton>() {
                    found.push(button.clone());
                }
                let mut child = widget.first_child();
                while let Some(each) = child {
                    walk(&each, found);
                    child = each.next_sibling();
                }
            }
            walk(&row, &mut found);
            let words: Vec<String> = found
                .iter()
                .map(|button| button.child().and_then(|child| child.last_child()).and_downcast::<gtk::Label>().expect("its name").text().to_string())
                .collect();
            assert_eq!(words, ["Soft", "Vivid"]);
            assert!(found[0].is_active() && !found[1].is_active(), "Soft until Vivid is chosen");
            found[1].set_active(true);
            assert_eq!(settings::get().colours, Colours::Vivid, "kept at once");
            assert!(!found[0].is_active());
            found[0].set_active(true);
            assert_eq!(settings::get().colours, Colours::Soft);
        });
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

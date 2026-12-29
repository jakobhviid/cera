//! What the New Event placeholder's popover (`placeholder`) is made of, and the fields an event's card opens in its
//! lines (`popover`): DESIGN.md, "Its popover's look" (maintainer, 2026-12-29). Two columns, as GNOME Calendar's
//! popovers and libadwaita's forms: the groups' icons, and one edge where every label and field starts. The fields are
//! libadwaita's entries (the notes a text view drawn as one); All Day's switch keeps its natural size; the times sit
//! under a clock and the calendar under a calendar icon, its picker showing each calendar's colour as a dot.

use std::rc::Rc;

use adw::prelude::*;

use super::form::WhenEditor;
use super::style;

/// A calendar an event can go to: its ID, name and colour.
pub type Choice = (String, String, String);

/// The grid's columns: the icons, then one edge where every label and field starts, the dates and the times.
pub const ICONS: i32 = 0;
pub const LINES: i32 = 1;
pub const DATES: i32 = 2;
pub const TIMES: i32 = 3;
/// The pixels between two columns, and between a line's icon and its words.
const SPACING: i32 = 8;
/// An icon's width, the first column's.
const ICON: i32 = 16;
/// The pixels between two groups of lines, over the row spacing.
pub const GAP: i32 = 10;
/// The popover's width, its lines' and fields'.
pub const WIDTH: i32 = 340;

/// The grid of a popover's fields.
pub fn grid() -> gtk::Grid {
    gtk::Grid::builder().column_spacing(SPACING).row_spacing(SPACING).width_request(WIDTH).build()
}

/// `widget` in `grid` at column `at` of line `line`, `span` columns wide, `top` pixels below the line above.
pub fn put(grid: &gtk::Grid, widget: &impl IsA<gtk::Widget>, at: i32, line: i32, span: i32, top: i32) {
    widget.set_margin_top(top);
    grid.attach(widget, at, line, span, 1);
}

/// A group's icon for the first column, dimmed, centred on its line: a clock for the times, a calendar for the
/// calendar.
pub fn icon(name: &str, spoken: &str) -> gtk::Image {
    let image = gtk::Image::builder().icon_name(name).pixel_size(ICON).valign(gtk::Align::Center).css_classes(["dimmed"]).build();
    image.update_property(&[gtk::accessible::Property::Label(spoken)]);
    image
}

/// A line's label: All Day, Starts, Ends.
pub fn label(words: &str) -> gtk::Label {
    gtk::Label::builder().label(words).xalign(0.0).valign(gtk::Align::Center).build()
}

/// The times in `grid` from line `line`: All Day with its switch at its own size at the group's right end, then Starts
/// and Ends, each a date button and a typed time, under a clock. Gives the line after them.
pub fn times(grid: &gtk::Grid, line: i32, editor: &WhenEditor) -> i32 {
    put(grid, &icon("preferences-system-time-symbolic", "When"), ICONS, line, 1, GAP);
    put(grid, &label("All Day"), LINES, line, 2, GAP);
    editor.all_day.set_halign(gtk::Align::End);
    editor.all_day.set_valign(gtk::Align::Center);
    editor.all_day.set_hexpand(false);
    put(grid, &editor.all_day, TIMES, line, 1, GAP);
    let mut line = line + 1;
    for (words, date, time) in [("Starts", &editor.start_date, &editor.start_time), ("Ends", &editor.end_date, &editor.end_time)] {
        put(grid, &label(words), LINES, line, 1, 0);
        date.set_hexpand(true);
        put(grid, date, DATES, line, 1, 0);
        put(grid, time, TIMES, line, 1, 0);
        line += 1;
    }
    line
}

/// A calendar as the popovers show it: its colour as a dot (how calendars are told apart in the grid), its name.
pub fn calendar_line(name: &str, colour: &str) -> gtk::Box {
    let line = gtk::Box::builder().spacing(SPACING).build();
    let dot = gtk::Box::builder().valign(gtk::Align::Center).css_classes(["cera-dot"]).build();
    if !colour.is_empty() {
        dot.add_css_class(&style::class(colour));
    }
    line.append(&dot);
    // Long names are cut at the popover's edge, not widening it.
    line.append(&gtk::Label::builder().label(name).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(1).build());
    line
}

/// A picker of `calendars`, `current` chosen, each with its dot. Its selection is the calendar's place in
/// `calendars`.
pub fn calendar_picker(calendars: &Rc<Vec<Choice>>, current: &str) -> gtk::DropDown {
    let ids = gtk::StringList::new(&calendars.iter().map(|(id, _, _)| id.as_str()).collect::<Vec<_>>());
    let choose = gtk::DropDown::builder().model(&ids).hexpand(true).build();
    let widest = calendars.iter().map(|(_, name, _)| name.chars().count()).max().unwrap_or(0).min(40);
    choose.set_factory(Some(&calendar_rows(calendars, 0)));
    choose.set_list_factory(Some(&calendar_rows(calendars, i32::try_from(widest).unwrap_or(40))));
    choose.set_selected(calendars.iter().position(|(id, _, _)| id == current).unwrap_or(0) as u32);
    choose.update_property(&[gtk::accessible::Property::Label("Calendar")]);
    choose
}

/// The calendar picker's rows, the chosen one on its button and each in its list: a calendar's dot and name, found
/// by the ID the row holds. In the list (`widest`, its names' width in characters, above 0) the chosen one has GTK's
/// check, as a drop-down's own rows do.
fn calendar_rows(calendars: &Rc<Vec<Choice>>, widest: i32) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let line = calendar_line("", "");
        if widest > 0 {
            if let Some(label) = line.last_child().and_downcast::<gtk::Label>() {
                label.set_max_width_chars(widest);
            }
            let check = gtk::Image::from_icon_name("object-select-symbolic");
            item.property_expression("selected").bind(&check, "visible", gtk::Widget::NONE);
            line.append(&check);
        }
        item.set_child(Some(&line));
    });
    let calendars = Rc::clone(calendars);
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let (Some(id), Some(line)) = (item.item().and_downcast::<gtk::StringObject>(), item.child()) else { return };
        let Some((_, name, colour)) = calendars.iter().find(|(this, _, _)| *this == id.string()) else { return };
        if let Some(dot) = line.first_child() {
            dot.set_css_classes(&["cera-dot", &style::class(colour)]);
        }
        if let Some(label) = line.first_child().and_then(|dot| dot.next_sibling()).and_downcast::<gtk::Label>() {
            label.set_label(name);
        }
    });
    factory
}

/// The notes' field holding `text`: a text view drawn as an entry, growing to a few lines, with "Add Notes" over it
/// while it is empty (a text view has no placeholder of its own).
pub fn notes(text: &str) -> (gtk::Overlay, gtk::TextView) {
    let notes = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).accepts_tab(false).top_margin(7).bottom_margin(7).left_margin(9).right_margin(9).build();
    notes.buffer().set_text(text);
    notes.update_property(&[gtk::accessible::Property::Label("Notes")]);
    let hint = gtk::Label::builder()
        .label("Add Notes")
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .margin_start(9)
        .margin_top(7)
        .can_target(false)
        .visible(text.is_empty())
        .css_classes(["cera-hint"])
        .build();
    {
        let hint = hint.clone();
        notes.buffer().connect_changed(move |buffer| hint.set_visible(buffer.char_count() == 0));
    }
    {
        // In the text's own font, which is not a label's.
        let hint = hint.clone();
        notes.connect_realize(move |notes| {
            let fonts = gtk::pango::AttrList::new();
            fonts.insert(gtk::pango::AttrFontDesc::new(&notes.pango_context().font_description().unwrap_or_default()));
            hint.set_attributes(Some(&fonts));
        });
    }
    let scroller = gtk::ScrolledWindow::builder().child(&notes).hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).min_content_height(64).max_content_height(160).build();
    let field = gtk::Overlay::builder().child(&scroller).hexpand(true).css_classes(["cera-notes"]).build();
    field.add_overlay(&hint);
    (field, notes)
}

/// The notes' icon, on their first line as the entries' icons are on theirs: put it `NOTES_ICON_TOP` pixels down.
pub fn notes_icon() -> gtk::Image {
    let image = icon("document-edit-symbolic", "Notes");
    image.set_valign(gtk::Align::Start);
    image
}

/// How far down the notes' icon sits, on their first line.
pub const NOTES_ICON_TOP: i32 = 9;

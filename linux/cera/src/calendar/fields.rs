//! The fields an event's card opens in its lines (`popover`, `placeholder`): the calendar's picker, each calendar
//! shown by its colour as a dot, and the notes, a text view drawn as one of libadwaita's entries.

use std::rc::Rc;

use adw::prelude::*;

use super::style;

/// A calendar an event can go to: its ID, name and colour.
pub type Choice = (String, String, String);

/// The pixels between a calendar's dot and its name.
const SPACING: i32 = 8;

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

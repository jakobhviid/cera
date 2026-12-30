//! The event line (DESIGN.md, "The event line"): the one part an event's card is made of, the read-first popover now,
//! the new event's card and the inspector later. A line is a row of a list: a 16-pixel symbolic icon, dimmed, in a
//! column of its own (or a calendar's dot, or nothing for the title); a primary line of text and, where needed, a dimmed
//! secondary one under it, both starting at one edge; and at its end what pressing it does, by Go To's rule 2: no mark
//! where it edits in place or does its act now (a pencil shows on hover only, for the first), "›" where it opens more
//! (the event's pane at that group), nothing where it only reads. Hover and focus are libadwaita's own, the activatable
//! background with rounded corners of a navigation sidebar's rows (`navigation-sidebar`), so it sits beside GNOME's
//! apps; the text is plain text until the line is pressed (a click, Return or Space), and only then does its editor
//! take its place, in the standard entry look, so a field always means "you are typing here".
//!
//! The list is GTK's own (`GtkListBox`): a screen reader hears "Event, list, 7 items", each line named by its words and
//! described by what pressing it does; the arrows move from line to line, Return or Space presses one, and Tab leaves
//! the list for the card's buttons (`Lines::tab_out`), so a card of seven lines is one stop and not seven. An editor
//! closes, keeping what was typed, at Return in a one-line field, at Escape, or when the focus leaves its line; a
//! second Escape is the card's (it closes). Keeping what was typed at Escape departs from `GtkEditableLabel`, whose
//! Escape puts the text back: Cera saves as a field is left and offers Undo, so Escape leaves the field as Tab would.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use adw::prelude::*;
use gtk::{gdk, glib};

/// The icon column's width: a symbolic icon's size.
pub const ICON: i32 = 16;
/// Between the icon column and the words.
pub const GAP: i32 = 12;
/// The card's width.
pub const WIDTH: i32 = 360;

/// What pressing a line does, which its end says before it is pressed (Go To's rule 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    /// It only reads: not a control.
    Reads,
    /// It becomes its field in place: no mark, a pencil on hover.
    Edits,
    /// It does its act now (Add Proton Meet Link): no mark.
    Acts,
    /// It opens more of the event (the event's pane at that group, a list in place): "›".
    Opens,
}

impl Does {
    /// What a screen reader hears it does.
    fn described(self) -> &'static str {
        match self {
            Does::Reads => "",
            Does::Edits => "Edit",
            Does::Acts => "",
            Does::Opens => "Opens the details",
        }
    }
}

/// What a line's icon column holds.
pub enum Icon<'a> {
    /// A symbolic icon by name, said as its words.
    Named(&'a str, &'a str),
    /// A calendar's colour as a dot (its `cera-cal-…` class).
    Dot(&'a str),
    /// Nothing: the title, whose words start at the card's edge.
    None,
}

/// A line's editor while it is open: its widget, the widget that takes the focus, and what leaving it does (save
/// what changed and show the line's new words).
pub struct Editor {
    pub widget: gtk::Widget,
    pub focus: gtk::Widget,
    pub commit: Box<dyn Fn()>,
}

type Build = Box<dyn Fn(&Line) -> Editor>;
type Act = Rc<dyn Fn(&Line)>;

struct Inner {
    row: gtk::ListBoxRow,
    primary: gtk::Label,
    secondary: gtk::Label,
    stack: gtk::Stack,
    end: gtk::Box,
    does: Cell<Does>,
    build: RefCell<Option<Build>>,
    act: RefCell<Option<Act>>,
    /// The editor open now, and the root's focus watch that closes it.
    open: RefCell<Option<(Editor, glib::SignalHandlerId, gtk::Root)>>,
    /// The editor is being closed: the focus moving as it goes does not close it twice.
    closing: Cell<bool>,
    /// Widgets outside the line that count as in it while its editor is open (an invitation's answers, for its note).
    inside: RefCell<Vec<glib::WeakRef<gtk::Widget>>>,
}

/// A line of an event's card.
#[derive(Clone)]
pub struct Line(Rc<Inner>);

/// A line held without keeping it: what is read later fills the line only while the card shows.
#[derive(Clone)]
pub struct WeakLine(Weak<Inner>);

impl WeakLine {
    pub fn upgrade(&self) -> Option<Line> {
        self.0.upgrade().map(Line)
    }
}

impl Line {
    pub fn downgrade(&self) -> WeakLine {
        WeakLine(Rc::downgrade(&self.0))
    }

    /// A line under `icon` saying `primary`, and `secondary` dimmed under it where there is one, that `does` what
    /// its end says.
    pub fn new(icon: Icon, primary: &str, secondary: Option<&str>, does: Does) -> Self {
        let row = gtk::ListBoxRow::builder().selectable(false).css_classes(["cera-line"]).build();
        let content = gtk::Box::builder().spacing(GAP).build();
        match icon {
            Icon::Named(name, spoken) => {
                let image = gtk::Image::builder().icon_name(name).pixel_size(ICON).valign(gtk::Align::Start).margin_top(2).css_classes(["dimmed"]).build();
                image.update_property(&[gtk::accessible::Property::Label(spoken)]);
                content.append(&image);
            }
            Icon::Dot(class) => {
                let column = gtk::Box::builder().width_request(ICON).valign(gtk::Align::Start).margin_top(5).build();
                let dot = gtk::Box::builder().halign(gtk::Align::Center).css_classes(["cera-dot"]).build();
                if !class.is_empty() {
                    dot.add_css_class(class);
                }
                column.append(&dot);
                content.append(&column);
            }
            Icon::None => {}
        }
        let primary = gtk::Label::builder().label(primary).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(1).hexpand(true).build();
        let secondary_label = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(1).css_classes(["dimmed"]).build();
        let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).valign(gtk::Align::Center).build();
        words.append(&primary);
        words.append(&secondary_label);
        let stack = gtk::Stack::builder().hexpand(true).vhomogeneous(false).hhomogeneous(false).interpolate_size(true).build();
        stack.add_named(&words, Some("read"));
        content.append(&stack);
        let end = gtk::Box::builder().spacing(6).valign(gtk::Align::Center).build();
        content.append(&end);
        row.set_child(Some(&content));
        let line = Line(Rc::new(Inner {
            row,
            primary,
            secondary: secondary_label,
            stack,
            end,
            does: Cell::new(does),
            build: RefCell::new(None),
            act: RefCell::new(None),
            open: RefCell::new(None),
            closing: Cell::new(false),
            inside: RefCell::default(),
        }));
        line.set_secondary(secondary.unwrap_or_default());
        line.set_does(does);
        line
    }

    /// The row in its list.
    pub fn row(&self) -> &gtk::ListBoxRow {
        &self.0.row
    }

    pub fn primary(&self) -> &gtk::Label {
        &self.0.primary
    }

    pub fn does(&self) -> Does {
        self.0.does.get()
    }

    /// Says what pressing the line does: its mark, its hover and what a screen reader hears.
    pub fn set_does(&self, does: Does) {
        let inner = &self.0;
        inner.does.set(does);
        while let Some(child) = inner.end.first_child().filter(|child| child.has_css_class("cera-line-mark")) {
            inner.end.remove(&child);
        }
        let mark = match does {
            Does::Edits => Some(("document-edit-symbolic", "cera-line-pencil")),
            Does::Opens => Some(("go-next-symbolic", "cera-line-opens")),
            Does::Reads | Does::Acts => None,
        };
        if let Some((name, class)) = mark {
            let image = gtk::Image::builder().icon_name(name).pixel_size(ICON).css_classes(["cera-line-mark", class, "dimmed"]).build();
            image.set_accessible_role(gtk::AccessibleRole::Presentation);
            inner.end.prepend(&image);
        }
        inner.row.set_activatable(does != Does::Reads);
        self.speak();
    }

    /// The line's words: `primary`, and `secondary` under it (none where empty).
    pub fn set_text(&self, primary: &str, secondary: &str) {
        self.0.primary.set_label(primary);
        self.set_secondary(secondary);
    }

    /// The dimmed line under the words.
    pub fn secondary_text(&self) -> String {
        self.0.secondary.label().to_string()
    }

    pub fn set_secondary(&self, secondary: &str) {
        self.0.secondary.set_label(secondary);
        self.0.secondary.set_visible(!secondary.is_empty());
        self.speak();
    }

    /// The line says what it would add ("Add Place"), dimmed, until it has a value.
    pub fn set_hint(&self, hint: bool) {
        if hint {
            self.0.primary.add_css_class("dimmed");
        } else {
            self.0.primary.remove_css_class("dimmed");
        }
    }

    /// The words can be selected and copied (a read-only event's place and notes).
    pub fn set_selectable(&self, selectable: bool) {
        self.0.primary.set_selectable(selectable);
    }

    /// Adds `widget` at the line's end, after its mark (a menu, Dismiss).
    pub fn add_end(&self, widget: &impl IsA<gtk::Widget>) {
        self.0.end.append(widget);
    }

    /// Gives the line its own menu at its end (the meeting's Copy Link): the button, and the Menu key or Shift+F10 on
    /// the line, as an event's menu opens in the grid.
    pub fn add_menu(&self, button: &gtk::MenuButton) {
        self.0.end.append(button);
        let keys = gtk::EventControllerKey::new();
        let weak = button.downgrade();
        keys.connect_key_pressed(move |_, key, _, state| {
            let held = state & (gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SHIFT_MASK);
            let menu = (key == gdk::Key::Menu && held.is_empty()) || (key == gdk::Key::F10 && held == gdk::ModifierType::SHIFT_MASK);
            match weak.upgrade().filter(|_| menu) {
                Some(button) => {
                    button.popup();
                    glib::Propagation::Stop
                }
                None => glib::Propagation::Proceed,
            }
        });
        self.0.row.add_controller(keys);
    }

    /// Puts `widget` in the words' place for good: a line that is a control of its own (Join, the answers).
    pub fn set_content(&self, widget: &impl IsA<gtk::Widget>) {
        let inner = &self.0;
        if let Some(read) = inner.stack.child_by_name("read") {
            inner.stack.remove(&read);
        }
        inner.stack.add_named(widget, Some("read"));
        inner.stack.set_visible_child_name("read");
    }

    /// The editor pressing the line opens in its place, made as it opens.
    pub fn edits_with(&self, build: impl Fn(&Line) -> Editor + 'static) {
        self.0.build.replace(Some(Box::new(build)));
    }

    /// What pressing a line that acts or opens does.
    pub fn on_press(&self, act: impl Fn(&Line) + 'static) {
        self.0.act.replace(Some(Rc::new(act)));
    }

    /// The focus moving into `widget` leaves the line's editor open, as if it were in the line: pressing an answer while
    /// its note is typed chooses the answer the note goes with.
    pub fn counts_inside(&self, widget: &impl IsA<gtk::Widget>) {
        self.0.inside.borrow_mut().push(widget.upcast_ref::<gtk::Widget>().downgrade());
    }

    /// The focus is on the line or in it, or in a widget that counts as in it.
    fn holds(&self, focus: &gtk::Widget) -> bool {
        let row = self.0.row.upcast_ref::<gtk::Widget>();
        focus == row || focus.is_ancestor(row) || self.0.inside.borrow().iter().filter_map(glib::WeakRef::upgrade).any(|widget| *focus == widget || focus.is_ancestor(&widget))
    }

    /// The line's editor is open.
    pub fn is_editing(&self) -> bool {
        self.0.open.borrow().is_some()
    }

    /// Pressed (a click, Return or Space): opens its editor, or does its act.
    pub fn press(&self) {
        match self.does() {
            Does::Reads => {}
            Does::Edits => self.open_editor(),
            Does::Acts | Does::Opens => {
                let act = self.0.act.borrow().clone();
                if let Some(act) = act {
                    act(self);
                }
            }
        }
    }

    fn open_editor(&self) {
        let inner = &self.0;
        if self.is_editing() {
            return;
        }
        let Some(editor) = inner.build.borrow().as_ref().map(|build| build(self)) else { return };
        let Some(root) = inner.row.root() else { return };
        if let Some(old) = inner.stack.child_by_name("edit") {
            inner.stack.remove(&old);
        }
        inner.stack.add_named(&editor.widget, Some("edit"));
        inner.stack.set_visible_child_name("edit");
        inner.row.set_activatable(false);
        inner.row.add_css_class("editing");
        // Into the field without selecting what it holds: nothing typed replaces it by accident.
        match editor.focus.downcast_ref::<gtk::Entry>() {
            Some(entry) => {
                entry.grab_focus_without_selecting();
                entry.set_position(-1);
            }
            None => {
                editor.focus.grab_focus();
            }
        }
        // The focus leaving the line (to another line, a button, the window) closes it, keeping what was typed. A
        // popover of the editor's own (a date's calendar, the calendars' list) hangs off a widget in the line, so it
        // counts as in the line.
        let weak = Rc::downgrade(&self.0);
        let watch = root.connect_notify_local(Some("focus-widget"), move |root, _| {
            let Some(inner) = weak.upgrade() else { return };
            let line = Line(inner);
            if line.0.closing.get() {
                return;
            }
            let inside = gtk::prelude::RootExt::focus(root).is_some_and(|focus| line.holds(&focus));
            if !inside {
                // After the focus has settled: closing changes the widgets the focus is moving through.
                let line = line.clone();
                glib::idle_add_local_once(move || {
                    let away = line.0.row.root().and_then(|root| gtk::prelude::RootExt::focus(&root)).is_none_or(|focus| !line.holds(&focus));
                    if away {
                        line.close(false);
                    }
                });
            }
        });
        inner.open.replace(Some((editor, watch, root)));
        self.speak();
    }

    /// Closes the line's editor, keeping what was typed, and shows its words again; `focus_line` puts the focus back
    /// on the line (Return, Escape), else it stays where it went.
    pub fn close(&self, focus_line: bool) {
        let inner = &self.0;
        let Some((editor, watch, root)) = inner.open.borrow_mut().take() else { return };
        inner.closing.set(true);
        root.disconnect(watch);
        (editor.commit)();
        inner.stack.set_visible_child_name("read");
        inner.row.remove_css_class("editing");
        inner.row.set_activatable(inner.does.get() != Does::Reads);
        if focus_line {
            inner.row.grab_focus();
        }
        if let Some(old) = inner.stack.child_by_name("edit") {
            // Once nothing points into it any more.
            let stack = inner.stack.downgrade();
            glib::idle_add_local_once(move || {
                if let Some(stack) = stack.upgrade()
                    && stack.visible_child_name().as_deref() == Some("read")
                    && stack.child_by_name("edit").as_ref() == Some(&old)
                {
                    stack.remove(&old);
                }
            });
        }
        inner.closing.set(false);
        self.speak();
    }

    /// Return in `entry` closes the line, the focus back on it.
    pub fn closes_on_return(&self, entry: &gtk::Entry) {
        let weak: Weak<Inner> = Rc::downgrade(&self.0);
        entry.connect_activate(move |_| {
            if let Some(inner) = weak.upgrade() {
                Line(inner).close(true);
            }
        });
    }

    /// What a screen reader hears: the words, and what pressing does.
    fn speak(&self) {
        let inner = &self.0;
        let secondary = inner.secondary.label();
        let said = if secondary.is_empty() { inner.primary.label().to_string() } else { format!("{}, {secondary}", inner.primary.label()) };
        inner.row.update_property(&[gtk::accessible::Property::Label(&said)]);
        let described = if self.is_editing() { "Editing" } else { inner.does.get().described() };
        inner.row.update_property(&[gtk::accessible::Property::Description(described)]);
    }
}

struct ListInner {
    list: gtk::ListBox,
    lines: RefCell<Vec<Line>>,
    forward: RefCell<Option<Box<dyn Fn() -> bool>>>,
    backward: RefCell<Option<Box<dyn Fn() -> bool>>>,
}

/// An event's lines as one list.
#[derive(Clone)]
pub struct Lines(Rc<ListInner>);

impl Lines {
    /// An empty list, said as `name` ("Event").
    pub fn new(name: &str) -> Self {
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["navigation-sidebar", "cera-lines"]).build();
        list.update_property(&[gtk::accessible::Property::Label(name)]);
        let lines = Lines(Rc::new(ListInner { list, lines: RefCell::default(), forward: RefCell::default(), backward: RefCell::default() }));
        {
            let weak = Rc::downgrade(&lines.0);
            lines.0.list.connect_row_activated(move |_, row| {
                let Some(inner) = weak.upgrade() else { return };
                let line = inner.lines.borrow().iter().find(|line| line.row() == row).cloned();
                if let Some(line) = line {
                    line.press();
                }
            });
        }
        let keys = gtk::EventControllerKey::new();
        {
            let weak = Rc::downgrade(&lines.0);
            keys.connect_key_pressed(move |_, key, _, state| {
                let Some(inner) = weak.upgrade() else { return glib::Propagation::Proceed };
                Lines(inner).key(key, state)
            });
        }
        lines.0.list.add_controller(keys);
        lines
    }

    pub fn widget(&self) -> &gtk::ListBox {
        &self.0.list
    }

    pub fn append(&self, line: &Line) {
        self.0.list.append(line.row());
        self.0.lines.borrow_mut().push(line.clone());
    }

    /// Puts `line` just before `before` (a person's row before Add People).
    pub fn insert_before(&self, line: &Line, before: &Line) {
        self.0.list.insert(line.row(), before.row().index());
        let mut lines = self.0.lines.borrow_mut();
        let at = lines.iter().position(|each| each.row() == before.row()).unwrap_or(lines.len());
        lines.insert(at, line.clone());
    }

    /// Takes `line` out of the list, its editor closed first.
    pub fn remove(&self, line: &Line) {
        line.close(false);
        self.0.list.remove(line.row());
        self.0.lines.borrow_mut().retain(|each| each.row() != line.row());
    }

    /// Adds `widget` as a row of its own that is no line (an invitation's answers): not pressed, its own controls
    /// reached by the arrows, at the words' edge.
    pub fn append_widget(&self, widget: &impl IsA<gtk::Widget>) {
        let content = gtk::Box::builder().spacing(GAP).build();
        content.append(&gtk::Box::builder().width_request(ICON).build());
        widget.set_hexpand(true);
        content.append(widget);
        let row = gtk::ListBoxRow::builder().selectable(false).activatable(false).focusable(false).css_classes(["cera-line", "cera-line-control"]).child(&content).build();
        self.0.list.append(&row);
    }

    /// The lines, in order.
    pub fn lines(&self) -> Vec<Line> {
        self.0.lines.borrow().clone()
    }

    /// Where Tab and Shift+Tab go from a line: the card's buttons, not the next line (the arrows are for those).
    /// Each gives whether it took the focus.
    pub fn tab_out(&self, forward: impl Fn() -> bool + 'static, backward: impl Fn() -> bool + 'static) {
        self.0.forward.replace(Some(Box::new(forward)));
        self.0.backward.replace(Some(Box::new(backward)));
    }

    /// Closes the editor open, if any, keeping what was typed: the card closing.
    pub fn close_editors(&self) {
        for line in self.lines() {
            line.close(false);
        }
    }

    fn key(&self, key: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
        let held = state & (gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK);
        if key == gdk::Key::Escape && held.is_empty() {
            let open = self.lines().into_iter().find(Line::is_editing);
            return match open {
                Some(line) => {
                    line.close(true);
                    glib::Propagation::Stop
                }
                None => glib::Propagation::Proceed,
            };
        }
        let tab = matches!(key, gdk::Key::Tab | gdk::Key::ISO_Left_Tab | gdk::Key::KP_Tab);
        if !tab || !held.is_empty() {
            return glib::Propagation::Proceed;
        }
        // Only from a line itself: inside an editor Tab goes from field to field, and on out of the line.
        let on_line = self.lines().iter().any(|line| line.row().has_focus()) || self.0.list.focus_child().is_some_and(|row| row.has_focus());
        if !on_line {
            return glib::Propagation::Proceed;
        }
        let backward = key == gdk::Key::ISO_Left_Tab || state.contains(gdk::ModifierType::SHIFT_MASK);
        let went = if backward { self.0.backward.borrow().as_ref().is_some_and(|go| go()) } else { self.0.forward.borrow().as_ref().is_some_and(|go| go()) };
        if went { glib::Propagation::Stop } else { glib::Propagation::Proceed }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use adw::prelude::*;
    use gtk::{gdk, glib};

    use super::{Does, Editor, Icon, Line, Lines};

    fn spin() {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(200);
        while std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn focus(window: &gtk::Window) -> Option<gtk::Widget> {
        gtk::prelude::RootExt::focus(window)
    }

    /// A line reads as text until it is pressed; pressed, its field takes its place with the focus and nothing
    /// selected; Escape closes the field keeping what was typed, the focus back on the line, and a second Escape is
    /// the card's. Tab from a line leaves the list; inside a field it is the field's.
    #[test]
    fn a_line_pressed_becomes_its_field_and_escape_keeps_what_was_typed() {
        crate::gtk_test::run("a_line_pressed_becomes_its_field_and_escape_keeps_what_was_typed", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let lines = Lines::new("Event");
            let place = Line::new(Icon::Named("mark-location-symbolic", "Place"), "Room 4", None, Does::Edits);
            let notes = Line::new(Icon::Named("document-edit-symbolic", "Notes"), "Bring slides", Some("and the plan"), Does::Opens);
            let kept = Rc::new(RefCell::new(String::new()));
            let field = Rc::new(RefCell::new(None::<gtk::Entry>));
            {
                let (kept, field) = (Rc::clone(&kept), Rc::clone(&field));
                place.edits_with(move |line| {
                    let entry = gtk::Entry::builder().text("Room 4").build();
                    line.closes_on_return(&entry);
                    field.replace(Some(entry.clone()));
                    let (kept, typed, line) = (Rc::clone(&kept), entry.clone(), line.clone());
                    Editor {
                        widget: entry.clone().upcast(),
                        focus: entry.upcast(),
                        commit: Box::new(move || {
                            kept.replace(typed.text().to_string());
                            line.set_text(&typed.text(), "");
                        }),
                    }
                });
            }
            lines.append(&place);
            lines.append(&notes);
            let after = gtk::Button::with_label("Edit…");
            let went = Rc::new(RefCell::new(Vec::new()));
            {
                let (forward, backward) = (Rc::clone(&went), Rc::clone(&went));
                let button = after.clone();
                lines.tab_out(
                    move || {
                        forward.borrow_mut().push("forward");
                        button.grab_focus()
                    },
                    move || {
                        backward.borrow_mut().push("backward");
                        true
                    },
                );
            }
            let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
            content.append(lines.widget());
            content.append(&after);
            let window = gtk::Window::builder().child(&content).build();
            window.present();
            spin();

            // A list for a screen reader, each line named by its words and described by what pressing does.
            assert_eq!(lines.widget().accessible_role(), gtk::AccessibleRole::List);
            assert_eq!(place.row().accessible_role(), gtk::AccessibleRole::ListItem);
            crate::gtk_test::accessible_text(lines.widget(), gtk::AccessibleProperty::Label, "Event").expect("the list's name");
            crate::gtk_test::accessible_text(notes.row(), gtk::AccessibleProperty::Label, "Bring slides, and the plan").expect("a line's words");
            crate::gtk_test::accessible_text(place.row(), gtk::AccessibleProperty::Description, "Edit").expect("an in-place line");
            crate::gtk_test::accessible_text(notes.row(), gtk::AccessibleProperty::Description, "Opens the details").expect("a › line");

            // Reading: text, no field.
            assert!(field.borrow().is_none(), "no field until pressed");
            place.row().grab_focus();
            assert_eq!(lines.key(gdk::Key::Tab, gdk::ModifierType::empty()), glib::Propagation::Stop, "Tab leaves the list");
            assert_eq!(*went.borrow(), ["forward"]);
            assert!(after.has_focus(), "on the card's button, not the next line");

            // Pressed: the field, focused, nothing selected.
            lines.widget().emit_by_name::<()>("row-activated", &[place.row()]);
            spin();
            let entry = field.borrow().clone().expect("the field");
            assert!(place.is_editing());
            assert!(focus(&window).is_some_and(|focus| focus.is_ancestor(&entry)), "the field has the focus");
            assert!(entry.selection_bounds().is_none(), "nothing selected to type over");
            assert_eq!(lines.key(gdk::Key::Tab, gdk::ModifierType::empty()), glib::Propagation::Proceed, "Tab is the field's");

            // Escape closes it, keeping what was typed.
            entry.set_text("Room 5");
            assert_eq!(lines.key(gdk::Key::Escape, gdk::ModifierType::empty()), glib::Propagation::Stop);
            spin();
            assert!(!place.is_editing());
            assert_eq!(*kept.borrow(), "Room 5", "kept, not put back");
            assert_eq!(place.primary().label(), "Room 5");
            assert!(place.row().has_focus(), "the focus back on the line");
            assert_eq!(lines.key(gdk::Key::Escape, gdk::ModifierType::empty()), glib::Propagation::Proceed, "a second Escape is the card's");

            // Return in the field closes it too; the focus leaving the line closes it.
            lines.widget().emit_by_name::<()>("row-activated", &[place.row()]);
            spin();
            let entry = field.borrow().clone().expect("the field again");
            entry.set_text("Room 6");
            entry.emit_by_name::<()>("activate", &[]);
            spin();
            assert!(!place.is_editing());
            assert_eq!(*kept.borrow(), "Room 6");
            lines.widget().emit_by_name::<()>("row-activated", &[place.row()]);
            spin();
            field.borrow().clone().expect("the field once more").set_text("Room 7");
            after.grab_focus();
            spin();
            assert!(!place.is_editing(), "closed as the focus left it");
            assert_eq!(*kept.borrow(), "Room 7");
            window.destroy();
        });
    }
}

//! The list of an @mention in the composer's text (DESIGN.md, "The composer", An @mention; the rules are
//! `cera_core::mentions`): a popover under the "@", a list on Go To's engine that keeps Go To's rules. The first row is
//! highlighted from the start; Up and Down (Page Up, Page Down) move it; Enter or a click takes the highlighted row, no
//! modifier changing what it does; Escape closes the list and the "@" stays text. Each row is a person as every list of
//! people draws one ("One list, everywhere"): the picture, the name, their work and the address under it, a note where
//! Enter adds nobody ("In Cc"), and "Person" dim at the end. The text keeps the focus throughout.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::mentions::Choice;
use gtk::gdk;

/// The size of a row's picture, as Go To's.
const PICTURE: i32 = 32;

/// What a row taken asks of the text: write the mention.
type Take = Rc<dyn Fn(Choice)>;

/// The list; cloning it shares it.
#[derive(Clone)]
pub struct MentionList(Rc<Inner>);

struct Inner {
    popover: gtk::Popover,
    list: gtk::ListBox,
    choices: RefCell<Vec<Choice>>,
    take: RefCell<Option<Take>>,
}

impl MentionList {
    /// A list over `parent` (the body's overlay: a text view takes no popover of another's), shown by
    /// [`MentionList::show`].
    pub fn new(parent: &impl IsA<gtk::Widget>) -> Self {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .activate_on_single_click(true)
            .width_request(360)
            .build();
        list.add_css_class("navigation-sidebar");
        list.update_property(&[gtk::accessible::Property::Label("People to mention")]);
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .max_content_height(400)
            .build();
        let popover = gtk::Popover::builder()
            .child(&scrolled)
            .autohide(false)
            .has_arrow(false)
            .can_focus(false)
            .position(gtk::PositionType::Bottom)
            .halign(gtk::Align::Start)
            .build();
        popover.add_css_class("cera-completion");
        popover.set_parent(parent);
        // A popover is not a child GTK takes away with its parent.
        let held = popover.clone();
        parent.as_ref().connect_destroy(move |_| held.unparent());
        let inner = Rc::new(Inner { popover, list, choices: RefCell::default(), take: RefCell::default() });
        let weak = Rc::downgrade(&inner);
        inner.list.connect_row_activated(move |_, row| {
            let Some(inner) = weak.upgrade() else { return };
            let chosen = usize::try_from(row.index()).ok().and_then(|at| inner.choices.borrow().get(at).cloned());
            let take = inner.take.borrow().clone();
            if let (Some(choice), Some(take)) = (chosen, take) {
                take(choice);
            }
        });
        Self(inner)
    }

    /// Calls `take` with the row clicked.
    pub fn connect_take(&self, take: impl Fn(Choice) + 'static) {
        self.0.take.replace(Some(Rc::new(take)));
    }

    /// Shows `choices` pointing at `at` (in the parent's coordinates), the first highlighted.
    pub fn show(&self, choices: Vec<Choice>, at: gdk::Rectangle) {
        let inner = &self.0;
        inner.list.remove_all();
        for choice in &choices {
            inner.list.append(&row(choice));
        }
        inner.choices.replace(choices);
        if let Some(first) = inner.list.row_at_index(0) {
            inner.list.select_row(Some(&first));
        }
        inner.popover.set_pointing_to(Some(&at));
        if !inner.popover.is_visible() {
            inner.popover.popup();
        }
    }

    pub fn hide(&self) {
        if self.0.popover.is_visible() {
            self.0.popover.popdown();
        }
        self.0.choices.replace(Vec::new());
    }

    pub fn is_open(&self) -> bool {
        self.0.popover.is_visible() && !self.0.choices.borrow().is_empty()
    }

    /// Moves the highlight `step` rows, kept in view.
    pub fn step(&self, step: i32) {
        let inner = &self.0;
        let count = inner.choices.borrow().len() as i32;
        if count == 0 {
            return;
        }
        let now = inner.list.selected_row().map_or(0, |row| row.index());
        let next = (now + step).clamp(0, count - 1);
        if let Some(row) = inner.list.row_at_index(next) {
            inner.list.select_row(Some(&row));
            if let Some(adjustment) = inner.list.adjustment()
                && let Some(bounds) = row.compute_bounds(&inner.list)
            {
                let (top, bottom) = (f64::from(bounds.y()), f64::from(bounds.y() + bounds.height()));
                if top < adjustment.value() {
                    adjustment.set_value(top);
                } else if bottom > adjustment.value() + adjustment.page_size() {
                    adjustment.set_value(bottom - adjustment.page_size());
                }
            }
        }
    }

    /// The highlighted row.
    pub fn highlighted(&self) -> Option<Choice> {
        let at = self.0.list.selected_row().map_or(0, |row| row.index());
        usize::try_from(at).ok().and_then(|at| self.0.choices.borrow().get(at).cloned())
    }
}

/// A row: the person's picture (their card's photo, else the one the sender pictures keep for the address, else their initials), the name, their work
/// and the address under it, the note and the kind, dim.
fn row(choice: &Choice) -> gtk::ListBoxRow {
    let words = choice.words();
    let picture = crate::pictures::avatar(PICTURE, crate::pictures::Ground::List);
    crate::pictures::initials(&picture, &words.title);
    crate::pictures::show_kept(&picture, &choice.email);
    let title = gtk::Label::builder().label(&words.title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    let work = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(28).visible(false).build();
    let detail = gtk::Label::builder().label(words.detail.as_deref().unwrap_or_default()).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    for label in [&work, &detail] {
        label.add_css_class("dimmed");
        label.add_css_class("caption");
    }
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    line.append(&work);
    line.append(&detail);
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
    texts.append(&title);
    texts.append(&line);
    let row_box = gtk::Box::builder().spacing(12).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    row_box.append(&picture);
    row_box.append(&texts);
    if let Some(note) = &words.note {
        let label = gtk::Label::new(Some(note));
        label.add_css_class("dimmed");
        label.add_css_class("caption");
        row_box.append(&label);
    }
    let kind = gtk::Label::new(Some(words.kind));
    kind.add_css_class("dimmed");
    kind.add_css_class("caption");
    row_box.append(&kind);
    let row = gtk::ListBoxRow::builder().child(&row_box).focusable(false).build();
    row.update_property(&[gtk::accessible::Property::Label(&words.spoken)]);
    // Their card's photo and work, from the store as Go To reads them, while the row still shows them.
    let (weak, spoken) = (row.downgrade(), words.spoken.clone());
    crate::one_list::row_facts(&choice.row(), move |facts| {
        let Some(row) = weak.upgrade() else { return };
        if let Some(photo) = &facts.photo
            && let Some(avatar) = picture.child().and_downcast::<adw::Avatar>()
        {
            avatar.set_custom_image(Some(photo));
        }
        if let Some(said) = &facts.work {
            work.set_label(&format!("{said} · "));
            work.set_visible(true);
            row.update_property(&[gtk::accessible::Property::Label(&format!("{spoken}, {said}"))]);
        }
    });
    row
}

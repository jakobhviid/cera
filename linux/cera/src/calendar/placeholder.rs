//! The new event's card (DESIGN.md, "The new event's card"; the review's Decision 3, 2026-12-30): one card to create,
//! whichever way an event is begun. A drag across empty time, a double click, Return on a chosen time, the header's
//! "+" and Ctrl+N all make a **placeholder**: a [`Draft`] of the core, on this computer only, shown in the grid with
//! the ghost's look, and this card beside it, built from the event line (`line`) as the event's own card is.
//!
//! Its title reads a sentence (`cera_calendar::quick`, English and Danish): "Lunch with Jane tomorrow 12 at Café Noir
//! every Friday remind me 10 min before on Meet". What was read is marked in the title as it is typed (the people
//! bold, the rest underlined) and shows as a chip with × under it ("Invites Jane Doe ×", "Proton Meet link ×"):
//! removing one keeps its words in the title and drops what was read from them. A time read moves the placeholder in
//! the grid once its word is settled (a space, a comma, a short pause), animated; a day outside the period shown does
//! not move the grid while typing: the When line says "not in this week". Under When, what the event overlaps among the
//! person's own events, read from the store. The lines below are the calendar (chosen in the card, never typed), the
//! place and the notes, each edited in place; When too, whose time stands until the sentence says another. The foot
//! says what Return will do ("Return: asks to send Jane Doe the invitation, then adds it with a Proton Meet link")
//! and what Escape does (nothing is added), as Go To's test asks.
//!
//! **Return** in the title makes it, at Proton, once something is changed or read (nothing changed: the foot says so,
//! and Return does nothing); one that invites people asks first. **Escape** or a click elsewhere adds nothing: a
//! click elsewhere with something typed says so in a toast with Reopen, so a stray click loses nothing. **Details…**
//! hands what the card says to the full form, whose Cancel brings the card back as it was. Typing asks Proton nothing
//! (the account's contacts are read from the store), `tests/core/guard.rs`.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use adw::prelude::*;
use cera_calendar::card;
use cera_calendar::editing;
use cera_calendar::quick::{self as sentence, Chosen, Dismissed, Reading};
use cera_calendar::recurrence::When as Times;
use cera_calendar::view::{View, event_of};
use cera_core::calendar::{Draft, EventFields, UNNAMED, add_reading};
use gtk::{gdk, glib};
use jiff::tz::TimeZone;

use super::fields::{self, Choice};
use super::form::{self, WhenEditor};
use super::line::{Does, Editor, Icon, Line, Lines, WIDTH};
use super::views::{AreaKind, clock, first_day, title_of};
use super::{CalendarWindow, drag, edit, quick};

/// How long typing rests before the placeholder follows a time not yet settled by a space or a comma.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(450);
/// How long the placeholder takes to move to a new time.
const MOVE_MS: u32 = 150;
/// What the foot says Escape does.
const ESCAPE_WORDS: &str = "Escape: nothing is added";
/// What the card says while nothing is typed.
const HINT: &str = "Type what, when, where and with whom, in English or Danish: “Lunch with Anna Friday 12:30 at Café Noir”";

/// What the card says, besides the sentence's reading: what it opened with and what the person changed in its lines.
#[derive(Clone, Debug)]
pub struct Start {
    /// The sentence typed.
    pub text: String,
    /// The readings taken back.
    pub dismissed: Vec<Dismissed>,
    /// The drag's or the grid's time.
    pub base: Times,
    /// A time set in the When line, and the time the sentence read when it was set: it stands until the sentence says
    /// another.
    pub when_set: Option<(Times, Option<Times>)>,
    /// A place typed in its line, and the place the sentence read then: likewise.
    pub place_set: Option<(String, Option<String>)>,
    pub notes: String,
    pub calendar: String,
}

impl Start {
    /// A card over `draft`'s time and calendar with `text` typed.
    pub fn new(draft: &Draft, text: &str) -> Self {
        Start {
            text: text.to_owned(),
            dismissed: Vec::new(),
            base: draft.when().clone().into(),
            when_set: None,
            place_set: None,
            notes: String::new(),
            calendar: draft.calendar_id().to_owned(),
        }
    }
}

/// What the card says now: its start, the sentence's reading, and the draft it makes.
pub struct State {
    pub start: Start,
    pub reading: Reading,
    /// The core's draft, its first state the time and calendar the card opened on: what changed is what it says.
    pub draft: Draft,
}

impl State {
    /// When the event is: a time set in the When line, else the sentence's, else the drag's.
    pub fn when(&self) -> Times {
        match &self.start.when_set {
            Some((set, _)) => set.clone(),
            None if self.reading.reads_when => self.reading.when.clone(),
            None => self.start.base.clone(),
        }
    }

    /// Its place: one typed in its line, else the sentence's.
    pub fn place(&self) -> String {
        match &self.start.place_set {
            Some((set, _)) => set.clone(),
            None => self.reading.place.clone().unwrap_or_default(),
        }
    }

    /// What the sentence reads beyond a title, a time and a place.
    fn extras(&self) -> bool {
        !self.reading.invitees.is_empty() || self.reading.repeat.is_some() || !self.reading.reminders.is_empty() || self.reading.meet
    }

    /// Whether there is anything to add: something changed or read ("no change means no event").
    pub fn changed(&self) -> bool {
        self.draft.is_changed() || self.extras()
    }

    /// The draft as the card says it now.
    fn sync(&mut self) {
        let (when, place) = (self.when(), self.place());
        self.draft.set_title(&self.reading.title);
        self.draft.set_when(when.into());
        self.draft.set_location(&place);
        self.draft.set_description(&self.start.notes);
        self.draft.set_calendar(&self.start.calendar);
    }

    /// What Return makes; none while nothing is changed.
    pub fn fields(&self) -> Option<EventFields> {
        self.changed().then(|| self.form_fields())
    }

    /// What the full form starts from (Details…), changed or not.
    fn form_fields(&self) -> EventFields {
        let mut fields = self.draft.form_fields();
        if self.changed() {
            fields.title = self.draft.shown_title().to_owned();
        }
        add_reading(&mut fields, &self.reading);
        fields
    }
}

/// Reads the sentence, with the time chosen and the readings taken back.
pub type ReadFn = dyn Fn(&str, Option<&Chosen>, &[Dismissed]) -> Reading;
/// The event's times and title, and whether the sentence's last word is settled.
pub type MovedFn = dyn Fn(&Times, &str, bool);
/// What the times overlap, in words.
pub type OverlapsFn = dyn Fn(&Times) -> Option<String>;
/// What the When line adds for times outside the period shown.
pub type AwayFn = dyn Fn(&Times) -> Option<&'static str>;

/// What the card asks of the window.
pub struct Hooks {
    /// Reads the sentence, with the time the grid has chosen and what was taken back.
    pub read: Rc<ReadFn>,
    /// The event's time or title changed: the placeholder follows, at once where `settled`, else after a pause.
    pub moved: Rc<MovedFn>,
    /// Another calendar chosen: its colour.
    pub colour: Rc<dyn Fn(&str)>,
    /// What the times overlap among the person's own events, in words.
    pub overlaps: Rc<OverlapsFn>,
    /// Where the times are outside the period shown, what the When line adds ("not in this week").
    pub away: Rc<AwayFn>,
    /// Proton's Add Proton Meet Links Automatically is on for the account.
    pub meet_automatically: bool,
    pub on_return: Rc<dyn Fn()>,
    pub on_details: Rc<dyn Fn()>,
}

struct Inner {
    state: RefCell<State>,
    zone: TimeZone,
    calendars: Rc<Vec<Choice>>,
    hooks: Hooks,
    content: gtk::Box,
    title: gtk::Entry,
    chips: adw::WrapBox,
    chip_words: RefCell<Vec<String>>,
    unread: gtk::Label,
    lines: Lines,
    when: Line,
    clash: gtk::Label,
    calendar: Line,
    place: Line,
    notes: Line,
    foot: gtk::Label,
    details: gtk::Button,
}

/// The new event's card.
#[derive(Clone)]
pub struct Card(Rc<Inner>);

/// The time `base` is, as the sentence reads it: the time chosen, or in Month a day.
fn chosen_of(base: &Times) -> Chosen {
    match base {
        Times::Timed { start, end } => Chosen::Slot { start: start.clone(), end: end.clone() },
        Times::AllDay { first, .. } => Chosen::Day(*first),
    }
}

/// Whether the sentence's last word is settled: nothing typed, or a space or punctuation after it.
fn settled(text: &str) -> bool {
    text.is_empty() || text.ends_with(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ';' | '!' | '?'))
}

impl Card {
    /// A card for `first` (the time and calendar it opened on) saying `start`, of the account's `calendars` that can be
    /// written.
    pub fn new(zone: &TimeZone, first: Draft, start: Start, calendars: Vec<Choice>, hooks: Hooks) -> Self {
        let title = gtk::Entry::builder().text(start.text.as_str()).placeholder_text(UNNAMED).hexpand(true).css_classes(["cera-new-title"]).margin_start(8).margin_end(8).margin_top(8).build();
        title.update_property(&[gtk::accessible::Property::Label("New Event: what, when, where and with whom"), gtk::accessible::Property::Description(HINT)]);
        // As wide as the card, so many chips wrap rather than widen it.
        let chips = adw::WrapBox::builder().child_spacing(6).line_spacing(6).natural_line_length(WIDTH - 16).margin_start(8).margin_end(8).margin_top(8).build();
        chips.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label("What was read")]);
        let unread = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(1).margin_start(8).margin_end(8).margin_top(6).css_classes(["caption"]).build();

        let lines = Lines::new("New Event");
        let when = Line::new(Icon::Named("preferences-system-time-symbolic", "When"), "", None, Does::Edits);
        lines.append(&when);
        let clash = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(1).css_classes(["warning", "cera-clash"]).build();
        lines.append_widget(&clash);
        let calendars = Rc::new(calendars);
        let current = calendars.iter().find(|(id, _, _)| *id == start.calendar);
        let class = current.map(|(_, _, colour)| super::style::class(colour)).unwrap_or_default();
        let calendar = Line::new(Icon::Dot(&class), current.map_or("", |(_, name, _)| name.as_str()), None, if calendars.len() > 1 { Does::Edits } else { Does::Reads });
        lines.append(&calendar);
        let place = Line::new(Icon::Named("mark-location-symbolic", "Place"), "Add Place", None, Does::Edits);
        lines.append(&place);
        let notes = Line::new(Icon::Named("document-edit-symbolic", "Notes"), "Add Notes", None, Does::Edits);
        notes.primary().set_lines(4);
        notes.primary().set_ellipsize(gtk::pango::EllipsizeMode::End);
        lines.append(&notes);
        lines.widget().set_margin_top(6);

        let foot = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(1).hexpand(true).css_classes(["caption", "dimmed"]).build();
        let escape = gtk::Label::builder().label(ESCAPE_WORDS).xalign(0.0).css_classes(["caption", "dimmed"]).build();
        let said = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).valign(gtk::Align::Center).build();
        said.append(&foot);
        said.append(&escape);
        let details = gtk::Button::builder().label("Details…").valign(gtk::Align::Center).tooltip_text("Everything about the event, in the full form").build();
        let foot_row = gtk::Box::builder().spacing(12).margin_start(8).margin_end(8).margin_top(8).margin_bottom(8).build();
        foot_row.append(&said);
        foot_row.append(&details);

        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).width_request(WIDTH).margin_start(4).margin_end(4).margin_top(4).margin_bottom(4).build();
        content.update_property(&[gtk::accessible::Property::Label("New Event")]);
        content.append(&title);
        content.append(&chips);
        content.append(&unread);
        content.append(lines.widget());
        content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        content.append(&foot_row);

        let mut draft = first;
        draft.set_calendar(&start.calendar);
        let reading = (hooks.read)(&start.text, Some(&chosen_of(&start.base)), &start.dismissed);
        let card = Card(Rc::new(Inner {
            state: RefCell::new(State { start, reading, draft }),
            zone: zone.clone(),
            calendars,
            hooks,
            content,
            title,
            chips,
            chip_words: RefCell::default(),
            unread,
            lines,
            when,
            clash,
            calendar,
            place,
            notes,
            foot,
            details,
        }));
        card.connect();
        card.refresh(true);
        card
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.0.content
    }

    #[cfg(test)]
    pub fn title(&self) -> &gtk::Entry {
        &self.0.title
    }

    #[cfg(test)]
    pub fn details(&self) -> &gtk::Button {
        &self.0.details
    }

    /// The chips shown, by their words.
    pub fn chips(&self) -> Vec<gtk::Button> {
        let mut found = Vec::new();
        let mut child = self.0.chips.first_child();
        while let Some(widget) = child {
            child = widget.next_sibling();
            if let Ok(button) = widget.downcast::<gtk::Button>() {
                found.push(button);
            }
        }
        found
    }

    /// The When line, the line under it saying what the event overlaps, and the foot's words.
    #[cfg(test)]
    pub fn said(&self) -> (String, String, String) {
        let inner = &self.0;
        let when = inner.when.primary().label().to_string();
        let clash = if inner.clash.is_visible() { inner.clash.label().to_string() } else { String::new() };
        (when, clash, inner.foot.label().to_string())
    }

    pub fn state(&self) -> std::cell::Ref<'_, State> {
        self.0.state.borrow()
    }

    /// A line's field is open.
    pub fn editing(&self) -> bool {
        self.0.lines.lines().iter().any(Line::is_editing)
    }

    /// The focus in the title, at its end, nothing selected.
    pub fn focus_title(&self) {
        self.0.title.grab_focus_without_selecting();
        self.0.title.set_position(-1);
    }

    /// Closes a line's field open, keeping what was typed.
    pub fn close_editors(&self) {
        self.0.lines.close_editors();
    }

    fn downgrade(&self) -> Weak<Inner> {
        Rc::downgrade(&self.0)
    }

    fn connect(&self) {
        let inner = &self.0;
        {
            let weak = self.downgrade();
            inner.title.connect_changed(move |entry| {
                if let Some(inner) = weak.upgrade() {
                    Card(inner).refresh(settled(&entry.text()));
                }
            });
        }
        {
            let weak = self.downgrade();
            inner.title.connect_activate(move |entry| {
                let Some(inner) = weak.upgrade() else { return };
                let card = Card(inner);
                if card.state().changed() {
                    (card.0.hooks.on_return)();
                } else {
                    // The foot says Return has nothing to add yet.
                    entry.error_bell();
                }
            });
        }
        {
            let weak = self.downgrade();
            inner.details.connect_clicked(move |_| {
                if let Some(inner) = weak.upgrade() {
                    (inner.hooks.on_details)();
                }
            });
        }
        {
            let (forward, backward) = (self.downgrade(), self.downgrade());
            inner.lines.tab_out(
                move || forward.upgrade().is_some_and(|inner| inner.details.grab_focus()),
                move || {
                    backward.upgrade().is_some_and(|inner| {
                        let card = Card(inner);
                        match card.chips().last() {
                            Some(chip) => chip.grab_focus(),
                            None => {
                                card.focus_title();
                                true
                            }
                        }
                    })
                },
            );
        }
        self.when_editor();
        self.calendar_editor();
        self.place_editor();
        self.notes_editor();
        self.keys();
    }

    /// Reads the sentence again and shows what it says; `settled`: its last word is complete, so the placeholder may
    /// move at once.
    fn refresh(&self, settled: bool) {
        let inner = &self.0;
        let text = inner.title.text().to_string();
        let (chosen, dismissed) = {
            let state = inner.state.borrow();
            (chosen_of(&state.start.base), state.start.dismissed.clone())
        };
        let reading = (inner.hooks.read)(&text, Some(&chosen), &dismissed);
        {
            let mut state = inner.state.borrow_mut();
            let read_when = reading.reads_when.then(|| reading.when.clone());
            // A time or place set in a line stands until the sentence says another.
            if state.start.when_set.as_ref().is_some_and(|(_, over)| *over != read_when) {
                state.start.when_set = None;
            }
            if state.start.place_set.as_ref().is_some_and(|(_, over)| *over != reading.place) {
                state.start.place_set = None;
            }
            state.start.text = text;
            state.reading = reading;
            state.sync();
        }
        self.show(settled);
    }

    /// Shows what the card says now.
    fn show(&self, settled: bool) {
        let inner = &self.0;
        let state = inner.state.borrow();
        let reading = &state.reading;
        inner.title.set_attributes(&quick::marks(reading));
        self.show_chips(reading, &state.start.text);
        let notes: Vec<String> = reading.said(&clock).notes;
        let hint = state.start.text.trim().is_empty();
        inner.unread.set_label(if hint { HINT } else { "" });
        if !hint {
            inner.unread.set_label(&notes.join("\n"));
        }
        inner.unread.set_css_classes(if hint { &["caption", "dimmed"] } else { &["caption", "warning"] });
        inner.unread.set_visible(!inner.unread.label().is_empty());

        let when = state.when();
        if !inner.when.is_editing() {
            let today = jiff::Zoned::now().with_time_zone(inner.zone.clone()).date();
            let (mut day, mut times) = card::when_lines(&when, &inner.zone, today, clock);
            if let Some(repeat) = &reading.repeat {
                // In the words the event's card says a repeat in ("every week on Friday"); the chip has the form's name.
                let start = first_day(&when, &inner.zone);
                times = format!("{times} · {}", card::repeat_tail(Some(&repeat.custom(start).words(start))));
            }
            if let Some(away) = (inner.hooks.away)(&when) {
                day = format!("{day}, {away}");
            }
            inner.when.set_text(&day, &times);
        }
        let clash = (inner.hooks.overlaps)(&when);
        inner.clash.set_label(clash.as_deref().unwrap_or_default());
        if let Some(row) = inner.clash.ancestor(gtk::ListBoxRow::static_type()) {
            row.set_visible(clash.is_some());
        }
        inner.clash.set_visible(clash.is_some());

        let place = state.place();
        if !inner.place.is_editing() {
            inner.place.set_text(if place.is_empty() { "Add Place" } else { &place }, "");
            inner.place.set_hint(place.is_empty());
        }
        if !inner.notes.is_editing() {
            let notes = &state.start.notes;
            inner.notes.set_text(if notes.is_empty() { "Add Notes" } else { notes }, "");
            inner.notes.set_hint(notes.is_empty());
        }

        let names: Vec<String> = reading.invitees.iter().map(|person| if person.name.is_empty() { person.email.clone() } else { person.name.clone() }).collect();
        let meet = reading.meet || (inner.hooks.meet_automatically && cera_calendar::conference::adds_meet_link(None, &place, &state.start.notes, 0, names.len()));
        inner.foot.set_label(&sentence::return_words(state.changed(), &names, meet));
        let title = state.draft.shown_title().to_owned();
        drop(state);
        (inner.hooks.moved)(&when, &title, settled);
    }

    /// The chips for what was read, made again only where they changed (so one with the focus keeps it).
    fn show_chips(&self, reading: &Reading, text: &str) {
        let inner = &self.0;
        let chips = reading.chips(text, &clock);
        let words: Vec<String> = chips.iter().map(|chip| chip.words.clone()).collect();
        if *inner.chip_words.borrow() == words {
            return;
        }
        inner.chip_words.replace(words);
        while let Some(child) = inner.chips.first_child() {
            inner.chips.remove(&child);
        }
        for chip in chips {
            let content = gtk::Box::builder().spacing(4).build();
            content.append(&gtk::Label::builder().label(&chip.words).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(36).build());
            content.append(&gtk::Image::builder().icon_name("window-close-symbolic").pixel_size(12).css_classes(["dimmed"]).build());
            let button = gtk::Button::builder().child(&content).css_classes(["cera-reading"]).tooltip_text("Take back what was read: its words stay in the title").build();
            button.update_property(&[gtk::accessible::Property::Label(&format!("{}, remove", chip.words))]);
            let weak = self.downgrade();
            button.connect_clicked(move |_| {
                if let Some(inner) = weak.upgrade() {
                    Card(inner).dismiss(&chip.dismiss);
                }
            });
            inner.chips.append(&button);
        }
        inner.chips.set_visible(inner.chips.first_child().is_some());
    }

    /// Takes back a reading: its words stay in the title, what was read from them goes.
    pub fn dismiss(&self, dismiss: &[Dismissed]) {
        self.0.state.borrow_mut().start.dismissed.extend(dismiss.iter().cloned());
        self.refresh(true);
        self.focus_title();
    }

    /// Sets the time from the When line or the keys: it stands until the sentence says another.
    fn set_when(&self, when: Times) {
        {
            let mut state = self.0.state.borrow_mut();
            let read = state.reading.reads_when.then(|| state.reading.when.clone());
            state.start.when_set = Some((when, read));
            state.sync();
        }
        self.show(true);
    }

    fn when_editor(&self) {
        let weak = self.downgrade();
        self.0.when.edits_with(move |line| {
            let inner = weak.upgrade().expect("the card is open");
            let card = Card(inner);
            let editor = WhenEditor::new(&card.state().when(), &card.0.zone).compact();
            {
                let weak = card.downgrade();
                editor.on_changed(move |when| {
                    if let Some(inner) = weak.upgrade() {
                        Card(inner).set_when(when.clone());
                    }
                });
            }
            for entry in [&editor.start_time, &editor.end_time] {
                line.closes_on_return(entry);
            }
            let grid = super::popover::when_editor(&editor);
            let (weak, editor) = (card.downgrade(), editor.clone());
            Editor {
                widget: grid.upcast(),
                focus: editor.start_time.clone().upcast(),
                commit: Box::new(move || {
                    // A time typed and left with Escape is read as Return would read it.
                    for entry in [&editor.start_time, &editor.end_time] {
                        if WidgetExt::is_visible(entry) {
                            entry.emit_by_name::<()>("activate", &[]);
                        }
                    }
                    if let Some(inner) = weak.upgrade() {
                        let card = Card(inner);
                        glib::idle_add_local_once(move || card.show(true));
                    }
                }),
            }
        });
    }

    fn calendar_editor(&self) {
        if self.0.calendars.len() < 2 {
            return;
        }
        let weak = self.downgrade();
        self.0.calendar.edits_with(move |line| {
            let inner = weak.upgrade().expect("the card is open");
            let current = inner.state.borrow().start.calendar.clone();
            let choose = fields::calendar_picker(&inner.calendars, &current);
            let (weak, line) = (Rc::downgrade(&inner), line.clone());
            choose.connect_selected_notify(move |choose| {
                let Some(inner) = weak.upgrade() else { return };
                let Some((id, name, colour)) = inner.calendars.get(choose.selected() as usize).cloned() else { return };
                {
                    let mut state = inner.state.borrow_mut();
                    state.start.calendar = id;
                    state.sync();
                }
                line.set_text(&name, "");
                // The line's dot in the chosen calendar's colour.
                (inner.hooks.colour)(&colour);
                let card = Card(inner);
                card.show(true);
                let line = line.clone();
                glib::idle_add_local_once(move || line.close(true));
            });
            Editor { widget: choose.clone().upcast(), focus: choose.upcast(), commit: Box::new(|| {}) }
        });
    }

    fn place_editor(&self) {
        let weak = self.downgrade();
        self.0.place.edits_with(move |line| {
            let inner = weak.upgrade().expect("the card is open");
            let entry = gtk::Entry::builder().text(inner.state.borrow().place().as_str()).placeholder_text("Add Place").hexpand(true).build();
            entry.update_property(&[gtk::accessible::Property::Label("Place")]);
            line.closes_on_return(&entry);
            let (weak, typed) = (Rc::downgrade(&inner), entry.clone());
            Editor {
                widget: entry.clone().upcast(),
                focus: entry.upcast(),
                commit: Box::new(move || {
                    let Some(inner) = weak.upgrade() else { return };
                    let now = typed.text().trim().to_owned();
                    {
                        let mut state = inner.state.borrow_mut();
                        if now != state.place() {
                            let read = state.reading.place.clone();
                            state.start.place_set = Some((now, read));
                            state.sync();
                        }
                    }
                    let card = Card(inner);
                    glib::idle_add_local_once(move || card.show(true));
                }),
            }
        });
    }

    fn notes_editor(&self) {
        let weak = self.downgrade();
        self.0.notes.edits_with(move |_| {
            let inner = weak.upgrade().expect("the card is open");
            let (field, view) = fields::notes(inner.state.borrow().start.notes.as_str());
            let (weak, typed) = (Rc::downgrade(&inner), view.clone());
            Editor {
                widget: field.upcast(),
                focus: view.upcast(),
                commit: Box::new(move || {
                    let Some(inner) = weak.upgrade() else { return };
                    let buffer = typed.buffer();
                    let now = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).trim().to_owned();
                    {
                        let mut state = inner.state.borrow_mut();
                        state.start.notes = now;
                        state.sync();
                    }
                    let card = Card(inner);
                    glib::idle_add_local_once(move || card.show(true));
                }),
            }
        });
    }

    /// The keys move the times as they move an event: Alt+Shift and the arrows 15 minutes or a day anywhere in the
    /// card; in the title (where Up and Down mean nothing else) Up and Down half an hour, Shift+Up and Shift+Down
    /// shorter or longer by 15 minutes.
    fn keys(&self) {
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        let weak = self.downgrade();
        keys.connect_key_pressed(move |_, key, _, state| {
            let Some(inner) = weak.upgrade() else { return glib::Propagation::Proceed };
            let card = Card(inner);
            let zone = card.0.zone.clone();
            let now = card.state().when();
            let (alt, shift) = (state.contains(gdk::ModifierType::ALT_MASK), state.contains(gdk::ModifierType::SHIFT_MASK));
            let plain = !state.intersects(gdk::ModifierType::ALT_MASK | gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SUPER_MASK);
            let moved = if alt && shift && !state.contains(gdk::ModifierType::CONTROL_MASK) {
                match key {
                    gdk::Key::Up => editing::by_minutes(&now, -15, &zone),
                    gdk::Key::Down => editing::by_minutes(&now, 15, &zone),
                    gdk::Key::Left => editing::by_days(&now, -1, &zone),
                    gdk::Key::Right => editing::by_days(&now, 1, &zone),
                    _ => return glib::Propagation::Proceed,
                }
            } else if plain && in_title(&card.0.title) && matches!(key, gdk::Key::Up | gdk::Key::Down) {
                let down = key == gdk::Key::Down;
                if shift {
                    let laid = event_of(&now, &zone);
                    let end = if down { laid.end + editing::SNAP } else { (laid.end - editing::SNAP).max(laid.start + editing::SNAP) };
                    editing::ending_at(&now, end, &zone)
                } else {
                    editing::by_minutes(&now, if down { 30 } else { -30 }, &zone)
                }
            } else {
                return glib::Propagation::Proceed;
            };
            if let Ok(moved) = moved {
                card.set_when(moved);
            }
            glib::Propagation::Stop
        });
        self.0.content.add_controller(keys);
    }
}

/// What holds the card: a popover beside the placeholder, or under 600sp a bottom sheet (as the event's card is).
#[derive(Clone)]
enum Holder {
    Popover(glib::WeakRef<gtk::Popover>),
    Sheet(glib::WeakRef<adw::Dialog>),
}

impl Holder {
    /// Closes the card.
    fn close(&self) {
        match self {
            Holder::Popover(popover) => {
                if let Some(popover) = popover.upgrade() {
                    popover.popdown();
                }
            }
            Holder::Sheet(sheet) => {
                if let Some(sheet) = sheet.upgrade() {
                    sheet.close();
                }
            }
        }
    }
}

/// Points the card at the placeholder's place, `start` to `end` of `area`. The card is the grid host's, not the
/// placeholder's: a popover whose parent is in the ghost layer (which takes no input) closed as it grew on the VM. A
/// bottom sheet points at nothing.
fn point(window: &CalendarWindow, holder: Option<&Holder>, area: AreaKind, start: i64, end: i64) {
    let Some(Holder::Popover(popover)) = holder else { return };
    let Some(popover) = popover.upgrade() else { return };
    let host: gtk::Widget = window.host().clone().upcast();
    if let Some(rect) = window.shown_view().as_ref().and_then(|view| view.rect(&host, area, start, end)) {
        #[allow(clippy::cast_possible_truncation, reason = "pixels")]
        popover.set_pointing_to(Some(&gdk::Rectangle::new(rect.x() as i32, rect.y() as i32, rect.width() as i32, rect.height() as i32)));
    }
}

/// Whether the keyboard focus is in `title` (an entry's focus is held by the text inside it).
fn in_title(title: &gtk::Entry) -> bool {
    let focus = title.root().and_then(|root| root.focus());
    focus.is_some_and(|focus| focus == *title.upcast_ref::<gtk::Widget>() || focus.is_ancestor(title))
}

/// The placeholder in the grid: the ghost of the event the card makes, following its time.
struct Ghost {
    window: CalendarWindow,
    label: gtk::Label,
    colour: RefCell<String>,
    /// Where it is drawn: its area and minutes.
    at: Cell<Option<(AreaKind, i64, i64)>>,
    /// Counts the times asked for, so a pause's move is only the latest's.
    asked: Cell<u64>,
    animation: RefCell<Option<adw::TimedAnimation>>,
    /// The card, which points at it.
    popover: RefCell<Option<Holder>>,
}

impl Ghost {
    fn new(window: &CalendarWindow, colour: String) -> Rc<Self> {
        Rc::new(Ghost {
            window: window.clone(),
            label: drag::ghost_label(window),
            colour: RefCell::new(colour),
            at: Cell::new(None),
            asked: Cell::new(0),
            animation: RefCell::default(),
            popover: RefCell::default(),
        })
    }

    /// Follows `when`: at once where `settled`, else once typing rests.
    fn follow(self: &Rc<Self>, when: &Times, title: &str, settled: bool) {
        let asked = self.asked.get() + 1;
        self.asked.set(asked);
        if settled {
            self.go(when, title);
            return;
        }
        let (ghost, when, title) = (Rc::downgrade(self), when.clone(), title.to_owned());
        glib::timeout_add_local_once(SETTLE, move || {
            if let Some(ghost) = ghost.upgrade()
                && ghost.asked.get() == asked
            {
                ghost.go(&when, &title);
            }
        });
    }

    /// Whether `start` to `end` of `area` is in sight in the grid, not scrolled out of the hours.
    fn in_sight(&self, area: AreaKind, start: i64, end: i64) -> bool {
        let host: gtk::Widget = self.window.host().clone().upcast();
        let rect = self.window.shown_view().as_ref().and_then(|view| view.rect(&host, area, start, end));
        rect.is_some_and(|rect| rect.y() >= 0.0 && rect.y() + rect.height() <= host.height() as f32)
    }

    /// Moves to `when`: animated where both times are in sight in the hours, else at once, the hours scrolled to bring
    /// it into sight (so the card beside it never points off the grid); a time outside the period shown leaves it
    /// where it was, faint.
    fn go(self: &Rc<Self>, when: &Times, title: &str) {
        let zone = self.window.zone_of();
        if !self.window.period().contains(first_day(when, &zone)) && self.at.get().is_some() {
            self.label.set_opacity(0.45);
            return;
        }
        self.label.set_opacity(1.0);
        let (area, start, end) = drag::area_of(&self.window, when);
        // The drag's ghost's words and look: the title over the times and the length.
        let (title, words) = (title.to_owned(), drag::ghost_rest(when, &zone, false));
        let colour = self.colour.borrow().clone();
        let seen = self.in_sight(area, start, end);
        if !seen
            && area == AreaKind::Time
            && let Some(view) = self.window.shown_view().as_ref()
        {
            view.reveal(start, end);
        }
        let from = self.at.replace(Some((area, start, end)));
        if let Some(animation) = self.animation.borrow_mut().take() {
            animation.skip();
        }
        if from.is_some() && from != self.at.get() {
            self.window.announce(&format!("New event: {}", sentence::when_words(when, &clock)));
        }
        match from {
            Some((was, from_start, from_end)) if seen && was == area && area == AreaKind::Time && (from_start, from_end) != (start, end) => {
                let (window, label, step_title, step_words, step_colour) = (self.window.clone(), self.label.clone(), title, words, colour);
                let popover = self.popover.borrow().clone();
                #[allow(clippy::cast_possible_truncation, reason = "minutes of a week")]
                let target = adw::CallbackAnimationTarget::new(move |done| {
                    let lerp = |a: i64, b: i64| a + ((b - a) as f64 * done).round() as i64;
                    let (at_start, at_end) = (lerp(from_start, start), lerp(from_end, end));
                    drag::dress_ghost(&window, &label, area, at_start, at_end, &step_title, &step_words, &step_colour);
                    point(&window, popover.as_ref(), area, at_start, at_end);
                });
                let animation = adw::TimedAnimation::new(&self.label, 0.0, 1.0, MOVE_MS, target);
                animation.play();
                self.animation.replace(Some(animation));
            }
            _ => {
                drag::dress_ghost(&self.window, &self.label, area, start, end, &title, &words, &colour);
                point(&self.window, self.popover.borrow().as_ref(), area, start, end);
                if !seen {
                    // Placed again once the hours have scrolled to it.
                    let (ghost, asked) = (Rc::downgrade(self), self.asked.get());
                    glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
                        if let Some(ghost) = ghost.upgrade()
                            && ghost.asked.get() == asked
                        {
                            drag::dress_ghost(&ghost.window, &ghost.label, area, start, end, &title, &words, &colour);
                            point(&ghost.window, ghost.popover.borrow().as_ref(), area, start, end);
                        }
                    });
                }
            }
        }
    }

    /// The placeholder leaves the grid.
    fn remove(&self) {
        if let Some(animation) = self.animation.borrow_mut().take() {
            animation.skip();
        }
        self.asked.set(self.asked.get() + 1);
        if self.label.parent().is_some() {
            self.window.ghost_layer().remove(&self.label);
        }
    }
}

thread_local! {
    /// The card shown, if any: one at a time.
    static OPEN: RefCell<Option<Holder>> = const { RefCell::new(None) };
}

/// Shows `draft`, a new event in `user_id`'s account, in the grid with its card open on the title, `text` typed in it.
pub fn open(window: &CalendarWindow, user_id: String, draft: Draft, text: &str) {
    let start = Start::new(&draft, text);
    open_card(window, user_id, draft, start);
}

/// What the person's own events over the period shown overlap `when` with, in words: from the store, no request.
fn overlaps(window: &CalendarWindow, when: &Times) -> Option<String> {
    let zone = window.zone_of();
    if !window.period().contains(first_day(when, &zone)) {
        return None;
    }
    let held: Vec<sentence::Held> = window
        .items_snapshot()
        .into_iter()
        .filter(|item| !item.occurrence.cancelled && !item.occurrence.invited.as_ref().is_some_and(|invited| invited.answer == Some(cera_core::invitations::Answer::No)))
        .map(|item| sentence::Held {
            account: item.user_id.clone(),
            title: title_of(&item),
            when: item.occurrence.occurrence.when.clone(),
            with_people: item.occurrence.invited.is_some() || !item.occurrence.attendees.is_empty(),
        })
        .collect();
    // An event the person keeps in two of their accounts is one event.
    let own = sentence::without_own_copies(held);
    let others: Vec<(&str, &Times)> = own.iter().map(|event| (event.title.as_str(), &event.when)).collect();
    sentence::overlaps(when, &others, &zone, &clock)
}

/// What the When line adds where `when` is outside the period shown.
fn away(window: &CalendarWindow, when: &Times) -> Option<&'static str> {
    let period = window.period();
    if period.contains(first_day(when, &window.zone_of())) {
        return None;
    }
    Some(match period.view {
        View::Day => "not on the day shown",
        View::Month => "not in this month",
        View::Year => "not in this year",
        View::Week | View::Agenda => "not in this week",
    })
}

/// Shows the card over `first` (the time and calendar it opened on) saying `start`.
fn open_card(window: &CalendarWindow, user_id: String, first: Draft, start: Start) {
    // One at a time: another is settled first, as its card closing does.
    if let Some(holder) = OPEN.with(|open| open.borrow_mut().take()) {
        holder.close();
    }
    let calendars = writable(window, &user_id);
    let colour_of = |id: &str| calendars.iter().find(|(this, _, _)| this == id).map_or_else(|| "#273EB2".to_owned(), |(_, _, colour)| colour.clone());
    let ghost = Ghost::new(window, colour_of(&start.calendar));
    let popover_of = Rc::new(RefCell::new(None::<Holder>));
    let (returned, handed, escaped) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
    let close = {
        let popover_of = Rc::clone(&popover_of);
        Rc::new(move || {
            if let Some(holder) = popover_of.borrow().as_ref() {
                holder.close();
            }
        })
    };
    let card_of: Rc<RefCell<Option<Card>>> = Rc::default();
    let hooks = Hooks {
        read: {
            let (window, user_id) = (window.clone(), user_id.clone());
            Rc::new(move |text, chosen, dismissed| quick::read_for(&window, &user_id, text, chosen, dismissed))
        },
        moved: {
            let ghost = Rc::clone(&ghost);
            Rc::new(move |when, title, settled| ghost.follow(when, title, settled))
        },
        colour: {
            let ghost = Rc::clone(&ghost);
            Rc::new(move |colour| {
                ghost.colour.replace(colour.to_owned());
                ghost.at.set(None);
            })
        },
        overlaps: {
            let window = window.clone();
            Rc::new(move |when| overlaps(&window, when))
        },
        away: {
            let window = window.clone();
            Rc::new(move |when| away(&window, when))
        },
        meet_automatically: window.calendar_settings_of(&user_id).is_some_and(|settings| settings.meet_links_automatically),
        on_return: {
            let (returned, close) = (Rc::clone(&returned), Rc::clone(&close));
            Rc::new(move || {
                returned.set(true);
                close();
            })
        },
        on_details: {
            let (window, user_id, handed, close, card_of, first) = (window.clone(), user_id.clone(), Rc::clone(&handed), Rc::clone(&close), Rc::clone(&card_of), first.clone());
            Rc::new(move || {
                let Some(card) = card_of.borrow().clone() else { return };
                card.close_editors();
                handed.set(true);
                close();
                let (fields, people, start) = {
                    let state = card.state();
                    (state.form_fields(), state.reading.invitees.clone(), state.start.clone())
                };
                let calendar = window.accounts().into_iter().filter(|calendars| calendars.account.user_id == user_id).flat_map(|calendars| calendars.calendars).find(|calendar| calendar.id == start.calendar);
                if let Some(calendar) = calendar {
                    // Cancel in the form brings the card back as it was, its sentence and what was taken back.
                    let back = {
                        let (window, user_id, first) = (window.clone(), user_id.clone(), first.clone());
                        Rc::new(move || open_card(&window, user_id.clone(), first.clone(), start.clone())) as Rc<dyn Fn()>
                    };
                    form::show_new_or(&window, &user_id, &calendar, fields, &people, Some(back));
                }
            })
        },
    };
    let card = Card::new(&window.zone_of(), first.clone(), start, calendars.clone(), hooks);
    card_of.replace(Some(card.clone()));
    {
        let weak = card.downgrade();
        quick::on_contacts(Some(Rc::new(move || {
            if let Some(inner) = weak.upgrade() {
                Card(inner).refresh(true);
            }
        })));
    }
    quick::load_contacts(window);

    // Under 600sp the card is a bottom sheet, as the event's card is: a popover there would open outside the window.
    let sheet = super::popover::narrow(window).then(|| adw::Dialog::builder().child(&super::popover::sheet_content(card.widget())).title("New Event").presentation_mode(adw::DialogPresentationMode::BottomSheet).build());
    let popover = sheet.is_none().then(|| {
        let popover = gtk::Popover::builder().child(card.widget()).position(gtk::PositionType::Right).css_classes(["cera-card"]).build();
        popover.set_parent(window.host());
        popover
    });
    let holder = match (&sheet, &popover) {
        (Some(sheet), _) => Holder::Sheet(sheet.downgrade()),
        (None, Some(popover)) => Holder::Popover(popover.downgrade()),
        (None, None) => unreachable!("a sheet or a popover"),
    };
    let holder_widget: gtk::Widget = match (&sheet, &popover) {
        (Some(sheet), _) => sheet.clone().upcast(),
        (None, Some(popover)) => popover.clone().upcast(),
        (None, None) => unreachable!("a sheet or a popover"),
    };
    ghost.popover.replace(Some(holder.clone()));
    if let Some((area, start, end)) = ghost.at.get() {
        point(window, Some(&holder), area, start, end);
    }
    popover_of.replace(Some(holder.clone()));
    OPEN.with(|open| open.replace(Some(holder)));
    // Escape with no field open closes the card: nothing is added, and nothing is said.
    let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    {
        let (escaped, card) = (Rc::clone(&escaped), card.downgrade());
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape && card.upgrade().is_some_and(|inner| !Card(inner).editing()) {
                escaped.set(true);
            }
            glib::Propagation::Proceed
        });
    }
    holder_widget.add_controller(keys);
    window.set_editing(true);
    {
        let close = Rc::clone(&close);
        window.editing_for(&user_id, move || close());
    }
    {
        let (window, card) = (window.clone(), card.clone());
        let closed = move |popover: Option<gtk::Popover>| {
            card.close_editors();
            quick::on_contacts(None);
            window.set_editing(false);
            ghost.remove();
            card_of.replace(None);
            if let Some(popover) = popover {
                glib::idle_add_local_once(move || popover.unparent());
            }
            if handed.get() {
                return;
            }
            let (fields, start, draft, extras, meet, title) = {
                let state = card.state();
                (state.fields(), state.start.clone(), state.draft.clone(), state.extras(), state.reading.meet, state.draft.shown_title().to_owned())
            };
            match fields {
                Some(fields) if returned.get() => {
                    // Made: the placeholder stays in the grid as the ghost of a change on its way, until the store has it.
                    let when: Times = fields.when.clone().into();
                    drag::show_made(&window, &when, &title, &colour_of_fields(&calendars, &start.calendar));
                    if extras {
                        let again = {
                            let (window, user_id, first, start) = (window.clone(), user_id.clone(), first.clone(), start.clone());
                            move || open_card(&window, user_id, first, start)
                        };
                        let meet = if meet { edit::Meet::Add } else { edit::Meet::IfAsked };
                        edit::make_event(&window, user_id.clone(), start.calendar.clone(), fields, again, meet);
                    } else {
                        edit::make_draft(&window, user_id.clone(), draft);
                    }
                }
                Some(_) if !escaped.get() && !start.text.trim().is_empty() => {
                    // A click elsewhere: nothing added, and a way back to what was typed.
                    let toast = adw::Toast::builder().title(format!("“{title}” was not added")).button_label("Reopen").build();
                    let (again, user_id, first) = (window.clone(), user_id.clone(), first.clone());
                    toast.connect_button_clicked(move |_| open_card(&again, user_id.clone(), first.clone(), start.clone()));
                    window.add_toast(toast);
                }
                _ => {}
            }
        };
        match (&sheet, &popover) {
            (Some(sheet), _) => {
                sheet.connect_closed(move |_| closed(None));
            }
            (None, Some(popover)) => {
                popover.connect_closed(move |popover| closed(Some(popover.clone())));
            }
            (None, None) => {}
        }
    }
    match (&sheet, &popover) {
        (Some(sheet), _) => sheet.present(Some(window.window())),
        (None, Some(popover)) => popover.popup(),
        (None, None) => {}
    }
    card.focus_title();
}

fn colour_of_fields(calendars: &[Choice], id: &str) -> String {
    calendars.iter().find(|(this, _, _)| this == id).map_or_else(|| "#273EB2".to_owned(), |(_, _, colour)| colour.clone())
}

/// The calendars of `user_id`'s account that can be written and show: their ID, name and colour.
fn writable(window: &CalendarWindow, user_id: &str) -> Vec<Choice> {
    window
        .accounts()
        .into_iter()
        .filter(|calendars| calendars.account.user_id == user_id)
        .flat_map(|calendars| calendars.calendars.into_iter().filter(|calendar| calendar.writable && window.is_shown(user_id, calendar)).map(|calendar| (calendar.id, calendar.name, calendar.color)))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use adw::prelude::*;
    use cera_calendar::quick::{self, Contact, Directory, Dismissed, Reading, Settings};
    use cera_calendar::recurrence::When as Times;
    use cera_core::calendar::{Draft, When};

    use super::{CalendarWindow, Card, Hooks, Start};

    fn zone() -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::get("Europe/Copenhagen").expect("a zone")
    }

    /// Monday 1 February 2027, 10:00 to 11:00: the drag's time.
    fn hour() -> Times {
        let start = jiff::civil::date(2027, 2, 1).at(10, 0, 0, 0).to_zoned(zone()).expect("a time");
        let end = start.checked_add(jiff::Span::new().hours(1)).expect("later");
        Times::Timed { start, end }
    }

    /// What the card told the window.
    #[derive(Default)]
    struct Told {
        moved: RefCell<Vec<(Times, bool)>>,
        returned: Cell<u32>,
        details: Cell<u32>,
    }

    fn card(told: &Rc<Told>, text: &str) -> Card {
        let read = |text: &str, chosen: Option<&quick::Chosen>, dismissed: &[Dismissed]| -> Reading {
            let now = jiff::civil::date(2027, 1, 30).at(9, 0, 0, 0).to_zoned(zone()).expect("now");
            let directory = Directory::new(vec![Contact { name: "Jane Doe".into(), email: "jane@example.com".into() }]);
            quick::read(text, &Settings { now: &now, week_start: jiff::civil::Weekday::Monday, twelve_hour: false, day_first: true, chosen, directory: &directory, dismissed })
        };
        let hooks = Hooks {
            read: Rc::new(read),
            moved: {
                let told = Rc::clone(told);
                Rc::new(move |when, _, settled| told.moved.borrow_mut().push((when.clone(), settled)))
            },
            colour: Rc::new(|_| {}),
            overlaps: Rc::new(|when| matches!(when, Times::Timed { .. }).then(|| "Overlaps “Standup” 09:30 to 10:15".to_owned())),
            away: Rc::new(|when| match when {
                Times::Timed { start, .. } if start.date().month() != 2 => Some("not in this week"),
                _ => None,
            }),
            meet_automatically: false,
            on_return: {
                let told = Rc::clone(told);
                Rc::new(move || told.returned.set(told.returned.get() + 1))
            },
            on_details: {
                let told = Rc::clone(told);
                Rc::new(move || told.details.set(told.details.get() + 1))
            },
        };
        let calendars = vec![("a".to_owned(), "Work".to_owned(), "#273EB2".to_owned()), ("b".to_owned(), "Home".to_owned(), "#0A77A6".to_owned())];
        let draft = Draft::new("a", When::from(hour()));
        Card::new(&zone(), draft.clone(), Start::new(&draft, text), calendars, hooks)
    }

    fn chips(card: &Card) -> Vec<String> {
        card.chips()
            .iter()
            .filter_map(|chip| chip.child().and_then(|content| content.first_child()).and_downcast::<gtk::Label>())
            .map(|label| label.label().to_string())
            .collect()
    }

    /// The sentence typed is read as it is typed: each reading a chip, the When line and the foot saying what Return
    /// will do; Return in the title is the card's, typing is not.
    #[test]
    fn the_title_reads_a_sentence_and_the_foot_says_what_return_does() {
        crate::gtk_test::run("the_title_reads_a_sentence_and_the_foot_says_what_return_does", || {
            let told = Rc::new(Told::default());
            let card = card(&told, "");
            assert!(chips(&card).is_empty());
            assert_eq!(card.said().2, "Return: nothing to add yet");
            card.title().emit_activate();
            assert_eq!(told.returned.get(), 0, "nothing to add: Return does nothing");

            card.title().set_text("Design review with Jane at 14 on Meet");
            assert_eq!(chips(&card), ["Invites Jane Doe", "Mon 1 Feb, 14:00 to 15:00", "Proton Meet link"]);
            let (when, clash, foot) = card.said();
            assert_eq!(when, "Monday 1 February 2027", "the drag's day, the time read");
            assert_eq!(clash, "Overlaps “Standup” 09:30 to 10:15");
            assert_eq!(foot, "Return: asks to send Jane Doe the invitation, then adds it with a Proton Meet link");
            let fields = card.state().fields().expect("something to add");
            assert_eq!(fields.title, "Design review with Jane");
            assert_eq!(fields.attendees.len(), 1);
            assert_eq!(told.returned.get(), 0, "typing is not Return");
            card.title().emit_activate();
            assert_eq!(told.returned.get(), 1);
            card.details().emit_clicked();
            assert_eq!(told.details.get(), 1, "Details… hands it to the form");
        });
    }

    /// The placeholder follows a time once its word is settled, not letter by letter.
    #[test]
    fn the_placeholder_follows_a_settled_time() {
        crate::gtk_test::run("the_placeholder_follows_a_settled_time", || {
            let told = Rc::new(Told::default());
            let card = card(&told, "");
            card.title().set_text("Lunch at 1");
            let (_, settled) = told.moved.borrow().last().cloned().expect("told");
            assert!(!settled, "“at 1” may become “at 13”");
            card.title().set_text("Lunch at 13 ");
            let (when, settled) = told.moved.borrow().last().cloned().expect("told");
            assert!(settled, "a space settles it");
            let Times::Timed { start, .. } = when else { panic!("timed") };
            assert_eq!(start.datetime(), jiff::civil::date(2027, 2, 1).at(13, 0, 0, 0));
            // A day outside the week shown: the When line says so.
            card.title().set_text("Lunch 15 March at 13 ");
            assert_eq!(card.said().0, "Monday 15 March 2027, not in this week");
        });
    }

    /// Removing a chip keeps its words in the title and drops what was read from them.
    #[test]
    fn a_chip_removed_keeps_its_words_and_drops_the_reading() {
        crate::gtk_test::run("a_chip_removed_keeps_its_words_and_drops_the_reading", || {
            let told = Rc::new(Told::default());
            let card = card(&told, "Call with Jane at Café Noir");
            assert_eq!(chips(&card), ["Invites Jane Doe", "At Café Noir"]);
            card.chips()[0].emit_clicked();
            assert_eq!(chips(&card), ["At Café Noir"]);
            assert_eq!(card.title().text(), "Call with Jane at Café Noir", "the words stay");
            assert!(card.state().reading.invitees.is_empty(), "no one invited");
            assert_eq!(card.said().2, "Return: adds it");
            card.chips()[0].emit_clicked();
            assert!(chips(&card).is_empty());
            assert_eq!(card.state().fields().expect("a title").location, "", "no place");
            assert_eq!(card.state().fields().expect("a title").title, "Call with Jane at Café Noir");
        });
    }

    /// Nothing typed or changed adds nothing; the drag's time stands where the sentence says none; a time set in the
    /// When line stands until the sentence says another.
    #[test]
    fn a_time_set_in_its_line_stands_until_the_sentence_says_another() {
        crate::gtk_test::run("a_time_set_in_its_line_stands_until_the_sentence_says_another", || {
            let told = Rc::new(Told::default());
            let card = card(&told, "");
            assert!(card.state().fields().is_none(), "no change, no event");
            card.title().set_text("Lunch");
            assert_eq!(card.state().when(), hour(), "the drag's time stands");
            let later = cera_calendar::editing::by_minutes(&hour(), 60, &zone()).expect("later");
            card.set_when(later.clone());
            card.title().set_text("Lunch with Jane");
            assert_eq!(card.state().when(), later, "kept while the sentence says no time");
            card.title().set_text("Lunch with Jane at 15");
            let Times::Timed { start, .. } = card.state().when() else { panic!("timed") };
            assert_eq!(start.time(), jiff::civil::time(15, 0, 0, 0), "the sentence says another");
        });
    }

    /// Under 600sp the new event's card is a bottom sheet in the window, not a popover pointing off it (A's defect 2,
    /// B's D12); wider, it is the popover beside the placeholder.
    #[test]
    fn the_new_events_card_is_a_sheet_under_600sp() {
        crate::gtk_test::run("the_new_events_card_is_a_sheet_under_600sp", || {
            let _animations = crate::gtk_test::Animations::set(false);
            for (width, sheet) in [(420, true), (1000, false)] {
                let app = adw::Application::builder().application_id(format!("dk.hviid.cera.test.calendar.newcard.sheet{width}")).build();
                let _ = app.register(gtk::gio::Cancellable::NONE);
                let window = CalendarWindow::new(&app);
                window.window().set_default_size(width, 700);
                window.present();
                let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
                while std::time::Instant::now() < until {
                    gtk::glib::MainContext::default().iteration(false);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                super::open(&window, "u".to_owned(), Draft::new("a", When::from(hour())), "");
                let holder = super::OPEN.with(|open| open.borrow().clone()).expect("a card is open");
                assert_eq!(matches!(holder, super::Holder::Sheet(_)), sheet, "at {width} px");
                holder.close();
                window.window().close();
            }
        });
    }
}

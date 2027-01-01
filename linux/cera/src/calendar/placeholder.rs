//! The new event's card (DESIGN.md, "The new event's card"; the review's Decision 3, 2026-12-30; the events plan's
//! EV2a, "work is first class in the new card"): one card to create, whichever way an event is begun. A drag across
//! empty time, a double click, Return on a chosen time, the header's "+" and Ctrl+N all make a **placeholder**: a
//! [`Draft`] of the core, on this computer only, shown in the grid with the ghost's look (opaque, over what it covers),
//! and this card beside it, built from the event line (`line`) as the event's own card is.
//!
//! Its field reads a sentence (`cera_calendar::quick`, English and Danish): "Lunch with Jane tomorrow 12 at Café Noir
//! every Friday remind me 10 min before on Meet". What was read is marked in the field as it is typed (the people
//! bold, the rest underlined); under it, **the title it will save**, in the heading's size; then **the event's own
//! lines**, always in one order (`cera_calendar::new_card::lines`): When (with what it overlaps under it), Repeat where
//! one was read, the **people**, a row each with its menu (Make Optional, Remove) and **Add People** (a field completed
//! from the account's contacts, as the composer's recipients are), Reminders where read, the calendar, **Proton Meet**
//! (Add Proton Meet Link, or the link to be made, with ×), the place and the notes. A line filled from the sentence says
//! "from your words ×" at its end: × takes the reading back, its words staying in the title. A time read moves the
//! placeholder once its word is settled (a space, a comma, a short pause), animated; a day outside the period shown does
//! not move the grid while typing: the When line says "not in this week".
//!
//! **The default button names what Return does** ("Add", "Add and Invite John", "Add and Invite 3 People";
//! `new_card::add_words`), so the screen says it and no question follows: Return in the field, or the button, makes it
//! at Proton once something is changed or read (nothing changed: the button is off, Return does nothing). **Escape** or
//! a click elsewhere adds nothing: a click elsewhere with something typed says so in a toast with Reopen. **More…**
//! moves the card, as it is, into the event's pane beside the grid (`pane::put_new`), its Meet line and all; once
//! made, the event shows there, for what the card leaves out (the time zone, a repeat of its own, the reminders). A
//! card filled from a message (New Event from Message, New Event With…) opens with its readings taken back, so the
//! subject's words stay the title. Typing asks Proton nothing (the account's contacts are read from the store),
//! `tests/core/guard.rs`.
//!
//! The placeholder can be dragged and resized in the grid while the card is open (`drag`, [`grab_at`]): the card asks
//! for no pointer grab, so a press on the placeholder reaches the grid, and closes itself at a press anywhere else in
//! the window or at Escape.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use adw::prelude::*;
use cera_calendar::card;
use cera_calendar::editing;
use cera_calendar::new_card::{self, Added, Meet, Person, PersonAct};
use cera_calendar::quick::{self as sentence, Chosen, Contact, Dismissed, PartKind, Reading};
use cera_calendar::recurrence::When as Times;
use cera_calendar::view::{View, event_of};
use cera_core::calendar::{Draft, EventFields, UNNAMED, add_reading, set_people};
use gtk::{gdk, gio, glib};
use jiff::tz::TimeZone;

use super::fields::{self, Choice};
use super::when::WhenEditor;
use super::line::{Does, Editor, Icon, Line, Lines, WIDTH};
use super::views::{AreaKind, clock, first_day, title_of};
use super::{CalendarWindow, drag, edit, quick};

/// How long typing rests before the placeholder follows a time not yet settled by a space or a comma.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(450);
/// How long the placeholder takes to move to a new time.
const MOVE_MS: u32 = 150;

/// What the card says, besides the sentence's reading: what it opened with and what the person changed in its lines.
#[derive(Clone, Debug)]
pub struct Start {
    /// The sentence typed.
    pub text: String,
    /// The readings taken back.
    pub dismissed: Vec<Dismissed>,
    /// The drag's or the grid's time.
    pub base: Times,
    /// A time set in the When line (or by dragging the placeholder), and the time the sentence read when it was set:
    /// it stands until the sentence says another.
    pub when_set: Option<(Times, Option<Times>)>,
    /// A place typed in its line, and the place the sentence read then: likewise.
    pub place_set: Option<(String, Option<String>)>,
    pub notes: String,
    pub calendar: String,
    /// The people added in the card, those made optional, and the Meet line's choice.
    pub added: Added,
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
            added: Added::default(),
        }
    }
}

/// What the card says now: its start, the sentence's reading, and the draft it makes.
pub struct State {
    pub start: Start,
    pub reading: Reading,
    /// The core's draft, its first state the time and calendar the card opened on: what changed is what it says.
    pub draft: Draft,
    /// Proton's Add Proton Meet Links Automatically is on for the account.
    automatic: bool,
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

    /// Everyone it invites: the sentence's, then the card's.
    pub fn people(&self) -> Vec<Person> {
        self.start.added.people(&self.reading)
    }

    /// What its Meet line says.
    pub fn meet(&self) -> Meet {
        new_card::meet(&self.reading, &self.start.added, self.automatic, self.people().len(), &self.place(), &self.start.notes)
    }

    /// How making it gives it a Proton Meet link: as asked, as Proton's setting says, or none where the line left it out.
    pub fn meet_making(&self) -> edit::Meet {
        match self.meet() {
            Meet::Asked { .. } => edit::Meet::Add,
            Meet::None if self.start.added.meet == Some(false) => edit::Meet::No,
            Meet::Automatic | Meet::None => edit::Meet::IfAsked,
        }
    }

    /// What it has beyond a title, a time and a place: people, a repeat, reminders, a Meet link asked for.
    fn extras(&self) -> bool {
        !self.people().is_empty() || self.reading.repeat.is_some() || !self.reading.reminders.is_empty() || matches!(self.meet(), Meet::Asked { .. })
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

    /// The fields as the card says them, changed or not.
    fn form_fields(&self) -> EventFields {
        let mut fields = self.draft.form_fields();
        if self.changed() {
            fields.title = self.draft.shown_title().to_owned();
        }
        add_reading(&mut fields, &self.reading);
        set_people(&mut fields, &self.people());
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
/// The people invited, by address, and what to tell as what is said of their busy times changes (their rows).
pub type InvitedFn = dyn Fn(&[String], &Rc<dyn Fn()>);
/// What is said of one person's busy times (`busy::said`), by address.
pub type BusySaidFn = dyn Fn(&str) -> super::busy::Said;
/// The account's contacts and groups, for Add People.
pub type PeopleFn = dyn Fn() -> Rc<Vec<cera_core::recipients::Suggestion>>;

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
    /// The account's contacts and groups, as the composer completes them.
    pub people: Rc<PeopleFn>,
    /// The people invited, once the sentence's last word is settled or one is added or removed in the card: their busy
    /// times are shown where the plan has them (`busy`).
    pub invited: Rc<InvitedFn>,
    /// What is said of a person's busy times, for their row's dot and words, and Hide Busy Times or Show Busy Times for
    /// one person (their row's menu).
    pub busy: Rc<BusySaidFn>,
    pub busy_toggle: Rc<dyn Fn(&str)>,
    /// The account the event goes to, whose contacts' cards name people first.
    pub account: String,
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
    /// The title it will save.
    heading: gtk::Label,
    /// The hint while nothing is typed, else what could not be read.
    unread: gtk::Label,
    lines: Lines,
    when: Line,
    clash: gtk::Label,
    repeat: Line,
    /// Each person invited, and their row, before Add People.
    people: RefCell<Vec<(Person, Line)>>,
    /// Each row's busy dot, its words under the name and the section of its menu for Hide or Show Busy Times, said again as
    /// their busy times are read (`said_busy`); and what the window tells as they change.
    busy_rows: RefCell<Vec<super::people::RowDot>>,
    told: RefCell<Option<Rc<dyn Fn()>>>,
    add_people: Line,
    reminders: Line,
    calendar: Line,
    meet: Line,
    /// Leaves out the link the line or Proton's setting would make.
    meet_off: gtk::Button,
    place: Line,
    notes: Line,
    /// Each line filled from the sentence, its "from your words ×".
    backs: Vec<(PartKind, gtk::Button)>,
    /// What each "from your words ×" takes back now.
    taken: RefCell<Vec<(PartKind, Vec<Dismissed>)>>,
    more: gtk::Button,
    add: gtk::Button,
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
    new_card::last_word_settled(text)
}

/// A line's "from your words ×": the reading's words were read, and pressing it takes the reading back.
fn back_button() -> gtk::Button {
    let content = gtk::Box::builder().spacing(4).build();
    content.append(&gtk::Label::new(Some(new_card::FROM_WORDS)));
    content.append(&gtk::Image::builder().icon_name("window-close-symbolic").pixel_size(12).build());
    let button = gtk::Button::builder().child(&content).valign(gtk::Align::Center).css_classes(["flat", "cera-from-words"]).tooltip_text(new_card::TAKE_BACK).build();
    button.update_property(&[gtk::accessible::Property::Label("From your words: take it back")]);
    button
}

impl Card {
    /// A card for `first` (the time and calendar it opened on) saying `start`, of the account's `calendars` that can be
    /// written.
    pub fn new(zone: &TimeZone, first: Draft, start: Start, calendars: Vec<Choice>, hooks: Hooks) -> Self {
        let title = gtk::Entry::builder().text(start.text.as_str()).placeholder_text(UNNAMED).hexpand(true).css_classes(["cera-new-title"]).margin_start(8).margin_end(8).margin_top(8).build();
        title.update_property(&[gtk::accessible::Property::Label("New Event: what, when, where and with whom"), gtk::accessible::Property::Description(new_card::HINT)]);
        let heading = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(1).margin_start(8).margin_end(8).margin_top(10).css_classes(["title-2"]).tooltip_text(new_card::TITLE_SAID).build();
        let unread = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(1).margin_start(8).margin_end(8).margin_top(6).css_classes(["caption"]).build();

        let lines = Lines::new("New Event");
        let line = |icon, primary, does| Line::new(icon, primary, None, does);
        let when = line(Icon::Named("preferences-system-time-symbolic", "When"), "", Does::Edits);
        lines.append(&when);
        let clash = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(1).css_classes(["warning", "cera-clash"]).build();
        lines.append_widget(&clash);
        let repeat = line(Icon::Named("media-playlist-repeat-symbolic", "Repeat"), "", Does::Reads);
        lines.append(&repeat);
        let add_people = line(Icon::Named("system-users-symbolic", "People"), new_card::ADD_PEOPLE, Does::Edits);
        add_people.set_hint(true);
        lines.append(&add_people);
        let reminders = line(Icon::Named("alarm-symbolic", "Reminders"), "", Does::Reads);
        lines.append(&reminders);
        let calendars = Rc::new(calendars);
        let current = calendars.iter().find(|(id, _, _)| *id == start.calendar);
        let class = current.map(|(_, _, colour)| super::style::class(colour)).unwrap_or_default();
        let calendar = Line::new(Icon::Dot(&class), current.map_or("", |(_, name, _)| name.as_str()), None, if calendars.len() > 1 { Does::Edits } else { Does::Reads });
        lines.append(&calendar);
        let meet = line(Icon::Named("camera-web-symbolic", "Proton Meet"), new_card::ADD_MEET, Does::Acts);
        let meet_off = gtk::Button::builder().icon_name("window-close-symbolic").valign(gtk::Align::Center).css_classes(["flat", "circular"]).tooltip_text("Don’t Add a Proton Meet Link").build();
        meet_off.update_property(&[gtk::accessible::Property::Label("Don’t Add a Proton Meet Link")]);
        meet.add_end(&meet_off);
        lines.append(&meet);
        let place = line(Icon::Named("mark-location-symbolic", "Place"), "Add Place", Does::Edits);
        lines.append(&place);
        let notes = line(Icon::Named("document-edit-symbolic", "Notes"), "Add Notes", Does::Edits);
        notes.primary().set_lines(4);
        notes.primary().set_ellipsize(gtk::pango::EllipsizeMode::End);
        lines.append(&notes);
        lines.widget().set_margin_top(6);
        let mut backs = Vec::new();
        for (kind, line) in [(PartKind::Day, &when), (PartKind::Repeat, &repeat), (PartKind::Reminder, &reminders), (PartKind::Meet, &meet), (PartKind::Place, &place)] {
            let button = back_button();
            line.add_end(&button);
            backs.push((kind, button));
        }

        let more = gtk::Button::builder().label(new_card::MORE).valign(gtk::Align::Center).tooltip_text("The card in the event's pane, beside the grid").build();
        let add = gtk::Button::builder().label("Add").valign(gtk::Align::Center).hexpand(true).halign(gtk::Align::End).css_classes(["suggested-action"]).build();
        if let Some(label) = add.child().and_downcast::<gtk::Label>() {
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        }
        let foot_row = gtk::Box::builder().spacing(12).margin_start(8).margin_end(8).margin_top(8).margin_bottom(8).build();
        foot_row.append(&more);
        foot_row.append(&add);

        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).width_request(WIDTH).margin_start(4).margin_end(4).margin_top(4).margin_bottom(4).build();
        content.update_property(&[gtk::accessible::Property::Label("New Event")]);
        content.append(&title);
        content.append(&heading);
        content.append(&unread);
        content.append(lines.widget());
        content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        content.append(&foot_row);

        let mut draft = first;
        draft.set_calendar(&start.calendar);
        let reading = (hooks.read)(&start.text, Some(&chosen_of(&start.base)), &start.dismissed);
        let automatic = hooks.meet_automatically;
        let card = Card(Rc::new(Inner {
            state: RefCell::new(State { start, reading, draft, automatic }),
            zone: zone.clone(),
            calendars,
            hooks,
            content,
            title,
            heading,
            unread,
            lines,
            when,
            clash,
            repeat,
            people: RefCell::default(),
            busy_rows: RefCell::default(),
            told: RefCell::default(),
            add_people,
            reminders,
            calendar,
            meet,
            meet_off,
            place,
            notes,
            backs,
            taken: RefCell::default(),
            more,
            add,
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
        &self.0.more
    }

    #[cfg(test)]
    pub fn add_button(&self) -> &gtk::Button {
        &self.0.add
    }

    /// The When line, the line under it saying what the event overlaps, and the default button's words.
    #[cfg(test)]
    pub fn said(&self) -> (String, String, String) {
        let inner = &self.0;
        let when = inner.when.primary().label().to_string();
        let clash = if inner.clash.is_visible() { inner.clash.label().to_string() } else { String::new() };
        (when, clash, inner.add.label().map(|label| label.to_string()).unwrap_or_default())
    }

    /// The lines shown, each by its words, in order.
    #[cfg(test)]
    pub fn shown_lines(&self) -> Vec<String> {
        self.0.lines.lines().iter().filter(|line| line.row().is_visible()).map(|line| line.primary().label().to_string()).collect()
    }

    /// The kinds of line whose "from your words ×" shows.
    #[cfg(test)]
    pub fn read_lines(&self) -> Vec<PartKind> {
        self.0.backs.iter().filter(|(_, button)| button.is_visible()).map(|(kind, _)| *kind).collect()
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

    /// More… shows where the card can move to the pane (not in a sheet, not in the pane).
    fn offer_more(&self, offered: bool) {
        self.0.more.set_visible(offered);
    }

    fn downgrade(&self) -> Weak<Inner> {
        Rc::downgrade(&self.0)
    }

    /// Return or the default button: the card's, where there is something to add.
    fn add_it(&self) -> bool {
        let changed = self.state().changed();
        if changed {
            (self.0.hooks.on_return)();
        }
        changed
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
                if !Card(inner).add_it() {
                    // The button is off: there is nothing to add yet.
                    entry.error_bell();
                }
            });
        }
        {
            let weak = self.downgrade();
            inner.add.connect_clicked(move |_| {
                if let Some(inner) = weak.upgrade() {
                    Card(inner).add_it();
                }
            });
        }
        {
            let weak = self.downgrade();
            inner.more.connect_clicked(move |_| {
                if let Some(inner) = weak.upgrade() {
                    (inner.hooks.on_details)();
                }
            });
        }
        {
            let (forward, backward) = (self.downgrade(), self.downgrade());
            inner.lines.tab_out(
                move || forward.upgrade().is_some_and(|inner| inner.more.grab_focus()),
                move || {
                    backward.upgrade().is_some_and(|inner| {
                        Card(inner).focus_title();
                        true
                    })
                },
            );
        }
        for (kind, button) in &inner.backs {
            let (weak, kind) = (self.downgrade(), *kind);
            button.connect_clicked(move |_| {
                if let Some(inner) = weak.upgrade() {
                    Card(inner).take_back(kind);
                }
            });
        }
        {
            let weak = self.downgrade();
            inner.meet.on_press(move |_| {
                if let Some(inner) = weak.upgrade() {
                    inner.state.borrow_mut().start.added.meet = Some(true);
                    Card(inner).show(true);
                }
            });
        }
        {
            let weak = self.downgrade();
            inner.meet_off.connect_clicked(move |_| {
                if let Some(inner) = weak.upgrade() {
                    inner.state.borrow_mut().start.added.meet = Some(false);
                    let card = Card(inner);
                    card.show(true);
                    card.0.meet.row().grab_focus();
                }
            });
        }
        self.when_editor();
        self.people_editor();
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
        let chips = reading.chips(&state.start.text, &clock);
        let typed = !state.start.text.trim().is_empty();
        inner.heading.set_label(state.draft.shown_title());
        inner.heading.set_visible(typed);
        let notes: Vec<String> = reading.said(&clock).notes;
        let unread = if typed { notes.join("\n") } else { new_card::HINT.to_owned() };
        inner.unread.set_label(&unread);
        inner.unread.set_css_classes(if typed { &["caption", "warning"] } else { &["caption", "dimmed"] });
        inner.unread.set_visible(!unread.is_empty());

        let when = state.when();
        if !inner.when.is_editing() {
            let today = jiff::Zoned::now().with_time_zone(inner.zone.clone()).date();
            let (mut day, times) = card::when_lines(&when, &inner.zone, today, clock, super::date_names());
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

        // Repeat and Reminders show only where the sentence read them, in the words of their chips.
        let words_of = |kind: PartKind| chips.iter().find(|chip| chip.kind == kind).map(|chip| chip.words.clone());
        inner.repeat.set_text(&words_of(PartKind::Repeat).unwrap_or_default(), "");
        inner.repeat.row().set_visible(reading.repeat.is_some());
        inner.reminders.set_text(&sentence::reminders_line(&reading.reminders), "");
        inner.reminders.row().set_visible(!reading.reminders.is_empty());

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

        let people = state.people();
        let meet = state.meet();
        let (meet_words, meet_under) = meet.words();
        inner.meet.set_text(meet_words, meet_under);
        inner.meet.set_hint(!meet.is_some());
        let does = if meet.is_some() { Does::Reads } else { Does::Acts };
        if inner.meet.does() != does {
            inner.meet.set_does(does);
        }
        inner.meet_off.set_visible(matches!(meet, Meet::Asked { from_words: false } | Meet::Automatic));

        // What each "from your words ×" takes back, and which show: a line whose value the sentence gave.
        let mut taken = Vec::new();
        for chip in &chips {
            taken.push((chip.kind, chip.dismiss.clone()));
        }
        for (kind, button) in &inner.backs {
            let from_words = match kind {
                PartKind::Day => reading.reads_when && state.start.when_set.is_none(),
                PartKind::Place => reading.place.is_some() && state.start.place_set.is_none(),
                PartKind::Meet => meet == Meet::Asked { from_words: true },
                PartKind::Repeat => reading.repeat.is_some(),
                PartKind::Reminder => !reading.reminders.is_empty(),
                _ => false,
            };
            button.set_visible(from_words && taken.iter().any(|(each, _)| each == kind));
        }
        inner.taken.replace(taken);

        let changed = state.changed();
        inner.add.set_label(&new_card::add_words(&people));
        let said = new_card::add_said(changed, &people, meet);
        inner.add.set_tooltip_text(Some(&said));
        inner.add.update_property(&[gtk::accessible::Property::Description(&said)]);
        inner.add.set_sensitive(changed);
        let title = state.draft.shown_title().to_owned();
        drop(state);
        self.show_people(&people);
        (inner.hooks.moved)(&when, &title, settled);
        // Never as a word is typed: a name half typed may be someone else.
        if settled {
            let emails: Vec<String> = people.iter().map(|person| person.email.clone()).collect();
            let told = inner
                .told
                .borrow_mut()
                .get_or_insert_with(|| {
                    let weak = self.downgrade();
                    Rc::new(move || {
                        if let Some(inner) = weak.upgrade() {
                            Card(inner).said_busy();
                        }
                    }) as Rc<dyn Fn()>
                })
                .clone();
            (inner.hooks.invited)(&emails, &told);
        }
    }

    /// Each row says what is known of its person's busy times, as the pane's rows do: a dot in their colour where drawn
    /// (a ring while hidden), "Availability unknown" after their address where Proton cannot give them, and Hide Busy
    /// Times or Show Busy Times first in their menu where drawn.
    fn said_busy(&self) {
        let inner = &self.0;
        let rows = inner.people.borrow();
        for dot in inner.busy_rows.borrow().iter() {
            let said = (inner.hooks.busy)(&dot.email);
            let line = rows.iter().find(|(person, _)| person.email.eq_ignore_ascii_case(&dot.email)).map(|(_, line)| line);
            super::people::say_busy(dot, &said, line);
        }
    }

    /// The people's rows, made again only where they changed (so one with the focus keeps it).
    fn show_people(&self, people: &[Person]) {
        let inner = &self.0;
        let same = inner.people.borrow().iter().map(|(person, _)| person).eq(people.iter());
        if same {
            return;
        }
        for (_, line) in inner.people.take() {
            inner.lines.remove(&line);
        }
        inner.busy_rows.borrow_mut().clear();
        let mut rows = Vec::new();
        for person in people {
            let line = self.person_line(person);
            inner.lines.insert_before(&line, &inner.add_people);
            rows.push((person.clone(), line));
        }
        inner.people.replace(rows);
        self.said_busy();
    }

    /// A person's row: their name over their address, and its menu (Make Optional or Make Required, Remove), which
    /// pressing the row opens too.
    fn person_line(&self, person: &Person) -> Line {
        let (primary, secondary) = person.words();
        let line = Line::new(Icon::Named("avatar-default-symbolic", "Invited"), &primary, Some(&secondary), Does::Acts);
        let menu = gio::Menu::new();
        // Hide Busy Times or Show Busy Times for this person alone first, where their times are drawn (`said_busy`).
        let busy_section = gio::Menu::new();
        menu.append_section(None, &busy_section);
        let changing = gio::Menu::new();
        menu.append_section(None, &changing);
        let dot = super::people::busy_dot();
        line.add_end(&dot);
        self.0.busy_rows.borrow_mut().push(super::people::RowDot { email: person.email.clone(), dot, base: secondary.clone(), menu: Some(busy_section) });
        let actions = gio::SimpleActionGroup::new();
        {
            let action = gio::SimpleAction::new("busy", None);
            let (weak, email) = (self.downgrade(), person.email.clone());
            action.connect_activate(move |_, _| {
                if let Some(inner) = weak.upgrade() {
                    (inner.hooks.busy_toggle)(&email);
                }
            });
            actions.add_action(&action);
        }
        for (act, words) in person.menu() {
            let name = match act {
                PersonAct::Optional => "optional",
                PersonAct::Required => "required",
                PersonAct::Remove => "remove",
            };
            changing.append(Some(words), Some(&format!("person.{name}")));
            let action = gio::SimpleAction::new(name, None);
            let (weak, email) = (self.downgrade(), person.email.clone());
            action.connect_activate(move |_, _| {
                let (weak, email) = (weak.clone(), email.clone());
                // Once the menu has closed: the row it hangs off is made again.
                glib::idle_add_local_once(move || {
                    if let Some(inner) = weak.upgrade() {
                        Card(inner).act_on(&email, act);
                    }
                });
            });
            actions.add_action(&action);
        }
        line.row().insert_action_group("person", Some(&actions));
        let button = gtk::MenuButton::builder().icon_name("view-more-symbolic").menu_model(&menu).valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text("Make Optional or Required, Remove").build();
        button.update_property(&[gtk::accessible::Property::Label(&format!("{primary}: options"))]);
        line.add_menu(&button);
        line.on_press(move |_| button.popup());
        line
    }

    /// A person's menu acted: made optional or required, or taken off the event (one the sentence read is taken back).
    fn act_on(&self, email: &str, act: PersonAct) {
        {
            let mut state = self.0.state.borrow_mut();
            match act {
                PersonAct::Optional => state.start.added.set_optional(email, true),
                PersonAct::Required => state.start.added.set_optional(email, false),
                PersonAct::Remove => {
                    if let Some(back) = state.start.added.remove(email) {
                        state.start.dismissed.push(back);
                    }
                }
            }
        }
        self.refresh(true);
        let row = self.0.people.borrow().iter().find(|(person, _)| person.email.eq_ignore_ascii_case(email)).map(|(_, line)| line.row().clone());
        match row {
            Some(row) => {
                row.grab_focus();
            }
            None => {
                self.0.add_people.row().grab_focus();
            }
        }
    }

    /// People picked in Add People: each invited, unless the event invites them already.
    fn add_people(&self, picked: Vec<cera_core::recipients::Address>) {
        {
            let mut state = self.0.state.borrow_mut();
            let state = &mut *state;
            for address in picked {
                state.start.added.add(&state.reading, Contact { name: address.name, email: address.email });
            }
        }
        self.show(true);
    }

    /// "From your words ×" on the line of `kind`: its reading taken back, its words staying in the title.
    fn take_back(&self, kind: PartKind) {
        let dismiss = self.0.taken.borrow().iter().find(|(each, _)| *each == kind).map(|(_, dismiss)| dismiss.clone()).unwrap_or_default();
        if kind == PartKind::Meet {
            // Taken back, the link stays out, whatever Proton's setting would add.
            self.0.state.borrow_mut().start.added.meet = Some(false);
        }
        self.dismiss(&dismiss);
    }

    /// Takes back a reading: its words stay in the title, what was read from them goes.
    pub fn dismiss(&self, dismiss: &[Dismissed]) {
        self.0.state.borrow_mut().start.dismissed.extend(dismiss.iter().cloned());
        self.refresh(true);
        self.focus_title();
    }

    /// Sets the time from the When line, the keys or a drag of the placeholder: it stands until the sentence says
    /// another.
    pub fn set_when(&self, when: Times) {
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

    /// Add People: a field in the line's place, completed from the account's contacts as the composer's recipients
    /// are; each person picked becomes a row of their own and the field waits for the next; Return with nothing typed,
    /// Escape or leaving it closes it (an address typed and left becomes a person too).
    fn people_editor(&self) {
        let weak = self.downgrade();
        self.0.add_people.edits_with(move |line| {
            let inner = weak.upgrade().expect("the card is open");
            let field = crate::composer::recipients::Recipients::attendees(new_card::ADD_PEOPLE, &[]);
            field.set_account(&inner.hooks.account);
            field.set_suggestions((inner.hooks.people)());
            {
                let weak = Rc::downgrade(&inner);
                field.hand_on(move |picked| {
                    if let Some(inner) = weak.upgrade() {
                        Card(inner).add_people(picked);
                    }
                });
            }
            line.closes_on_return(field.entry());
            let focus: gtk::Widget = field.entry().clone().upcast();
            let widget = field.widget().clone();
            Editor { widget, focus, commit: Box::new(move || field.finish()) }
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

/// What holds the card: a popover beside the placeholder, under 600sp a bottom sheet (as the event's card is), or the
/// event's pane, More… having moved it there (holding what closes it there).
#[derive(Clone)]
enum Holder {
    Popover(glib::WeakRef<gtk::Popover>),
    Sheet(glib::WeakRef<adw::Dialog>),
    Pane(Rc<dyn Fn()>),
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
            Holder::Pane(close) => close(),
        }
    }
}

/// Points the card at the placeholder's place, `start` to `end` of `area`, on a side of it with room for the card
/// (`popover::side`): its right, else its left. Where neither has room, as in Day, where the placeholder spans the
/// grid, the card points at the placeholder's left part and lies over the rest of it, its title still showing: below
/// it there is seldom room for the card's height either, and to a side GTK slides it up or down to fit. The card is
/// the grid host's, not the placeholder's: a popover whose parent is in the ghost layer (which takes no input) closed
/// as it grew on the VM. A bottom sheet points at nothing.
///
/// A popover given less room than its least size is closed by GTK at once (`gtk_popover_native_layout`), so a card
/// always placed to the right was never shown in Day (2026-12-31).
fn point(window: &CalendarWindow, holder: Option<&Holder>, area: AreaKind, start: i64, end: i64) {
    let Some(Holder::Popover(popover)) = holder else { return };
    let Some(popover) = popover.upgrade() else { return };
    let host: gtk::Widget = window.host().clone().upcast();
    // A time outside the period shown (a new event at 23:30 begins at midnight, tomorrow, which Day shows no column
    // for) has no place in the grid: the card shows in the middle of it, its When line saying "not on the day shown".
    // The same for a time the hours have not yet scrolled to (midnight, with the morning in sight): its place is off the
    // grid until the scroll is laid out, and a card pointing off the grid is closed. It is pointed again once they have.
    let rect = window.shown_view().as_ref().and_then(|view| view.rect(&host, area, start, end)).filter(|rect| rect.y() + rect.height() > 0.0 && rect.y() < host.height() as f32);
    let Some(rect) = rect else {
        point_at_middle(window, &popover);
        return;
    };
    let root: &gtk::Widget = window.window().upcast_ref();
    let Some(at) = host.compute_point(root, &gtk::graphene::Point::new(rect.x(), rect.y())) else { return };
    let (left, right) = (f64::from(at.x()), f64::from(root.width()) - f64::from(at.x() + rect.width()));
    let (position, width) = beside(left, right, f64::from(rect.width()), super::popover::needs(&popover));
    popover.set_position(position);
    #[allow(clippy::cast_possible_truncation, reason = "pixels")]
    popover.set_pointing_to(Some(&gdk::Rectangle::new(rect.x() as i32, rect.y() as i32, width as i32, rect.height() as i32)));
}

/// Points the card at a small place near the grid's left, to its right, for a time the grid shows no place for: the
/// card lies over the grid there, as it does over Day's placeholder. A popover with nothing to point at has no room and
/// GTK closes it as it opens, and one pointed at the middle with the card below it had too little height.
fn point_at_middle(window: &CalendarWindow, popover: &gtk::Popover) {
    let host = window.host();
    popover.set_position(gtk::PositionType::Right);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(60, host.height() / 4, 48, 48)));
}

/// The side the card goes to of a placeholder `width` wide with `left` and `right` of room beside it in the window, and
/// the width of the placeholder it points at: all of it beside it, or only its left part where no side has room for
/// the `needs` of the card, which then lies over the rest (Day's placeholder spans the grid).
fn beside(left: f64, right: f64, width: f64, needs: f64) -> (gtk::PositionType, f64) {
    match super::popover::side(left, right, needs) {
        gtk::PositionType::Bottom => {
            let showing = width - (needs - right.max(0.0));
            if showing >= super::popover::SHOWING { (gtk::PositionType::Right, showing) } else { (gtk::PositionType::Bottom, width) }
        }
        side => (side, width),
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
    /// Its later days, where it goes on past midnight: a tint of its colour in each day's column, as a drag's ghost's.
    tails: RefCell<Vec<gtk::Label>>,
    /// The times it shows now, for a drag of it.
    when: RefCell<Option<Times>>,
    title: RefCell<String>,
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
            tails: RefCell::default(),
            when: RefCell::default(),
            title: RefCell::default(),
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
        self.when.replace(Some(when.clone()));
        self.title.replace(title.to_owned());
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
        drag::place_tails_in(&self.window, &self.tails, area, start, end, &colour);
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
                            drag::place_tails_in(&ghost.window, &ghost.tails, area, start, end, &colour);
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
        for tail in self.tails.take() {
            if tail.parent().is_some() {
                self.window.ghost_layer().remove(&tail);
            }
        }
    }

    /// Whether the point `x`, `y` of the grid's host is on the placeholder.
    fn holds(&self, x: f64, y: f64) -> bool {
        if !self.label.is_visible() || self.label.parent().is_none() || self.label.opacity() < 1.0 {
            return false;
        }
        let host: gtk::Widget = self.window.host().clone().upcast();
        host.compute_point(&self.label, &gtk::graphene::Point::new(x as f32, y as f32))
            .is_some_and(|point| self.label.contains(f64::from(point.x()), f64::from(point.y())))
    }
}

thread_local! {
    /// The card shown, if any: one at a time.
    static OPEN: RefCell<Option<Holder>> = const { RefCell::new(None) };
    /// The placeholder of the card shown, and the card, for a drag of the placeholder in the grid.
    static PLACED: RefCell<Option<(Weak<Ghost>, Weak<Inner>)>> = const { RefCell::new(None) };
}

/// Whether the new event's card is open as a popover on the screen (shown and mapped, not closed by GTK for want of
/// room), for a GTK test.
#[cfg(test)]
pub(super) fn card_on_screen() -> bool {
    OPEN.with(|open| match open.borrow().as_ref() {
        Some(Holder::Popover(popover)) => popover.upgrade().is_some_and(|popover| popover.is_visible() && popover.is_mapped()),
        _ => false,
    })
}

/// Closes the new event's card, if one is open, for a GTK test.
#[cfg(test)]
pub(super) fn close_card() {
    if let Some(holder) = OPEN.with(|open| open.borrow_mut().take()) {
        holder.close();
    }
}

/// The placeholder at the point `x`, `y` of the grid's host, while its card is open beside it (not as a bottom sheet):
/// its times, its title and its colour, and its tile, for a drag that moves or resizes it.
pub fn grab_at(x: f64, y: f64) -> Option<(Times, String, String, gtk::Widget)> {
    let (ghost, _) = PLACED.with(|placed| placed.borrow().clone())?;
    let ghost = ghost.upgrade()?;
    if !ghost.holds(x, y) || matches!(ghost.popover.borrow().as_ref(), Some(Holder::Sheet(_)) | None) {
        return None;
    }
    let when = ghost.when.borrow().clone()?;
    let (title, colour) = (ghost.title.borrow().clone(), ghost.colour.borrow().clone());
    Some((when, title, colour, ghost.label.clone().upcast()))
}

/// The placeholder dragged to `when`: the card's time, which stands until the sentence says another.
pub fn dropped(when: Times) {
    let Some((_, card)) = PLACED.with(|placed| placed.borrow().clone()) else { return };
    if let Some(inner) = card.upgrade() {
        let card = Card(inner);
        card.set_when(when);
        card.focus_title();
    }
}

/// A click on the placeholder: the focus back in its card.
pub fn focus_card() {
    let Some((_, card)) = PLACED.with(|placed| placed.borrow().clone()) else { return };
    if let Some(inner) = card.upgrade() {
        Card(inner).focus_title();
    }
}

/// Shows `draft`, a new event in `user_id`'s account, in the grid with its card open on the title, `text` typed in it.
pub fn open(window: &CalendarWindow, user_id: String, draft: Draft, text: &str) {
    let start = Start::new(&draft, text);
    open_card(window, user_id, draft, start);
}

/// The new event's card filled from `fields` in `calendar_id` of `user_id`'s account (New Event from Message, New
/// Event With…), `people` naming those invited: its title is the fields' and reads nothing (every reading of its words
/// taken back), its time, place, notes and people as given.
pub fn open_filled(window: &CalendarWindow, user_id: &str, calendar_id: &str, fields: &EventFields, people: &[Contact]) {
    let when: Times = fields.when.clone().into();
    let draft = Draft::new(calendar_id.to_owned(), fields.when.clone());
    let mut start = Start::new(&draft, &fields.title);
    let chosen = chosen_of(&when);
    let first = quick::read_for(window, user_id, &fields.title, Some(&chosen), &[]);
    start.dismissed = first.chips(&fields.title, &clock).into_iter().flat_map(|chip| chip.dismiss).collect();
    let reading = quick::read_for(window, user_id, &fields.title, Some(&chosen), &start.dismissed);
    start.when_set = Some((when, reading.reads_when.then(|| reading.when.clone())));
    if !fields.location.trim().is_empty() {
        start.place_set = Some((fields.location.clone(), reading.place.clone()));
    }
    start.notes.clone_from(&fields.description);
    for invitee in &fields.attendees {
        let name = people.iter().find(|person| person.email.eq_ignore_ascii_case(&invitee.email)).map(|person| person.name.clone()).unwrap_or_default();
        start.added.add(&reading, Contact { name, email: invitee.email.clone() });
        if invitee.optional {
            start.added.set_optional(&invitee.email, true);
        }
    }
    open_card(window, user_id.to_owned(), draft, start);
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

/// What settles a new event's card as it leaves the pane: made, or not added.
type Settle = Rc<dyn Fn()>;

/// The new event's card as the event busy times are shown for (`busy`): it has no event of its own yet.
pub const NEW_EVENT: &str = "new event";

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
    // More… moving the card into the pane (its popover closing then settles nothing), and what settles it as it
    // leaves the pane.
    let moving = Rc::new(Cell::new(false));
    let settle_of: Rc<RefCell<Option<Settle>>> = Rc::default();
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
        people: {
            let user_id = user_id.clone();
            Rc::new(move || quick::suggestions_for(&user_id))
        },
        invited: {
            let (window, user_id) = (window.clone(), user_id.clone());
            // The card's rows say their person's busy times (`Card::said_busy`), as the pane's rows do.
            Rc::new(move |emails: &[String], told: &Rc<dyn Fn()>| {
                if emails.is_empty() {
                    if super::busy::invites(&window, NEW_EVENT) {
                        super::busy::stop(&window);
                    }
                } else {
                    super::busy::invite(&window, &user_id, NEW_EVENT, emails.to_vec(), told);
                }
            })
        },
        busy: {
            let window = window.clone();
            Rc::new(move |email: &str| super::busy::said(&window, email))
        },
        busy_toggle: {
            let window = window.clone();
            Rc::new(move |email: &str| super::busy::toggle(&window, email))
        },
        account: user_id.clone(),
        meet_automatically: window.calendar_settings_of(&user_id).is_some_and(|settings| settings.meet_links_automatically),
        on_return: {
            let (returned, close) = (Rc::clone(&returned), Rc::clone(&close));
            Rc::new(move || {
                returned.set(true);
                close();
            })
        },
        on_details: {
            let (window, moving, popover_of, card_of, settle_of, ghost) = (window.clone(), Rc::clone(&moving), Rc::clone(&popover_of), Rc::clone(&card_of), Rc::clone(&settle_of), Rc::clone(&ghost));
            Rc::new(move || {
                let Some(card) = card_of.borrow().clone() else { return };
                let Some(settle) = settle_of.borrow().clone() else { return };
                card.close_editors();
                // Out of its popover, into the pane, as it is.
                moving.set(true);
                if let Some(Holder::Popover(popover)) = popover_of.borrow().as_ref()
                    && let Some(popover) = popover.upgrade()
                {
                    popover.set_child(None::<&gtk::Widget>);
                    popover.popdown();
                }
                let close = super::pane::put_new(&window, card.widget(), Box::new(move || settle()));
                let holder = Holder::Pane(close);
                popover_of.replace(Some(holder.clone()));
                ghost.popover.replace(Some(holder.clone()));
                OPEN.with(|open| open.replace(Some(holder)));
                card.offer_more(false);
                card.focus_title();
            })
        },
    };
    let card = Card::new(&window.zone_of(), first.clone(), start, calendars.clone(), hooks);
    card_of.replace(Some(card.clone()));
    // Event | Reminder at the card's top (D-0082): Reminder makes what is typed, at the card's time, a reminder of this
    // computer's instead, adding no event (`reminders::new_with`, its popover opened).
    {
        use cera_calendar::reminders::{Due, UNTITLED, words};
        let kinds = gtk::Box::builder().css_classes(["linked"]).halign(gtk::Align::Center).margin_bottom(6).build();
        let event_toggle = gtk::ToggleButton::builder().label(words::EVENT).active(true).build();
        let reminder_toggle = gtk::ToggleButton::builder().label(words::REMINDER).group(&event_toggle).build();
        kinds.append(&event_toggle);
        kinds.append(&reminder_toggle);
        let (window, weak, escaped, close) = (window.clone(), card.downgrade(), Rc::clone(&escaped), Rc::clone(&close));
        reminder_toggle.connect_toggled(move |toggle| {
            let Some(inner) = weak.upgrade().filter(|_| toggle.is_active()) else { return };
            let (title, when) = {
                let card = Card(inner);
                let state = card.state();
                (state.reading.title.clone(), state.when())
            };
            escaped.set(true);
            close();
            let due = match when {
                Times::Timed { start, .. } => Due::Timed(start),
                Times::AllDay { first, .. } => Due::Day(first),
            };
            super::reminders::new_with(&window, if title.trim().is_empty() { UNTITLED } else { &title }, Some(due));
        });
        card.widget().prepend(&kinds);
    }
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
        // No pointer grab, so a press on the placeholder reaches the grid and drags it: the card closes itself at a press
        // elsewhere in the window and at Escape (below), as the event's card opened from outside Cera does.
        let popover = gtk::Popover::builder().child(card.widget()).position(gtk::PositionType::Right).autohide(false).css_classes(["cera-card"]).build();
        popover.set_parent(window.host());
        popover
    });
    let holder = match (&sheet, &popover) {
        (Some(sheet), _) => Holder::Sheet(sheet.downgrade()),
        (None, Some(popover)) => Holder::Popover(popover.downgrade()),
        (None, None) => unreachable!("a sheet or a popover"),
    };
    ghost.popover.replace(Some(holder.clone()));
    if let Some((area, start, end)) = ghost.at.get() {
        point(window, Some(&holder), area, start, end);
    } else if let Holder::Popover(popover) = &holder
        && let Some(popover) = popover.upgrade()
    {
        point_at_middle(window, &popover);
    }
    popover_of.replace(Some(holder.clone()));
    OPEN.with(|open| open.replace(Some(holder)));
    PLACED.with(|placed| placed.replace(Some((Rc::downgrade(&ghost), card.downgrade()))));
    // Escape with no field open closes the card: nothing is added, and nothing is said.
    let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    {
        let (escaped, card, close, sheet, moving) = (Rc::clone(&escaped), card.downgrade(), Rc::clone(&close), sheet.is_some(), Rc::clone(&moving));
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape && card.upgrade().is_some_and(|inner| !Card(inner).editing()) {
                escaped.set(true);
                // A bottom sheet closes itself at Escape; the popover, asking for no grab, and the pane are closed here.
                if !sheet || moving.get() {
                    close();
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
    }
    // On the card itself, so it goes with it into the pane.
    card.widget().add_controller(keys);
    if sheet.is_some() {
        card.offer_more(false);
    }
    // A press in the window outside the card and its placeholder closes it, as a click elsewhere does; one in a popover
    // of the card's own (the calendars' list, the people's completions, a person's menu) is the card's.
    let outside = popover.as_ref().map(|_| {
        let outside = gtk::GestureClick::builder().propagation_phase(gtk::PropagationPhase::Capture).button(0).build();
        let (window_of, close, moving) = (window.clone(), Rc::clone(&close), Rc::clone(&moving));
        outside.connect_pressed(move |gesture, _, x, y| {
            // In the pane the card stays as the grid is used.
            if moving.get() {
                return;
            }
            let surface = gesture.current_event().and_then(|event| event.surface());
            let own = window_of.window().surface();
            if surface.is_none() || surface != own {
                return;
            }
            let root: &gtk::Widget = window_of.window().upcast_ref();
            let on_placeholder = root
                .compute_point(window_of.host(), &gtk::graphene::Point::new(x as f32, y as f32))
                .is_some_and(|point| grab_at(f64::from(point.x()), f64::from(point.y())).is_some());
            if !on_placeholder {
                close();
            }
        });
        window.window().add_controller(outside.clone());
        outside
    });
    window.set_editing(true);
    {
        let close = Rc::clone(&close);
        window.editing_for(&user_id, move || close());
    }
    {
        let (window, card, outside_of) = (window.clone(), card.clone(), outside.clone());
        let settled = Rc::new(Cell::new(false));
        let closed = move |popover: Option<gtk::Popover>| {
            if settled.replace(true) {
                return;
            }
            card.close_editors();
            quick::on_contacts(None);
            if super::busy::invites(&window, NEW_EVENT) {
                super::busy::stop(&window);
            }
            window.set_editing(false);
            ghost.remove();
            card_of.replace(None);
            PLACED.with(|placed| placed.take());
            if let Some(outside) = &outside_of {
                window.window().remove_controller(outside);
            }
            drop(popover);
            if handed.get() {
                return;
            }
            let (fields, start, draft, extras, meet, title) = {
                let state = card.state();
                (state.fields(), state.start.clone(), state.draft.clone(), state.extras(), state.meet_making(), state.draft.shown_title().to_owned())
            };
            match fields {
                Some(fields) if returned.get() => {
                    // Made: the placeholder stays in the grid as the ghost of a change on its way, until the store has it.
                    let when: Times = fields.when.clone().into();
                    drag::show_made(&window, &when, &title, &colour_of_fields(&calendars, &start.calendar));
                    if extras {
                        // The button named who is told: no question follows, and the toast offers Undo.
                        edit::make_event(&window, user_id.clone(), start.calendar.clone(), fields, meet);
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
        let closed = Rc::new(closed);
        {
            let closed = Rc::clone(&closed);
            settle_of.replace(Some(Rc::new(move || closed(None))));
        }
        match (&sheet, &popover) {
            (Some(sheet), _) => {
                sheet.connect_closed(move |_| closed(None));
            }
            (None, Some(popover)) => {
                let moving = Rc::clone(&moving);
                popover.connect_closed(move |popover| {
                    // Moved into the pane: it settles as it leaves there.
                    if !moving.get() {
                        closed(Some(popover.clone()));
                    }
                });
                crate::popovers::unparent_when_closed(popover);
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
    use cera_calendar::quick::{self, Contact, Directory, Dismissed, PartKind, Reading, Settings};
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

    fn card_with(told: &Rc<Told>, text: &str, automatic: bool) -> Card {
        card_made(told, text, automatic, Rc::new(|_| super::super::busy::Said::Hidden))
    }

    /// A card whose window says `busy` of each person's busy times.
    fn card_made(told: &Rc<Told>, text: &str, automatic: bool, busy: Rc<super::BusySaidFn>) -> Card {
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
            people: Rc::new(Rc::default),
            invited: Rc::new(|_, _| {}),
            busy,
            busy_toggle: Rc::new(|_| {}),
            account: "u".to_owned(),
            meet_automatically: automatic,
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

    fn card(told: &Rc<Told>, text: &str) -> Card {
        card_with(told, text, false)
    }

    /// The sentence is read as it is typed into the event's own lines, the title it will save over them, and the
    /// default button names what Return does; Return in the field is the card's, typing is not.
    #[test]
    fn the_title_reads_a_sentence_and_the_button_names_what_return_does() {
        crate::gtk_test::run("the_title_reads_a_sentence_and_the_button_names_what_return_does", || {
            let told = Rc::new(Told::default());
            let card = card(&told, "");
            assert_eq!(card.said().2, "Add");
            assert!(!card.add_button().is_sensitive(), "nothing to add yet");
            card.title().emit_activate();
            assert_eq!(told.returned.get(), 0, "nothing to add: Return does nothing");

            card.title().set_text("Design review with Jane at 14 on Meet");
            let (when, clash, button) = card.said();
            // The year is named only when it is not the real one.
            let year = if jiff::Zoned::now().year() == 2027 { "" } else { " 2027" };
            assert_eq!(when, format!("Monday 1 February{year}"), "the drag's day, the time read");
            assert_eq!(clash, "Overlaps “Standup” 09:30 to 10:15");
            assert_eq!(button, "Add and Invite Jane");
            assert!(card.add_button().is_sensitive());
            assert_eq!(card.add_button().tooltip_text().as_deref(), Some("Adds the event with a Proton Meet link and sends Jane Doe the invitation"));
            assert_eq!(card.0.heading.label(), "Design review with Jane", "the title it will save");
            let lines = card.shown_lines();
            assert_eq!(lines[1..], ["Jane Doe", "Add People", "Work", "Proton Meet", "Add Place", "Add Notes"], "{lines:?}");
            assert_eq!(card.read_lines(), [PartKind::Day, PartKind::Meet], "the lines the words filled");
            let fields = card.state().fields().expect("something to add");
            assert_eq!(fields.title, "Design review with Jane");
            assert_eq!(fields.attendees.len(), 1);
            assert_eq!(told.returned.get(), 0, "typing is not Return");
            card.title().emit_activate();
            assert_eq!(told.returned.get(), 1);
            card.add_button().emit_clicked();
            assert_eq!(told.returned.get(), 2, "the button is Return");
            card.details().emit_clicked();
            assert_eq!(told.details.get(), 1, "More… hands it to the form");
        });
    }

    /// People are added in the card itself, without a word typed: each a row before Add People, made optional by its
    /// row's menu and removed by it; one the sentence read is taken back, its name staying in the title.
    #[test]
    fn people_are_added_and_made_optional_in_the_card() {
        crate::gtk_test::run("people_are_added_and_made_optional_in_the_card", || {
            let told = Rc::new(Told::default());
            let card = card(&told, "Sync with Jane");
            card.add_people(vec![cera_core::recipients::Address { name: "Ann Berg".into(), email: "ann@example.org".into() }]);
            assert_eq!(card.said().2, "Add and Invite 2 People");
            let lines = card.shown_lines();
            assert_eq!(lines[1..4], ["Jane Doe", "Ann Berg", "Add People"], "{lines:?}");
            card.act_on("ann@example.org", super::PersonAct::Optional);
            let fields = card.state().fields().expect("people to invite");
            let optional: Vec<(&str, bool)> = fields.attendees.iter().map(|invitee| (invitee.email.as_str(), invitee.optional)).collect();
            assert_eq!(optional, [("jane@example.com", false), ("ann@example.org", true)]);
            card.act_on("jane@example.com", super::PersonAct::Remove);
            assert_eq!(card.said().2, "Add and Invite Ann");
            assert_eq!(card.title().text(), "Sync with Jane", "the words stay");
            assert_eq!(card.state().fields().expect("Ann").title, "Sync with Jane");
        });
    }

    /// The card's person rows say their busy times as the pane's do (D-0077): a dot in the person's colour where their times
    /// are drawn, "Availability unknown" after the address of one whose times Proton cannot give, and Hide Busy Times in the
    /// menu of the row whose times are drawn, none in the other's; nothing at all where the plan has none.
    #[test]
    fn the_cards_person_rows_say_their_busy_times() {
        crate::gtk_test::run("the_cards_person_rows_say_their_busy_times", || {
            use super::super::busy::Said;
            let told = Rc::new(Told::default());
            let said = Rc::new(RefCell::new(Said::Hidden));
            let card = {
                let said = Rc::clone(&said);
                card_made(&told, "Sync with Jane", false, Rc::new(move |email| if email == "jane@example.com" { said.borrow().clone() } else { Said::Unknown }))
            };
            card.add_people(vec![cera_core::recipients::Address { name: "Ann Berg".into(), email: "ann@example.org".into() }]);
            let row_dots = |card: &Card| card.0.busy_rows.borrow().iter().map(|row| (row.email.clone(), row.dot.is_visible(), row.dot.label().to_string())).collect::<Vec<_>>();
            assert_eq!(row_dots(&card), [("jane@example.com".to_owned(), false, "●".to_owned()), ("ann@example.org".to_owned(), false, "●".to_owned())], "no plan with busy slots: no dot");
            *said.borrow_mut() = Said::Known { colour: Some("#273EB2".to_owned()), slots: Vec::new(), hidden: false };
            card.said_busy();
            let dots = row_dots(&card);
            assert_eq!((dots[0].1, dots[0].2.as_str()), (true, "●"), "Jane's times are drawn in a colour: {dots:?}");
            assert!(!dots[1].1, "Ann's are not: she has no dot");
            let under: Vec<String> = card.0.people.borrow().iter().map(|(_, line)| line.secondary_text()).collect();
            assert!(!under[0].contains("Availability unknown"), "{under:?}");
            assert!(under[1].ends_with(" · Availability unknown"), "Ann's row says it after her address: {under:?}");
            let section = |at: usize| {
                let menu = card.0.busy_rows.borrow()[at].menu.clone().expect("a busy section");
                (0..menu.n_items()).filter_map(|item| menu.item_attribute_value(item, "label", None).and_then(|label| label.get::<String>())).collect::<Vec<_>>()
            };
            assert_eq!(section(0), ["Hide Busy Times"]);
            assert!(section(1).is_empty(), "nothing to hide where Proton gives no times");
            *said.borrow_mut() = Said::Known { colour: Some("#273EB2".to_owned()), slots: Vec::new(), hidden: true };
            card.said_busy();
            assert_eq!(row_dots(&card)[0].2, "○", "hidden: a ring");
            assert_eq!(section(0), ["Show Busy Times"]);
        });
    }

    /// The Meet line adds a link without a word typed, and its × leaves it out; Proton's setting adds one for an
    /// event given people, said on the line before Return, and its × leaves that out too.
    #[test]
    fn the_meet_line_adds_and_leaves_out_a_link() {
        crate::gtk_test::run("the_meet_line_adds_and_leaves_out_a_link", || {
            let told = Rc::new(Told::default());
            let card = card_with(&told, "Sync", true);
            assert_eq!(card.0.meet.primary().label(), "Add Proton Meet Link");
            card.0.meet.press();
            assert_eq!(card.0.meet.primary().label(), "Proton Meet");
            assert_eq!(card.state().meet_making(), super::edit::Meet::Add);
            card.0.meet_off.emit_clicked();
            assert_eq!(card.state().meet_making(), super::edit::Meet::No);
            card.0.state.borrow_mut().start.added.meet = None;
            card.title().set_text("Sync with Jane");
            assert_eq!(card.0.meet.secondary_text(), "Added as the event is made, as your Proton setting asks");
            assert_eq!(card.state().meet_making(), super::edit::Meet::IfAsked);
        });
    }

    /// The placeholder follows a time once its word is settled, not letter by letter; a dragged time stands until
    /// the sentence says another.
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
            // The year is named only when it is not the real one.
            let year = if jiff::Zoned::now().year() == 2027 { "" } else { " 2027" };
            assert_eq!(card.said().0, format!("Monday 15 March{year}, not in this week"));
        });
    }

    /// "From your words ×" takes a reading back: its words stay in the title, what was read from them goes.
    #[test]
    fn from_your_words_takes_a_reading_back() {
        crate::gtk_test::run("from_your_words_takes_a_reading_back", || {
            let told = Rc::new(Told::default());
            let card = card(&told, "Call with Jane at Café Noir every Friday");
            assert_eq!(card.read_lines(), [PartKind::Repeat, PartKind::Place]);
            card.take_back(PartKind::Place);
            assert_eq!(card.read_lines(), [PartKind::Repeat]);
            assert_eq!(card.title().text(), "Call with Jane at Café Noir every Friday", "the words stay");
            assert_eq!(card.state().fields().expect("a title").location, "", "no place");
            assert!(card.state().fields().expect("a title").title.contains("at Café Noir"));
            card.take_back(PartKind::Repeat);
            assert!(card.state().fields().expect("a title").repeat.is_none());
            assert!(card.read_lines().is_empty());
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

    /// The card goes beside its placeholder where a side has room, and over the right of one that spans the grid
    /// (Day's), pointing at its left part; below only one too narrow for that.
    #[test]
    fn the_card_goes_beside_its_placeholder_or_over_a_wide_one() {
        assert_eq!(super::beside(200.0, 600.0, 100.0, 444.0), (gtk::PositionType::Right, 100.0));
        assert_eq!(super::beside(600.0, 100.0, 100.0, 444.0), (gtk::PositionType::Left, 100.0));
        assert_eq!(super::beside(361.0, 2.0, 917.0, 444.0), (gtk::PositionType::Right, 475.0), "Day on the VM");
        assert_eq!(super::beside(425.0, -44.0, 643.0, 444.0), (gtk::PositionType::Right, 199.0), "the grid wider than the window");
        assert_eq!(super::beside(300.0, 300.0, 100.0, 444.0), (gtk::PositionType::Bottom, 100.0));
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

//! The pane's people and reminders (DESIGN.md, "The event's pane"), made of event lines in the card's list: each
//! person a row, the organiser first, saying their answer ("Optional · Maybe", "Not answered yet", `cera_calendar::pane::
//! PersonRow`) with a menu (Make Optional or Required, Remove) for the organiser, and Add People after them, completed
//! from the account's contacts as the new event's card's is; each reminder a row in words, pressed to change its time or
//! kind, with Remove, then Add Reminder and Use the Calendar's. Each change is kept as it is made, or held where the
//! event has invitees or repeats (`popover::save`).
//!
//! Pressing a person's row pushes their sub-page: their card and the person popover's actions under what they are in
//! this event. For an event the person organises, once they go to its people (the focus in a person's row or Add
//! People, the pane opened there, someone added, a sub-page opened), the people's busy times are shown where the plan
//! has them (`busy`): a dot in each drawn person's colour on their row, "Availability unknown" where Proton cannot give
//! them, the blocks on the grid, the times in words on the sub-page.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::editing::{ALL_DAY_REMINDERS, TIMED_REMINDERS, reminder_words};
use cera_calendar::pane::{self as words, PersonRow};
use cera_calendar::recurrence::When;
use cera_core::calendar::{CalendarDetails, Invitee, Reminder};
use gtk::{gio, glib};

use super::line::{Does, Editor, Icon, Line, Lines};
use super::popover::{self, Pending};
use super::views::{clock, title_of};
use super::{CalendarWindow, Item};

/// What a person's menu does.
#[derive(Clone, Copy)]
enum Act {
    Optional,
    Required,
    Remove,
}

/// What a person's row keeps to say their busy times again: their address, the colour dot at the row's end, the words
/// under their name before busy times add theirs, and for the organiser's menu the section that holds Show Busy Times or
/// Hide Busy Times. The pane's rows and the new event's card's are alike.
pub(super) struct RowDot {
    pub(super) email: String,
    pub(super) dot: gtk::Label,
    pub(super) base: String,
    pub(super) menu: Option<gio::Menu>,
}

/// The dot of a person's busy times: a disc in their colour while shown, a ring while hidden (the web calendar's).
pub(super) fn dot_glyph(hidden: bool) -> &'static str {
    if hidden { "○" } else { "●" }
}

/// A person's dot, hidden until their times are drawn (`say_busy`).
pub(super) fn busy_dot() -> gtk::Label {
    let dot = gtk::Label::builder().label(dot_glyph(false)).css_classes(["cera-glyph"]).valign(gtk::Align::Center).visible(false).build();
    dot.set_tooltip_text(Some(cera_calendar::busy::BUSY_TIMES));
    dot.update_property(&[gtk::accessible::Property::Label(cera_calendar::busy::BUSY_TIMES)]);
    dot
}

/// Says what is known of a person's busy times on their row `line`: a dot in their colour where drawn (a ring while
/// hidden), "Availability unknown" after their words where Proton cannot give them, and Hide Busy Times or Show Busy
/// Times in their menu where their times are drawn.
pub(super) fn say_busy(row: &RowDot, said: &super::busy::Said, line: Option<&Line>) {
    let RowDot { dot, base, menu, .. } = row;
    let (colour, hidden) = match said {
        super::busy::Said::Known { colour: Some(colour), hidden, .. } => (Some(colour.clone()), *hidden),
        _ => (None, false),
    };
    for class in dot.css_classes() {
        if class.starts_with("cera-cal-") {
            dot.remove_css_class(&class);
        }
    }
    if let Some(colour) = &colour {
        dot.add_css_class(&super::style::class(colour));
    }
    dot.set_label(dot_glyph(hidden));
    dot.set_visible(colour.is_some());
    // The dot says the action the row's menu and the person's page offer for their busy times.
    dot.set_tooltip_text(Some(super::busy::toggle_words(said).unwrap_or(cera_calendar::busy::BUSY_TIMES)));
    if let Some(menu) = menu {
        menu.remove_all();
        if let Some(words) = super::busy::toggle_words(said) {
            menu.append(Some(words), Some("person.busy"));
        }
    }
    let under = match super::busy::row_words(said) {
        Some(words) => format!("{base} · {words}"),
        None => base.clone(),
    };
    if let Some(line) = line
        && line.secondary_text() != under
    {
        line.set_secondary(&under);
    }
}

struct PeopleInner {
    window: CalendarWindow,
    item: Item,
    pending: Pending,
    lines: Lines,
    organizing: bool,
    /// The people as the event has them now, the changes made in the pane included.
    people: RefCell<Vec<Invitee>>,
    /// Their names, by address in lower case, from the event and those added.
    names: RefCell<HashMap<String, String>>,
    /// Each row, with its person's address.
    rows: RefCell<Vec<(String, Line)>>,
    /// Add People, after the rows; hidden for an invitation.
    add: Line,
    /// The note each person sent with their answer, by address in lower case (`invitee::CopyLines`).
    notes: RefCell<HashMap<String, String>>,
    /// The person has gone to the people of an event they organise: their busy times are shown (`busy`), told through
    /// `told`, each row's dot and words (its answer's words, before busy times add theirs) kept to be said again.
    busy_wanted: Cell<bool>,
    told: RefCell<Option<Rc<dyn Fn()>>>,
    dots: RefCell<Vec<RowDot>>,
    /// What an open sub-page says of its person's busy times, told as they change.
    page_told: RefCell<Option<Rc<dyn Fn()>>>,
    /// Find a Time, under Add People, for a timed event the person organises (DESIGN.md, "Busy Times").
    find: Option<FindATime>,
}

/// The Find a Time line and what it sets: the event's times as the pane holds them now, the change that puts the event
/// at the time found (held as the time box's is), and the time the line says now.
struct FindATime {
    line: Line,
    when: Rc<RefCell<When>>,
    apply: Rc<dyn Fn(When)>,
    found: RefCell<Option<(String, String)>>,
    told: Told,
}

/// A place for a line to be told, set by the one that wants telling.
pub type Told = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

/// What the pane gives People to find a time with: the event's times as they are now, and the change to them.
pub struct Retime {
    /// Set to say Find a Time's line again when the event's times change.
    pub told: Told,
    pub when: Rc<RefCell<When>>,
    pub apply: Rc<dyn Fn(When)>,
}

/// The people's rows in the pane.
#[derive(Clone)]
pub struct People(Rc<PeopleInner>);

/// The account's own address, for "(you)".
fn own_address(window: &CalendarWindow, user_id: &str) -> Option<String> {
    window.accounts().into_iter().find(|calendars| calendars.account.user_id == user_id).and_then(|calendars| calendars.account.address)
}

fn answer_of(answer: Option<cera_core::invitations::Answer>) -> Option<words::Answer> {
    match answer? {
        cera_core::invitations::Answer::Yes => Some(words::Answer::Going),
        cera_core::invitations::Answer::Maybe => Some(words::Answer::Maybe),
        cera_core::invitations::Answer::No => Some(words::Answer::NotGoing),
    }
}

impl People {
    /// The rows of `item`'s people, appended to `lines`; `organizing`: the person organises it and may change them.
    /// None for an event with no one and nothing to add.
    pub fn new(window: &CalendarWindow, item: &Item, pending: &Pending, organizing: bool, lines: &Lines, retime: Option<Retime>) -> Option<Self> {
        let occurrence = &item.occurrence;
        if occurrence.attendees.is_empty() && occurrence.organizer.is_none() && (!organizing || occurrence.cancelled) {
            return None;
        }
        let names: HashMap<String, String> = occurrence
            .attendees
            .iter()
            .map(|attendee| &attendee.person)
            .chain(occurrence.organizer.as_ref())
            .map(|person| (person.email.to_lowercase(), popover::shown_name(&item.user_id, person)))
            .collect();
        let people: Vec<Invitee> = occurrence.attendees.iter().map(|attendee| Invitee { answer: attendee.answer, ..Invitee::new(attendee.person.email.clone()) }).collect();
        let add = Line::new(Icon::Named("list-add-symbolic", "Add People"), cera_calendar::new_card::ADD_PEOPLE, None, Does::Edits);
        add.set_hint(true);
        add.row().set_visible(organizing && !occurrence.cancelled);
        lines.append(&add);
        // Find a Time, only for a timed event the person organises: it says its answer once busy times are read.
        let find = retime.filter(|_| organizing && !occurrence.cancelled && matches!(occurrence.occurrence.when, When::Timed { .. })).map(|retime| {
            let line = Line::new(Icon::Named("system-search-symbolic", cera_calendar::busy::FIND_A_TIME), cera_calendar::busy::FIND_A_TIME, None, Does::Acts);
            line.row().set_visible(false);
            lines.append(&line);
            FindATime { line, when: retime.when, apply: retime.apply, found: RefCell::default(), told: retime.told }
        });
        let this = People(Rc::new(PeopleInner {
            window: window.clone(),
            item: item.clone(),
            pending: Rc::clone(pending),
            lines: lines.clone(),
            organizing,
            people: RefCell::new(people),
            names: RefCell::new(names),
            rows: RefCell::default(),
            add,
            notes: RefCell::default(),
            busy_wanted: Cell::new(false),
            told: RefCell::default(),
            dots: RefCell::default(),
            page_told: RefCell::default(),
            find,
        }));
        this.show();
        this.add_editor();
        this.find_acts();
        this.goes_to_people(this.0.add.row().upcast_ref());
        // Shown again after a change to the same event: its busy times stay shown.
        if super::busy::invites(window, &item.event_key()) {
            this.want_busy();
        }
        Some(this)
    }

    /// The first row, for the pane opened at its people.
    pub fn first(&self) -> gtk::Widget {
        let inner = &self.0;
        inner.rows.borrow().first().map_or_else(|| inner.add.row().clone().upcast(), |(_, line)| line.row().clone().upcast())
    }

    /// The people as the store keeps them (each optional or not), once read.
    pub fn fill(&self, people: &[Invitee]) {
        let inner = &self.0;
        if inner.pending.holds() {
            return;
        }
        let same = inner.people.borrow().iter().map(|invitee| (&invitee.email, invitee.optional)).eq(people.iter().map(|invitee| (&invitee.email, invitee.optional)));
        if !same {
            inner.people.replace(people.to_vec());
            self.show();
        }
    }

    /// Each person's note sent with their answer, under their answer, once the store is read.
    pub fn show_notes(&self, notes: &HashMap<String, String>) {
        if *self.0.notes.borrow() == *notes {
            return;
        }
        self.0.notes.replace(notes.clone());
        self.show();
    }

    /// The rows made again for the people as they are now.
    fn show(&self) {
        let inner = &self.0;
        for (_, line) in inner.rows.take() {
            inner.lines.remove(&line);
        }
        // The person is the address the calendar was invited at, else the account's own.
        let calendar_address = Some(inner.item.calendar.email.clone()).filter(|address| !address.is_empty());
        let own = calendar_address.or_else(|| own_address(&inner.window, &inner.item.user_id)).map(|address| address.to_lowercase());
        let names = inner.names.borrow().clone();
        let name_of = |email: &str| names.get(&email.to_lowercase()).cloned().filter(|name| !name.eq_ignore_ascii_case(email)).unwrap_or_default();
        let mut rows: Vec<PersonRow> = Vec::new();
        if let Some(organizer) = &inner.item.occurrence.organizer {
            rows.push(PersonRow {
                name: name_of(&organizer.email),
                email: organizer.email.clone(),
                answer: None,
                optional: false,
                organiser: true,
                you: own.as_deref() == Some(organizer.email.to_lowercase().as_str()),
            });
        }
        for invitee in inner.people.borrow().iter() {
            rows.push(PersonRow {
                name: name_of(&invitee.email),
                email: invitee.email.clone(),
                answer: answer_of(invitee.answer),
                optional: invitee.optional,
                organiser: false,
                you: own.as_deref() == Some(invitee.email.to_lowercase().as_str()),
            });
        }
        words::people_order(&mut rows);
        let mut made = Vec::new();
        inner.dots.borrow_mut().clear();
        for row in &rows {
            let line = self.row(row);
            inner.lines.insert_before(&line, &inner.add);
            made.push((row.email.clone(), line));
        }
        inner.rows.replace(made);
        self.said_busy();
    }

    /// Going to the people (the focus entering `widget`, a person's row or Add People) shows their busy times.
    fn goes_to_people(&self, widget: &gtk::Widget) {
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(&self.0);
        focus.connect_enter(move |_| {
            if let Some(inner) = weak.upgrade() {
                People(inner).want_busy();
            }
        });
        widget.add_controller(focus);
    }

    /// Shows the busy times of the event's people, for an event the person organises: asked for those the core does not
    /// keep for the days shown, once the person has gone to its people.
    pub fn want_busy(&self) {
        let inner = &self.0;
        if !inner.organizing || inner.item.occurrence.cancelled {
            return;
        }
        inner.busy_wanted.set(true);
        let told = inner
            .told
            .borrow_mut()
            .get_or_insert_with(|| {
                let weak = Rc::downgrade(&self.0);
                Rc::new(move || {
                    if let Some(inner) = weak.upgrade() {
                        let this = People(inner);
                        this.said_busy();
                        if let Some(page) = this.0.page_told.borrow().clone() {
                            page();
                        }
                    }
                }) as Rc<dyn Fn()>
            })
            .clone();
        let emails: Vec<String> = inner.people.borrow().iter().map(|invitee| invitee.email.clone()).collect();
        super::busy::invite(&inner.window, &inner.item.user_id, &inner.item.event_key(), emails, &told);
    }

    /// Each invitee's row says what is known of their busy times: a dot in their colour where drawn, "Availability
    /// unknown" under their answer where Proton cannot give them.
    fn said_busy(&self) {
        let inner = &self.0;
        let rows = inner.rows.borrow();
        for row in inner.dots.borrow().iter() {
            let said = super::busy::said(&inner.window, &row.email);
            let line = rows.iter().find(|(each, _)| each.eq_ignore_ascii_case(&row.email)).map(|(_, line)| line);
            say_busy(row, &said, line);
        }
        drop(rows);
        self.said_find();
    }

    /// Pressing Find a Time puts the event at the time the line says: the change the time box makes, held with the
    /// people told as it leaves the event.
    fn find_acts(&self) {
        let Some(find) = &self.0.find else { return };
        let weak = Rc::downgrade(&self.0);
        // The event's times changed (the time box, the time zone): the time looked for is as long as the event is now.
        let again = Rc::downgrade(&self.0);
        find.told.replace(Some(Rc::new(move || {
            if let Some(inner) = again.upgrade() {
                People(inner).said_find();
            }
        })));
        find.line.on_press(move |_| {
            let Some(inner) = weak.upgrade() else { return };
            let Some(find) = &inner.find else { return };
            let Some((start, end)) = find.found.borrow().clone() else { return };
            let zone = inner.window.zone_of();
            let read = |text: &str| text.parse::<jiff::civil::DateTime>().ok().and_then(|at| at.to_zoned(zone.clone()).ok());
            if let (Some(start), Some(end)) = (read(&start), read(&end)) {
                (find.apply)(When::Timed { start, end });
            }
        });
    }

    /// Find a Time says the earliest time all invited are free, or why there is none, from the busy times read: shown
    /// once they are, dimmed and saying why where there is no time.
    fn said_find(&self) {
        let inner = &self.0;
        let Some(find) = &inner.find else { return };
        let minutes = match &*find.when.borrow() {
            When::Timed { start, end } => (end.timestamp().as_second() - start.timestamp().as_second()) / 60,
            When::AllDay { .. } => 0,
        };
        let said = if inner.busy_wanted.get() { super::busy::find(&inner.window, &inner.item.event_key(), minutes) } else { None };
        let row = find.line.row();
        match said {
            Some(said) => {
                find.line.set_text(&said.title, &said.said);
                let found = (!said.start.is_empty()).then_some((said.start, said.end));
                row.set_sensitive(found.is_some());
                find.found.replace(found);
                row.set_visible(true);
            }
            None => {
                find.found.replace(None);
                row.set_visible(false);
            }
        }
    }

    /// A person's row: their name, their answer under it, and for the organiser a menu (Make Optional or Required,
    /// Remove), which pressing the row opens too.
    fn row(&self, person: &PersonRow) -> Line {
        let (primary, secondary) = person.words();
        let secondary = match self.0.notes.borrow().get(&person.email.to_lowercase()) {
            Some(note) => format!("{secondary} · “{note}”"),
            None => secondary,
        };
        let icon = if person.organiser { Icon::Named("avatar-default-symbolic", "Organiser") } else { Icon::Named("avatar-default-symbolic", "Invited") };
        let changes = self.0.organizing && !person.organiser;
        // Pressing the row pushes the person's sub-page, their card and the person popover's actions under what they
        // are in this event (DESIGN.md, "The event's pane"); the organiser's menu is the row's own button, the Menu key
        // and Shift+F10.
        let line = Line::new(icon, &primary, Some(&secondary), Does::Opens);
        line.row().update_property(&[gtk::accessible::Property::Label(&format!("{primary}, {secondary}"))]);
        {
            let (weak, person) = (Rc::downgrade(&self.0), person.clone());
            line.on_press(move |line| {
                if let Some(inner) = weak.upgrade() {
                    People(inner).open_page(line, &person);
                }
            });
        }
        self.goes_to_people(line.row().upcast_ref());
        // The organiser's menu: Show or Hide Busy Times for this person first, where their times are drawn (said again
        // as they change, `said_busy`), then Make Optional or Required and Remove.
        let busy_section = changes.then(gio::Menu::new);
        if !person.organiser {
            // The person's colour where their busy times are drawn (`said_busy`).
            let dot = busy_dot();
            line.add_end(&dot);
            self.0.dots.borrow_mut().push(RowDot { email: person.email.clone(), dot, base: secondary.clone(), menu: busy_section.clone() });
        }
        if !changes {
            return line;
        }
        let menu = gio::Menu::new();
        if let Some(section) = &busy_section {
            menu.append_section(None, section);
        }
        let changing = gio::Menu::new();
        menu.append_section(None, &changing);
        let actions = gio::SimpleActionGroup::new();
        {
            let action = gio::SimpleAction::new("busy", None);
            let (weak, email) = (Rc::downgrade(&self.0), person.email.clone());
            action.connect_activate(move |_, _| {
                if let Some(inner) = weak.upgrade() {
                    super::busy::toggle(&inner.window, &email);
                }
            });
            actions.add_action(&action);
        }
        let choices: [(Act, &str, &str); 2] = [
            if person.optional { (Act::Required, "required", "Make Required") } else { (Act::Optional, "optional", "Make Optional") },
            (Act::Remove, "remove", "Remove"),
        ];
        for (act, name, words) in choices {
            changing.append(Some(words), Some(&format!("person.{name}")));
            let action = gio::SimpleAction::new(name, None);
            let (weak, email) = (Rc::downgrade(&self.0), person.email.clone());
            action.connect_activate(move |_, _| {
                let (weak, email) = (weak.clone(), email.clone());
                // Once the menu has closed: the row it hangs off is made again.
                glib::idle_add_local_once(move || {
                    if let Some(inner) = weak.upgrade() {
                        People(inner).act(&email, act);
                    }
                });
            });
            actions.add_action(&action);
        }
        line.row().insert_action_group("person", Some(&actions));
        let button = gtk::MenuButton::builder().icon_name("view-more-symbolic").menu_model(&menu).valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text("Make Optional or Required, Remove").build();
        button.update_property(&[gtk::accessible::Property::Label(&format!("{primary}: options"))]);
        line.add_menu(&button);
        line
    }

    fn act(&self, email: &str, act: Act) {
        let mut now = self.0.people.borrow().clone();
        match act {
            Act::Optional | Act::Required => {
                for invitee in &mut now {
                    if invitee.email.eq_ignore_ascii_case(email) {
                        invitee.optional = matches!(act, Act::Optional);
                    }
                }
            }
            Act::Remove => now.retain(|invitee| !invitee.email.eq_ignore_ascii_case(email)),
        }
        self.change(now);
        let row = self.0.rows.borrow().iter().find(|(each, _)| each.eq_ignore_ascii_case(email)).map(|(_, line)| line.row().clone());
        match row {
            Some(row) => {
                row.grab_focus();
            }
            None => {
                self.0.add.row().grab_focus();
            }
        }
    }

    /// Pushes `person`'s sub-page on the pane (or sheet) holding `line`: their card, what they are in this event, and the
    /// person popover's actions; where `line` is in no pane, the person popover instead.
    fn open_page(&self, line: &Line, person: &PersonRow) {
        let inner = &self.0;
        let host = crate::person_popover::Host::calendar(&inner.window);
        let whom = crate::person_card::Whom {
            name: person.name.clone(),
            address: person.email.clone(),
            user_id: Some(inner.item.user_id.clone()),
            account_name: inner.item.whose.clone(),
        };
        if line.row().ancestor(adw::NavigationView::static_type()).is_none() {
            crate::person_popover::open_person(line.row().upcast_ref(), &host, whom);
            return;
        }
        self.want_busy();
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_start(12).margin_end(12).margin_top(6).margin_bottom(12).build();
        let card = crate::person_card::card(&whom);
        content.append(&card.widget);

        let group = adw::PreferencesGroup::builder().title(words::IN_THIS_EVENT).build();
        let note = inner.notes.borrow().get(&person.email.to_lowercase()).cloned();
        let answer = adw::ActionRow::builder().title(person.answer_words()).build();
        if let Some(note) = &note {
            answer.set_subtitle(&format!("“{note}”"));
        }
        group.add(&answer);
        if self.0.organizing && !person.organiser {
            let optional = adw::SwitchRow::builder().title(words::OPTIONAL).subtitle(words::OPTIONAL_UNDER).active(person.optional).build();
            let (weak, email) = (Rc::downgrade(&self.0), person.email.clone());
            optional.connect_active_notify(move |row| {
                if let Some(inner) = weak.upgrade() {
                    let act = if row.is_active() { Act::Optional } else { Act::Required };
                    People(inner).act_quietly(&email, act);
                }
            });
            group.add(&optional);
        }
        if !person.organiser {
            // Their busy times in the days shown, where the plan has them: said again as they change.
            let busy = adw::ActionRow::builder().title(cera_calendar::busy::BUSY_TIMES).subtitle_lines(0).visible(false).build();
            busy.add_css_class("property");
            let dot = gtk::Label::builder().label("●").css_classes(["cera-glyph"]).valign(gtk::Align::Center).visible(false).build();
            busy.add_prefix(&dot);
            group.add(&busy);
            // Hide Busy Times or Show Busy Times for this person alone, where their times are drawn: the row says the
            // action it does (Enter on it does exactly that).
            let toggle = adw::ButtonRow::builder().visible(false).build();
            let (window_for, email_for) = (inner.window.clone(), person.email.clone());
            toggle.connect_activated(move |_| super::busy::toggle(&window_for, &email_for));
            group.add(&toggle);
            let (window, email, weak_row, weak_dot, weak_toggle) = (inner.window.clone(), person.email.clone(), busy.downgrade(), dot.downgrade(), toggle.downgrade());
            let told: Rc<dyn Fn()> = Rc::new(move || {
                let (Some(busy), Some(dot), Some(toggle)) = (weak_row.upgrade(), weak_dot.upgrade(), weak_toggle.upgrade()) else { return };
                let said = super::busy::said(&window, &email);
                let words = super::busy::sub_page_words(&window, &said);
                busy.set_visible(words.is_some());
                busy.set_subtitle(words.as_deref().unwrap_or_default());
                for class in dot.css_classes() {
                    if class.starts_with("cera-cal-") {
                        dot.remove_css_class(&class);
                    }
                }
                let action = super::busy::toggle_words(&said);
                toggle.set_visible(action.is_some());
                toggle.set_title(action.unwrap_or_default());
                match &said {
                    super::busy::Said::Known { colour: Some(colour), hidden, .. } => {
                        dot.add_css_class(&super::style::class(colour));
                        dot.set_label(dot_glyph(*hidden));
                        dot.set_visible(true);
                    }
                    _ => dot.set_visible(false),
                }
            });
            told();
            inner.page_told.replace(Some(told));
        }
        content.append(&group);

        // The person popover's actions, as a name has them everywhere, once the stores say whether they are a contact.
        let actions = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        content.append(&actions);
        {
            let (card, actions, host_read, whom_read) = (card.clone(), actions.clone(), host.clone(), whom.clone());
            crate::person_popover::read_facts(&host, &whom, move |facts| {
                card.fill(&facts);
                let (host, whom, anchor) = (host_read.clone(), whom_read.clone(), actions.downgrade());
                let list = crate::person_popover::actions(&whom_read, facts.in_contacts(), move |id| {
                    if let Some(anchor) = anchor.upgrade() {
                        crate::person_popover::act_in(&host, anchor.upcast_ref(), id, &whom, None);
                    }
                });
                actions.append(&list);
            });
        }
        if self.0.organizing && !person.organiser && !inner.item.occurrence.cancelled {
            // Destructive, so last and in a group of its own. The class is added, never set: setting the list would
            // take away the row's own `button` class, and with it the look of a button row.
            let remove = adw::ButtonRow::builder().title(words::REMOVE_FROM_EVENT).build();
            remove.add_css_class("destructive-action");
            let (weak, email) = (Rc::downgrade(&self.0), person.email.clone());
            remove.connect_activated(move |row| {
                let nav = row.ancestor(adw::NavigationView::static_type()).and_downcast::<adw::NavigationView>();
                if let Some(inner) = weak.upgrade() {
                    let this = People(inner);
                    // Back first: the row it came from is made again without them.
                    if let Some(nav) = nav {
                        nav.pop();
                    }
                    let email = email.clone();
                    glib::idle_add_local_once(move || this.act(&email, Act::Remove));
                }
            });
            let foot = adw::PreferencesGroup::builder().margin_top(12).build();
            foot.add(&remove);
            content.append(&foot);
        }
        let title = person.words().0;
        if let Some(page) = super::pane::push(line.row(), &title, &content) {
            let weak = Rc::downgrade(&self.0);
            page.connect_hidden(move |_| {
                if let Some(inner) = weak.upgrade() {
                    inner.page_told.replace(None);
                }
            });
        }
    }

    /// [`Self::act`] from a sub-page's switch: the rows said again, the focus left where it is.
    fn act_quietly(&self, email: &str, act: Act) {
        let mut now = self.0.people.borrow().clone();
        for invitee in &mut now {
            if invitee.email.eq_ignore_ascii_case(email) {
                invitee.optional = matches!(act, Act::Optional);
            }
        }
        self.change(now);
    }

    /// The people changed to `now`: kept or held, the rows said again. The first people added to an event with none,
    /// where Proton's Add Proton Meet Links Automatically is on, give it a link with the change.
    fn change(&self, now: Vec<Invitee>) {
        let inner = &self.0;
        let before = inner.people.replace(now.clone());
        if before == now {
            return;
        }
        let automatic = inner.window.calendar_settings_of(&inner.item.user_id).is_some_and(|settings| settings.meet_links_automatically);
        let has_link = inner.item.occurrence.conference || inner.item.occurrence.link.is_some();
        if before.is_empty() && !now.is_empty() && automatic && !has_link {
            inner.pending.adds_meet.set(true);
        }
        let said = format!("Changed the people of “{}”", title_of(&inner.item));
        inner.pending.people_after.replace(Some(now.iter().map(|invitee| invitee.email.clone()).collect()));
        popover::save(&inner.window, &inner.item, &inner.pending, cera_calendar::pane::PEOPLE_CHANGED, said, move |fields| fields.attendees = now);
        self.show();
        // Someone added is going to the people: busy times for them too.
        if inner.busy_wanted.get() || inner.people.borrow().len() > before.len() {
            self.want_busy();
        }
    }

    /// People picked in Add People or dragged from Contacts: each invited, unless the event invites them already.
    fn add_people(&self, picked: Vec<cera_core::recipients::Address>) {
        let inner = &self.0;
        let mut now = inner.people.borrow().clone();
        for address in picked {
            if now.iter().any(|invitee| invitee.email.eq_ignore_ascii_case(&address.email)) {
                continue;
            }
            if !address.name.is_empty() {
                inner.names.borrow_mut().insert(address.email.to_lowercase(), address.name.clone());
            }
            now.push(Invitee::new(address.email));
        }
        self.change(now);
    }

    /// Add People: a field in the line's place, completed from the account's contacts; each person picked is added and
    /// the field waits for the next. Contacts dragged from the Contacts window onto the people are added as well.
    fn add_editor(&self) {
        if self.0.organizing {
            let weak = Rc::downgrade(&self.0);
            super::with_mail::take_contacts(self.0.add.row().upcast_ref(), move |picked| {
                if let Some(inner) = weak.upgrade() {
                    People(inner).add_people(picked);
                }
            });
        }
        let weak = Rc::downgrade(&self.0);
        self.0.add.edits_with(move |line| {
            let inner = weak.upgrade().expect("the pane is open");
            let field = crate::composer::recipients::Recipients::attendees(cera_calendar::new_card::ADD_PEOPLE, &[]);
            field.set_account(&inner.item.user_id);
            field.set_suggestions(super::quick::suggestions_for(&inner.item.user_id));
            {
                let weak = Rc::downgrade(&inner);
                field.hand_on(move |picked| {
                    if let Some(inner) = weak.upgrade() {
                        People(inner).add_people(picked);
                    }
                });
            }
            line.closes_on_return(field.entry());
            let focus: gtk::Widget = field.entry().clone().upcast();
            let widget = field.widget().clone();
            Editor { widget, focus, commit: Box::new(move || field.finish()) }
        });
        super::quick::load_contacts(&self.0.window);
    }
}

struct RemindersInner {
    window: CalendarWindow,
    item: Item,
    pending: Pending,
    lines: Lines,
    /// The Reminders line above the rows: "From the calendar" under it while they are the calendar's.
    head: Line,
    all_day: bool,
    /// The event's own (none: the calendar's), and the calendar's.
    own: RefCell<Option<Vec<Reminder>>>,
    calendars: RefCell<Option<CalendarDetails>>,
    rows: RefCell<Vec<Line>>,
    add: Line,
    use_calendars: Line,
}

/// The reminders' rows in the pane.
#[derive(Clone)]
pub struct Reminders(Rc<RemindersInner>);

impl Reminders {
    /// The rows of `item`'s reminders under `head`, appended to `lines`, filled once read (`fill`).
    pub fn new(window: &CalendarWindow, item: &Item, pending: &Pending, lines: &Lines, head: &Line) -> Self {
        let add = Line::new(Icon::Named("list-add-symbolic", words::ADD_REMINDER), words::ADD_REMINDER, None, Does::Acts);
        add.set_hint(true);
        lines.append(&add);
        let use_calendars = Line::new(Icon::Named("edit-undo-symbolic", words::USE_CALENDARS), words::USE_CALENDARS, None, Does::Acts);
        use_calendars.set_hint(true);
        use_calendars.row().set_visible(false);
        lines.append(&use_calendars);
        let this = Reminders(Rc::new(RemindersInner {
            window: window.clone(),
            item: item.clone(),
            pending: Rc::clone(pending),
            lines: lines.clone(),
            head: head.clone(),
            all_day: matches!(item.occurrence.occurrence.when, When::AllDay { .. }),
            own: RefCell::default(),
            calendars: RefCell::default(),
            rows: RefCell::default(),
            add,
            use_calendars,
        }));
        {
            let weak = Rc::downgrade(&this.0);
            this.0.add.on_press(move |_| {
                let Some(inner) = weak.upgrade() else { return };
                let this = Reminders(inner);
                let mut now = this.shown();
                // The first of the choices, as the form had it: ten minutes before, or the day before at nine.
                now.push(Reminder { minutes_before: if this.0.all_day { ALL_DAY_REMINDERS[1] } else { 10 }, by_email: false });
                this.change(Some(now));
                if let Some(line) = this.0.rows.borrow().last() {
                    line.press();
                }
            });
        }
        {
            let weak = Rc::downgrade(&this.0);
            this.0.use_calendars.on_press(move |_| {
                if let Some(inner) = weak.upgrade() {
                    let this = Reminders(inner);
                    this.change(None);
                    this.0.add.row().grab_focus();
                }
            });
        }
        this.show();
        this
    }

    /// The event's own reminders (none: the calendar's) and the calendar's, once read.
    pub fn fill(&self, own: Option<Vec<Reminder>>, calendars: Option<CalendarDetails>) {
        if self.0.pending.holds() {
            return;
        }
        self.0.own.replace(own);
        self.0.calendars.replace(calendars);
        self.show();
    }

    /// The reminders shown: the event's own, else the calendar's.
    fn shown(&self) -> Vec<Reminder> {
        let inner = &self.0;
        match &*inner.own.borrow() {
            Some(own) => own.clone(),
            None => inner.calendars.borrow().as_ref().map(|calendar| if inner.all_day { calendar.all_day_reminders.clone() } else { calendar.timed_reminders.clone() }).unwrap_or_default(),
        }
    }

    fn change(&self, now: Option<Vec<Reminder>>) {
        let inner = &self.0;
        let before = inner.own.replace(now.clone());
        if before == now {
            return;
        }
        // An invitation's reminders are the person's alone: set at once, with Undo, no one told.
        if super::edit::owns_copy(&inner.item) {
            super::edit::set_own_reminders(&inner.window, &inner.item, now);
            self.show();
            return;
        }
        let said = format!("Changed the reminders of “{}”", title_of(&inner.item));
        popover::save(&inner.window, &inner.item, &inner.pending, cera_calendar::pane::REMINDERS_CHANGED, said, move |fields| fields.reminders = now);
        self.show();
    }

    fn show(&self) {
        let inner = &self.0;
        for line in inner.rows.take() {
            inner.lines.remove(&line);
        }
        let own = inner.own.borrow().is_some();
        let shown = self.shown();
        let owns = super::edit::owns_copy(&inner.item);
        if !own && inner.calendars.borrow().is_none() {
            // The calendar's own are not held yet: said so, never "No reminders".
            inner.head.set_text(words::FROM_CALENDAR_UNKNOWN, if owns { cera_calendar::invitee::YOURS_TO_SET } else { "" });
        } else {
            let under = if own { "" } else { words::FROM_CALENDAR };
            let under = if owns { cera_calendar::invitee::with_yours_to_set(under) } else { under.to_owned() };
            inner.head.set_text(if shown.is_empty() { words::NO_REMINDERS } else { words::REMINDERS }, &under);
        }
        let mut made = Vec::new();
        for (at, reminder) in shown.iter().enumerate() {
            let line = self.row(at, *reminder);
            inner.lines.insert_before(&line, &inner.add);
            made.push(line);
        }
        inner.rows.replace(made);
        inner.use_calendars.row().set_visible(own);
    }

    /// A reminder's row: in words, pressed its time and kind as two menus, with Remove at its end.
    fn row(&self, at: usize, reminder: Reminder) -> Line {
        let all_day = self.0.all_day;
        let said = reminder_words(reminder.minutes_before, all_day, clock);
        let line = Line::new(Icon::None, &said, Some(if reminder.by_email { "By email" } else { "Notification" }), Does::Edits);
        let remove = gtk::Button::builder().icon_name("user-trash-symbolic").valign(gtk::Align::Center).css_classes(["flat", "cera-discard"]).tooltip_text("Remove").build();
        remove.update_property(&[gtk::accessible::Property::Label("Remove Reminder")]);
        {
            let weak = Rc::downgrade(&self.0);
            remove.connect_clicked(move |_| {
                let Some(inner) = weak.upgrade() else { return };
                let this = Reminders(inner);
                let mut now = this.shown();
                if at < now.len() {
                    now.remove(at);
                }
                // Once the click is done: its row goes.
                glib::idle_add_local_once(move || {
                    this.change(Some(now));
                    this.0.add.row().grab_focus();
                });
            });
        }
        line.add_end(&remove);
        let weak = Rc::downgrade(&self.0);
        line.edits_with(move |line| {
            let mut choices: Vec<i64> = if all_day { ALL_DAY_REMINDERS.to_vec() } else { TIMED_REMINDERS.to_vec() };
            if !choices.contains(&reminder.minutes_before) {
                choices.push(reminder.minutes_before);
                choices.sort_unstable();
            }
            let named: Vec<String> = choices.iter().map(|minutes| reminder_words(*minutes, all_day, clock)).collect();
            let choice = gtk::DropDown::from_strings(&named.iter().map(String::as_str).collect::<Vec<_>>());
            popover::shrinks(&choice);
            choice.set_hexpand(true);
            choice.set_selected(choices.iter().position(|minutes| *minutes == reminder.minutes_before).unwrap_or(0) as u32);
            choice.update_property(&[gtk::accessible::Property::Label("When")]);
            let kind = gtk::DropDown::from_strings(&["Notification", "By email"]);
            kind.set_selected(u32::from(reminder.by_email));
            kind.update_property(&[gtk::accessible::Property::Label("How")]);
            let fields = gtk::Box::builder().spacing(6).build();
            fields.append(&choice);
            fields.append(&kind);
            let (weak, line, typed_choice, typed_kind) = (weak.clone(), line.clone(), choice.clone(), kind.clone());
            Editor {
                widget: fields.upcast(),
                focus: choice.upcast(),
                commit: Box::new(move || {
                    let chosen = Reminder { minutes_before: choices.get(typed_choice.selected() as usize).copied().unwrap_or(0), by_email: typed_kind.selected() == 1 };
                    line.set_text(&reminder_words(chosen.minutes_before, all_day, clock), if chosen.by_email { "By email" } else { "Notification" });
                    if chosen == reminder {
                        return;
                    }
                    let Some(inner) = weak.upgrade() else { return };
                    let this = Reminders(inner);
                    let mut now = this.shown();
                    if let Some(kept) = now.get_mut(at) {
                        *kept = chosen;
                    }
                    glib::idle_add_local_once(move || this.change(Some(now)));
                }),
            }
        });
        line
    }
}

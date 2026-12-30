//! An event's card (DESIGN.md, "The event line" and "Making and changing events"), opened by a click or Return on an
//! event: a popover beside it, or under 600sp a bottom sheet. It is read first: the title as a heading, then one line
//! each, made of the event line (`line`), for when (a sentence: the day, the times, the length and the repeat in
//! words, with the event's own zone where it differs), the meeting (Join while it is on offer, `meet::card_line`), the
//! place, the calendar, the invitees ("Jane Doe, John Smith and 3 others", their answers counted), the reminders in
//! words, the notes, and the marks of a booked or waiting event. Nothing is selected and nothing is a field until a
//! line is pressed: the focus starts on the heading, so a key typed to do something else replaces nothing. A line with
//! no mark edits in place (the title, when, the place, the calendar, the notes), a line ending in "›" opens the full
//! form at that group (the invitees, the reminders; for an invitation the invitees open their list in the card). Each
//! change is saved as its line closes, through the core (a one-off at once, with Undo); one that repeats or has
//! invitees keeps its changes until the card closes and asks once. What it keeps is said at its foot ("Not sent yet:
//! the time and the place", with Send Update…), the time kept shows on the grid where it puts the event, and Escape
//! closes the card letting it all go; any other way of leaving it asks to send it.
//!
//! At its top end Edit… (the full form) and the event's menu (`event_menu::card_menu`: the right click's list without
//! what the card shows). For an invitation the answer comes first, under the title, as Accept, Maybe and Decline, and
//! the lines read only; one that cannot be changed says why at its foot. The arrows go from line to line, Tab to Edit…
//! and the menu, Escape closes a line's field and then the card, the focus going back to the event in the grid; with
//! no field open, the event's keys act on it as in the grid (Delete, Ctrl+D, Ctrl+C, Ctrl+J, Ctrl+E). Opening and
//! reading it asks Proton nothing: what it says beyond the grid's occurrence (the repeat in words, the reminders) is
//! read from the store, and the calendar's own reminders only where the core keeps them (`tests/core/guard.rs`).
//!
//! While it is open the grid goes on being drawn, so a change shows on it at once, and the card follows its event
//! there (`following`). A card opened at something other than the event's tile in the grid (an agenda's row, the
//! bottom sheet) has the view wait to be drawn again instead (`CalendarWindow::set_editing`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::recurrence::When;
use cera_core::calendar::EventFields;
use cera_core::invitations::Answer;
use gtk::glib;

use super::answers::ANSWERS;
use super::form::WhenEditor;
use super::line::{Does, Editor, Icon, Line, Lines, WIDTH};
use super::views::{clock, short_day, title_of};
use super::{CalendarWindow, Item, answers, edit, following};
use crate::tasks;

/// Under this width (in sp) the card is a bottom sheet, as a popover would not fit.
const SHEET_BELOW: f64 = 600.0;
/// The room the heading leaves at its end for Edit… and the menu.
const HEAD_BUTTONS: i32 = 112;
/// The notes read in the card are cut at this many lines; pressed, they show whole in their field.
const NOTES_LINES: i32 = 4;

/// The event's own zone, where it differs from the person's: "09:00 to 10:00 in New York", its day where that differs;
/// for `when`, the times the card shows (changed in it, they are read in the event's zone all the same).
fn other_zone(item: &Item, when: &When, zone: &jiff::tz::TimeZone) -> Option<String> {
    let When::Timed { start: kept, .. } = &item.occurrence.occurrence.when else { return None };
    let When::Timed { start, end } = when else { return None };
    let own = kept.time_zone();
    if own.iana_name().is_none() || super::views::same_zone(own, zone) {
        return None;
    }
    let start = &start.with_time_zone(own.clone());
    let name = own.iana_name().unwrap_or_default().replace('_', " ");
    let name = name.rsplit('/').next().unwrap_or(&name).to_owned();
    let day = if start.date() == start.with_time_zone(zone.clone()).date() { String::new() } else { format!("{}, ", short_day(start.date())) };
    Some(format!("{day}{} to {} in {name}", clock(start.time()), clock(end.with_time_zone(own.clone()).time())))
}

/// The When line's two lines for `when`: the day, then the times, the length, the repeat (`repeat`, its words once
/// read) and the event's own zone where it differs.
fn when_words(item: &Item, when: &When, zone: &jiff::tz::TimeZone, repeat: Option<&str>) -> (String, String) {
    let today = jiff::Zoned::now().with_time_zone(zone.clone()).date();
    let (day, mut times) = cera_calendar::card::when_lines(when, zone, today, clock);
    if item.occurrence.recurring || item.occurrence.changed_occurrence {
        times = format!("{times} · {}", cera_calendar::card::repeat_tail(repeat));
    }
    if let Some(there) = other_zone(item, when, zone) {
        times = format!("{times}\n{there}");
    }
    (day, times)
}

/// A person's name as an event's lines say it, met in the account `user_id`: the card's name where their address is on
/// one (`cera_core::card_names`), else the name the event gives, else their address.
pub(super) fn shown_name(user_id: &str, person: &cera_core::invitations::Person) -> String {
    let name = crate::card_names::get().name(Some(user_id), person.name.as_deref().unwrap_or_default(), &person.email);
    if name.is_empty() { person.email.clone() } else { name }
}

/// "Organised by Anna", the name a flat button opening the organiser's popover; none for an event with no organiser.
/// The event's form says it so.
pub(super) fn organised_by(window: &CalendarWindow, item: &Item) -> Option<gtk::Box> {
    let organizer = item.occurrence.organizer.as_ref()?;
    let by = gtk::Box::builder().spacing(6).build();
    by.append(&gtk::Label::builder().label("Organised by").xalign(0.0).build());
    by.append(&person_button(&crate::person_popover::Host::calendar(window), item, organizer, &shown_name(&item.user_id, organizer), None));
    Some(by)
}

/// A flat button saying `words` (and `answer` dimmed after them) that opens `person`'s popover, met in `item`'s
/// account.
fn person_button(host: &crate::person_popover::Host, item: &Item, person: &cera_core::invitations::Person, words: &str, answer: Option<&str>) -> gtk::Button {
    let content = gtk::Box::builder().spacing(8).build();
    content.append(&gtk::Label::builder().label(words).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(30).build());
    if let Some(answer) = answer {
        content.append(&gtk::Label::builder().label(answer).xalign(0.0).css_classes(["dimmed"]).build());
    }
    let button = crate::person_popover::button_in(host, Some(&item.user_id), item.whose.as_deref(), person.name.as_deref().unwrap_or_default(), &person.email, &content);
    button.set_halign(gtk::Align::Start);
    button.add_css_class("cera-person");
    if let Some(answer) = answer {
        button.update_property(&[gtk::accessible::Property::Description(answer)]);
    }
    button
}

/// An attendee's answer, as the list of them says it.
fn short_answer(answer: Option<Answer>) -> &'static str {
    match answer {
        Some(Answer::Yes) => "going",
        Some(Answer::Maybe) => "maybe",
        Some(Answer::No) => "not going",
        None => "not answered",
    }
}

/// The card holding `widget`, closed: its popover, or its bottom sheet.
pub(super) fn close_popover(widget: &impl IsA<gtk::Widget>) {
    if let Some(popover) = widget.ancestor(gtk::Popover::static_type()).and_downcast::<gtk::Popover>() {
        // A menu of the card's own (the meeting's, the event's) closes the card it hangs in.
        let card = popover.ancestor(gtk::Popover::static_type()).and_downcast::<gtk::Popover>().filter(|_| popover.is::<gtk::PopoverMenu>());
        match card {
            Some(card) => card.popdown(),
            None => popover.popdown(),
        }
        return;
    }
    if let Some(sheet) = widget.ancestor(adw::Dialog::static_type()).and_downcast::<adw::Dialog>() {
        sheet.close();
    }
}

/// Accept, Maybe and Decline as one toggle group, the answer given chosen: choosing another sends it, and the card
/// closes (a declined event leaves the grid unless Show Declined Events is on).
fn answer_buttons(window: &CalendarWindow, item: &Item, given: Option<Answer>) -> adw::ToggleGroup {
    let group = adw::ToggleGroup::builder().hexpand(true).build();
    group.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label("Your answer")]);
    for (answer, words) in ANSWERS {
        group.add(adw::Toggle::builder().name(name_of(answer)).label(words).build());
    }
    group.set_active_name(given.map(name_of));
    let (window, item) = (window.clone(), item.clone());
    group.connect_active_name_notify(move |group| {
        let Some(chosen) = group.active_name().and_then(|name| ANSWERS.iter().map(|(answer, _)| *answer).find(|answer| name_of(*answer) == name)) else { return };
        if Some(chosen) == item.occurrence.invited.and_then(|invited| invited.answer) {
            return;
        }
        close_popover(group);
        let Some(open) = edit::account(&window, &item.user_id) else { return };
        answers::answer_telling(open, item.calendar.clone(), item.occurrence.event_id.clone(), (title_of(&item), answers::organiser_of(&item)), chosen, |_| {});
    });
    group
}

fn name_of(answer: Answer) -> &'static str {
    match answer {
        Answer::Yes => "yes",
        Answer::Maybe => "maybe",
        Answer::No => "no",
    }
}

/// Opens `item`'s card pointing at `at`, at the person's click or key in the window.
pub fn show(window: &CalendarWindow, item: &Item, at: &gtk::Widget) {
    open(window, item, at, true);
}

/// Opens `item`'s card with no click or key of the person's in Cera to open it from: a notification's click, the
/// tray's menu, Go To. A popover that closes at a click outside asks the compositor for a grab, which on Wayland needs
/// the app's own last input, and after a click on GNOME Shell's banner Cera has none: the Shell closes such a popover
/// at once. So this one asks for no grab, and closes itself at Escape or at a click elsewhere in the window.
pub fn show_unasked(window: &CalendarWindow, item: &Item, at: &gtk::Widget) {
    let Some(popover) = open(window, item, at, false) else { return };
    let keys = gtk::EventControllerKey::new();
    {
        let popover = popover.downgrade();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key != gtk::gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            glib::Propagation::Stop
        });
    }
    popover.add_controller(keys);
    let outside = gtk::GestureClick::builder().propagation_phase(gtk::PropagationPhase::Capture).button(0).build();
    {
        let popover = popover.downgrade();
        outside.connect_pressed(move |gesture, _, _, _| {
            let Some(popover) = popover.upgrade() else { return };
            // A press in the popover's own surface is the popover's.
            let surface = gesture.current_event().and_then(|event| event.surface());
            if surface.is_some() && surface == popover.native().and_then(|native| native.surface()) {
                return;
            }
            popover.popdown();
        });
    }
    let root = window.window().clone();
    root.add_controller(outside.clone());
    popover.connect_closed(move |_| root.remove_controller(&outside));
}

/// `card` as a bottom sheet's content: in a scrolled window that grows to the card's height and no further than the
/// sheet has, so a short window (or text zoomed) scrolls the card instead of cutting it at the foot.
pub(super) fn sheet_content(card: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder().child(card).hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).build()
}

/// The window is narrower than a popover would fit in: the card is a bottom sheet.
pub(super) fn narrow(window: &CalendarWindow) -> bool {
    let root = window.window();
    // sp follow the text's scale, as libadwaita's breakpoints read them.
    // (A display that gives no resolution, as a test's does, is the usual 96.)
    let dpi = root.settings().gtk_xft_dpi();
    let scale = if dpi > 0 { f64::from(dpi) / (96.0 * 1024.0) } else { 1.0 };
    let width = f64::from(root.width());
    width > 0.0 && width / scale.max(0.1) < SHEET_BELOW
}

fn open(window: &CalendarWindow, item: &Item, at: &gtk::Widget, autohide: bool) -> Option<gtk::Popover> {
    window.select(Some(item.key()));
    let pending: Pending = Rc::default();
    let card = Card::new(window, item, &pending);
    let sheet = narrow(window);
    // A card on the event's tile follows it as the grid is drawn; any other waits for the grid.
    let follows = !sheet && window.inner_button(&item.key()).as_ref() == Some(at);
    if !follows {
        window.set_editing(true);
    }
    // Leaving the card: a field still open keeps what was typed, what waited goes as one change (or, left with Escape,
    // goes), and the focus goes back to the event in the grid.
    let finish = {
        let (window, item, pending, lines, at) = (window.clone(), item.clone(), Rc::clone(&pending), card.lines.clone(), at.downgrade());
        move || {
            lines.close_editors();
            let held = !pending.changes.borrow().is_empty();
            let changes = to_commit(&pending);
            let tile = following::stop(&window);
            window.set_editing(false);
            match changes {
                Some(changes) => {
                    let said = format!("Changed “{}”", title_of(&item));
                    edit::change(&window, &item, "Change", said, false, move |fields| {
                        for change in changes {
                            change(fields);
                        }
                    });
                }
                None if held => window.toast(&format!("“{}” is as it was: the change was let go", title_of(&item))),
                None => {}
            }
            let (window, key, at) = (window.clone(), item.key(), tile.or_else(|| at.upgrade()));
            glib::idle_add_local_once(move || give_back_focus(&window, &key, at));
        }
    };
    if sheet {
        let sheet = adw::Dialog::builder().child(&sheet_content(&card.content)).title(title_of(item)).presentation_mode(adw::DialogPresentationMode::BottomSheet).build();
        {
            let sheet = sheet.downgrade();
            window.editing_for(&item.user_id, move || {
                if let Some(sheet) = sheet.upgrade() {
                    sheet.close();
                }
            });
        }
        sheet.connect_closed(move |_| finish());
        sheet.present(Some(window.window()));
        card.focus_start();
        window.focus_without_ring_after_pointer();
        return None;
    }
    let popover = gtk::Popover::builder().child(&card.content).position(side_of(window, at)).autohide(autohide).css_classes(["cera-card"]).build();
    if follows {
        popover.set_parent(&following::start(window, item, at, &popover));
    } else {
        popover.set_parent(at);
    }
    {
        let popover = popover.downgrade();
        window.editing_for(&item.user_id, move || {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
        });
    }
    popover.connect_closed(move |popover| {
        finish();
        let popover = popover.clone();
        glib::idle_add_local_once(move || popover.unparent());
    });
    popover.popup();
    card.focus_start();
    window.focus_without_ring_after_pointer();
    Some(popover)
}

/// The focus back on the event `key` in the grid once its card has closed (the view may have been drawn again with a
/// new button for it), else on `at`, the widget it was opened at; never left on a day's header.
fn give_back_focus(window: &CalendarWindow, key: &str, at: Option<gtk::Widget>) {
    // A dialog the card's act opened (the form, a question) keeps the focus.
    let elsewhere = gtk::Window::list_toplevels().into_iter().filter_map(|toplevel| toplevel.downcast::<gtk::Window>().ok()).any(|toplevel| toplevel.is_active() && toplevel != *window.window().upcast_ref::<gtk::Window>());
    if elsewhere || window.window().visible_dialog().is_some() {
        return;
    }
    let button = window.inner_button(key).filter(|button| button.is_mapped());
    if let Some(button) = button.or(at.filter(|at| at.is_mapped())) {
        button.grab_focus();
    }
}

/// Where the popover goes about `at`: to its right, else its left, where either has room for it; below it (GTK moves it
/// above near the window's bottom) where the event spans the grid, as one does in Day, where neither side has room and
/// a popover placed to a side was never shown.
fn side_of(window: &CalendarWindow, at: &gtk::Widget) -> gtk::PositionType {
    let root = window.window();
    match at.compute_bounds(root) {
        Some(bounds) => side(f64::from(bounds.x()), f64::from(root.width()) - f64::from(bounds.x() + bounds.width())),
        None => gtk::PositionType::Right,
    }
}

/// The side of an event the popover goes to, from the room left and right of the event in the window.
fn side(left: f64, right: f64) -> gtk::PositionType {
    // The card's width, its margins and the arrow.
    let needs = f64::from(WIDTH) + 40.0;
    if right >= needs {
        gtk::PositionType::Right
    } else if left >= needs {
        gtk::PositionType::Left
    } else {
        gtk::PositionType::Bottom
    }
}

/// A change to an event's fields, waiting for the card to close.
type Change = Box<dyn FnOnce(&mut EventFields)>;
type Pending = Rc<Held>;

/// What the card keeps of an event that repeats or has invitees until it closes and asks once: the changes, each with
/// what it changes ("the time"), and the line at the card's foot saying so.
#[derive(Default)]
struct Held {
    changes: RefCell<Vec<(&'static str, Change)>>,
    /// Escape closed the card: what it keeps goes.
    discard: Cell<bool>,
    /// The line at the card's foot, and its words.
    line: RefCell<Option<(gtk::Box, gtk::Label)>>,
}

/// Saves `change` (of `what`, "the time") now, for a one-off event with no invitees; else keeps it for the card's
/// close, saying so at its foot. True where it is kept.
fn save(window: &CalendarWindow, item: &Item, pending: &Pending, what: &'static str, said: String, change: impl FnOnce(&mut EventFields) + 'static) -> bool {
    let asks = item.occurrence.recurring || item.occurrence.changed_occurrence || !item.occurrence.attendees.is_empty();
    if asks {
        pending.changes.borrow_mut().push((what, Box::new(change)));
        if let Some((line, words)) = pending.line.borrow().as_ref() {
            words.set_label(&held_words(item, &pending.changes.borrow()));
            line.set_visible(true);
        }
    } else {
        edit::change(window, item, "Change", said, false, change);
    }
    asks
}

/// What the held line says: "Not sent yet: the time and the place" for an event with invitees, "Not saved yet: the
/// title" for one that repeats.
fn held_words(item: &Item, changes: &[(&'static str, Change)]) -> String {
    let mut named: Vec<&str> = Vec::new();
    for (what, _) in changes {
        if !named.contains(what) {
            named.push(what);
        }
    }
    let list = match named.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    let state = if item.occurrence.attendees.is_empty() { "Not saved yet" } else { "Not sent yet" };
    format!("{state}: {list}")
}

/// The line at the card's foot, hidden until the card keeps a change: what it keeps, that Escape lets it go, and Send
/// Update… (Save… for an event with no invitees), which closes the card and so asks to send it.
fn held_line(item: &Item, pending: &Pending) -> gtk::Box {
    let line = gtk::Box::builder().spacing(8).margin_start(8).margin_end(4).margin_top(2).margin_bottom(4).visible(false).css_classes(["cera-held"]).build();
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
    let words = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["heading"]).build();
    texts.append(&words);
    texts.append(&gtk::Label::builder().label("Escape lets it go; leaving the card asks to send it").xalign(0.0).wrap(true).css_classes(["dimmed", "caption"]).build());
    line.append(&texts);
    let send = gtk::Button::builder().label(if item.occurrence.attendees.is_empty() { "Save…" } else { "Send Update…" }).valign(gtk::Align::Center).build();
    send.connect_clicked(close_popover);
    line.append(&send);
    line.update_property(&[gtk::accessible::Property::Label("Changes not sent yet")]);
    pending.line.replace(Some((line.clone(), words)));
    line
}

/// Escape reached the card, no field open: it closes, letting what it keeps go.
fn escape_lets_go(pending: &Pending, key: gtk::gdk::Key) -> glib::Propagation {
    if key == gtk::gdk::Key::Escape && !pending.changes.borrow().is_empty() {
        pending.discard.set(true);
    }
    // The card's own Escape closes it.
    glib::Propagation::Proceed
}

/// The changes the card kept, to be sent as it closes; none where Escape closed it.
fn to_commit(pending: &Pending) -> Option<Vec<Change>> {
    let changes: Vec<Change> = pending.changes.borrow_mut().drain(..).map(|(_, change)| change).collect();
    if let Some((line, _)) = pending.line.borrow().as_ref() {
        line.set_visible(false);
    }
    (!changes.is_empty() && !pending.discard.get()).then_some(changes)
}

/// The event's keys the card takes while no field is open, from the core's table, as the grid takes them.
const CARD_KEYS: &[&str] = &["delete-event", "duplicate-event", "copy-event", "join-meeting", "edit-event"];

/// The card: its content, its lines and its heading.
struct Card {
    content: gtk::Box,
    lines: Lines,
    heading: Line,
}

impl Card {
    /// Where the focus starts: the title's line, never in a field, so a key typed to do something else replaces
    /// nothing.
    fn focus_start(&self) {
        self.heading.row().grab_focus();
    }

    fn new(window: &CalendarWindow, item: &Item, pending: &Pending) -> Self {
        let editable = edit::editable(item);
        let can = editable.is_ok();
        let zone = window.zone_of();
        let occurrence = &item.occurrence;
        let lines = Lines::new("Event");
        // The title as it now is, for what the toasts say.
        let named = Rc::new(RefCell::new(title_of(item)));

        // The heading: the title, which edits in place.
        let heading = Line::new(Icon::None, &title_of(item), None, if can { Does::Edits } else { Does::Reads });
        heading.row().add_css_class("cera-line-heading");
        heading.primary().add_css_class("title-2");
        heading.primary().set_margin_end(HEAD_BUTTONS);
        if occurrence.cancelled {
            heading.primary().add_css_class("dimmed");
        }
        if can {
            let (window, item, pending, named) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(&named));
            heading.edits_with(move |line| {
                let entry = gtk::Entry::builder().text(named.borrow().as_str()).placeholder_text("Title").hexpand(true).css_classes(["cera-new-title"]).build();
                entry.update_property(&[gtk::accessible::Property::Label("Title")]);
                entry.set_margin_end(HEAD_BUTTONS - 8);
                line.closes_on_return(&entry);
                let (window, item, pending, named, line, typed) = (window.clone(), item.clone(), Rc::clone(&pending), Rc::clone(&named), line.clone(), entry.clone());
                Editor {
                    widget: entry.clone().upcast(),
                    focus: entry.upcast(),
                    commit: Box::new(move || {
                        let now = typed.text().trim().to_owned();
                        let shown = if now.is_empty() { "(No Title)".to_owned() } else { now.clone() };
                        if shown != *named.borrow() {
                            named.replace(shown.clone());
                            let said = format!("Renamed to “{now}”");
                            save(&window, &item, &pending, "the title", said, move |fields| fields.title = now);
                        }
                        line.set_text(&shown, "");
                    }),
                }
            });
        }
        lines.append(&heading);

        // An invitation's answer first, under the title.
        let answering = occurrence.invited.filter(|_| !occurrence.cancelled);
        if let Some(invited) = answering {
            lines.append_widget(&answer_buttons(window, item, invited.answer));
        }
        if occurrence.cancelled {
            lines.append(&Line::new(Icon::Named("dialog-information-symbolic", "Cancelled"), "Cancelled by the organiser", None, Does::Reads));
        }

        // When.
        let when_now = Rc::new(RefCell::new(occurrence.occurrence.when.clone()));
        let repeat_words: Rc<RefCell<Option<String>>> = Rc::default();
        let (day, times) = when_words(item, &when_now.borrow(), &zone, None);
        let when_line = Line::new(Icon::Named("preferences-system-time-symbolic", "When"), &day, Some(&times), if can { Does::Edits } else { Does::Reads });
        if can {
            let (window, item, pending, named, when_now, repeat_words) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(&named), Rc::clone(&when_now), Rc::clone(&repeat_words));
            when_line.edits_with(move |line| {
                let editor = WhenEditor::new(&when_now.borrow(), &window.zone_of()).compact();
                {
                    let (window, item, pending, named, when_now) = (window.clone(), item.clone(), Rc::clone(&pending), Rc::clone(&named), Rc::clone(&when_now));
                    editor.on_changed(move |when| {
                        when_now.replace(when.clone());
                        let when = when.clone();
                        let said = format!("Moved “{}”", named.borrow());
                        let shown = when.clone();
                        if save(&window, &item, &pending, "the time", said, move |fields| fields.when = when.into()) {
                            following::hold(&window, Some((shown, named.borrow().clone(), item.calendar.color.clone())));
                        }
                    });
                }
                for entry in [&editor.start_time, &editor.end_time] {
                    line.closes_on_return(entry);
                }
                let fields = when_editor(&editor);
                let (window, item, when_now, repeat_words, line, editor) = (window.clone(), item.clone(), Rc::clone(&when_now), Rc::clone(&repeat_words), line.clone(), editor.clone());
                Editor {
                    widget: fields.upcast(),
                    focus: editor.start_time.clone().upcast(),
                    commit: Box::new(move || {
                        // A time typed and left with Escape is read as Return would read it.
                        for entry in [&editor.start_time, &editor.end_time] {
                            if WidgetExt::is_visible(entry) {
                                entry.emit_by_name::<()>("activate", &[]);
                            }
                        }
                        let (day, times) = when_words(&item, &when_now.borrow(), &window.zone_of(), repeat_words.borrow().as_deref());
                        line.set_text(&day, &times);
                    }),
                }
            });
        }
        lines.append(&when_line);

        // The meeting, right under when.
        if let Some(meeting) = super::meet::card_line(window, item, can && occurrence.invited.is_none()) {
            lines.append(&meeting);
        }

        // The place.
        let place = occurrence.location.as_deref().map(str::trim).filter(|place| !place.is_empty()).map(str::to_owned);
        if can {
            let line = Line::new(Icon::Named("mark-location-symbolic", "Place"), place.as_deref().unwrap_or("Add Place"), None, Does::Edits);
            line.set_hint(place.is_none());
            let place_now = Rc::new(RefCell::new(place.unwrap_or_default()));
            let (window, item, pending, named) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(&named));
            line.edits_with(move |line| {
                let entry = gtk::Entry::builder().text(place_now.borrow().as_str()).placeholder_text("Add Place").hexpand(true).build();
                entry.update_property(&[gtk::accessible::Property::Label("Place")]);
                line.closes_on_return(&entry);
                let (window, item, pending, named, place_now, line, typed) = (window.clone(), item.clone(), Rc::clone(&pending), Rc::clone(&named), Rc::clone(&place_now), line.clone(), entry.clone());
                Editor {
                    widget: entry.clone().upcast(),
                    focus: entry.upcast(),
                    commit: Box::new(move || {
                        let now = typed.text().trim().to_owned();
                        if now != *place_now.borrow() {
                            place_now.replace(now.clone());
                            let said = format!("Changed the place of “{}”", named.borrow());
                            let kept = now.clone();
                            save(&window, &item, &pending, "the place", said, move |fields| fields.location = kept);
                        }
                        line.set_text(if now.is_empty() { "Add Place" } else { &now }, "");
                        line.set_hint(now.is_empty());
                    }),
                }
            });
            lines.append(&line);
        } else if let Some(place) = place {
            let line = Line::new(Icon::Named("mark-location-symbolic", "Place"), &place, None, Does::Reads);
            line.set_selectable(true);
            lines.append(&line);
        }

        // The calendar, with its dot, and its account with two or more; another of the account's that can be written
        // chosen in place.
        lines.append(&calendar_line(window, item, can));

        // The invitees.
        if let Some(line) = people_line(window, item, can && occurrence.invited.is_none()) {
            lines.append(&line);
        }

        // The reminders, for an event the person may change: in words once read, "›" to the form.
        let reminders = can.then(|| {
            let line = Line::new(Icon::Named("alarm-symbolic", "Reminders"), "Reminders", None, Does::Opens);
            let (window, item) = (window.clone(), item.clone());
            line.on_press(move |line| {
                close_popover(line.row());
                super::form::show(&window, &item);
            });
            lines.append(&line);
            line
        });

        // The notes.
        if let Some(line) = notes_line(window, item, pending, &named, can) {
            lines.append(&line);
        }

        // What marks the event: booked through a page, waiting to be sent or refused.
        for line in [super::booking::card_line(item), super::marks::card_line(window, item)].into_iter().flatten() {
            lines.append(&line);
        }

        // The repeat in words and the reminders, read from the store once the card shows: nothing asked of Proton.
        fill_from_store(window, item, &when_line, &when_now, &repeat_words, reminders.as_ref());

        // Edit… and the event's menu at the top end, over the heading's room.
        let head = gtk::Box::builder().spacing(6).halign(gtk::Align::End).valign(gtk::Align::Start).margin_top(4).margin_end(4).build();
        let edit_button = can.then(|| {
            let button = gtk::Button::builder().label("Edit…").valign(gtk::Align::Center).tooltip_text("All of the event, in the full form (Ctrl+E)").build();
            let (window, item) = (window.clone(), item.clone());
            button.connect_clicked(move |button| {
                close_popover(button);
                super::form::show(&window, &item);
            });
            head.append(&button);
            button
        });
        let menu = gtk::MenuButton::builder().icon_name("view-more-symbolic").css_classes(["flat"]).valign(gtk::Align::Center).tooltip_text("Event Menu").build();
        super::event_menu::card_menu(window, item, &menu, answering.is_some());
        head.append(&menu);
        {
            let (first, last) = (edit_button.clone().map(|button| button.upcast::<gtk::Widget>()).unwrap_or_else(|| menu.clone().upcast()), menu.clone());
            lines.tab_out(move || first.grab_focus(), move || last.grab_focus());
        }

        let overlay = gtk::Overlay::builder().child(lines.widget()).build();
        overlay.add_overlay(&head);
        let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
        card.append(&overlay);
        card.append(&held_line(item, pending));
        if let Err(why) = editable {
            card.append(&gtk::Label::builder().label(why).xalign(0.0).wrap(true).margin_start(8).margin_end(8).margin_top(2).margin_bottom(4).css_classes(["dimmed", "caption"]).build());
        }
        let pages = gtk::Stack::builder().vhomogeneous(false).hhomogeneous(false).interpolate_size(true).transition_type(gtk::StackTransitionType::SlideLeftRight).build();
        pages.add_named(&card, Some("card"));
        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(560)
            .child(&pages)
            .build();
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).width_request(WIDTH).margin_start(4).margin_end(4).margin_top(4).margin_bottom(4).build();
        content.append(&scrolled);
        content.add_controller(card_keys(window, item));
        let escape = gtk::EventControllerKey::new();
        {
            let pending = Rc::clone(pending);
            escape.connect_key_pressed(move |_, key, _, _| escape_lets_go(&pending, key));
        }
        content.add_controller(escape);
        Card { content, lines, heading }
    }
}

/// The When editor's fields in its line: the start's day; the start's time, "to", the end's day where it differs and its
/// time; All Day with its switch. The zone and the rest are the full form's.
pub(super) fn when_editor(editor: &WhenEditor) -> gtk::Grid {
    let grid = gtk::Grid::builder().column_spacing(8).row_spacing(8).build();
    editor.start_date.set_halign(gtk::Align::Start);
    grid.attach(&editor.start_date, 0, 0, 4, 1);
    grid.attach(&editor.start_time, 0, 1, 1, 1);
    grid.attach(&gtk::Label::builder().label("to").css_classes(["dimmed"]).build(), 1, 1, 1, 1);
    grid.attach(&editor.end_date, 2, 1, 1, 1);
    grid.attach(&editor.end_time, 3, 1, 1, 1);
    for entry in [&editor.start_time, &editor.end_time] {
        entry.set_width_chars(6);
        entry.set_hexpand(false);
    }
    let all_day = gtk::Box::builder().spacing(12).build();
    all_day.append(&gtk::Label::builder().label("All Day").xalign(0.0).build());
    editor.all_day.set_hexpand(false);
    editor.all_day.set_valign(gtk::Align::Center);
    all_day.append(&editor.all_day);
    grid.attach(&all_day, 0, 2, 4, 1);
    grid
}

/// The calendar's line: its colour as a dot, its name, and its account with two or more. Where the account has other
/// calendars the event can go to, pressing it opens the list of them in place, each with its dot; one chosen moves the
/// event there at once.
fn calendar_line(window: &CalendarWindow, item: &Item, can: bool) -> Line {
    let name = match &item.whose {
        Some(whose) => format!("{} · {whose}", item.calendar.name),
        None => item.calendar.name.clone(),
    };
    let class = if item.calendar.color.is_empty() { String::new() } else { super::style::class(&item.calendar.color) };
    let calendars: Vec<super::fields::Choice> = if can {
        window
            .accounts()
            .into_iter()
            .filter(|calendars| calendars.account.user_id == item.user_id)
            .flat_map(|calendars| calendars.calendars.into_iter().filter(|calendar| calendar.writable).map(|calendar| (calendar.id, calendar.name, calendar.color)))
            .collect()
    } else {
        Vec::new()
    };
    let line = Line::new(Icon::Dot(&class), &name, None, if calendars.len() > 1 { Does::Edits } else { Does::Reads });
    line.row().update_property(&[gtk::accessible::Property::Label(&format!("Calendar: {name}"))]);
    if calendars.len() > 1 {
        let calendars = Rc::new(calendars);
        let (window, item) = (window.clone(), item.clone());
        line.edits_with(move |line| {
            let choose = super::fields::calendar_picker(&calendars, &item.calendar.id);
            {
                let (window, item, calendars, line) = (window.clone(), item.clone(), Rc::clone(&calendars), line.clone());
                choose.connect_selected_notify(move |choose| {
                    if let Some((id, name, _)) = calendars.get(choose.selected() as usize).filter(|(id, _, _)| *id != item.calendar.id) {
                        line.set_text(name, "");
                        edit::move_to_calendar(&window, &item, id, name);
                        close_popover(line.row());
                    }
                });
            }
            Editor { widget: choose.clone().upcast(), focus: choose.upcast(), commit: Box::new(|| {}) }
        });
    }
    line
}

/// The invitees' line: their names summarised and their answers counted. For the organiser, "›" opens the full form at
/// them, and with none invited yet it says "Add Attendees"; for an invitation it opens their list in the card, the
/// organiser first, each name opening the person's popover.
fn people_line(window: &CalendarWindow, item: &Item, organizing: bool) -> Option<Line> {
    let occurrence = &item.occurrence;
    let icon = Icon::Named("system-users-symbolic", "Attendees");
    if occurrence.attendees.is_empty() {
        if organizing && !occurrence.cancelled {
            let line = Line::new(icon, "Add Attendees", None, Does::Opens);
            line.set_hint(true);
            let (window, item) = (window.clone(), item.clone());
            line.on_press(move |line| {
                close_popover(line.row());
                super::form::show_at_attendees(&window, &item);
            });
            return Some(line);
        }
        occurrence.organizer.as_ref()?;
    }
    let names: Vec<String> = occurrence.attendees.iter().map(|attendee| shown_name(&item.user_id, &attendee.person)).collect();
    let count = |answer| occurrence.attendees.iter().filter(|attendee| attendee.answer == answer).count();
    // A cancelled event is no one's to answer: its people are named, their answers (the ones last given) are not counted.
    let answers = if occurrence.cancelled {
        String::new()
    } else {
        cera_calendar::card::answers_counted(count(Some(Answer::Yes)), count(Some(Answer::Maybe)), count(Some(Answer::No)), count(None))
    };
    let by = occurrence.organizer.as_ref().filter(|_| !organizing).map(|organizer| format!("Organised by {}", shown_name(&item.user_id, organizer)));
    let primary = if names.is_empty() { by.clone().unwrap_or_default() } else { cera_core::calendar::invitees_summary(&names) };
    let secondary = [by.filter(|_| !names.is_empty()), Some(answers).filter(|answers| !answers.is_empty())].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let line = Line::new(icon, &primary, Some(&secondary), Does::Opens);
    let (window, item) = (window.clone(), item.clone());
    line.on_press(move |line| {
        if organizing {
            close_popover(line.row());
            super::form::show_at_attendees(&window, &item);
        } else {
            show_people(&window, &item, line);
        }
    });
    Some(line)
}

/// An invitation's people in the card, in place of its lines (Go To's "›": a list opened in the same place): the
/// organiser, then each attendee with their answer, each opening the person's popover. Back or Escape returns to the
/// lines, the focus on the invitees' line.
fn show_people(window: &CalendarWindow, item: &Item, line: &Line) {
    let Some(pages) = line.row().ancestor(gtk::Stack::static_type()).and_downcast::<gtk::Stack>() else { return };
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).margin_start(4).margin_end(4).margin_top(4).margin_bottom(8).build();
    let head = gtk::Box::builder().spacing(6).build();
    let back = gtk::Button::builder().icon_name("go-previous-symbolic").css_classes(["flat"]).tooltip_text("Back").build();
    let occurrence = &item.occurrence;
    let count = occurrence.attendees.len();
    head.append(&back);
    head.append(&gtk::Label::builder().label(if count == 1 { "1 Attendee".to_owned() } else { format!("{count} Attendees") }).xalign(0.0).css_classes(["heading"]).build());
    page.append(&head);
    let host = crate::person_popover::Host::calendar(window);
    if let Some(organizer) = &occurrence.organizer {
        page.append(&person_button(&host, item, organizer, &shown_name(&item.user_id, organizer), Some("organiser")));
    }
    for attendee in &occurrence.attendees {
        page.append(&person_button(&host, item, &attendee.person, &shown_name(&item.user_id, &attendee.person), Some(short_answer(attendee.answer))));
    }
    if let Some(old) = pages.child_by_name("people") {
        pages.remove(&old);
    }
    pages.add_named(&page, Some("people"));
    pages.set_visible_child_name("people");
    back.grab_focus();
    let go_back = {
        let (pages, row) = (pages.downgrade(), line.row().downgrade());
        Rc::new(move || {
            if let Some(pages) = pages.upgrade() {
                pages.set_visible_child_name("card");
            }
            if let Some(row) = row.upgrade() {
                row.grab_focus();
            }
        })
    };
    {
        let go_back = Rc::clone(&go_back);
        back.connect_clicked(move |_| go_back());
    }
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            go_back();
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    page.add_controller(keys);
}

/// The notes' line: their words, cut at a few lines, pressed to edit them whole; "Add Notes" while there are none. One
/// that cannot be changed shows them whole, to be selected and copied.
fn notes_line(window: &CalendarWindow, item: &Item, pending: &Pending, named: &Rc<RefCell<String>>, can: bool) -> Option<Line> {
    let notes = item.occurrence.description.as_deref().map(str::trim).filter(|notes| !notes.is_empty()).map(str::to_owned);
    let icon = Icon::Named("document-edit-symbolic", "Notes");
    if !can {
        let line = Line::new(icon, &notes?, None, Does::Reads);
        line.set_selectable(true);
        return Some(line);
    }
    let line = Line::new(icon, notes.as_deref().unwrap_or("Add Notes"), None, Does::Edits);
    line.set_hint(notes.is_none());
    cut(&line);
    let notes_now = Rc::new(RefCell::new(notes.unwrap_or_default()));
    let (window, item, pending, named) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(named));
    line.edits_with(move |line| {
        let (field, view) = super::fields::notes(notes_now.borrow().as_str());
        let (window, item, pending, named, notes_now, line, typed) = (window.clone(), item.clone(), Rc::clone(&pending), Rc::clone(&named), Rc::clone(&notes_now), line.clone(), view.clone());
        Editor {
            widget: field.upcast(),
            focus: view.upcast(),
            commit: Box::new(move || {
                let buffer = typed.buffer();
                let now = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).trim().to_owned();
                if now != *notes_now.borrow() {
                    notes_now.replace(now.clone());
                    let said = format!("Changed the notes of “{}”", named.borrow());
                    let kept = now.clone();
                    save(&window, &item, &pending, "the notes", said, move |fields| fields.description = kept);
                }
                line.set_text(if now.is_empty() { "Add Notes" } else { &now }, "");
                line.set_hint(now.is_empty());
            }),
        }
    });
    Some(line)
}

/// The notes' words cut at a few lines, "…" at the cut.
fn cut(line: &Line) {
    let words = line.primary();
    words.set_lines(NOTES_LINES);
    words.set_ellipsize(gtk::pango::EllipsizeMode::End);
}

/// Reads what the card says beyond the grid's occurrence from the store (the repeat's rule, the event's reminders) and
/// the calendar's own reminders from what the core keeps, asking Proton nothing (`OpenAccount::read_target`,
/// `OpenAccount::kept_calendar_details`), and puts them in the When and Reminders lines; with nothing read, those
/// lines keep their plain words ("repeats", "Reminders").
fn fill_from_store(window: &CalendarWindow, item: &Item, when_line: &Line, when_now: &Rc<RefCell<When>>, repeat_words: &Rc<RefCell<Option<String>>>, reminders: Option<&Line>) {
    let repeats = item.occurrence.recurring || item.occurrence.changed_occurrence;
    if !repeats && reminders.is_none() {
        return;
    }
    let Some(open) = edit::account(window, &item.user_id) else { return };
    let (target, calendar_id) = (edit::target(item), item.calendar.id.clone());
    let (window, item, when_line, when_now, repeat_words, reminders) =
        (window.clone(), item.clone(), when_line.downgrade(), Rc::clone(when_now), Rc::clone(repeat_words), reminders.map(Line::downgrade));
    tasks::run(
        async move {
            let fields = open.read_target(&target).await.ok();
            let kept = match &fields {
                Some(fields) if fields.reminders.is_none() => open.kept_calendar_details(&calendar_id).await,
                _ => None,
            };
            (fields, kept)
        },
        move |(fields, kept)| {
            let Some(fields) = fields else { return };
            let zone = window.zone_of();
            let all_day = matches!(item.occurrence.occurrence.when, When::AllDay { .. });
            if let (Some(rule), Some(when_line)) = (fields.repeat.as_deref(), when_line.upgrade()) {
                let start = super::views::first_day(&item.occurrence.occurrence.when, &zone);
                let words = cera_calendar::custom::Custom::from_rule(rule, start, &zone).map(|custom| custom.words(start));
                repeat_words.replace(words);
                if !when_line.is_editing() {
                    let (day, times) = when_words(&item, &when_now.borrow(), &zone, repeat_words.borrow().as_deref());
                    when_line.set_text(&day, &times);
                }
            }
            if let Some(line) = reminders.and_then(|line| line.upgrade()) {
                let said = |reminders: &[cera_core::calendar::Reminder]| {
                    reminders
                        .iter()
                        .map(|reminder| {
                            let words = cera_calendar::editing::reminder_words(reminder.minutes_before, all_day, clock);
                            if reminder.by_email { format!("{words} by email") } else { words }
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                match (&fields.reminders, kept) {
                    (Some(own), _) if own.is_empty() => line.set_text("No reminders", ""),
                    (Some(own), _) => line.set_text(&said(own), ""),
                    (None, Some(calendar)) => {
                        let theirs = if all_day { calendar.all_day_reminders } else { calendar.timed_reminders };
                        if theirs.is_empty() { line.set_text("No reminders", "From the calendar") } else { line.set_text(&said(&theirs), "From the calendar") }
                    }
                    (None, None) => line.set_text("Reminders from the calendar", ""),
                }
            }
        },
    );
}

/// The event's keys in the card while no field is open, from the core's table (`CARD_KEYS`): each closes the card and
/// does what the key does on the event in the grid. In a field the field keeps its own (Delete, Ctrl+C).
fn card_keys(window: &CalendarWindow, item: &Item) -> gtk::ShortcutController {
    let keys = gtk::ShortcutController::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Bubble);
    for name in CARD_KEYS {
        let Some(definition) = cera_core::calendar_commands::definition(name) else { continue };
        for key in definition.linux_keys() {
            let (window, item, name) = (window.clone(), item.clone(), *name);
            let action = gtk::CallbackAction::new(move |widget, _| {
                if typing(widget) {
                    return glib::Propagation::Proceed;
                }
                // Copy leaves the card open: nothing about the event changes.
                if name != "copy-event" {
                    close_popover(widget);
                }
                let (window, item) = (window.clone(), item.clone());
                glib::idle_add_local_once(move || act(&window, &item, name));
                glib::Propagation::Stop
            });
            keys.add_shortcut(gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string(key), Some(action)));
        }
    }
    keys
}

/// The focus is in a field of the card, where the keys are the field's.
fn typing(widget: &gtk::Widget) -> bool {
    widget.root().and_then(|root| gtk::prelude::RootExt::focus(&root)).is_some_and(|focus| {
        focus.is::<gtk::Text>() || focus.is::<gtk::TextView>() || focus.ancestor(gtk::Text::static_type()).is_some() || focus.ancestor(gtk::TextView::static_type()).is_some()
    })
}

/// Does the key `name` on `item`, as the grid's key does on the event selected.
fn act(window: &CalendarWindow, item: &Item, name: &str) {
    match name {
        "delete-event" if edit::removable(item).is_ok() => edit::remove_invitation(window, item),
        "delete-event" => edit::delete(window, item),
        "duplicate-event" => edit::duplicate(window, item),
        "copy-event" => edit::copy(window, item),
        "join-meeting" => match &item.occurrence.link {
            Some(link) => gtk::UriLauncher::new(link).launch(Some(window.window()), gtk::gio::Cancellable::NONE, |_| {}),
            None => window.toast("This event has no meeting to join"),
        },
        "edit-event" => super::form::show(window, item),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A popover goes beside its event where there is room, and below it where the event spans the grid (Day's, and a
    /// week-long event in Month), so it is never placed where no side has room.
    #[test]
    fn the_popover_goes_beside_its_event_or_below_a_wide_one() {
        assert_eq!(side(200.0, 600.0), gtk::PositionType::Right);
        assert_eq!(side(600.0, 100.0), gtk::PositionType::Left, "no room on the right");
        assert_eq!(side(360.0, 2.0), gtk::PositionType::Bottom, "Day's event spans the window: 360 px of sidebar on the left is too little");
        assert_eq!(side(0.0, 0.0), gtk::PositionType::Bottom);
    }

    /// The keys the card takes are the core's, each with its key on GNOME.
    #[test]
    fn the_cards_keys_are_the_grids() {
        for name in CARD_KEYS {
            let definition = cera_core::calendar_commands::definition(name).unwrap_or_else(|| panic!("{name} is a command"));
            assert!(!definition.linux_keys().is_empty(), "{name} has a key");
        }
    }

    fn spin() {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
        while std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn window(name: &str) -> CalendarWindow {
        let app = adw::Application::builder().application_id(format!("dk.hviid.cera.test.calendar.card.{name}")).build();
        let _ = app.register(gtk::gio::Cancellable::NONE);
        let window = CalendarWindow::new(&app);
        window.window().set_default_size(1280, 800);
        window.present();
        spin();
        window
    }

    fn person(name: &str, email: &str) -> cera_core::invitations::Person {
        cera_core::invitations::Person { name: Some(name.to_owned()), email: email.to_owned() }
    }

    /// A meeting starting in five minutes, an hour long, with a Proton Meet link (password and all), a place, notes and
    /// two invitees; `invited` makes it an invitation to the person.
    fn meeting(invited: bool) -> Item {
        let zone = jiff::tz::TimeZone::system();
        let start = jiff::Zoned::now().with_time_zone(zone.clone()).checked_add(jiff::SignedDuration::from_mins(5)).expect("a time");
        let end = start.checked_add(jiff::SignedDuration::from_hours(1)).expect("a time");
        let when = When::Timed { start: start.clone(), end };
        Item {
            user_id: "u".into(),
            calendar: cera_core::calendar::CalendarInfo {
                id: "c".into(),
                name: "Work".into(),
                color: "#273EB2".into(),
                kind: cera_core::calendar::CalendarKind::Mine,
                email: "me@proton.me".into(),
                owner: "me@proton.me".into(),
                shown_at_proton: true,
                member_id: "m".into(),
                description: String::new(),
                writable: true,
                disabled: false,
            },
            whose: None,
            occurrence: cera_core::calendar::EventOccurrence {
                calendar_id: "c".into(),
                event_id: "e".into(),
                summary: "Cera test: design review".into(),
                location: Some("Room 4".into()),
                description: Some("Agenda: the plan".into()),
                recurring: false,
                changed_occurrence: false,
                cancelled: false,
                occurrence: cera_calendar::recurrence::Occurrence { moment: cera_calendar::recurrence::Moment::Day(start.date()), when: when.clone() },
                organizer: invited.then(|| person("Jane Doe", "jane@example.com")),
                attendees: vec![
                    cera_core::calendar::Attendee { person: person("Anna Berg", "anna@example.com"), answer: Some(Answer::Yes) },
                    cera_core::calendar::Attendee { person: person("Bo Lund", "bo@example.com"), answer: None },
                ],
                invited: invited.then_some(cera_core::calendar::Invited { answer: None }),
                link: Some("https://meet.proton.me/join/id-ABC123#pwd-SECRET".into()),
                conference: true,
                waiting: false,
                sending: false,
                created: 0,
                refused: None,
                booked: None,
            },
            laid: cera_calendar::view::event_of(&when, &zone),
        }
    }

    fn find_all<T: IsA<gtk::Widget>>(widget: &gtk::Widget, found: &mut Vec<T>) {
        let mut child = widget.first_child();
        while let Some(now) = child {
            if let Some(wanted) = now.downcast_ref::<T>() {
                found.push(wanted.clone());
            }
            find_all(&now, found);
            child = now.next_sibling();
        }
    }

    fn all<T: IsA<gtk::Widget>>(widget: &impl IsA<gtk::Widget>) -> Vec<T> {
        let mut found = Vec::new();
        find_all(widget.upcast_ref(), &mut found);
        found
    }

    /// `item`'s card in a window of its own, its focus where opening it puts it: the card itself, as a popover that
    /// pops up with no input on the test's display closes at once.
    fn open_card(window: &CalendarWindow, item: &Item) -> (gtk::Window, gtk::Box) {
        let pending: Pending = Rc::default();
        let card = Card::new(window, item, &pending);
        let shown = gtk::Window::builder().child(&card.content).build();
        shown.present();
        card.focus_start();
        spin();
        (shown, card.content)
    }

    /// The card reads first: the focus on the title's line, no field anywhere until a line is pressed, the meeting
    /// named and never its link (which carries its password), Join the one prominent button while it is on offer, and
    /// each line's end saying what pressing it does.
    #[test]
    fn the_card_reads_first_with_its_focus_on_the_title() {
        crate::gtk_test::run("the_card_reads_first_with_its_focus_on_the_title", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("reads");
            let item = meeting(false);
            let (shown, card) = open_card(&window, &item);
            let focus = gtk::prelude::RootExt::focus(&shown).expect("a focus");
            assert!(focus.has_css_class("cera-line-heading"), "the focus starts on the title's line, not in a field: {focus:?}");
            assert!(all::<gtk::Text>(&card).is_empty() && all::<gtk::TextView>(&card).is_empty(), "no field until a line is pressed");
            let words: Vec<String> = all::<gtk::Label>(&card).iter().map(|label| label.label().to_string()).collect();
            assert!(words.iter().all(|words| !words.contains("pwd-") && !words.contains("meet.proton.me")), "never the link: {words:?}");
            assert!(words.iter().any(|words| words == "Cera test: design review"), "the title: {words:?}");
            assert!(words.iter().any(|words| words == "Anna Berg and Bo Lund"), "the invitees summarised: {words:?}");
            assert!(words.iter().any(|words| words == "1 going · 1 not answered"), "and their answers counted: {words:?}");
            let prominent: Vec<gtk::Button> = all::<gtk::Button>(&card).into_iter().filter(|button| button.has_css_class("suggested-action")).collect();
            assert_eq!(prominent.len(), 1, "one prominent button");
            assert_eq!(prominent[0].label().as_deref(), Some("Join Proton Meet"));
            let rows = all::<gtk::ListBoxRow>(&card);
            let with = |class: &str| rows.iter().filter(|row| !all::<gtk::Image>(*row).iter().all(|image| !image.has_css_class(class))).count();
            assert!(with("cera-line-pencil") >= 3, "the title, when and the place edit in place");
            assert_eq!(with("cera-line-opens"), 2, "the invitees and the reminders open the form there");
            assert!(all::<gtk::Button>(&card).iter().any(|button| button.label().as_deref() == Some("Edit…")), "Edit… at its top");
            shown.destroy();
            window.window().close();
        });
    }

    /// A change to a meeting or a repeating event waits in the card and is said at its foot, each thing changed named
    /// once; leaving the card sends what waits, and Escape lets it go (DESIGN.md, "Changes show at once").
    #[test]
    fn a_held_change_is_said_and_escape_lets_it_go() {
        crate::gtk_test::run("a_held_change_is_said_and_escape_lets_it_go", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("held");
            let item = meeting(false);
            let pending: Pending = Rc::default();
            let _card = Card::new(&window, &item, &pending);
            let (line, words) = pending.line.borrow().clone().expect("the held line");
            assert!(!line.is_visible(), "hidden while nothing waits");
            for what in ["the time", "the place", "the time"] {
                assert!(save(&window, &item, &pending, what, String::new(), |_| {}), "a meeting's change waits");
            }
            assert!(line.is_visible());
            assert_eq!(words.label(), "Not sent yet: the time and the place");
            assert!(all::<gtk::Button>(&line).iter().any(|button| button.label().as_deref() == Some("Send Update…")));
            assert_eq!(to_commit(&pending).map(|changes| changes.len()), Some(3), "leaving the card sends what waits");
            assert!(!line.is_visible());

            assert!(save(&window, &item, &pending, "the notes", String::new(), |_| {}));
            assert_eq!(escape_lets_go(&pending, gtk::gdk::Key::Escape), glib::Propagation::Proceed, "the card's own Escape closes it");
            assert!(to_commit(&pending).is_none(), "Escape lets it go");

            let mut repeating = meeting(false);
            repeating.occurrence.attendees.clear();
            repeating.occurrence.recurring = true;
            let pending: Pending = Rc::default();
            let _card = Card::new(&window, &repeating, &pending);
            assert!(save(&window, &repeating, &pending, "the title", String::new(), |_| {}));
            let (line, words) = pending.line.borrow().clone().expect("the held line");
            assert_eq!(words.label(), "Not saved yet: the title");
            assert!(all::<gtk::Button>(&line).iter().any(|button| button.label().as_deref() == Some("Save…")));
            window.window().close();
        });
    }

    /// An invitation's card has its answer first, under the title, its lines read only, no Edit…, and why at its foot.
    #[test]
    fn an_invitation_answers_first_and_reads_only() {
        crate::gtk_test::run("an_invitation_answers_first_and_reads_only", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("invitation");
            let (shown, card) = open_card(&window, &meeting(true));
            let rows = all::<gtk::ListBoxRow>(&card);
            assert!(rows[0].has_css_class("cera-line-heading"));
            assert!(!all::<adw::ToggleGroup>(&rows[1]).is_empty(), "the answer first under the title");
            assert!(rows.iter().filter(|row| row.has_css_class("cera-line")).all(|row| all::<gtk::Image>(row).iter().all(|image| !image.has_css_class("cera-line-pencil"))), "nothing edits in place");
            assert!(all::<gtk::Button>(&card).iter().all(|button| button.label().as_deref() != Some("Edit…")), "no Edit…");
            let words: Vec<String> = all::<gtk::Label>(&card).iter().map(|label| label.label().to_string()).collect();
            assert!(words.iter().any(|words| words == "Only the organiser can change this event"), "why, at its foot: {words:?}");
            assert!(words.iter().any(|words| words.starts_with("Organised by Jane Doe")), "the organiser: {words:?}");
            shown.destroy();
            window.window().close();
        });
    }

    /// A cancelled copy (D8, A12): no meeting line, no answers counted, and the card says it was cancelled.
    #[test]
    fn a_cancelled_copy_has_no_meeting_and_no_answers_counted() {
        crate::gtk_test::run("a_cancelled_copy_has_no_meeting_and_no_answers_counted", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("cancelled");
            let mut item = meeting(true);
            item.occurrence.cancelled = true;
            let (shown, card) = open_card(&window, &item);
            let words: Vec<String> = all::<gtk::Label>(&card).iter().map(|label| label.label().to_string()).collect();
            assert!(words.iter().any(|words| words == "Cancelled by the organiser"), "{words:?}");
            assert!(words.iter().all(|words| words != "Proton Meet" && !words.contains("going")), "no meeting, no \"1 going\": {words:?}");
            assert!(all::<gtk::Button>(&card).iter().all(|button| button.label().as_deref() != Some("Join Proton Meet")), "nothing to join");
            shown.destroy();
            window.window().close();
        });
    }

    /// The bottom sheet's content scrolls where the sheet is shorter than the card, not cut at the foot (B's D13).
    #[test]
    fn a_sheet_taller_than_its_room_scrolls() {
        crate::gtk_test::run("a_sheet_taller_than_its_room_scrolls", || {
            let tall = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
            for _ in 0..30 {
                tall.append(&gtk::Label::new(Some("A line of the card")));
            }
            let scrolled = sheet_content(&tall);
            let shown = gtk::Window::builder().child(&scrolled).default_width(300).default_height(200).build();
            shown.present();
            spin();
            let adjustment = scrolled.vadjustment();
            assert!(adjustment.upper() > adjustment.page_size() + 1.0, "the card is taller than the room and scrolls: {} in {}", adjustment.upper(), adjustment.page_size());
            assert!(scrolled.hscrollbar_policy() == gtk::PolicyType::Never, "never sideways");
            shown.destroy();
        });
    }
}

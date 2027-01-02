//! An event's card (DESIGN.md, "The event line" and "Making and changing events"), opened by a click or Return on an
//! event: a popover beside it, or under 600sp a bottom sheet. It is read first: the title as a heading, then one line
//! each, made of the event line (`line`), for when (a sentence: the day, the times, the length and the repeat in
//! words, with the event's own zone where it differs), the meeting (Join, `meet::card_line`), the
//! place, the calendar, the invitees ("Jane Doe, John Smith and 3 others", their answers counted), the reminders in
//! words, the notes, and the marks of a booked or waiting event. Nothing is selected and nothing is a field until a
//! line is pressed: the focus starts on the heading, so a key typed to do something else replaces nothing. A line with
//! no mark edits in place (the title, when, the place, the calendar, the notes), a line ending in "›" opens the event's
//! pane at that group (the invitees, the reminders; for an invitation the invitees open their list in the card). Each
//! change is saved as its line closes, through the core (a one-off at once, with Undo); one that repeats or has
//! invitees keeps its changes until the card closes and asks once. What it keeps is said at its foot ("Not sent yet:
//! the time and the place", with Send Update…, which asks now and leaves the card open), the time kept shows on the
//! grid where it puts the event, and Escape closes the card letting it all go; any other way of leaving it asks to send
//! it.
//!
//! At its top end the delete button (`cera_calendar::pane::delete_button`: Delete, Delete… or Remove from Calendar,
//! an icon grey until hovered or focused, then red), Edit… (the event's pane, `pane`) and the event's menu
//! (`event_menu::card_menu`: the right click's list without what the card shows). For an invitation the answer comes
//! first, under the title, as Accept, Maybe and Decline, and the lines read only; one that cannot be changed says why
//! at its foot. The arrows go from line to line, Tab to the header's buttons, Escape closes a line's field and then the
//! card, the focus going back to the event in the grid; with no field open, the event's keys act on it as in the grid
//! (Delete, Ctrl+D, Ctrl+C, Ctrl+J, Ctrl+E). Opening and reading it asks Proton nothing: what it says beyond the grid's
//! occurrence (the repeat in words, the reminders, who is optional) is read from the store, and the calendar's own
//! reminders from what the core keeps with the calendar (`tests/core/guard.rs`).
//!
//! The same card, grown, is the event's pane ([`Place::Pane`]): its lines with the groups the card leaves out (`pane`).
//! While it is open the grid goes on being drawn, so a change shows on it at once, and the card follows its event
//! there (`following`), as a bottom sheet and an agenda's card do too.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::recurrence::When;
use cera_core::calendar::{EventFields, Occurrences};
use cera_core::invitations::Answer;
use gtk::glib;

use cera_calendar::pane::Group;

use super::answers::ANSWERS;
use super::line::{Does, Editor, Icon, Line, Lines, WIDTH};
use super::views::{clock, title_of};
use super::when::WhenEditor;
use super::{CalendarWindow, Item, answers, edit, following};
use crate::tasks;

/// Under this width (in sp) the card is a bottom sheet, as a popover would not fit.
const SHEET_BELOW: f64 = 600.0;
/// The room the heading leaves at its end for the delete button, Edit… and the menu.
const HEAD_BUTTONS: i32 = 150;
/// The notes read in the card are cut at this many lines; pressed, they show whole in their field.
const NOTES_LINES: i32 = 4;

/// The When line's two lines for `when`: the day, then the times, the length, the repeat (`repeat`, its words once
/// read) and the event's own zone where it differs (`cera_core::calendar_pane::when_words`).
fn when_words(item: &Item, when: &When, zone: &jiff::tz::TimeZone, repeat: Option<&str>) -> (String, String) {
    let today = jiff::Zoned::now().with_time_zone(zone.clone()).date();
    let repeats = item.occurrence.recurring || item.occurrence.changed_occurrence;
    cera_core::calendar_pane::when_words(&item.occurrence.occurrence.when, when, repeats, repeat, zone, today, &clock, super::date_names())
}

/// A person's name as an event's lines say it, met in the account `user_id`: the card's name where their address is on
/// one (`cera_core::card_names`), else the name the event gives, else their address.
pub(super) fn shown_name(user_id: &str, person: &cera_core::invitations::Person) -> String {
    let name = crate::card_names::get().name(Some(user_id), person.name.as_deref().unwrap_or_default(), &person.email);
    if name.is_empty() { person.email.clone() } else { name }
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
/// closes (a declined event leaves the grid unless Show Declined Events is on); while the note's field is open, it is
/// chosen for the note's Send instead (`invitee::Noting`).
fn answer_buttons(window: &CalendarWindow, item: &Item, given: Option<Answer>, noting: &Rc<super::invitee::Noting>) -> adw::ToggleGroup {
    let group = adw::ToggleGroup::builder().hexpand(true).build();
    group.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label("Your answer")]);
    for (answer, words) in ANSWERS {
        group.add(adw::Toggle::builder().name(name_of(answer)).label(words).build());
    }
    group.set_active_name(given.map(name_of));
    let (window, item, noting) = (window.clone(), item.clone(), Rc::clone(noting));
    group.connect_active_name_notify(move |group| {
        let Some(chosen) = group.active_name().and_then(|name| ANSWERS.iter().map(|(answer, _)| *answer).find(|answer| name_of(*answer) == name)) else { return };
        // While Reply with a Note's field is open the answer is chosen for its Send, not sent.
        if noting.chose(chosen) {
            return;
        }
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
    // Under 600sp the card is the pane's bottom sheet; with the pane open, the pane shows the event.
    if narrow(window) {
        super::pane::sheet(window, item, None);
        return None;
    }
    if super::pane::shows(window, item) {
        return None;
    }
    window.select(Some(item.key()));
    let pending: Pending = Rc::default();
    let card = Card::new(window, item, &pending, Place::Popover, None);
    // Every card follows its event as the grid is drawn (an agenda's row and the bottom sheet too, decided by the
    // orchestrator 2026-12-30): the grid never waits for it.
    let follows = window.inner_button(&item.key()).as_ref() == Some(at);
    window.card_opened();
    if !follows {
        // Opened at something other than a tile the grid draws (a day's list of "3 more"): the view waits for it,
        // as its widget would go with a drawing.
        window.set_editing(true);
    }
    // Leaving the card: a field still open keeps what was typed, what waited goes as one change (or, left with Escape,
    // goes), and the focus goes back to the event in the grid.
    let finish = {
        let (window, item, pending, lines, at) = (window.clone(), item.clone(), Rc::clone(&pending), card.lines.clone(), at.downgrade());
        move || {
            lines.close_editors();
            let tile = following::stop(&window);
            window.card_closed();
            if !follows {
                window.set_editing(false);
            }
            leave(&window, &item, &pending);
            let (window, key, at) = (window.clone(), item.key(), tile.or_else(|| at.upgrade()));
            glib::idle_add_local_once(move || give_back_focus(&window, &key, at));
        }
    };
    let popover = gtk::Popover::builder().child(&card.content).autohide(autohide).css_classes(["cera-card"]).build();
    if follows {
        popover.set_parent(&following::start(window, item, at, Some(&popover), true));
    } else {
        popover.set_parent(at);
    }
    // Measured once it has its parent, and so its style.
    place(window, at, &popover);
    {
        let popover = popover.downgrade();
        window.editing_for(&item.user_id, move || {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
        });
    }
    popover.connect_closed(move |_| finish());
    crate::popovers::unparent_when_closed(&popover);
    popover.popup();
    card.focus_start();
    window.focus_without_ring_after_pointer();
    Some(popover)
}

/// The focus back on the event `key` in the grid once its card has closed (the view may have been drawn again with a
/// new button for it), else on `at`, the widget it was opened at; never left on a day's header.
fn give_back_focus(window: &CalendarWindow, key: &str, at: Option<gtk::Widget>) {
    // A dialog the card's act opened (a question) keeps the focus.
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
/// a popover placed to a side was never shown; and where neither has room for its height either (a mid-day event in a
/// window 800 pixels tall, GTK closes a popover given less room than its least size as it opens), over the event's left
/// part, as the new event's card lies over its placeholder (`placeholder::point`), the event's title still showing.
fn place(window: &CalendarWindow, at: &gtk::Widget, popover: &gtk::Popover) {
    let root = window.window();
    let Some(bounds) = at.compute_bounds(root) else {
        popover.set_position(gtk::PositionType::Right);
        return;
    };
    let (left, right) = (f64::from(bounds.x()), f64::from(root.width()) - f64::from(bounds.x() + bounds.width()));
    let (below, above) = (f64::from(root.height()) - f64::from(bounds.y() + bounds.height()), f64::from(bounds.y()));
    let (position, showing) = placed(Room { left, right, below, above }, f64::from(bounds.width()), needs(popover), tall(popover));
    popover.set_position(position);
    match showing {
        #[allow(clippy::cast_possible_truncation, reason = "pixels")]
        Some(showing) => popover.set_pointing_to(Some(&gtk::gdk::Rectangle::new(0, 0, showing as i32, popover.parent().map_or(bounds.height() as i32, |parent| parent.height()))))
        ,
        None => popover.set_pointing_to(None),
    }
}

/// The room about an event in the window, in pixels.
#[derive(Clone, Copy, Debug)]
pub(super) struct Room {
    pub left: f64,
    pub right: f64,
    pub below: f64,
    pub above: f64,
}

/// The side the card of an event `width` wide goes to, given the `room` about it, the width the card `needs` beside
/// it and its `height`: beside it where there is room ([`side`]); else below it where the room below or above holds its
/// height; else to its right, pointing at only the event's left part of the width given (the second value), over the
/// rest, where at least [`SHOWING`] of the event is left beside the card; else below it all the same.
pub(super) fn placed(room: Room, width: f64, needs: f64, height: f64) -> (gtk::PositionType, Option<f64>) {
    let position = side(room.left, room.right, needs);
    if position != gtk::PositionType::Bottom || room.below.max(room.above) >= height {
        return (position, None);
    }
    let showing = width - (needs - room.right.max(0.0));
    if showing >= SHOWING { (gtk::PositionType::Right, Some(showing)) } else { (gtk::PositionType::Bottom, None) }
}

/// The least of an event left showing beside the card that lies over it.
pub(super) const SHOWING: f64 = 48.0;

/// The height `popover` needs: its child's, with its padding and arrow, at the card's width.
fn tall(popover: &gtk::Popover) -> f64 {
    /// What a popover adds about its child, as [`needs`] has it.
    const CHROME: i32 = 84;
    let natural = popover.child().map_or(0, |child| child.measure(gtk::Orientation::Vertical, WIDTH).1);
    f64::from(natural + CHROME)
}

/// The width `popover` needs beside what it points at: its least width as GTK measures it, with its padding, shadow
/// and arrow (the card's 360 px come to 444 under Adwaita). GTK closes a popover given less room than its least size
/// as it opens (`gtk_popover_native_layout`). A popover not yet shown measures nothing, so then its child is measured
/// and the popover's own part added.
pub(super) fn needs(popover: &gtk::Popover) -> f64 {
    /// What a popover adds about its child: its padding, its shadow's margin and its arrow, under Adwaita.
    const CHROME: i32 = 84;
    let least = |widget: &gtk::Widget| widget.measure(gtk::Orientation::Horizontal, -1).0;
    let measured = if popover.is_visible() { least(popover.upcast_ref()) } else { popover.child().map_or(0, |child| least(&child)) + CHROME };
    f64::from(measured.max(WIDTH + CHROME))
}

/// The side of an event the popover goes to, from the room left and right of the event in the window and the width
/// the popover `needs`; the new event's card's too (`placeholder::point`).
pub(super) fn side(left: f64, right: f64, needs: f64) -> gtk::PositionType {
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
pub(super) type Pending = Rc<Held>;

/// What the card keeps of an event that repeats or has invitees until it closes and sends it as one change: the
/// changes, each with what it changes ("the time"), and the line at the card's foot saying so and who is told.
#[derive(Default)]
pub(super) struct Held {
    changes: RefCell<Vec<(&'static str, Change)>>,
    /// Escape closed the card: what it keeps goes.
    discard: Cell<bool>,
    /// One of the changes gives the event another rule (Repeat): Only This Event cannot take it.
    pub(super) new_rule: Cell<bool>,
    /// The people changed from none to some where Proton's Add Proton Meet Links Automatically is on: a link is made
    /// with the change, once it goes.
    pub(super) adds_meet: Cell<bool>,
    /// The people's addresses as the change leaves them, where it changes them (`people`): who the line names.
    pub(super) people_after: RefCell<Option<Vec<String>>>,
    /// Which occurrences of a series the pane's changes are for, chosen first at its top; none asks as it goes.
    pub(super) scope: Cell<Option<Occurrences>>,
    /// The line at the card's foot.
    line: RefCell<Option<HeldLine>>,
}

/// The held line's parts: the line, what waits, who is told and when, and its Send Now (or Save Now).
struct HeldLine {
    line: gtk::Box,
    words: gtk::Label,
    under: gtk::Label,
    send: gtk::Button,
    pane: bool,
}

impl Held {
    /// Something waits to be sent.
    pub(super) fn holds(&self) -> bool {
        !self.changes.borrow().is_empty()
    }
}

/// An event's change waits for the card or the pane to leave it: one that repeats or has invitees, which goes as one.
pub(super) fn asks(item: &Item) -> bool {
    cera_core::calendar_edits::holds_changes(&item.occurrence)
}

/// Saves `change` (of `what`, "the time") now, for a one-off event with no invitees; else keeps it for the card's
/// close, saying so at its foot with who is told. True where it is kept.
pub(super) fn save(window: &CalendarWindow, item: &Item, pending: &Pending, what: &'static str, said: String, change: impl FnOnce(&mut EventFields) + 'static) -> bool {
    let asks = asks(item);
    if asks {
        pending.changes.borrow_mut().push((what, Box::new(change)));
        say_held(item, pending);
    } else {
        let (new_rule, adds_meet) = (pending.new_rule.replace(false), pending.adds_meet.replace(false));
        edit::change_then_with_meet(window, item, said, new_rule, change, |_| {}, adds_meet);
    }
    asks
}

/// The held line said again: "Not sent yet: the time and the place" over "John Smith is told when you leave this event"
/// (`cera_calendar::pane::held_words`, `held_told`, `held_under`), Send Now where anyone is told, else Save Now.
fn say_held(item: &Item, pending: &Pending) {
    let held = pending.line.borrow();
    let Some(held) = held.as_ref() else { return };
    let changed: Vec<&str> = pending.changes.borrow().iter().map(|(what, _)| *what).collect();
    let before: Vec<String> = item.occurrence.attendees.iter().map(|attendee| attendee.person.email.clone()).collect();
    let after = pending.people_after.borrow();
    let told: Vec<String> = cera_calendar::pane::held_told(&changed, &before, after.as_deref())
        .iter()
        .map(|email| match item.occurrence.attendees.iter().find(|attendee| attendee.person.email.eq_ignore_ascii_case(email)) {
            Some(attendee) => shown_name(&item.user_id, &attendee.person),
            None => shown_name(&item.user_id, &cera_core::invitations::Person { name: None, email: email.clone() }),
        })
        .collect();
    held.words.set_label(&cera_calendar::pane::held_words(&changed, !told.is_empty()));
    held.under.set_label(&cera_calendar::pane::held_under(&told, pending.adds_meet.get() && !told.is_empty(), held.pane));
    held.send.set_label(cera_calendar::pane::held_button(!told.is_empty()));
    held.line.set_visible(!changed.is_empty());
}

/// The line at the foot of the card (or the pane, `place`), hidden until it keeps a change: what it keeps, who is told
/// and when, and Send Now (Save Now where no one is told), which sends it now; the card stays open. The pane adds
/// Discard, which lets it go.
fn held_line(window: &CalendarWindow, item: &Item, pending: &Pending, place: Place) -> gtk::Box {
    // The pane is 360 wide: Discard and Send Now beside the words left them a few letters to a line, so there the
    // buttons are a row of their own under the words, at the end.
    let in_pane = place == Place::Pane;
    let line = gtk::Box::builder()
        .orientation(if in_pane { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal })
        .spacing(if in_pane { 6 } else { 8 })
        .margin_start(8)
        .margin_end(4)
        .margin_top(2)
        .margin_bottom(4)
        .visible(false)
        .css_classes(["cera-held"])
        .build();
    let buttons = gtk::Box::builder().spacing(8).halign(if in_pane { gtk::Align::End } else { gtk::Align::Fill }).build();
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
    let words = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["heading"]).build();
    texts.append(&words);
    let under = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["dimmed", "caption"]).build();
    texts.append(&under);
    line.append(&texts);
    if place == Place::Pane {
        let discard = gtk::Button::builder().label(cera_calendar::pane::DISCARD).valign(gtk::Align::Center).build();
        let (window, item, pending) = (window.clone(), item.clone(), Rc::clone(pending));
        discard.connect_clicked(move |_| {
            let _ = take_changes(&pending);
            window.toast(&cera_core::calendar_edits::let_go(&title_of(&item)));
            // The pane shows the event as it is.
            super::pane::again(&window);
        });
        buttons.append(&discard);
    }
    let send = gtk::Button::builder().label(cera_calendar::pane::held_button(true)).valign(gtk::Align::Center).css_classes(["suggested-action"]).build();
    {
        let (window, item, pending) = (window.clone(), item.clone(), Rc::clone(pending));
        send.connect_clicked(move |send| leave_at(&window, &item, &pending, Some(send.clone().upcast())));
    }
    if in_pane {
        buttons.append(&send);
        line.append(&buttons);
    } else {
        line.append(&send);
    }
    line.update_property(&[gtk::accessible::Property::Label("Changes not sent yet")]);
    pending.line.replace(Some(HeldLine { line: line.clone(), words, under, send, pane: place == Place::Pane }));
    line
}

/// The card or the pane leaves its event: what it keeps is sent, as one change, or, where Escape let it go, said to be
/// as it was.
pub(super) fn leave(window: &CalendarWindow, item: &Item, pending: &Pending) {
    leave_at(window, item, pending, None);
}

/// [`leave`] from Send Now (`at`, where the series' question is asked if the pane has not chosen already): what waits
/// goes now, waiting for Undo where it tells people, and the card stays open.
fn leave_at(window: &CalendarWindow, item: &Item, pending: &Pending, at: Option<gtk::Widget>) {
    let held = pending.holds();
    let (new_rule, adds_meet) = (pending.new_rule.replace(false), pending.adds_meet.replace(false));
    pending.people_after.replace(None);
    match to_commit(pending) {
        Some(changes) => {
            let said = cera_core::calendar_edits::changed_said(&title_of(item));
            let asked = edit::Asked { scope: pending.scope.get(), at };
            edit::change_held(window, item, said, new_rule, move |fields| {
                for change in changes {
                    change(fields);
                }
            }, adds_meet, asked);
        }
        None if held => window.toast(&cera_core::calendar_edits::let_go(&title_of(item))),
        None => {}
    }
    following::hold(window, None);
}

/// Takes what the card keeps without sending it: Discard.
fn take_changes(pending: &Pending) -> usize {
    pending.new_rule.set(false);
    pending.adds_meet.set(false);
    pending.people_after.replace(None);
    let taken = pending.changes.borrow_mut().drain(..).count();
    if let Some(held) = pending.line.borrow().as_ref() {
        held.line.set_visible(false);
    }
    taken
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
    if let Some(held) = pending.line.borrow().as_ref() {
        held.line.set_visible(false);
    }
    (!changes.is_empty() && !pending.discard.get()).then_some(changes)
}

/// The pane's first control for a series with no one invited (the flow's reviews, "the scope at the inspector's top",
/// decided 2026-12-30): which of its events the pane's changes are for, This Event or All Events, chosen before
/// changing anything; This Event first, as the occurrence shown is what was opened.
fn scope_line(pending: &Pending) -> adw::ToggleGroup {
    let group = adw::ToggleGroup::builder().margin_start(8).margin_end(8).margin_top(4).margin_bottom(2).css_classes(["round"]).build();
    for (name, words) in [("this", "This Event"), ("all", "All Events")] {
        group.add(adw::Toggle::builder().name(name).label(words).build());
    }
    group.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label("Changes apply to")]);
    // This Event as the pane opens; the choice already made stays while the pane shows the same event again after a
    // change was saved (`pane::show_event_with`).
    let chosen = pending.scope.get().filter(|scope| *scope == Occurrences::All).unwrap_or(Occurrences::This);
    group.set_active_name(Some(if chosen == Occurrences::All { "all" } else { "this" }));
    pending.scope.set(Some(chosen));
    let pending = Rc::clone(pending);
    group.connect_active_name_notify(move |group| {
        pending.scope.set(Some(if group.active_name().as_deref() == Some("all") { Occurrences::All } else { Occurrences::This }));
    });
    group
}

/// The event's keys the card takes while no field is open, from the core's table, as the grid takes them.
const CARD_KEYS: &[&str] = &["delete-event", "duplicate-event", "copy-event", "join-meeting", "edit-event"];

/// Where the card is: a popover beside its event (or under 600sp its sheet), or the event's pane, which adds the
/// groups the popover leaves out (`pane`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Popover,
    Pane,
}

/// The card: its content, its lines and its heading, and each group's line, for the pane opened at one.
pub(super) struct Card {
    pub(super) content: gtk::Box,
    pub(super) lines: Lines,
    heading: Line,
    groups: Vec<(Group, gtk::Widget)>,
}

/// What the card reads of the event from the store once it shows: its rule, its reminders and its people as kept.
#[derive(Default)]
struct Read {
    /// The event's rule, once read.
    rule: RefCell<Option<String>>,
    /// The event's own reminders (none: the calendar's), and the calendar's.
    reminders: RefCell<Option<Option<Vec<cera_core::calendar::Reminder>>>>,
    calendars: RefCell<Option<cera_core::calendar::CalendarDetails>>,
    /// The people as the event keeps them, each optional or not.
    people: RefCell<Option<Vec<cera_core::calendar::Invitee>>>,
    /// Says Repeat again (the pane's line), once the rule is read.
    says_repeat: RefCell<Option<Rc<dyn Fn()>>>,
}

impl Card {
    /// Where the focus starts: the title's line, never in a field, so a key typed to do something else replaces
    /// nothing.
    pub(super) fn focus_start(&self) {
        self.heading.row().grab_focus();
    }

    /// The focus on `group`'s line once the card is laid out (the pane opened at it), else on the title's.
    pub(super) fn focus_at(&self, group: Option<Group>) {
        let target = group.and_then(|group| self.groups.iter().find(|(each, _)| *each == group)).map(|(_, widget)| widget.clone());
        let heading = self.heading.row().clone();
        let target = target.unwrap_or_else(|| heading.upcast());
        target.grab_focus();
        // Before its first frame a pane has no size to scroll in: the line is focused again once it has.
        let frames = Cell::new(0);
        target.clone().add_tick_callback(move |widget, _| {
            frames.set(frames.get() + 1);
            if widget.height() > 0 || frames.get() > 20 {
                widget.grab_focus();
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    pub(super) fn new(window: &CalendarWindow, item: &Item, pending: &Pending, place: Place, _group: Option<Group>) -> Self {
        let editable = edit::editable(item);
        let can = editable.is_ok();
        // An invitation's calendar and reminders are the person's own (DESIGN.md, "An invitation is yours").
        let owns = edit::owns_copy(item);
        let zone = window.zone_of();
        let occurrence = &item.occurrence;
        let lines = Lines::new("Event");
        let pane = place == Place::Pane;
        let mut groups: Vec<(Group, gtk::Widget)> = Vec::new();
        let read: Rc<Read> = Rc::default();
        // The title as it now is, for what the toasts say.
        let named = Rc::new(RefCell::new(title_of(item)));

        // The heading: the title, which edits in place.
        let invited_by = super::invitee::invited_words(item);
        let heading = Line::new(Icon::None, &title_of(item), invited_by.as_deref(), if can { Does::Edits } else { Does::Reads });
        heading.row().add_css_class("cera-line-heading");
        heading.primary().add_css_class("title-2");
        let head_room = if pane { HEAD_BUTTONS - 44 } else { HEAD_BUTTONS };
        // The room is at the line's end, after its pencil, so the pencil shown on hover sits before the buttons.
        heading.add_end(&gtk::Box::builder().width_request(head_room - 6).build());
        if occurrence.cancelled {
            heading.primary().add_css_class("dimmed");
        }
        if can {
            let (window, item, pending, named) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(&named));
            heading.edits_with(move |line| {
                let entry = gtk::Entry::builder().text(named.borrow().as_str()).placeholder_text("Title").hexpand(true).css_classes(["cera-new-title"]).build();
                entry.update_property(&[gtk::accessible::Property::Label("Title")]);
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
                            let said = cera_core::calendar_edits::renamed_said(&now);
                            save(&window, &item, &pending, cera_core::calendar_edits::TITLE_CHANGED, said, move |fields| fields.title = now);
                        }
                        line.set_text(&shown, "");
                    }),
                }
            });
        }
        lines.append(&heading);
        groups.push((Group::Title, heading.row().clone().upcast()));

        // An invitation's answer first, under the title, then what an update changed since and Reply with a Note.
        let noting: Rc<super::invitee::Noting> = Rc::default();
        let answering = occurrence.invited.filter(|_| !occurrence.cancelled);
        let answers = answering.map(|invited| answer_buttons(window, item, invited.answer, &noting));
        if let Some(answers) = &answers {
            lines.append_widget(answers);
            groups.push((Group::Answer, answers.clone().upcast()));
        }
        let copy = super::invitee::copy_lines(window, item, &noting);
        if let Some(copy) = &copy {
            lines.append(copy.changed());
            lines.append(copy.note());
            // Pressing an answer while the note is typed chooses the answer it goes with, the note kept open.
            if let Some(answers) = &answers {
                copy.note().counts_inside(answers);
            }
        }
        // A cancelled copy says who called it off, and its one button takes it off the calendar.
        if occurrence.cancelled {
            lines.append(&Line::new(Icon::Named("dialog-information-symbolic", "Cancelled"), &super::invitee::cancelled_words(item), None, Does::Reads));
            if let Some(remove) = super::invitee::remove_button(window, item) {
                lines.append_widget(&remove);
                groups.push((Group::Answer, remove.upcast()));
            }
        }

        // When.
        let when_now = Rc::new(RefCell::new(occurrence.occurrence.when.clone()));
        let repeat_words: Rc<RefCell<Option<String>>> = Rc::default();
        let (day, times) = when_words(item, &when_now.borrow(), &zone, None);
        let when_line = Line::new(Icon::Named("preferences-system-time-symbolic", "When"), &day, Some(&times), if can { Does::Edits } else { Does::Reads });
        // The zone's line in the pane, said again as the times change.
        let zone_line: Rc<RefCell<Option<Line>>> = Rc::default();
        // Find a Time (the people's) says its answer again as the times change: their length is what it looks for.
        let time_told: super::people::Told = Rc::default();
        let said_when: Rc<dyn Fn()> = {
            let (window, item, when_line, when_now, repeat_words, zone_line, time_told) = (window.clone(), item.clone(), when_line.downgrade(), Rc::clone(&when_now), Rc::clone(&repeat_words), Rc::clone(&zone_line), Rc::clone(&time_told));
            Rc::new(move || {
                let told = time_told.borrow().clone();
                if let Some(told) = told {
                    told();
                }
                if let Some(line) = when_line.upgrade()
                    && !line.is_editing()
                {
                    let (day, times) = when_words(&item, &when_now.borrow(), &window.zone_of(), repeat_words.borrow().as_deref());
                    line.set_text(&day, &times);
                }
                if let (Some(line), Some((words, under))) = (zone_line.borrow().as_ref(), super::pane::zone_words(&when_now.borrow())) {
                    line.set_text(&words, &under);
                }
            })
        };
        if can {
            let (window, item, pending, named, when_now, said_when) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(&named), Rc::clone(&when_now), Rc::clone(&said_when));
            when_line.edits_with(move |line| {
                let editor = WhenEditor::new(&when_now.borrow(), &window.zone_of()).compact();
                {
                    let (window, item, pending, named, when_now) = (window.clone(), item.clone(), Rc::clone(&pending), Rc::clone(&named), Rc::clone(&when_now));
                    editor.on_changed(move |when| {
                        when_now.replace(when.clone());
                        hold_time(&window, &item, &pending, &named, when.clone(), cera_core::calendar_edits::TIME_CHANGED);
                    });
                }
                for entry in [&editor.start_time, &editor.end_time] {
                    line.closes_on_return(entry);
                }
                let fields = when_editor(&editor);
                let (said_when, editor) = (Rc::clone(&said_when), editor.clone());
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
                        let said_when = Rc::clone(&said_when);
                        glib::idle_add_local_once(move || said_when());
                    }),
                }
            });
        }
        lines.append(&when_line);
        groups.push((Group::When, when_line.row().clone().upcast()));
        // What an invitation overlaps, under when.
        if let Some(line) = super::invitee::overlap_line(window, item) {
            lines.append(&line);
        }

        // In the pane: the time zone, then Repeat.
        if pane {
            if let Some((words, under)) = super::pane::zone_words(&when_now.borrow()) {
                let line = Line::new(Icon::Named("web-browser-symbolic", cera_calendar::pane::TIME_ZONE), &words, Some(&under), if can { Does::Opens } else { Does::Reads });
                if can {
                    let (window, item, pending, named, when_now, said_when) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(&named), Rc::clone(&when_now), Rc::clone(&said_when));
                    line.on_press(move |line| {
                        let changed: Rc<dyn Fn(When)> = {
                            let (window, item, pending, named, when_now, said_when) = (window.clone(), item.clone(), Rc::clone(&pending), Rc::clone(&named), Rc::clone(&when_now), Rc::clone(&said_when));
                            Rc::new(move |when: When| {
                                when_now.replace(when.clone());
                                hold_time(&window, &item, &pending, &named, when, "the time zone");
                                said_when();
                            })
                        };
                        super::pane::push(line.row(), cera_calendar::pane::TIME_ZONE, &super::pane::zone_page(&when_now.borrow(), changed));
                    });
                }
                lines.append(&line);
                groups.push((Group::Zone, line.row().clone().upcast()));
                zone_line.replace(Some(line));
            }
            let repeat = repeat_line(window, item, pending, &read, &when_now, &repeat_words, &said_when, can);
            lines.append(&repeat);
            groups.push((Group::Repeat, repeat.row().clone().upcast()));
        }

        // The meeting, right under when.
        if let Some(meeting) = super::meet::card_line(window, item, can && occurrence.invited.is_none()) {
            lines.append(&meeting);
            groups.push((Group::Meeting, meeting.row().clone().upcast()));
        }

        // The place.
        let place_now = occurrence.location.as_deref().map(str::trim).filter(|place| !place.is_empty()).map(str::to_owned);
        if can {
            let line = Line::new(Icon::Named("mark-location-symbolic", "Place"), place_now.as_deref().unwrap_or(cera_calendar::pane::ADD_PLACE), None, Does::Edits);
            line.set_hint(place_now.is_none());
            let place_now = Rc::new(RefCell::new(place_now.unwrap_or_default()));
            let (window, item, pending, named) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(&named));
            line.edits_with(move |line| {
                let entry = gtk::Entry::builder().text(place_now.borrow().as_str()).placeholder_text(cera_calendar::pane::ADD_PLACE).hexpand(true).build();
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
                            let said = cera_core::calendar_edits::place_said(&named.borrow());
                            let kept = now.clone();
                            save(&window, &item, &pending, cera_core::calendar_edits::PLACE_CHANGED, said, move |fields| fields.location = kept);
                        }
                        line.set_text(if now.is_empty() { cera_calendar::pane::ADD_PLACE } else { &now }, "");
                        line.set_hint(now.is_empty());
                    }),
                }
            });
            lines.append(&line);
            groups.push((Group::Place, line.row().clone().upcast()));
        } else if let Some(place) = place_now.as_deref().and_then(|place| cera_calendar::links::place_shown(place, occurrence.link.as_deref())) {
            // A place that is only the meeting's link is the meeting's line's, named by its service.
            let line = Line::new(Icon::Named("mark-location-symbolic", "Place"), place, None, Does::Reads);
            line.set_selectable(true);
            lines.append(&line);
            groups.push((Group::Place, line.row().clone().upcast()));
        }

        // The calendar, with its dot, and its account with two or more; another of the account's that can be written
        // chosen in place.
        let calendar = calendar_line(window, item, can || owns, owns);
        lines.append(&calendar);
        groups.push((Group::Calendar, calendar.row().clone().upcast()));

        // The invitees: in the card summarised, in the pane as rows.
        let organizing = can && occurrence.invited.is_none();
        let (people_summary, people_rows) = if pane {
            // Find a Time puts the event at the time found: the change the time box makes, its zones kept.
            let retime = super::people::Retime {
                told: Rc::clone(&time_told),
                when: Rc::clone(&when_now),
                apply: {
                    let (window, item, pending, named, when_now, said_when) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(&named), Rc::clone(&when_now), Rc::clone(&said_when));
                    Rc::new(move |when: When| {
                        let when = cera_core::calendar_edits::in_zones_of(when, &when_now.borrow());
                        when_now.replace(when.clone());
                        hold_time(&window, &item, &pending, &named, when, cera_core::calendar_edits::TIME_CHANGED);
                        said_when();
                    })
                },
            };
            let people = super::people::People::new(window, item, pending, organizing, &lines, can.then_some(retime));
            if let Some(people) = &people {
                groups.push((Group::People, people.first()));
            }
            (None, people)
        } else {
            (
                people_line(window, item, organizing, copy.as_ref().map(|copy| Rc::clone(&copy.notes))).inspect(|line| {
                    lines.append(line);
                    groups.push((Group::People, line.row().clone().upcast()));
                }),
                None,
            )
        };

        // The reminders, for an event the person may change: in words once read; in the card "›" to the pane, in the
        // pane each one, Add Reminder and Use the Calendar's.
        let reminders = (can || owns).then(|| {
            let yours = owns.then_some(cera_calendar::invitee::YOURS_TO_SET);
            let line = Line::new(Icon::Named("alarm-symbolic", cera_calendar::pane::REMINDERS), cera_calendar::pane::REMINDERS, yours, if pane { Does::Reads } else { Does::Opens });
            if !pane {
                let (window, item) = (window.clone(), item.clone());
                line.on_press(move |line| {
                    close_popover(line.row());
                    super::pane::open_at(&window, &item, Some(Group::Reminders));
                });
            }
            lines.append(&line);
            groups.push((Group::Reminders, line.row().clone().upcast()));
            line
        });
        let reminder_rows = reminders.as_ref().filter(|_| pane).map(|line| super::people::Reminders::new(window, item, pending, &lines, line));

        // The notes: cut at a few lines in the card, whole in the pane.
        if let Some(line) = notes_line(window, item, pending, &named, can, pane) {
            lines.append(&line);
            groups.push((Group::Notes, line.row().clone().upcast()));
        }

        // What marks the event: booked through a page, waiting to be sent or refused.
        for line in [super::booking::card_line(item), super::marks::card_line(window, item)].into_iter().flatten() {
            lines.append(&line);
        }

        // An invitation's copy as the store keeps it: what changed, the notes sent with the answers.
        if let Some(copy) = &copy {
            let (rows, notes) = (people_rows.clone(), Rc::clone(&copy.notes));
            copy.fill(window, item, move || {
                if let Some(rows) = &rows {
                    rows.show_notes(&notes.borrow());
                }
            });
        } else if let Some(rows) = people_rows.clone().filter(|_| !occurrence.attendees.is_empty()) {
            // The organiser's: the notes the attendees sent with their answers, under each of them in the pane.
            super::invitee::read_notes(window, item, move |notes| rows.show_notes(&notes));
        }

        // The repeat in words, the reminders and who is optional, read from the store once the card shows: nothing
        // asked of Proton.
        let filled: Rc<dyn Fn()> = {
            let (said_when, reminders, people_summary, reminder_rows, people_rows, read, item) =
                (Rc::clone(&said_when), reminders.as_ref().map(Line::downgrade), people_summary.as_ref().map(Line::downgrade), reminder_rows.clone(), people_rows.clone(), Rc::clone(&read), item.clone());
            Rc::new(move || {
                said_when();
                let says = read.says_repeat.borrow().clone();
                if let Some(says) = says {
                    says();
                }
                if let Some(line) = reminders.as_ref().and_then(super::line::WeakLine::upgrade).filter(|_| reminder_rows.is_none()) {
                    let all_day = matches!(item.occurrence.occurrence.when, When::AllDay { .. });
                    let (words, under) = reminders_said(&read, all_day);
                    let under = if edit::owns_copy(&item) { cera_calendar::invitee::with_yours_to_set(&under) } else { under };
                    line.set_text(&words, &under);
                }
                if let Some(line) = people_summary.as_ref().and_then(super::line::WeakLine::upgrade) {
                    say_optional(&item, &line, &read);
                }
                let own = read.reminders.borrow().clone();
                if let (Some(rows), Some(own)) = (&reminder_rows, own) {
                    rows.fill(own, read.calendars.borrow().clone());
                }
                if let (Some(rows), Some(people)) = (&people_rows, read.people.borrow().as_ref()) {
                    rows.fill(people);
                }
            })
        };
        fill_from_store(window, item, &read, &repeat_words, filled);

        // The delete button, Edit… (the card's) and the event's menu at the top end, over the heading's room.
        let head = gtk::Box::builder().spacing(6).halign(gtk::Align::End).valign(gtk::Align::Start).margin_top(4).margin_end(4).build();
        let delete = delete_button(window, item, pending);
        if let Some(delete) = &delete {
            head.append(delete);
        }
        let edit_button = (can && !pane).then(|| {
            let button = gtk::Button::builder().label("Edit…").valign(gtk::Align::Center).tooltip_text(crate::tooltips::calendar("edit-event", "All of the event, in its pane")).build();
            let (window, item) = (window.clone(), item.clone());
            button.connect_clicked(move |button| {
                close_popover(button);
                super::pane::open_at(&window, &item, Some(Group::Title));
            });
            head.append(&button);
            button
        });
        let menu = gtk::MenuButton::builder().icon_name("view-more-symbolic").css_classes(["flat"]).valign(gtk::Align::Center).tooltip_text("Event Menu").build();
        super::event_menu::card_menu(window, item, &menu, answering.is_some());
        head.append(&menu);
        {
            let first: gtk::Widget = delete.clone().map(|button| button.upcast()).or_else(|| edit_button.clone().map(|button| button.upcast())).unwrap_or_else(|| menu.clone().upcast());
            let last = menu.clone();
            lines.tab_out(move || first.grab_focus(), move || last.grab_focus());
        }

        let overlay = gtk::Overlay::builder().child(lines.widget()).build();
        overlay.add_overlay(&head);
        let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
        // A series with no one invited: which of its events the pane's changes are for, chosen first. One with people
        // changes whole, as Proton changes it.
        if pane && can && (occurrence.recurring || occurrence.changed_occurrence) && occurrence.attendees.is_empty() {
            card.append(&scope_line(pending));
        }
        card.append(&overlay);
        card.append(&held_line(window, item, pending, place));
        if let Err(why) = editable {
            card.append(&gtk::Label::builder().label(why).xalign(0.0).wrap(true).margin_start(8).margin_end(8).margin_top(2).margin_bottom(4).css_classes(["dimmed", "caption"]).build());
        }
        let pages = gtk::Stack::builder().vhomogeneous(false).hhomogeneous(false).interpolate_size(true).transition_type(gtk::StackTransitionType::SlideLeftRight).build();
        pages.add_named(&card, Some("card"));
        let scrolled = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&pages).build();
        if pane {
            scrolled.set_vexpand(true);
        } else {
            scrolled.set_propagate_natural_height(true);
            scrolled.set_max_content_height(560);
        }
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_start(4).margin_end(4).margin_top(4).margin_bottom(4).build();
        if !pane {
            content.set_width_request(WIDTH);
        }
        content.append(&scrolled);
        content.add_controller(card_keys(window, item));
        if !pane {
            let escape = gtk::EventControllerKey::new();
            let pending = Rc::clone(pending);
            escape.connect_key_pressed(move |_, key, _, _| escape_lets_go(&pending, key));
            content.add_controller(escape);
        }
        // The pane's people and reminder rows live as long as the card: their buttons hold them only weakly.
        {
            let kept = (people_rows, reminder_rows);
            content.connect_destroy(move |_| {
                let _ = &kept;
            });
        }
        Card { content, lines, heading, groups }
    }
}

/// A change of the event's times (`what`: "the time", "the time zone"): saved, or held and shown on the grid where it
/// puts the event.
fn hold_time(window: &CalendarWindow, item: &Item, pending: &Pending, named: &Rc<RefCell<String>>, when: When, what: &'static str) {
    let said = cera_core::calendar_edits::retimed_said(&named.borrow());
    let shown = when.clone();
    if save(window, item, pending, what, said, move |fields| fields.when = when.into()) {
        following::hold(window, Some((shown, named.borrow().clone(), item.calendar.color.clone())));
    }
}

/// The delete button of the card's header (`cera_calendar::pane::delete_button_of`): grey, red on hover and focus as
/// the composer's Discard, its words and act the event's (Delete at once with Undo, Delete… asking which of a series
/// without people, Remove from Calendar for an invitation, at once with no one told for a cancelled one); none for an
/// event that cannot be changed.
fn delete_button(window: &CalendarWindow, item: &Item, pending: &Pending) -> Option<gtk::Button> {
    let repeats = item.occurrence.recurring || item.occurrence.changed_occurrence;
    let button = cera_calendar::pane::delete_button_of(edit::editable(item).is_ok(), edit::removable(item).is_ok(), item.occurrence.cancelled, repeats, !item.occurrence.attendees.is_empty())?;
    let delete = gtk::Button::builder()
        .icon_name("user-trash-symbolic")
        .valign(gtk::Align::Center)
        .css_classes(["flat", "cera-discard"])
        .tooltip_text(crate::tooltips::calendar(button.command, button.words))
        .build();
    delete.update_property(&[gtk::accessible::Property::Label(button.words)]);
    let (window, item, pending) = (window.clone(), item.clone(), Rc::clone(pending));
    delete.connect_clicked(move |delete| {
        // What the card held goes with the event.
        let _ = take_changes(&pending);
        close_popover(delete);
        let (window, item) = (window.clone(), item.clone());
        glib::idle_add_local_once(move || act(&window, &item, "delete-event"));
    });
    Some(delete)
}

/// The Repeat line of the pane: the rule in words, pressed its named choices in place (`Preset::offered_in`, by the
/// week's start), Custom… a sub-page; one event of a series changed alone says so and reads only.
#[allow(clippy::too_many_arguments, reason = "the card's parts it reads and says")]
fn repeat_line(window: &CalendarWindow, item: &Item, pending: &Pending, read: &Rc<Read>, when_now: &Rc<RefCell<When>>, repeat_words: &Rc<RefCell<Option<String>>>, said_when: &Rc<dyn Fn()>, can: bool) -> Line {
    use cera_calendar::custom::{Custom, Preset};
    let alone = item.occurrence.changed_occurrence;
    let repeats = item.occurrence.recurring;
    let words = cera_calendar::pane::repeat_line(None, alone);
    let shown = if repeats && !alone { "Repeats".to_owned() } else { words };
    let line = Line::new(Icon::Named("media-playlist-repeat-symbolic", "Repeat"), &shown, None, if can && !alone { Does::Edits } else { Does::Reads });
    // Said again once the rule is read or chosen: the line and the When line's repeat.
    let says: Rc<dyn Fn()> = {
        let (line, repeat_words, said_when) = (line.downgrade(), Rc::clone(repeat_words), Rc::clone(said_when));
        Rc::new(move || {
            said_when();
            if let Some(line) = line.upgrade()
                && !line.is_editing()
            {
                line.set_text(&cera_calendar::pane::repeat_line(repeat_words.borrow().as_deref(), alone), "");
            }
        })
    };
    read.says_repeat.replace(Some(Rc::clone(&says)));
    if !can || alone {
        return line;
    }
    let (window, item, pending, read, when_now, repeat_words) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(read), Rc::clone(when_now), Rc::clone(repeat_words));
    line.edits_with(move |line| {
        let says = Rc::clone(&says);
        let zone = window.zone_of();
        let week_start = window.week_start();
        let start = super::views::first_day(&when_now.borrow(), &zone);
        let all_day = matches!(*when_now.borrow(), When::AllDay { .. });
        let rule = read.rule.borrow().clone();
        let custom_now = rule.as_deref().and_then(|rule| Custom::from_rule(rule, start, &zone));
        let presets = Preset::offered_in(start, week_start);
        let mut choices = vec![cera_calendar::custom::DOES_NOT_REPEAT.to_owned()];
        choices.extend(presets.iter().map(|preset| preset.title_in(start, week_start)));
        let custom_words = custom_now.as_ref().filter(|custom| Preset::of_in(custom, start, week_start).is_none()).map(|custom| custom.words_in(start, week_start));
        choices.push(custom_words.clone().map_or_else(|| cera_core::calendar_repeat::CUSTOM_CHOICE.to_owned(), |words| format!("{words}…")));
        let at = match (&rule, &custom_now) {
            (None, _) => 0,
            (Some(_), Some(custom)) => Preset::of_in(custom, start, week_start).and_then(|preset| presets.iter().position(|each| *each == preset)).map_or(choices.len() - 1, |at| at + 1),
            (Some(_), None) => choices.len() - 1,
        };
        let menu = gtk::DropDown::from_strings(&choices.iter().map(String::as_str).collect::<Vec<_>>());
        shrinks(&menu);
        menu.set_selected(at as u32);
        menu.update_property(&[gtk::accessible::Property::Label("Repeat")]);
        let give: Rc<dyn Fn(Option<String>, Option<String>)> = {
            let (window, item, pending, read, repeat_words, says) = (window.clone(), item.clone(), Rc::clone(&pending), Rc::clone(&read), Rc::clone(&repeat_words), Rc::clone(&says));
            Rc::new(move |rule: Option<String>, words: Option<String>| {
                if rule == *read.rule.borrow() {
                    return;
                }
                read.rule.replace(rule.clone());
                repeat_words.replace(words);
                pending.new_rule.set(true);
                let said = format!("Changed the repeat of “{}”", title_of(&item));
                save(&window, &item, &pending, "the repeat", said, move |fields| fields.repeat = rule);
                says();
            })
        };
        let custom_at = choices.len() - 1;
        {
            let (give, line) = (Rc::clone(&give), line.clone());
            menu.connect_selected_notify(move |menu| {
                let chosen = menu.selected() as usize;
                let zone = jiff::tz::TimeZone::system();
                if chosen == 0 {
                    give(None, None);
                } else if let Some(preset) = chosen.checked_sub(1).and_then(|at| presets.get(at)).filter(|_| chosen != custom_at) {
                    let custom = preset.custom_in(start, week_start);
                    give(Some(custom.rule(start, all_day, &zone)), Some(custom.words_in(start, week_start)));
                } else {
                    // Custom…: a sub-page, its rule given as it is left.
                    let custom = custom_now.clone().unwrap_or_else(|| Custom::new(start));
                    let give = Rc::clone(&give);
                    let page = super::repeat::page(start, custom, move |custom| {
                        give(Some(custom.rule(start, all_day, &zone)), Some(custom.words_in(start, week_start)));
                    });
                    super::pane::push_page(line.row(), &page);
                }
            });
        }
        Editor { widget: menu.clone().upcast(), focus: menu.upcast(), commit: Box::new(|| {}) }
    });
    line
}

/// The reminders' words for the card's line: each in words, "From the calendar" under the calendar's.
fn reminders_said(read: &Read, all_day: bool) -> (String, String) {
    let own = read.reminders.borrow();
    let calendar = read.calendars.borrow();
    cera_core::calendar_pane::reminders_said(own.as_ref().map(|own| own.as_deref()), calendar.as_ref(), all_day, &clock)
}

/// A menu whose button cuts its words with "…" where the room ends, so a long choice ("Every week on Thursday, 3
/// times…") never widens the pane; its list keeps them whole.
pub(super) fn shrinks(menu: &gtk::DropDown) {
    let label = |ellipsize: bool| {
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(move |_, item| {
            if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
                let label = gtk::Label::builder().xalign(0.0).build();
                if ellipsize {
                    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                }
                item.set_child(Some(&label));
            }
        });
        factory.connect_bind(|_, item| {
            if let Some(item) = item.downcast_ref::<gtk::ListItem>()
                && let (Some(label), Some(words)) = (item.child().and_downcast::<gtk::Label>(), item.item().and_downcast::<gtk::StringObject>())
            {
                label.set_label(&words.string());
            }
        });
        factory
    };
    menu.set_factory(Some(&label(true)));
    menu.set_list_factory(Some(&label(false)));
}

/// The card's people line again, those optional named so ("Bo Lund (optional)"), once the event is read.
fn say_optional(item: &Item, line: &Line, read: &Read) {
    let Some(people) = read.people.borrow().clone() else { return };
    if item.occurrence.attendees.is_empty() || !people.iter().any(|invitee| invitee.optional) {
        return;
    }
    let names: Vec<String> = item
        .occurrence
        .attendees
        .iter()
        .map(|attendee| {
            let optional = people.iter().any(|invitee| invitee.optional && invitee.email.eq_ignore_ascii_case(&attendee.person.email));
            cera_calendar::card::invitee_name(&shown_name(&item.user_id, &attendee.person), optional)
        })
        .collect();
    let secondary = line.secondary_text();
    line.set_text(&cera_core::calendar::invitees_summary(&names), &secondary);
}

/// The When editor's fields in its line: the start's day; the start's time, "to", the end's day where it differs, its
/// time and the length; All Day with its switch. The zone is the pane's own line.
pub(super) fn when_editor(editor: &WhenEditor) -> gtk::Grid {
    let grid = gtk::Grid::builder().column_spacing(8).row_spacing(8).build();
    editor.start_date.set_halign(gtk::Align::Start);
    grid.attach(&editor.start_date, 0, 0, 4, 1);
    grid.attach(&editor.start_time, 0, 1, 1, 1);
    grid.attach(&gtk::Label::builder().label("to").css_classes(["dimmed"]).build(), 1, 1, 1, 1);
    grid.attach(&editor.end_date, 2, 1, 1, 1);
    grid.attach(&editor.end_time, 3, 1, 1, 1);
    // The length the reading line said stays in sight while it is edited (the first review's step 4).
    grid.attach(&editor.length, 4, 1, 1, 1);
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
fn calendar_line(window: &CalendarWindow, item: &Item, can: bool, owns: bool) -> Line {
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
    // An invitation's copy is the person's to move: said under it where there is somewhere to move it.
    let under = (owns && calendars.len() > 1).then_some(cera_calendar::invitee::YOURS_TO_MOVE);
    let line = Line::new(Icon::Dot(&class), &name, under, if calendars.len() > 1 { Does::Edits } else { Does::Reads });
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

/// The invitees' line: their names summarised and their answers counted. For the organiser, "›" opens the pane at
/// them, and with none invited yet it says "Add Attendees"; for an invitation it opens their list in the card, the
/// organiser first, each name opening the person's popover.
fn people_line(window: &CalendarWindow, item: &Item, organizing: bool, notes: Option<Rc<RefCell<HashMap<String, String>>>>) -> Option<Line> {
    let occurrence = &item.occurrence;
    let icon = Icon::Named("system-users-symbolic", "Attendees");
    if occurrence.attendees.is_empty() {
        if organizing && !occurrence.cancelled {
            let line = Line::new(icon, "Add Attendees", None, Does::Opens);
            line.set_hint(true);
            let (window, item) = (window.clone(), item.clone());
            line.on_press(move |line| {
                close_popover(line.row());
                super::pane::open_at(&window, &item, Some(Group::People));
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
            super::pane::open_at(&window, &item, Some(Group::People));
        } else {
            show_people(&window, &item, line, notes.as_ref().map(|notes| notes.borrow().clone()).unwrap_or_default());
        }
    });
    Some(line)
}

/// An invitation's people in the card, in place of its lines (Go To's "›": a list opened in the same place): the
/// organiser, then each attendee with their answer, each opening the person's popover. Back or Escape returns to the
/// lines, the focus on the invitees' line.
fn show_people(window: &CalendarWindow, item: &Item, line: &Line, notes: HashMap<String, String>) {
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
        page.append(&person_button(&host, item, organizer, &super::invitee::named(item, organizer), Some("organiser")));
    }
    for attendee in &occurrence.attendees {
        page.append(&person_button(&host, item, &attendee.person, &super::invitee::named(item, &attendee.person), Some(short_answer(attendee.answer))));
        // The note they sent with their answer, under them.
        if let Some(note) = notes.get(&attendee.person.email.to_lowercase()) {
            page.append(&gtk::Label::builder().label(format!("“{note}”")).xalign(0.0).wrap(true).margin_start(12).margin_bottom(4).css_classes(["dimmed", "caption"]).build());
        }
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

/// The notes' line: their words, cut at a few lines in the card (whole in the pane, `whole`), pressed to edit them
/// whole; "Add Notes" (`cera_calendar::pane::ADD_NOTES`) while there are none. One that cannot be changed shows them whole, to be selected and copied.
fn notes_line(window: &CalendarWindow, item: &Item, pending: &Pending, named: &Rc<RefCell<String>>, can: bool, whole: bool) -> Option<Line> {
    let notes = item.occurrence.description.as_deref().map(str::trim).filter(|notes| !notes.is_empty()).map(str::to_owned);
    let icon = Icon::Named("document-edit-symbolic", "Notes");
    if !can {
        let line = Line::new(icon, &notes?, None, Does::Reads);
        line.set_selectable(true);
        return Some(line);
    }
    let line = Line::new(icon, notes.as_deref().unwrap_or(cera_calendar::pane::ADD_NOTES), None, Does::Edits);
    line.set_hint(notes.is_none());
    if !whole {
        cut(&line);
    }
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
                    let said = cera_core::calendar_edits::notes_said(&named.borrow());
                    let kept = now.clone();
                    save(&window, &item, &pending, cera_core::calendar_edits::NOTES_CHANGED, said, move |fields| fields.description = kept);
                }
                line.set_text(if now.is_empty() { cera_calendar::pane::ADD_NOTES } else { &now }, "");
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

/// Reads what the card says beyond the grid's occurrence from the store (the repeat's rule, the event's reminders,
/// who is optional) and the calendar's own reminders from what the core keeps with the calendar, asking Proton nothing
/// (`OpenAccount::read_target`, `OpenAccount::kept_calendar_details`), into `read`, then calls `filled`; with nothing
/// read, the lines keep their plain words ("Repeats", "Reminders").
fn fill_from_store(window: &CalendarWindow, item: &Item, read: &Rc<Read>, repeat_words: &Rc<RefCell<Option<String>>>, filled: Rc<dyn Fn()>) {
    let Some(open) = edit::account(window, &item.user_id) else { return };
    let (target, calendar_id) = (edit::target(item), item.calendar.id.clone());
    let (window, item, read, repeat_words) = (window.clone(), item.clone(), Rc::clone(read), Rc::clone(repeat_words));
    tasks::run(
        async move {
            let fields = open.read_target(&target).await.ok();
            let kept = open.kept_calendar_details(&calendar_id).await;
            (fields, kept)
        },
        move |(fields, kept)| {
            let Some(fields) = fields else { return };
            let zone = window.zone_of();
            if let Some(rule) = fields.repeat.as_deref() {
                let start = super::views::first_day(&item.occurrence.occurrence.when, &zone);
                let words = cera_calendar::custom::Custom::from_rule(rule, start, &zone).map(|custom| custom.words_in(start, window.week_start()));
                repeat_words.replace(words);
            }
            read.rule.replace(fields.repeat.clone());
            read.reminders.replace(Some(fields.reminders.clone()));
            read.calendars.replace(kept);
            read.people.replace(Some(fields.attendees.clone()));
            filled();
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
            Some(link) => crate::meeting::join_as(Some(window.window()), link, Some(&item.user_id)),
            None => window.toast("This event has no meeting to join"),
        },
        "edit-event" => super::pane::open_at(window, item, None),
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
        assert_eq!(side(200.0, 600.0, 444.0), gtk::PositionType::Right);
        assert_eq!(side(600.0, 100.0, 444.0), gtk::PositionType::Left, "no room on the right");
        assert_eq!(side(360.0, 2.0, 444.0), gtk::PositionType::Bottom, "Day's event spans the window: 360 px of sidebar on the left is too little");
        assert_eq!(side(425.0, 0.0, 444.0), gtk::PositionType::Bottom, "425 px is less than the card with its padding, shadow and arrow");
        assert_eq!(side(0.0, 0.0, 444.0), gtk::PositionType::Bottom);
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
                uid: None,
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
        open_in(window, item, Place::Popover)
    }

    fn open_in(window: &CalendarWindow, item: &Item, place: Place) -> (gtk::Window, gtk::Box) {
        let pending: Pending = Rc::default();
        let card = Card::new(window, item, &pending, place, None);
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
            let prominent: Vec<gtk::Button> = all::<gtk::Button>(&card).into_iter().filter(|button| button.has_css_class("suggested-action") && button.is_mapped()).collect();
            assert_eq!(prominent.len(), 1, "one prominent button");
            assert_eq!(prominent[0].label().as_deref(), Some("Join Proton Meet"));
            let rows = all::<gtk::ListBoxRow>(&card);
            let with = |class: &str| rows.iter().filter(|row| !all::<gtk::Image>(*row).iter().all(|image| !image.has_css_class(class))).count();
            assert!(with("cera-line-pencil") >= 3, "the title, when and the place edit in place");
            assert_eq!(with("cera-line-opens"), 2, "the invitees and the reminders open the pane there");
            assert!(all::<gtk::Button>(&card).iter().any(|button| button.label().as_deref() == Some("Edit…")), "Edit… at its top");
            shown.destroy();
            window.window().close();
        });
    }

    /// An event's card goes beside the event, below it where neither side has room (Day), and over the event's left
    /// part where the window has not the height for it either, as the new event's card lies over its placeholder.
    #[test]
    fn an_event_card_lies_over_the_event_where_nothing_has_room() {
        let room = |left, right, below, above| Room { left, right, below, above };
        assert_eq!(placed(room(100.0, 900.0, 50.0, 50.0), 200.0, 444.0, 700.0), (gtk::PositionType::Right, None), "beside it");
        assert_eq!(placed(room(900.0, 100.0, 50.0, 50.0), 200.0, 444.0, 700.0), (gtk::PositionType::Left, None), "on its left");
        assert_eq!(placed(room(100.0, 100.0, 500.0, 50.0), 800.0, 444.0, 400.0), (gtk::PositionType::Bottom, None), "Day: below it, room for its height");
        assert_eq!(placed(room(100.0, 100.0, 50.0, 450.0), 800.0, 444.0, 400.0), (gtk::PositionType::Bottom, None), "above it, GTK moves it there");
        // A mid-day event in a window 800 pixels tall: a card of 700 pixels fits neither below nor above.
        assert_eq!(placed(room(100.0, 100.0, 200.0, 300.0), 800.0, 444.0, 700.0), (gtk::PositionType::Right, Some(456.0)), "over its left part");
        assert_eq!(placed(room(0.0, 0.0, 100.0, 100.0), 300.0, 444.0, 700.0), (gtk::PositionType::Bottom, None), "too narrow an event to lie over");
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
            let _card = Card::new(&window, &item, &pending, Place::Popover, None);
            let line = |pending: &Pending| pending.line.borrow().as_ref().map(|held| (held.line.clone(), held.words.label().to_string(), held.under.label().to_string(), held.send.label().map(|label| label.to_string()))).expect("the held line");
            assert!(!line(&pending).0.is_visible(), "hidden while nothing waits");
            for what in ["the time", "the place", "the time"] {
                assert!(save(&window, &item, &pending, what, String::new(), |_| {}), "a meeting's change waits");
            }
            let (shown_line, words, under, send) = line(&pending);
            assert!(shown_line.is_visible());
            assert_eq!(words, "Not sent yet: the time and the place");
            assert_eq!(under, "Anna Berg and Bo Lund are told when the card closes", "who is told, and when");
            assert_eq!(send.as_deref(), Some("Send Now"));
            assert_eq!(to_commit(&pending).map(|changes| changes.len()), Some(3), "leaving the card sends what waits");
            assert!(!shown_line.is_visible());

            assert!(save(&window, &item, &pending, "the notes", String::new(), |_| {}));
            assert_eq!(escape_lets_go(&pending, gtk::gdk::Key::Escape), glib::Propagation::Proceed, "the card's own Escape closes it");
            assert!(to_commit(&pending).is_none(), "Escape lets it go");

            let mut repeating = meeting(false);
            repeating.occurrence.attendees.clear();
            repeating.occurrence.recurring = true;
            let pending: Pending = Rc::default();
            let _card = Card::new(&window, &repeating, &pending, Place::Popover, None);
            assert!(save(&window, &repeating, &pending, "the title", String::new(), |_| {}));
            let (_, words, under, send) = line(&pending);
            assert_eq!(words, "Not saved yet: the title");
            assert_eq!(under, "Saved when the card closes", "no one is told");
            assert_eq!(send.as_deref(), Some("Save Now"));
            window.window().close();
        });
    }

    /// The card's header deletes (the maintainer, 2026-12-30: "I need delete often"): a trash button before Edit… and
    /// the menu, grey until hovered or focused, its words the event's; an invitation's removes it from the person's
    /// calendar. The words for each kind of event, and none for one that cannot be changed, are the core's
    /// (`cera_calendar::pane::delete_button`).
    #[test]
    fn the_cards_header_deletes_in_the_events_words() {
        crate::gtk_test::run("the_cards_header_deletes_in_the_events_words", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("delete");
            let trash = |card: &gtk::Box| all::<gtk::Button>(card).into_iter().filter(|button| button.icon_name().as_deref() == Some("user-trash-symbolic") && button.has_css_class("cera-discard")).collect::<Vec<_>>();
            let mut alone = meeting(false);
            alone.occurrence.attendees.clear();
            alone.occurrence.organizer = None;
            let (shown, card) = open_card(&window, &alone);
            let found = trash(&card);
            assert_eq!(found.len(), 1, "one delete button");
            assert_eq!(found[0].tooltip_text().as_deref(), Some("Delete (Delete)"), "a one-off goes at once, with Undo");
            let head: Vec<gtk::Widget> = found[0].parent().map(|head| {
                let mut children = Vec::new();
                let mut child = head.first_child();
                while let Some(now) = child {
                    child = now.next_sibling();
                    children.push(now);
                }
                children
            }).unwrap_or_default();
            assert_eq!(head.first(), Some(&found[0].clone().upcast::<gtk::Widget>()), "before Edit… and the menu");
            assert!(head.iter().any(|widget| widget.downcast_ref::<gtk::Button>().is_some_and(|button| button.label().as_deref() == Some("Edit…"))));
            shown.destroy();
            let (shown, card) = open_card(&window, &meeting(false));
            assert_eq!(trash(&card)[0].tooltip_text().as_deref(), Some("Delete (Delete)"), "a meeting goes at once, its people told with Undo");
            shown.destroy();
            let (shown, card) = open_card(&window, &meeting(true));
            assert_eq!(trash(&card)[0].tooltip_text().as_deref(), Some("Remove from Calendar (Delete)"), "an invitation is removed, its organiser told with Undo");
            shown.destroy();
            window.window().close();
        });
    }

    /// The pane is the card grown: the same lines with the groups the popover leaves out (the time zone, Repeat, the
    /// people as rows, the reminders), no Edit…, the notes whole, and the delete button in its header too.
    #[test]
    fn the_pane_grows_the_card() {
        crate::gtk_test::run("the_pane_grows_the_card", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("pane");
            let (shown, card) = open_in(&window, &meeting(false), Place::Pane);
            let words: Vec<String> = all::<gtk::Label>(&card).iter().map(|label| label.label().to_string()).collect();
            assert!(words.iter().any(|words| words == "Time Zone"), "the zone's line: {words:?}");
            assert!(words.iter().any(|words| words == "Does Not Repeat"), "Repeat: {words:?}");
            assert!(words.iter().any(|words| words == "Anna Berg"), "each person a row: {words:?}");
            assert!(words.iter().any(|words| words == "Going") && words.iter().any(|words| words == "Not answered yet"), "with their answers: {words:?}");
            assert!(words.iter().any(|words| words == "Add People") && words.iter().any(|words| words == "Add Reminder"), "{words:?}");
            assert!(all::<gtk::Button>(&card).iter().all(|button| button.label().as_deref() != Some("Edit…")), "no Edit… in the pane");
            assert!(all::<gtk::Button>(&card).iter().any(|button| button.icon_name().as_deref() == Some("user-trash-symbolic")), "the delete button");
            // Once the card has been read, its rows still answer: Add Reminder adds one (found on the VM: the rows were
            // let go with the reading, so the press did nothing).
            crate::gtk_test::spin(std::time::Duration::from_millis(300));
            let add = all::<gtk::ListBoxRow>(&card).into_iter().find(|row| all::<gtk::Label>(row).iter().any(|label| label.label() == "Add Reminder")).expect("Add Reminder");
            add.emit_by_name::<()>("activate", &[]);
            crate::gtk_test::spin(std::time::Duration::from_millis(100));
            let words: Vec<String> = all::<gtk::Label>(&card).iter().map(|label| label.label().to_string()).collect();
            assert!(words.iter().any(|words| words == "10 minutes before"), "a reminder added: {words:?}");
            shown.destroy();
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
            // What the organiser wrote reads only; the note to send with the answer is the person's own.
            let editing: Vec<&gtk::ListBoxRow> = rows.iter().filter(|row| row.has_css_class("cera-line") && all::<gtk::Image>(*row).iter().any(|image| image.has_css_class("cera-line-pencil"))).collect();
            let edits_words = |row: &gtk::ListBoxRow| all::<gtk::Label>(row).iter().map(|label| label.label().to_string()).collect::<Vec<_>>();
            assert_eq!(editing.len(), 1, "only Reply with a Note edits in place");
            assert!(edits_words(editing[0]).iter().any(|words| words == "Reply with a Note"), "{:?}", edits_words(editing[0]));
            assert!(all::<gtk::Button>(&card).iter().all(|button| button.label().as_deref() != Some("Edit…")), "no Edit…");
            let words: Vec<String> = all::<gtk::Label>(&card).iter().map(|label| label.label().to_string()).collect();
            assert!(words.iter().any(|words| words == "Only the organiser can change this event"), "why, at its foot: {words:?}");
            assert!(words.iter().any(|words| words.starts_with("Organised by Jane Doe")), "the organiser: {words:?}");
            assert!(words.iter().any(|words| words == "Jane Doe invited you"), "whose invitation, under the title: {words:?}");
            // Its reminders are the person's own; Join is there however far off the meeting is.
            assert!(words.iter().any(|words| words.contains("Yours to set")), "{words:?}");
            assert!(all::<gtk::Button>(&card).iter().any(|button| button.label().as_deref() == Some("Join Proton Meet")), "Join always");
            shown.destroy();
            window.window().close();
        });
    }

    /// Pressing an answer while the note is typed chooses the answer the note goes with: the field stays open, what was
    /// typed kept, and Send sends them together (found on the VM: the press moved the focus out of the note's line,
    /// which closed it, so the answer went at once without the note).
    #[test]
    fn an_answer_pressed_while_noting_goes_with_the_note() {
        crate::gtk_test::run("an_answer_pressed_while_noting_goes_with_the_note", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("noting");
            let (shown, card) = open_in(&window, &meeting(true), Place::Pane);
            let note = all::<gtk::ListBoxRow>(&card).into_iter().find(|row| all::<gtk::Label>(row).iter().any(|label| label.label() == "Reply with a Note")).expect("Reply with a Note");
            note.emit_by_name::<()>("activate", &[]);
            spin();
            let entry = all::<gtk::Entry>(&card).into_iter().find(|entry| entry.placeholder_text().as_deref() == Some(cera_calendar::invitee::NOTE_PLACEHOLDER)).expect("the note's field");
            entry.set_text("Might be late");
            let answers = all::<adw::ToggleGroup>(&card).into_iter().next().expect("the answers");
            let press = all::<gtk::Widget>(&answers).into_iter().find(|widget| widget.is_focusable()).expect("an answer to focus");
            assert!(press.grab_focus(), "the answer takes the focus, as a click does");
            spin();
            answers.set_active_name(Some("maybe"));
            spin();
            assert!(entry.is_mapped(), "the note's field is still open");
            assert_eq!(entry.text(), "Might be late");
            let send = all::<gtk::Button>(&card).into_iter().find(|button| button.label().as_deref() == Some(cera_calendar::invitee::SEND_NOTE)).expect("Send");
            assert!(send.is_sensitive(), "Send goes with the answer chosen");
            shown.destroy();
            window.window().close();
        });
    }

    /// The pane's person rows open the person popover, as a name does everywhere (LB4, from EV3a): pressing a row of the
    /// organiser's own event opens it (the row's menu is its ⋮, the Menu key and Shift+F10), and so does one of an
    /// invitation, whose rows read only.
    #[test]
    fn the_panes_person_rows_open_the_person_popover() {
        crate::gtk_test::run("the_panes_person_rows_open_the_person_popover", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("person-rows");
            for invited in [false, true] {
                let (shown, card) = open_in(&window, &meeting(invited), Place::Pane);
                crate::gtk_test::spin(std::time::Duration::from_millis(300));
                for name in ["Anna Berg", "Bo Lund"] {
                    let row = all::<gtk::ListBoxRow>(&card).into_iter().find(|row| all::<gtk::Label>(row).iter().any(|label| label.label() == name)).expect("the person's row");
                    assert!(row.is_activatable(), "{name}: a row that opens something (invited: {invited})");
                    row.emit_by_name::<()>("activate", &[]);
                    // The popover is made once the store has been read for the card, then taken off its row once it closes,
                    // which a display with no input does at once: watch for it.
                    let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
                    let mut opened = false;
                    while !opened && std::time::Instant::now() < until {
                        glib::MainContext::default().iteration(false);
                        opened = row.observe_children().into_iter().flatten().any(|child| child.downcast_ref::<gtk::Popover>().is_some());
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
                    assert!(opened, "{name}: pressing the row opens the person popover (invited: {invited})");
                    spin();
                }
                if !invited {
                    let menus = all::<gtk::MenuButton>(&card).into_iter().filter(|button| button.tooltip_text().as_deref() == Some("Make Optional or Required, Remove")).count();
                    assert_eq!(menus, 2, "the organiser's menu stays on each row's own button");
                }
                shown.destroy();
            }
            window.window().close();
        });
    }

    /// In the pane a person's row pushes their sub-page (E4a's drawing, from EV3a): their card, what they are in this
    /// event (their answer; for the organiser's own event Optional and Remove from Event) and the person popover's
    /// actions; with no plan read to have busy slots, no Busy Times line. An invitation's sub-page reads only.
    #[test]
    fn a_person_row_in_the_pane_pushes_their_sub_page() {
        crate::gtk_test::run("a_person_row_in_the_pane_pushes_their_sub_page", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("person-page");
            for invited in [false, true] {
                let pending: Pending = Rc::default();
                let card = Card::new(&window, &meeting(invited), &pending, Place::Pane, None);
                let nav = adw::NavigationView::new();
                nav.add(&adw::NavigationPage::builder().title("Details").tag("details").child(&card.content).build());
                let shown = gtk::Window::builder().child(&nav).default_width(360).default_height(800).build();
                shown.present();
                crate::gtk_test::spin(std::time::Duration::from_millis(300));
                let row = all::<gtk::ListBoxRow>(&card.content).into_iter().find(|row| all::<gtk::Label>(row).iter().any(|label| label.label() == "Anna Berg")).expect("Anna's row");
                row.emit_by_name::<()>("activate", &[]);
                spin();
                let page = nav.visible_page().expect("a page");
                assert_eq!(page.title(), "Anna Berg", "her sub-page (invited: {invited})");
                let words: Vec<String> = all::<gtk::Label>(&page).iter().filter(|label| label.is_mapped()).map(|label| label.label().to_string()).collect();
                assert!(words.iter().any(|words| words == cera_calendar::pane::IN_THIS_EVENT), "{words:?}");
                assert!(words.iter().any(|words| words == "Going"), "her answer: {words:?}");
                assert_eq!(words.iter().any(|words| words == cera_calendar::pane::OPTIONAL), !invited, "Optional is the organiser's: {words:?}");
                assert_eq!(words.iter().any(|words| words == cera_calendar::pane::REMOVE_FROM_EVENT), !invited, "{words:?}");
                assert!(!words.iter().any(|words| words == cera_calendar::busy::BUSY_TIMES), "no busy times without a plan that has them: {words:?}");
                assert!(words.iter().any(|words| words == "Copy Address"), "the person popover's actions: {words:?}");
                nav.pop();
                spin();
                shown.destroy();
            }
            window.window().close();
        });
    }

    /// Busy Times per person (D-0077): where a person's times are drawn, their row's menu and their sub-page offer Hide Busy
    /// Times, and once it is done Show Busy Times, for that person alone; their dot is a ring while hidden and Proton's
    /// "Availability unknown" stays on the row of one whose times it cannot give, with no line to hide.
    #[test]
    fn a_persons_busy_times_are_hidden_and_shown_from_their_row_and_their_page() {
        crate::gtk_test::run("a_persons_busy_times_are_hidden_and_shown_from_their_row_and_their_page", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("busy-toggle");
            let item = meeting(false);
            super::super::busy::set_for_test(&window, "u", &item.event_key(), &[("anna@example.com", true), ("bo@example.com", false)]);
            let pending: Pending = Rc::default();
            let card = Card::new(&window, &item, &pending, Place::Pane, None);
            let nav = adw::NavigationView::new();
            nav.add(&adw::NavigationPage::builder().title("Details").tag("details").child(&card.content).build());
            let shown = gtk::Window::builder().child(&nav).default_width(360).default_height(800).build();
            shown.present();
            crate::gtk_test::spin(std::time::Duration::from_millis(300));
            let dots = |widget: &gtk::Box| all::<gtk::Label>(widget).into_iter().filter(|label| label.has_css_class("cera-glyph") && (label.label() == "●" || label.label() == "○")).collect::<Vec<_>>();
            let visible: Vec<String> = dots(&card.content).iter().filter(|dot| dot.is_visible()).map(|dot| dot.label().to_string()).collect();
            assert_eq!(visible, ["●"], "Anna's times are drawn, Bo's are not known: {visible:?}");
            let words: Vec<String> = all::<gtk::Label>(&card.content).iter().map(|label| label.label().to_string()).collect();
            assert!(words.iter().any(|words| words.contains("Availability unknown")), "Bo's row says so: {words:?}");
            let menus: Vec<gtk::MenuButton> = all::<gtk::MenuButton>(&card.content).into_iter().filter(|button| button.tooltip_text().as_deref() == Some("Make Optional or Required, Remove")).collect();
            let first_of = |menu: &gtk::MenuButton| {
                let model = menu.menu_model().expect("a menu");
                let section = model.item_link(0, "section").expect("the busy section first");
                (section.n_items() > 0).then(|| section.item_attribute_value(0, "label", None).and_then(|label| label.get::<String>()).unwrap_or_default())
            };
            assert_eq!(first_of(&menus[0]), Some("Hide Busy Times".to_owned()), "Anna's menu");
            assert_eq!(first_of(&menus[1]), None, "Bo's menu has no line about busy times");

            let row = all::<gtk::ListBoxRow>(&card.content).into_iter().find(|row| all::<gtk::Label>(row).iter().any(|label| label.label() == "Anna Berg")).expect("Anna's row");
            row.emit_by_name::<()>("activate", &[]);
            spin();
            let page = nav.visible_page().expect("her page");
            let toggle = |page: &adw::NavigationPage| all::<adw::ButtonRow>(page).into_iter().find(|row| row.is_visible() && row.title().ends_with("Busy Times"));
            let row = toggle(&page).expect("a line that hides her busy times");
            assert_eq!(row.title(), "Hide Busy Times");
            row.emit_by_name::<()>("activated", &[]);
            crate::gtk_test::spin(std::time::Duration::from_millis(200));
            assert_eq!(toggle(&page).expect("the line").title(), "Show Busy Times", "it says the action that undoes it");
            nav.pop();
            crate::gtk_test::spin(std::time::Duration::from_millis(200));
            let visible: Vec<String> = dots(&card.content).iter().filter(|dot| dot.is_visible()).map(|dot| dot.label().to_string()).collect();
            assert_eq!(visible, ["○"], "hidden: a ring: {visible:?}");
            assert_eq!(first_of(&menus[0]), Some("Show Busy Times".to_owned()), "her menu says so too");
            shown.destroy();
            window.window().close();
        });
    }

    /// The pane's held bar keeps its words wide at 360: Discard and Send Now are a row of their own under them, so the
    /// words are not squeezed to a few letters a line beside two buttons (seen on the VM, EV3b).
    #[test]
    fn the_panes_held_bar_keeps_its_words_wide_at_360() {
        crate::gtk_test::run("the_panes_held_bar_keeps_its_words_wide_at_360", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("held-bar");
            let item = meeting(false);
            let pending: Pending = Rc::default();
            let card = Card::new(&window, &item, &pending, Place::Pane, None);
            let shown = gtk::Window::builder().child(&card.content).default_width(360).default_height(700).build();
            shown.present();
            spin();
            assert!(save(&window, &item, &pending, "the time", String::new(), |_| {}), "a meeting's change waits");
            assert!(save(&window, &item, &pending, "the place", String::new(), |_| {}));
            spin();
            let (words, under, send, line) = pending.line.borrow().as_ref().map(|held| (held.words.clone(), held.under.clone(), held.send.clone(), held.line.clone())).expect("the held line");
            let discard = all::<gtk::Button>(&card.content).into_iter().find(|button| button.label().as_deref() == Some(cera_calendar::pane::DISCARD)).expect("Discard");
            assert!(line.is_visible() && words.is_mapped());
            // Laid out so the words have the whole width (a display with no client ticks no frames, so the shape is what
            // is checked): the words over the buttons, the buttons a row of their own at the end.
            assert_eq!(line.orientation(), gtk::Orientation::Vertical, "the pane's bar stacks its words over its buttons");
            let buttons = send.parent().expect("a row of buttons");
            assert!(buttons != line && discard.parent().as_ref() == Some(&buttons), "Discard and Send Now in a row of their own");
            assert_eq!(buttons.parent().as_ref(), Some(line.upcast_ref::<gtk::Widget>()));
            assert_eq!(buttons.halign(), gtk::Align::End);
            assert!(buttons.prev_sibling().is_some_and(|texts| under.is_ancestor(&texts) && words.is_ancestor(&texts)), "under the words");
            assert!(discard.prev_sibling().is_none() && discard.next_sibling().as_ref() == Some(send.upcast_ref::<gtk::Widget>()), "Discard, then Send Now at the end");
            // The card's own bar (a popover, 360 wide too) has only Send Now, beside its words.
            let pending: Pending = Rc::default();
            let popover = Card::new(&window, &item, &pending, Place::Popover, None);
            let beside = pending.line.borrow().as_ref().map(|held| (held.line.clone(), held.send.clone())).expect("the card's held line");
            assert_eq!(beside.0.orientation(), gtk::Orientation::Horizontal);
            assert_eq!(beside.1.parent().as_ref(), Some(beside.0.upcast_ref::<gtk::Widget>()));
            drop(popover);
            shown.destroy();
            window.window().close();
        });
    }

    /// A pane that shows the same event again (it followed the store after a change was saved, or Discard) keeps the
    /// scope chosen at its top, This Event or All Events; another event opens with This Event (LB4, from EV3b).
    #[test]
    fn the_panes_scope_stays_where_it_was_put_when_the_same_event_is_shown_again() {
        crate::gtk_test::run("the_panes_scope_stays_where_it_was_put_when_the_same_event_is_shown_again", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("scope");
            let mut series = meeting(false);
            series.occurrence.attendees.clear();
            series.occurrence.organizer = None;
            series.occurrence.recurring = true;
            super::super::pane::set_shown(&window, true, false);
            let toggles = |window: &CalendarWindow| all::<adw::ToggleGroup>(window.pane().split()).into_iter().find(|group| group.n_toggles() == 2 && group.toggle(0).is_some_and(|toggle| toggle.name().as_str() == "this"));
            super::super::pane::show_event(&window, &series, None, false);
            spin();
            let group = toggles(&window).expect("the scope at the pane's top for a series with no one invited");
            assert_eq!(group.active_name().as_deref(), Some("this"), "This Event as the pane opens");
            group.set_active_name(Some("all"));
            // Discard shows the event as the store has it, All Events still chosen.
            super::super::pane::again(&window);
            spin();
            let group = toggles(&window).expect("the scope again");
            assert_eq!(group.active_name().as_deref(), Some("all"), "kept through Discard");
            assert_eq!(super::super::pane::scope_of(&window), Some(Occurrences::All), "and what the changes held will go by");
            // Another event: This Event again.
            let mut other = series.clone();
            other.occurrence.event_id = "other".into();
            super::super::pane::show_event(&window, &other, None, false);
            spin();
            assert_eq!(toggles(&window).expect("the scope").active_name().as_deref(), Some("this"), "another event starts at This Event");
            window.window().close();
        });
    }

    /// The pane that empties because its event is gone leaves nothing chosen, so Delete, which acts on the event chosen,
    /// does not reach it unseen should it come back (LB4, from EV3b).
    #[test]
    fn an_emptied_pane_leaves_no_event_chosen_for_the_delete_key() {
        crate::gtk_test::run("an_emptied_pane_leaves_no_event_chosen_for_the_delete_key", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("emptied");
            let invitation = meeting(true);
            super::super::pane::set_shown(&window, true, false);
            super::super::pane::show_event(&window, &invitation, None, false);
            spin();
            assert_eq!(window.inner().selected.borrow().as_deref(), Some(invitation.key().as_str()), "the pane's event is the one chosen");
            // The store has no such event any more (removed elsewhere, or another week shown): the grid is drawn again.
            super::super::pane::follow(&window);
            spin();
            assert!(window.inner().selected.borrow().is_none(), "nothing chosen once the pane has emptied");
            window.window().close();
        });
    }

    /// Reply with a Note opens with a note already written selected, so typing replaces it as in the web calendar (LB4,
    /// from EV3c); one never written opens empty.
    #[test]
    fn reply_with_a_note_opens_with_its_note_selected() {
        crate::gtk_test::run("reply_with_a_note_opens_with_its_note_selected", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("note-selected");
            let (shown, card) = open_in(&window, &meeting(true), Place::Pane);
            let note_row = |card: &gtk::Box| all::<gtk::ListBoxRow>(card).into_iter().find(|row| all::<gtk::Label>(row).iter().any(|label| label.label() == "Reply with a Note")).expect("Reply with a Note");
            let field = |card: &gtk::Box| all::<gtk::Entry>(card).into_iter().find(|entry| entry.placeholder_text().as_deref() == Some(cera_calendar::invitee::NOTE_PLACEHOLDER)).expect("the note's field");
            note_row(&card).emit_by_name::<()>("activate", &[]);
            spin();
            let first = field(&card);
            assert!(first.selection_bounds().is_none() && first.text().is_empty(), "nothing written: an empty field");
            first.set_text("Might be late");
            // Leaving the field keeps what was typed for the next time it opens.
            all::<gtk::ListBoxRow>(&card)[0].grab_focus();
            spin();
            assert!(!first.is_mapped(), "the field closed");
            note_row(&card).emit_by_name::<()>("activate", &[]);
            spin();
            let again = field(&card);
            assert_eq!(again.text(), "Might be late", "kept");
            assert_eq!(again.selection_bounds(), Some((0, 13)), "and selected, so typing replaces it");
            shown.destroy();
            window.window().close();
        });
    }

    /// Join is on every event with a meeting link, a plain button until ten minutes before (B's question 4).
    #[test]
    fn join_is_plain_until_ten_minutes_before() {
        crate::gtk_test::run("join_is_plain_until_ten_minutes_before", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("join-later");
            let mut item = meeting(false);
            let later = |at: &jiff::Zoned| at.checked_add(jiff::SignedDuration::from_hours(2)).expect("a time");
            if let When::Timed { start, end } = &item.occurrence.occurrence.when {
                item.occurrence.occurrence.when = When::Timed { start: later(start), end: later(end) };
            }
            let (shown, card) = open_card(&window, &item);
            let join: Vec<gtk::Button> = all::<gtk::Button>(&card).into_iter().filter(|button| button.label().as_deref() == Some("Join Proton Meet")).collect();
            assert_eq!(join.len(), 1, "Join, two hours before");
            assert!(!join[0].has_css_class("suggested-action"), "plain until ten minutes before");
            shown.destroy();
            window.window().close();
        });
    }

    /// A cancelled copy (D8, A12): no meeting line, no answers counted, the card says who cancelled it, and its one
    /// button removes it.
    #[test]
    fn a_cancelled_copy_has_no_meeting_and_no_answers_counted() {
        crate::gtk_test::run("a_cancelled_copy_has_no_meeting_and_no_answers_counted", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("cancelled");
            let mut item = meeting(true);
            item.occurrence.cancelled = true;
            let (shown, card) = open_card(&window, &item);
            let words: Vec<String> = all::<gtk::Label>(&card).iter().map(|label| label.label().to_string()).collect();
            assert!(words.iter().any(|words| words == "Cancelled by Jane Doe"), "{words:?}");
            assert!(words.iter().all(|words| words != "Proton Meet" && !words.contains("going")), "no meeting, no \"1 going\": {words:?}");
            assert!(words.iter().all(|words| words != "Reply with a Note" && words != "Jane Doe invited you"), "nothing to answer: {words:?}");
            let buttons = all::<gtk::Button>(&card);
            assert!(buttons.iter().all(|button| button.label().as_deref() != Some("Join Proton Meet")), "nothing to join");
            assert!(buttons.iter().any(|button| button.label().as_deref() == Some("Remove from Calendar")), "its one button, in the answers' place");
            assert!(all::<adw::ToggleGroup>(&card).is_empty(), "no answers");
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

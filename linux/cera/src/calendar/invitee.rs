//! An invitation's own parts of its card and pane (DESIGN.md, "An invitation is yours"), each word and rule
//! `cera_calendar::invitee`'s: whose invitation it is under the title ("Jane Doe invited you"), what an update changed
//! since the person last answered, a note sent with the answer (Reply with a Note), what it overlaps under When, the
//! cancelled copy's one Remove from Calendar, and the note each person sent with their answer. What the card says is
//! read from the store (`OpenAccount::own_copy`), asking Proton nothing; the note goes with the answer in one request
//! (`OpenAccount::answer_event_noted`).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::invitee;
use cera_calendar::pane::Answer as Said;
use cera_core::invitations::Answer;
use gtk::glib;

use super::line::{Does, Editor, Icon, Line};
use super::views::{clock, first_day, title_of};
use super::{CalendarWindow, Item, answers, edit};
use crate::tasks;

fn said(answer: Answer) -> Said {
    match answer {
        Answer::Yes => Said::Going,
        Answer::Maybe => Said::Maybe,
        Answer::No => Said::NotGoing,
    }
}

/// The organiser, as the event's lines name them.
fn organiser(item: &Item) -> Option<String> {
    answers::organiser_of(item)
}

/// Under an invitation's title: "Jane Doe invited you"; none for an event the person organises or one cancelled.
pub(super) fn invited_words(item: &Item) -> Option<String> {
    (item.occurrence.invited.is_some() && !item.occurrence.cancelled).then(|| invitee::invited_by(organiser(item).as_deref()))
}

/// A cancelled copy's line: "Cancelled by Jane Doe".
pub(super) fn cancelled_words(item: &Item) -> String {
    invitee::cancelled_by(organiser(item).as_deref())
}

/// A person as the event's lines name them, "(you)" after the person themself (the calendar's address).
pub(super) fn named(item: &Item, person: &cera_core::invitations::Person) -> String {
    let is_you = !item.calendar.email.is_empty() && item.calendar.email.eq_ignore_ascii_case(&person.email);
    invitee::you(&super::popover::shown_name(&item.user_id, person), is_you)
}

/// A cancelled copy's one button, Remove from Calendar, in the answers' place: it removes the copy at once, with no
/// question, since nothing is lost and no one is told. None where the copy is not the person's to remove.
pub(super) fn remove_button(window: &CalendarWindow, item: &Item) -> Option<gtk::Button> {
    if !item.occurrence.cancelled || edit::removable(item).is_err() {
        return None;
    }
    let button = gtk::Button::builder().label(invitee::REMOVE_CANCELLED).halign(gtk::Align::Start).build();
    button.update_property(&[gtk::accessible::Property::Description(invitee::REMOVE_CANCELLED_SAYS)]);
    let (window, item) = (window.clone(), item.clone());
    button.connect_clicked(move |button| {
        super::popover::close_popover(button);
        let (window, item) = (window.clone(), item.clone());
        glib::idle_add_local_once(move || edit::remove_cancelled(&window, &item));
    });
    Some(button)
}

/// What an invitation overlaps among the person's own events the window holds, under When ("Overlaps “Standup”
/// 13:15 to 14:00", or "Nothing else then"): from what the grid shows, no request. None for an event the person
/// organises, one cancelled or all day, and one outside the period shown, whose neighbours the window does not hold.
pub(super) fn overlap_line(window: &CalendarWindow, item: &Item) -> Option<Line> {
    let occurrence = &item.occurrence;
    if occurrence.invited.is_none() || occurrence.cancelled {
        return None;
    }
    let zone = window.zone_of();
    let when = &occurrence.occurrence.when;
    if !window.period().contains(first_day(when, &zone)) {
        return None;
    }
    let others: Vec<cera_calendar::quick::Held> = window
        .items_snapshot()
        .into_iter()
        .filter(|other| !(other.calendar.id == item.calendar.id && other.occurrence.event_id == occurrence.event_id && other.occurrence.occurrence.moment == occurrence.occurrence.moment))
        .filter(|other| !other.occurrence.cancelled && !other.declined())
        .map(|other| cera_calendar::quick::Held {
            account: other.user_id.clone(),
            title: title_of(&other),
            when: other.occurrence.occurrence.when.clone(),
            with_people: other.occurrence.invited.is_some() || !other.occurrence.attendees.is_empty(),
        })
        .collect();
    let words = invitee::overlap_line(when, (&item.user_id, &title_of(item)), others, &zone, &clock)?;
    let clear = words == invitee::NOTHING_ELSE;
    let icon = if clear { Icon::Named("object-select-symbolic", "Overlaps") } else { Icon::Named("dialog-warning-symbolic", "Overlaps") };
    let line = Line::new(icon, &words, None, Does::Reads);
    line.primary().add_css_class("dimmed");
    Some(line)
}

/// An Invitations row's caption where an update changed the invitation since the person last had it ("Changed: Moved
/// to 13:00 (was 10:00)"), hidden until the store says so (`OpenAccount::own_copy`, no request).
pub(super) fn changed_caption(window: &CalendarWindow, item: &Item) -> gtk::Label {
    let label = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).css_classes(["caption", "accent"]).build();
    let Some(open) = edit::account(window, &item.user_id) else { return label };
    let (calendar, event_id, zone, weak) = (item.calendar.clone(), item.occurrence.event_id.clone(), window.zone_of(), label.downgrade());
    tasks::run(async move { open.own_copy(&calendar, &event_id).await }, move |copy| {
        let (Some(label), Ok(copy)) = (weak.upgrade(), copy) else { return };
        let Some((was, now)) = copy.changed.as_ref() else { return };
        let today = jiff::Zoned::now().with_time_zone(zone.clone()).date();
        if let Some(words) = invitee::changed_words(was, now, &zone, today, &clock, super::date_names()) {
            label.set_label(&cera_core::calendar_invitations::changed_line(&words));
            label.set_visible(true);
        }
    });
    label
}

/// The answer chosen while the note's field is open: the card's answers choose it rather than send it, and Send sends
/// it with the note.
#[derive(Default)]
pub(super) struct Noting {
    open: Cell<bool>,
    chosen: Cell<Option<Answer>>,
    /// Says again whether Send may go, once the answer chosen changes.
    heard: RefCell<Option<Rc<dyn Fn()>>>,
}

impl Noting {
    /// The card's answers chose `answer`: kept for Send while the note's field is open (true), else sent as ever.
    pub(super) fn chose(&self, answer: Answer) -> bool {
        if !self.open.get() {
            return false;
        }
        self.chosen.set(Some(answer));
        let heard = self.heard.borrow().clone();
        if let Some(heard) = heard {
            heard();
        }
        true
    }
}

/// What the card says once the store is read: what an update changed, the person's own note, and each person's.
pub(super) struct CopyLines {
    changed: Line,
    note: Line,
    given_note: Rc<RefCell<Option<String>>>,
    /// Each person's note, by address in lower case, for the people's rows.
    pub(super) notes: Rc<RefCell<HashMap<String, String>>>,
}

/// The changed line (hidden until the store says the event changed since the person answered) and Reply with a Note,
/// for an invitation still standing; the caller places them under the answers.
pub(super) fn copy_lines(window: &CalendarWindow, item: &Item, noting: &Rc<Noting>) -> Option<CopyLines> {
    if item.occurrence.invited.is_none() || item.occurrence.cancelled {
        return None;
    }
    let changed = Line::new(Icon::Named("view-refresh-symbolic", invitee::CHANGED), invitee::CHANGED, None, Does::Reads);
    changed.row().set_visible(false);
    let note = Line::new(Icon::Named("mail-reply-sender-symbolic", invitee::REPLY_WITH_NOTE), invitee::REPLY_WITH_NOTE, None, Does::Edits);
    note.set_hint(true);
    let given_note: Rc<RefCell<Option<String>>> = Rc::default();
    note_editor(window, item, &note, noting, &given_note);
    Some(CopyLines { changed, note, given_note, notes: Rc::default() })
}

impl CopyLines {
    pub(super) fn changed(&self) -> &Line {
        &self.changed
    }

    pub(super) fn note(&self) -> &Line {
        &self.note
    }

    /// Reads the copy from the store (`OpenAccount::own_copy`, no request) and says what it found; `filled` hears
    /// once each person's note is known.
    pub(super) fn fill(&self, window: &CalendarWindow, item: &Item, filled: impl Fn() + 'static) {
        let Some(open) = edit::account(window, &item.user_id) else { return };
        let (calendar, event_id) = (item.calendar.clone(), item.occurrence.event_id.clone());
        let (changed, note, given_note, notes) = (self.changed.downgrade(), self.note.downgrade(), Rc::clone(&self.given_note), Rc::clone(&self.notes));
        let (zone, own) = (window.zone_of(), item.calendar.email.to_lowercase());
        tasks::run(async move { open.own_copy(&calendar, &event_id).await }, move |copy| {
            let Ok(copy) = copy else { return };
            if let (Some(line), Some((was, now))) = (changed.upgrade(), copy.changed.as_ref()) {
                let today = jiff::Zoned::now().with_time_zone(zone.clone()).date();
                if let Some(words) = invitee::changed_words(was, now, &zone, today, &clock, super::date_names()) {
                    line.set_text(&words, "");
                    line.row().set_visible(true);
                }
            }
            let mine = copy.notes.get(&own).cloned();
            if let (Some(line), Some(mine)) = (note.upgrade(), &mine)
                && !line.is_editing()
            {
                line.set_text(&invitee::note_said(mine), "");
                line.set_hint(false);
            }
            given_note.replace(mine);
            notes.replace(copy.notes);
            filled();
        });
    }
}

/// The notes the event's attendees sent with their answers, read from the store (nothing asked of Proton), by address
/// in lower case: for the organiser's pane, where an invitation's own copy reads them with the rest (`CopyLines::fill`).
pub(super) fn read_notes(window: &CalendarWindow, item: &Item, read: impl Fn(HashMap<String, String>) + 'static) {
    let Some(open) = edit::account(window, &item.user_id) else { return };
    let (calendar, event_id) = (item.calendar.clone(), item.occurrence.event_id.clone());
    tasks::run(async move { open.own_copy(&calendar, &event_id).await }, move |copy| {
        if let Ok(copy) = copy
            && !copy.notes.is_empty()
        {
            read(copy.notes);
        }
    });
}

/// Reply with a Note's field: the note (at most 128 characters, counted beside it) and Send, which sends the answer
/// chosen with it; while it is open the card's answers choose the answer rather than send it. Return sends where Send
/// may go; leaving the field sends nothing and keeps what was typed for the next time it opens.
fn note_editor(window: &CalendarWindow, item: &Item, line: &Line, noting: &Rc<Noting>, given_note: &Rc<RefCell<Option<String>>>) {
    let typed: Rc<RefCell<Option<String>>> = Rc::default();
    let (window, item, noting, given_note) = (window.clone(), item.clone(), Rc::clone(noting), Rc::clone(given_note));
    line.edits_with(move |line| {
        let given = item.occurrence.invited.and_then(|invited| invited.answer);
        noting.open.set(true);
        noting.chosen.set(given);
        let start = typed.borrow().clone().or_else(|| given_note.borrow().clone()).unwrap_or_default();
        let entry = gtk::Entry::builder().text(start.as_str()).placeholder_text(invitee::NOTE_PLACEHOLDER).max_length(invitee::NOTE_LONGEST as i32).hexpand(true).build();
        entry.update_property(&[gtk::accessible::Property::Label(invitee::REPLY_WITH_NOTE)]);
        let count = gtk::Label::builder().label(invitee::note_count(&start)).css_classes(["dimmed", "caption", "numeric"]).build();
        let send = gtk::Button::builder().label(invitee::SEND_NOTE).css_classes(["suggested-action"]).valign(gtk::Align::Center).build();
        let field = gtk::Box::builder().spacing(6).build();
        field.append(&entry);
        field.append(&count);
        field.append(&send);
        let may_send: Rc<dyn Fn() -> bool> = {
            let (entry, noting, given_note) = (entry.downgrade(), Rc::clone(&noting), Rc::clone(&given_note));
            Rc::new(move || {
                let Some(entry) = entry.upgrade() else { return false };
                let given_note = given_note.borrow().clone();
                invitee::can_send_note(&entry.text(), noting.chosen.get().map(said), given.map(said), given_note.as_deref())
            })
        };
        let heard: Rc<dyn Fn()> = {
            let (send, count, entry, may_send) = (send.downgrade(), count.downgrade(), entry.downgrade(), Rc::clone(&may_send));
            Rc::new(move || {
                if let (Some(send), Some(count), Some(entry)) = (send.upgrade(), count.upgrade(), entry.upgrade()) {
                    count.set_label(&invitee::note_count(&entry.text()));
                    send.set_sensitive(may_send());
                }
            })
        };
        noting.heard.replace(Some(Rc::clone(&heard)));
        heard();
        // A note already written opens selected, so typing replaces it as it does in the web calendar, and the
        // arrow keys keep it to add to (the line focuses its field without selecting, once it is in the card).
        if !start.is_empty() {
            let entry = entry.downgrade();
            glib::idle_add_local_once(move || {
                if let Some(entry) = entry.upgrade() {
                    entry.select_region(0, -1);
                }
            });
        }
        {
            let heard = Rc::clone(&heard);
            entry.connect_changed(move |_| heard());
        }
        let sent = Rc::new(Cell::new(false));
        let go: Rc<dyn Fn()> = {
            let (window, item, noting, entry, line, sent, may_send) = (window.clone(), item.clone(), Rc::clone(&noting), entry.downgrade(), line.clone(), Rc::clone(&sent), Rc::clone(&may_send));
            Rc::new(move || {
                let (Some(entry), Some(answer)) = (entry.upgrade(), noting.chosen.get()) else { return };
                if !may_send() {
                    return;
                }
                let note = entry.text().trim().to_owned();
                sent.set(true);
                line.set_text(&invitee::note_said(&note), "");
                line.set_hint(false);
                line.close(true);
                super::popover::close_popover(line.row());
                send_with_note(&window, &item, answer, note);
            })
        };
        {
            let go = Rc::clone(&go);
            send.connect_clicked(move |_| go());
        }
        entry.connect_activate(move |_| go());
        let (noting, kept, typed_now) = (Rc::clone(&noting), Rc::clone(&typed), entry.clone());
        Editor {
            widget: field.upcast(),
            focus: entry.upcast(),
            commit: Box::new(move || {
                noting.open.set(false);
                noting.heard.replace(None);
                kept.replace((!sent.get()).then(|| typed_now.text().to_string()).filter(|typed| !typed.trim().is_empty()));
            }),
        }
    });
}

/// Sends `answer` with `note` to the invitation `item` shows: it waits with Undo as any answer does, and goes with it.
fn send_with_note(window: &CalendarWindow, item: &Item, answer: Answer, note: String) {
    let Some(open) = edit::account(window, &item.user_id) else { return };
    answers::answer_telling_noted(open, item.calendar.clone(), item.occurrence.event_id.clone(), (title_of(item), organiser(item)), answer, note);
}

//! The Calendar app's changes to events (DESIGN.md, "Making and changing events", "Telling people, with Undo";
//! docs/design/mac.md, 3.3): an event's card and inspector, its fields changed, a drag's move, resize and copy, a new
//! event from a sentence, a delete, an invitation answered or taken off, and Undo of them. Each goes through the core's
//! changes as GNOME's window makes them (`calendar::changes`, `telling`) and says what happened in the words GNOME's
//! window says (`calendar_edits`, `calendar_pane`, `cera_calendar::pane`); the app shows the card and the words and
//! decides none of them. One change at a time, each read after the last is written, as GNOME's queue makes them, so two
//! quick changes never cross on their way to Proton. A change that tells people waits the account's Undo Send delay,
//! said at once with who is told and when; Undo inside the wait sends nothing. What Undo keeps is the core's: the
//! last thirty changes, each for ten minutes (`calendar_edits::UndoStack`).
//!
//! Every path asks Proton what the same change asks through GNOME's window and nothing more (`tests/core/guard.rs`):
//! a card reads the store only, a change its own requests, a held change undone none.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use cera_calendar::quick::{self, Chosen, Contact, Directory};
use cera_calendar::recurrence::When as Times;
use cera_wire::calendar::{HeldBar, NewCard, NewSeed, PaneAct, PaneGroup};
use cera_wire::frame::Frame;
use cera_wire::hello::App;
use cera_wire::messages::{CalendarAnswer, CalendarRequest, EventEdit, FromCore};
use jiff::Zoned;
use jiff::civil::Time;
use jiff::tz::TimeZone;
use tokio::sync::mpsc;

use super::Inner;
use super::calendar::{Found, SheetAccount, zone_shown};
use crate::calendar::{Asking, CalendarInfo, Doing, Done, EventFields, HeldTimes, Occurrences, Shown, Telling, Undo, copied, mailing, newly_invited, occurrences_for, series_question};
use crate::calendar_edits::{self as edits, UndoStack};
use crate::calendar_pane::{self as pane, Making};
use crate::calendar_window::Item;
use crate::card_names::CardNames;
use crate::drag::{CalendarOnto, Carry, EventDragged, Modifier, Outcome, event_done_words, event_onto};
use cera_wire::drag::DragModifier;
use crate::core::OpenAccount;
use crate::invitations::{Answer, Person};
use crate::mail::MailError;

/// A change Undo puts back: its account, what it was ("Move"), and how.
struct Undoable {
    open: Arc<OpenAccount>,
    what: &'static str,
    taking: Taking,
}

enum Taking {
    /// Made: what writes it back.
    Done(Box<Undo>),
    /// Still waiting to tell people: taken back, nothing is sent. `title` as the words name it; `answer` for an
    /// invitation's answer, whose taking back says so.
    Held { id: u64, title: String, answer: bool },
}

/// The Calendar app's changes in the core process: one at a time, Undo, and what each card keeps.
#[derive(Default)]
pub(super) struct Edits {
    turn: tokio::sync::Mutex<()>,
    undos: Mutex<UndoStack<Undoable>>,
    /// What each card or inspector keeps of an event that repeats or has invitees until it leaves it, by the
    /// occurrence's key: each field changed, in the order changed.
    kept: Mutex<HashMap<String, Vec<EventEdit>>>,
    /// Which events of a series each inspector's changes are for, as its first control says, by the occurrence's key.
    scopes: Mutex<HashMap<String, Occurrences>>,
    /// The move keys' presses kept until they rest, by the occurrence's key.
    nudging: Mutex<HashMap<String, Nudging>>,
    /// The event Copy put aside for Paste.
    copied: Mutex<Option<CopiedEvent>>,
}

/// A burst of move keys on one event: where they put it so far, and which press was the last.
struct Nudging {
    when: Times,
    press: u64,
    /// Kept after the series' question, for the answer's request to make.
    asked: bool,
}

/// An event copied: its account, calendar and fields as read, and its title as the words name it.
#[derive(Clone)]
struct CopiedEvent {
    user_id: String,
    calendar_id: String,
    fields: EventFields,
    title: String,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn refused(words: impl Into<String>, retry: bool) -> CalendarAnswer {
    CalendarAnswer::Refused { words: words.into(), retry }
}

fn gone() -> CalendarAnswer {
    refused("That event is no longer shown", false)
}

/// The person's clock, as the core process says times (`Serving::clock`).
pub(super) fn clock_of(inner: &Inner, zone: &TimeZone) -> impl Fn(Time) -> String + use<> {
    let (clock, zone) = (inner.serving.clock.clone(), zone.clone());
    let day = Zoned::now().with_time_zone(zone.clone()).date();
    move |time| day.to_datetime(time).to_zoned(zone.clone()).map(|at| clock(&at)).unwrap_or_default()
}

/// A person by the card's name where their address is on one, else the name the event gives, else their address.
fn names_of(names: &CardNames, user_id: &str) -> impl Fn(&Person) -> String {
    move |person: &Person| {
        let name = names.name(Some(user_id), person.name.as_deref().unwrap_or_default(), &person.email);
        if name.trim().is_empty() { person.email.clone() } else { name }
    }
}

fn scope_of(scope: Option<&str>) -> Option<Occurrences> {
    match scope? {
        "this" => Some(Occurrences::This),
        "following" => Some(Occurrences::ThisAndFollowing),
        "all" => Some(Occurrences::All),
        _ => None,
    }
}

fn scope_act(which: Occurrences) -> &'static str {
    match which {
        Occurrences::This => "this",
        Occurrences::ThisAndFollowing => "following",
        Occurrences::All => "all",
    }
}

pub(super) fn title_of(item: &Item) -> String {
    let title = item.occurrence.summary.trim();
    if title.is_empty() { crate::calendar::UNNAMED.to_owned() } else { title.to_owned() }
}

/// What the held line names for a field changed.
fn changed_name(edit: &EventEdit) -> &'static str {
    match edit {
        EventEdit::Title { .. } => edits::TITLE_CHANGED,
        EventEdit::Place { .. } => edits::PLACE_CHANGED,
        EventEdit::Notes { .. } => edits::NOTES_CHANGED,
        EventEdit::When { .. } => edits::TIME_CHANGED,
        EventEdit::Calendar { .. } => "the calendar",
        EventEdit::Zone { .. } => edits::ZONE_CHANGED,
        EventEdit::Repeat { .. } | EventEdit::Custom { .. } => edits::REPEAT_CHANGED,
        EventEdit::AddPeople { .. } | EventEdit::RemovePerson { .. } => cera_calendar::pane::PEOPLE_CHANGED,
        EventEdit::AddReminder | EventEdit::RemoveReminder { .. } | EventEdit::SetReminder { .. } | EventEdit::CalendarReminders => cera_calendar::pane::REMINDERS_CHANGED,
    }
}

/// What a change is made over beside the event's fields: the zone shown, the week's first day (for Repeat's named
/// rules) and the calendar's own reminders (what an event with none of its own has).
pub(super) struct Applying {
    pub(super) zone: TimeZone,
    pub(super) week_start: jiff::civil::Weekday,
    pub(super) details: Option<crate::calendar::CalendarDetails>,
}

/// The reminders shown for `fields`: its own, else the calendar's.
fn reminders_shown(fields: &EventFields, applying: &Applying) -> Vec<crate::calendar::Reminder> {
    let all_day = matches!(Times::from(fields.when.clone()), Times::AllDay { .. });
    match &fields.reminders {
        Some(own) => own.clone(),
        None => applying.details.as_ref().map(|calendar| if all_day { calendar.all_day_reminders.clone() } else { calendar.timed_reminders.clone() }).unwrap_or_default(),
    }
}

/// `edit` made to `fields`; false where its times do not read.
fn apply(fields: &mut EventFields, edit: &EventEdit, applying: &Applying) -> bool {
    let zone = &applying.zone;
    let times = Times::from(fields.when.clone());
    let all_day = matches!(times, Times::AllDay { .. });
    let start = crate::calendar::found::first_day(&times, zone);
    match edit {
        EventEdit::Title { text } => fields.title = text.trim().to_owned(),
        EventEdit::Place { text } => fields.location = text.trim().to_owned(),
        EventEdit::Notes { text } => fields.description = text.trim().to_owned(),
        EventEdit::When { all_day, start, end } => match pane::when_of(*all_day, start, end, zone) {
            Some(when) => fields.when = edits::in_zones_of(when, &times).into(),
            None => return false,
        },
        EventEdit::Calendar { .. } => {}
        EventEdit::Zone { start, end } => match edits::zone_moved(&times, Some(start.as_str()), Some(end.as_str())) {
            Some(when) => fields.when = when.into(),
            None => return false,
        },
        EventEdit::Repeat { choice } => match crate::calendar_repeat::rule_of_choice(choice, start, applying.week_start, all_day, zone) {
            Some(rule) => fields.repeat = rule,
            None => return false,
        },
        EventEdit::Custom { chosen } => fields.repeat = Some(crate::calendar_repeat::custom_of(chosen, start).rule(start, all_day, zone)),
        EventEdit::AddPeople { text } => {
            for email in edits::typed_addresses(text) {
                if !fields.attendees.iter().any(|invitee| invitee.email.eq_ignore_ascii_case(&email)) {
                    fields.attendees.push(crate::calendar::Invitee::new(email));
                }
            }
        }
        EventEdit::RemovePerson { email } => fields.attendees.retain(|invitee| !invitee.email.eq_ignore_ascii_case(email)),
        EventEdit::AddReminder => {
            let mut now = reminders_shown(fields, applying);
            now.push(crate::calendar_sheets::added_reminder(all_day));
            fields.reminders = Some(now);
        }
        EventEdit::RemoveReminder { at } => {
            let mut now = reminders_shown(fields, applying);
            let at = usize::try_from(*at).unwrap_or(usize::MAX);
            if at < now.len() {
                now.remove(at);
            }
            fields.reminders = Some(now);
        }
        EventEdit::SetReminder { at, value, email } => {
            let mut now = reminders_shown(fields, applying);
            if let Some(row) = now.get_mut(usize::try_from(*at).unwrap_or(usize::MAX)) {
                row.minutes_before = value.parse().unwrap_or(row.minutes_before);
                row.by_email = *email;
            }
            fields.reminders = Some(now);
        }
        EventEdit::CalendarReminders => fields.reminders = None,
    }
    true
}

/// The said words for one field's change, as GNOME's card says them.
fn edit_said(edit: &EventEdit, title: &str) -> String {
    match edit {
        EventEdit::Title { text } => edits::renamed_said(text.trim()),
        EventEdit::Place { .. } => edits::place_said(title),
        EventEdit::Notes { .. } => edits::notes_said(title),
        EventEdit::When { .. } | EventEdit::Calendar { .. } | EventEdit::Zone { .. } => edits::retimed_said(title),
        EventEdit::Repeat { .. } | EventEdit::Custom { .. } => edits::repeat_changed_said(title),
        EventEdit::AddPeople { .. } | EventEdit::RemovePerson { .. } => edits::people_said(title),
        EventEdit::AddReminder | EventEdit::RemoveReminder { .. } | EventEdit::SetReminder { .. } | EventEdit::CalendarReminders => edits::event_reminders_said(title),
    }
}

impl Edits {
    fn push(&self, open: &Arc<OpenAccount>, what: &'static str, taking: Taking) {
        locked(&self.undos).push(Undoable { open: Arc::clone(open), what, taking });
    }

    /// When the last change Undo would take back was made, so the window's one Undo takes back whichever of the
    /// events' and the reminders' came last (`super::reminders`).
    pub(super) fn last_change(&self) -> Option<std::time::Instant> {
        locked(&self.undos).last_made()
    }

    pub(super) fn undoable(&self) -> bool {
        locked(&self.undos).holds_any()
    }

    /// What Undo would put back now ("Move"), and the title of the event Copy put aside: Go To's commands name them.
    pub(super) fn undo_and_copied(&self) -> (Option<&'static str>, Option<String>) {
        (locked(&self.undos).last().map(|undoable| undoable.what), locked(&self.copied).as_ref().map(|copied| copied.title.clone()))
    }

    /// The change held as `id` has gone: Undo puts it back as any change made, or it leaves the stack.
    fn settled(&self, id: u64, undo: Option<Undo>) {
        let mut undos = locked(&self.undos);
        let held = |undoable: &Undoable| matches!(undoable.taking, Taking::Held { id: held, .. } if held == id);
        match undo {
            Some(undo) => {
                if let Some(undoable) = undos.find_mut(held) {
                    undoable.taking = Taking::Done(Box::new(undo));
                }
            }
            None => {
                undos.remove(held);
            }
        }
    }

    /// The event `key`'s times once the changes held for it are made (the last `When` held, in `zone`), else as it is
    /// stored: Find a Time looks for a time as long as the event will be.
    pub(super) fn times_held(&self, key: &str, stored: &Times, zone: &TimeZone) -> Times {
        let kept = locked(&self.kept);
        let mut when = stored.clone();
        for edit in kept.get(key).into_iter().flatten() {
            if let EventEdit::When { all_day, start, end } = edit
                && let Some(held) = pane::when_of(*all_day, start, end, zone)
            {
                when = held.into();
            }
        }
        when
    }

    fn held_bar(&self, key: &str, item: &Item, names: &CardNames) -> Option<HeldBar> {
        let kept = locked(&self.kept);
        let edits = kept.get(key).filter(|edits| !edits.is_empty())?;
        let mut changed: Vec<&str> = Vec::new();
        for name in edits.iter().map(changed_name) {
            if !changed.contains(&name) {
                changed.push(name);
            }
        }
        // The people as the changes kept leave them, where they change them: who is told of what.
        let people_after = edits.iter().any(|edit| matches!(edit, EventEdit::AddPeople { .. } | EventEdit::RemovePerson { .. })).then(|| {
            let mut after: Vec<String> = item.occurrence.attendees.iter().map(|attendee| attendee.person.email.clone()).collect();
            for edit in edits {
                match edit {
                    EventEdit::AddPeople { text } => {
                        for email in edits::typed_addresses(text) {
                            if !after.iter().any(|known| known.eq_ignore_ascii_case(&email)) {
                                after.push(email);
                            }
                        }
                    }
                    EventEdit::RemovePerson { email } => after.retain(|known| !known.eq_ignore_ascii_case(email)),
                    _ => {}
                }
            }
            after
        });
        Some(pane::held_bar(item, &changed, people_after.as_deref(), true, &names_of(names, &item.user_id)))
    }
}

/// Says `words` to every Calendar app: a change that ended after its answer.
fn say(inner: &Inner, words: String, retry: bool) {
    let undo = inner.calendar_edits.undoable();
    let Ok(frame) = Frame::of(&FromCore::CalendarSaid { words, undo, retry }) else { return };
    to_calendars(inner, &frame);
}

/// Where the move keys have put the event `key` so far, drawn as a ghost by every Calendar app until the keys rest
/// (`None` then): its times as the grid lays them out, and what a screen reader says.
fn ghost(inner: &Inner, key: &str, when: Option<&Times>) {
    let zone = zone_shown();
    let ghost = when.map(|when| {
        let clock = clock_of(inner, &zone);
        let first = crate::calendar::found::first_day(when, &zone);
        let today = Zoned::now().with_time_zone(zone.clone()).date();
        let (_, words) = cera_calendar::card::when_lines(when, &zone, today, &clock, &inner.serving.names);
        let into_first = |at: &Zoned| i32::try_from(cera_calendar::view::minutes_of(at.with_time_zone(zone.clone()).datetime()) - cera_calendar::view::start_of(first)).unwrap_or(0);
        let (all_day, last, start, end) = match when {
            Times::AllDay { last, .. } => (true, *last, 0, 0),
            Times::Timed { start, end } => (false, end.with_time_zone(zone.clone()).date(), into_first(start), into_first(end)),
        };
        cera_wire::calendar::EventGhost { key: key.to_owned(), all_day, date: first.to_string(), days: u32::try_from((last - first).get_days() + 1).unwrap_or(1).max(1), start, end, words }
    });
    let Ok(frame) = Frame::of(&FromCore::CalendarGhost { key: key.to_owned(), ghost }) else { return };
    to_calendars(inner, &frame);
}

fn to_calendars(inner: &Inner, frame: &Frame) {
    let open: Vec<mpsc::Sender<Frame>> = inner.routes().open.iter().filter(|(_, app, _)| *app == App::Calendar).map(|(_, _, sender)| sender.clone()).collect();
    for sender in open {
        let frame = frame.clone();
        tokio::spawn(async move {
            let _ = sender.send(frame).await;
        });
    }
}

pub(super) async fn run(inner: &Arc<Inner>, mut request: CalendarRequest) -> CalendarAnswer {
    // A reminder's (D-0082), and Undo where the reminders' change came last: the computer's own, nothing asked of Proton.
    if let Some(answer) = Box::pin(super::reminders::run(inner, &request)).await {
        return answer;
    }
    // A period row's key or the occurrence's: what each card keeps is the occurrence's, whichever day shows it.
    if let CalendarRequest::Pane { key }
    | CalendarRequest::Edit { key, .. }
    | CalendarRequest::Leave { key, .. }
    | CalendarRequest::Discard { key }
    | CalendarRequest::Drag { key, .. }
    | CalendarRequest::Delete { key, .. }
    | CalendarRequest::Remove { key }
    | CalendarRequest::Dismiss { key }
    | CalendarRequest::Answer { key, .. }
    | CalendarRequest::Duplicate { key }
    | CalendarRequest::Nudge { key, .. }
    | CalendarRequest::Copy { key }
    | CalendarRequest::Note { key, .. }
    | CalendarRequest::Busy { key, .. }
    | CalendarRequest::Mail { key, .. }
    | CalendarRequest::Repeat { key, .. } = &mut request
    {
        *key = crate::calendar_window::item_key(key).to_owned();
    }
    // Each on the heap: together they are a large future for a debug build's worker stack.
    match request {
        CalendarRequest::Pane { key } => Box::pin(pane_of(inner, &key)).await,
        CalendarRequest::Edit { key, edit, scope } => Box::pin(edit_of(inner, &key, edit, scope.as_deref())).await,
        CalendarRequest::Leave { key, scope } => Box::pin(leave(inner, &key, scope.as_deref())).await,
        CalendarRequest::Discard { key } => discard(inner, &key),
        CalendarRequest::Drag { key, days, minutes, end_only, start_only, to, copy, scope } => {
            Box::pin(dragged(inner, &key, Dragged { days, minutes, end_only, start_only, to }, copy, scope.as_deref())).await
        }
        CalendarRequest::Delete { key, scope } => Box::pin(delete(inner, &key, scope.as_deref())).await,
        CalendarRequest::Remove { key } => Box::pin(remove(inner, &key)).await,
        CalendarRequest::Dismiss { key } => Box::pin(dismiss(inner, &key)).await,
        CalendarRequest::Answer { key, answer: act, note } => Box::pin(answer(inner, &key, &act, note)).await,
        CalendarRequest::Duplicate { key } => Box::pin(duplicate(inner, &key)).await,
        CalendarRequest::NewCard { text, all_day, start, end, seed } => Box::pin(new_card(inner, &text, (all_day, &start, &end), seed.as_ref())).await,
        CalendarRequest::Make { text, all_day, start, end, seed } => Box::pin(make(inner, &text, (all_day, &start, &end), seed.as_ref())).await,
        CalendarRequest::Undo => Box::pin(undo(inner)).await,
        CalendarRequest::Nudge { key, by, scope } => Box::pin(nudge(inner, &key, &by, scope.as_deref())).await,
        CalendarRequest::Copy { key } => Box::pin(copy(inner, &key)).await,
        CalendarRequest::Paste { view, date, slot } => Box::pin(paste(inner, view, &date, slot.as_deref())).await,
        CalendarRequest::Invitations => Box::pin(super::calendar_more::invitations(inner)).await,
        CalendarRequest::Note { key, note, answer } => Box::pin(super::calendar_more::note(inner, &key, &note, answer.as_deref())).await,
        CalendarRequest::BusyNew { account, people, view, date, first } => Box::pin(super::calendar_more::busy_new(inner, account.as_deref(), &people, view, &date, first.as_deref())).await,
        CalendarRequest::Busy { key, view, date, first } => Box::pin(super::calendar_more::busy(inner, &key, view, &date, first.as_deref())).await,
        CalendarRequest::Mail { key, act } => Box::pin(super::calendar_more::mail(inner, &key, &act)).await,
        CalendarRequest::Repeat { key, chosen } => Box::pin(super::calendar_more::repeat(inner, &key, chosen)).await,
        CalendarRequest::Slot { view, date, chosen, at, by } => super::calendar_more::slot(inner, view, &date, chosen.as_ref(), at.as_deref(), &by),
        CalendarRequest::NewEventWith { name, address, account } => Box::pin(super::calendar_more::new_event_with(inner, &name, &address, account)).await,
        CalendarRequest::FromMessage { account, message } => Box::pin(super::calendar_more::from_message(inner, &account, message)).await,
        CalendarRequest::Dropped { carried, at } => Box::pin(super::drag::on_grid(inner, &carried, &at)).await,
        CalendarRequest::Onto { carried, calendar, modifier } => Box::pin(onto_calendar(inner, &carried, &calendar, modifier)).await,
        CalendarRequest::Share { calendar } => Box::pin(super::calendar_share::open(inner, &calendar)).await,
        CalendarRequest::ShareEdit { session, edit } => Box::pin(super::calendar_share::edit(inner, session, edit)).await,
        CalendarRequest::ShareClose { session } => super::calendar_share::close(inner, session),
        // The calendars' sheets are `calendar_sheet`'s.
        CalendarRequest::Sheet { .. }
        | CalendarRequest::SheetEdit { .. }
        | CalendarRequest::SheetFile { .. }
        | CalendarRequest::SheetDo { .. }
        | CalendarRequest::SheetClose { .. }
        | CalendarRequest::Booking { .. }
        | CalendarRequest::DeleteCalendar { .. }
        | CalendarRequest::Export { .. }
        | CalendarRequest::Job { .. }
        | CalendarRequest::JobFile { .. }
        | CalendarRequest::JobStop { .. } => CalendarAnswer::Nothing,
        // Answered above, by `super::reminders`.
        CalendarRequest::Reminder { .. } | CalendarRequest::NewReminder { .. } => CalendarAnswer::Nothing,
    }
}

/// The card of the event `key`: read from the store, with what the card keeps of it.
async fn pane_of(inner: &Arc<Inner>, key: &str) -> CalendarAnswer {
    let Some(Found { mut item, open, calendars }) = inner.calendars.found(key) else { return gone() };
    let zone = zone_shown();
    let target = edits::target(&item.occurrence);
    let mut fields = open.read_target(&target).await.ok();
    let details = open.kept_calendar_details(&item.calendar.id).await;
    let names = CardNames::read(std::slice::from_ref(&open)).await;
    // The plan's word from the store (nothing asked): Busy Times are offered where it may have busy slots.
    let busy_may_be = open.kept_busy_slots_offered().await != Some(false);
    let clock = clock_of(inner, &zone);
    let held = inner.calendar_edits.held_bar(key, &item, &names);
    let scope = locked(&inner.calendar_edits.scopes).get(key).copied();
    // What the card holds is drawn as it will be made: a time, zone, rule, person or reminder changed shows changed
    // while the held bar (made from the event as stored) waits, as GNOME's card keeps it in its rows.
    let kept = locked(&inner.calendar_edits.kept).get(key).cloned().unwrap_or_default();
    if let Some(fields) = fields.as_mut().filter(|_| !kept.is_empty()) {
        let applying = Applying { zone: zone.clone(), week_start: inner.calendars.week_start(), details: details.clone() };
        held_shown(&mut item, fields, &kept, &applying);
    }
    // A change of the event still waiting to tell its people (`read_target` laid it over the fields) shows its people
    // here too: the list item this card was found among may have been read before the change was held, so the
    // invitee just added was a tile's and not yet a row of the card's (seen twice on a single event, W21P7 and W22P6).
    if let Some(fields) = fields.as_ref().filter(|_| open.holds().changes(&item.occurrence.calendar_id, &item.occurrence.event_id) && item.occurrence.invited.is_none()) {
        people_as(&mut item, fields);
    }
    let name_of = names_of(&names, &item.user_id);
    let now = Zoned::now().with_time_zone(zone.clone());
    // An invitation standing: the person's copy as the store keeps it (no request), for their note and what the
    // organiser's last update changed, as GNOME's card reads it.
    let standing = item.occurrence.invited.is_some() && !item.occurrence.cancelled;
    let copy = if standing { open.own_copy(&item.calendar, &item.occurrence.event_id).await.ok() } else { None };
    let own_address = item.calendar.email.to_lowercase();
    let given_note = copy.as_ref().and_then(|copy| copy.notes.get(&own_address).cloned());
    let changed = copy.as_ref().and_then(|copy| copy.changed.as_ref()).and_then(|(was, now_copy)| cera_calendar::invitee::changed_words(was, now_copy, &zone, now.date(), &clock, &inner.serving.names));
    let making = Making {
        item: &item,
        fields: fields.as_ref(),
        details: details.as_ref(),
        calendars: &calendars,
        zone: &zone,
        now: &now,
        week_start: inner.calendars.week_start(),
        clock: &clock,
        names: &inner.serving.names,
        name_of: &name_of,
        held,
        scope,
        given_note: given_note.as_deref(),
        changed,
    };
    let mut shown = pane::pane(&making);
    // The people of an event the person organises offer Busy Times, where the plan may have busy slots (the store's
    // word: nothing asked here). Asked for only once the person goes to the people (`CalendarRequest::Busy`).
    if item.occurrence.invited.is_none() && !item.occurrence.cancelled && busy_may_be {
        let own = item.calendar.email.to_lowercase();
        if let Some(people) = shown.groups.iter_mut().find(|group| group.group == "people").filter(|group| group.people.iter().any(|person| person.mark != "organiser" && person.email.to_lowercase() != own)) {
            people.busy = Some(cera_wire::calendar::BusyOffer { heading: cera_calendar::busy::BUSY_TIMES.into(), asking: cera_calendar::busy::ASKING.into() });
        }
    }
    shown.booked = super::booking_sheet::booked_line(inner, &item.user_id, item.occurrence.booked.as_deref());
    CalendarAnswer::Pane { pane: shown }
}

/// The edits `kept` for the event `item` made to its `fields` and to what the card reads of the occurrence (its title,
/// place, times and people), so the card shows what is held.
fn held_shown(item: &mut Item, fields: &mut EventFields, kept: &[EventEdit], applying: &Applying) {
    for edit in kept {
        apply(fields, edit, applying);
    }
    for edit in kept {
        match edit {
            EventEdit::Title { .. } => item.occurrence.summary.clone_from(&fields.title),
            EventEdit::Place { .. } => item.occurrence.location = Some(fields.location.clone()).filter(|place| !place.is_empty()),
            EventEdit::When { .. } | EventEdit::Zone { .. } => item.occurrence.occurrence.when = fields.when.clone().into(),
            EventEdit::AddPeople { .. } | EventEdit::RemovePerson { .. } => people_as(item, fields),
            _ => {}
        }
    }
}

/// The people of `item`'s event as `fields` say them: those no longer named go, those newly named are added waiting
/// for an answer, and an event that had no organiser is the person's own once it has people.
fn people_as(item: &mut Item, fields: &EventFields) {
    let occurrence = &mut item.occurrence;
    occurrence.attendees.retain(|attendee| fields.attendees.iter().any(|invitee| invitee.email.eq_ignore_ascii_case(&attendee.person.email)));
    for invitee in &fields.attendees {
        if !occurrence.attendees.iter().any(|attendee| attendee.person.email.eq_ignore_ascii_case(&invitee.email)) {
            let person = crate::invitations::Person { name: None, email: invitee.email.clone() };
            occurrence.attendees.push(crate::calendar::Attendee { person, answer: None });
        }
    }
    if occurrence.organizer.is_none() && !occurrence.attendees.is_empty() {
        occurrence.organizer = Some(crate::invitations::Person { name: None, email: item.calendar.email.clone() });
    }
}

/// A field of the card changed: the calendar moved to at once; for an event that repeats or has invitees kept until the
/// card leaves it; else made at once.
async fn edit_of(inner: &Arc<Inner>, key: &str, edit: EventEdit, scope: Option<&str>) -> CalendarAnswer {
    let Some(found) = inner.calendars.found(key) else { return gone() };
    let (item, title) = (found.item.clone(), title_of(&found.item));
    if let EventEdit::Calendar { calendar } = &edit {
        let owns = edits::owns_copy(&item.calendar, &item.occurrence);
        if let Err(why) = edits::editable(&item.calendar, &item.occurrence).or(if owns { Ok(()) } else { Err("") }) {
            return refused(why, false);
        }
        let Some((user, to)) = calendar.split_once('/') else { return refused("That calendar is gone", false) };
        let Some(name) = found.calendars.iter().find(|each| each.id == to && user == item.user_id).map(|each| each.name.clone()) else { return refused("That calendar is gone", false) };
        let said = edits::moved_to_said(&title, &name);
        let target = edits::target(&item.occurrence);
        let _turn = inner.calendar_edits.turn.lock().await;
        return made(inner, &found.open, ("Calendar Change", &title), said, found.open.move_to(&target, to).await);
    }
    // An invitation's reminders are the person's alone: set at once with Undo, no one told and nothing held.
    let reminder = matches!(edit, EventEdit::AddReminder | EventEdit::RemoveReminder { .. } | EventEdit::SetReminder { .. } | EventEdit::CalendarReminders);
    if reminder && edits::owns_copy(&item.calendar, &item.occurrence) && edits::editable(&item.calendar, &item.occurrence).is_err() {
        return own_reminders(inner, &found, &edit).await;
    }
    if let Err(why) = edits::editable(&item.calendar, &item.occurrence) {
        return refused(why, false);
    }
    if let Some(which) = scope_of(scope) {
        locked(&inner.calendar_edits.scopes).insert(key.to_owned(), which);
    }
    if edits::holds_changes(&item.occurrence) {
        locked(&inner.calendar_edits.kept).entry(key.to_owned()).or_default().push(edit);
        // The card again, with what it holds drawn and the held bar under it (read from the store).
        return Box::pin(pane_of(inner, key)).await;
    }
    let said = edit_said(&edit, &title);
    change(inner, &found, vec![edit], ("Change", said), Some(Occurrences::All)).await
}

/// The person's own reminders on the invitation `found` shows, changed by `edit` (the calendar's own again for
/// `CalendarReminders`): written at once and undone by Undo, as GNOME's card does ([`OpenAccount::set_copy_reminders`]).
async fn own_reminders(inner: &Arc<Inner>, found: &Found, edit: &EventEdit) -> CalendarAnswer {
    let (open, item) = (&found.open, &found.item);
    let title = title_of(item);
    let target = edits::target(&item.occurrence);
    let _turn = inner.calendar_edits.turn.lock().await;
    let mut fields = match open.read_target(&target).await {
        Ok(fields) => fields,
        Err(problem) => return refused(edits::read_failed(&problem), true),
    };
    let applying = Applying { zone: zone_shown(), week_start: inner.calendars.week_start(), details: open.kept_calendar_details(&item.calendar.id).await };
    if !apply(&mut fields, edit, &applying) {
        return refused("That time does not read", false);
    }
    made(inner, open, ("Reminders", &title), edits::reminders_said(&title), open.set_copy_reminders(&target, fields.reminders).await)
}

/// Dismiss on a refused change's mark: the event unmarked, as Proton keeps it; asks Proton nothing. The card again.
async fn dismiss(inner: &Arc<Inner>, key: &str) -> CalendarAnswer {
    let Some(found) = inner.calendars.found(key) else { return gone() };
    let item = &found.item;
    if let Err(problem) = found.open.dismiss_refusal(&item.occurrence.calendar_id, &item.occurrence.event_id).await {
        return refused(edits::read_failed(&problem), true);
    }
    // The store has the mark gone; the lists read it again as the store rings, so the card is given unmarked now.
    match Box::pin(pane_of(inner, key)).await {
        CalendarAnswer::Pane { mut pane } => {
            pane.mark = None;
            CalendarAnswer::Pane { pane }
        }
        other => other,
    }
}

/// The card leaves the event `key`: what it kept goes as one change, asking which events first where it must.
async fn leave(inner: &Arc<Inner>, key: &str, scope: Option<&str>) -> CalendarAnswer {
    let kept = locked(&inner.calendar_edits.kept).remove(key).unwrap_or_default();
    let chosen = scope_of(scope).or_else(|| locked(&inner.calendar_edits.scopes).remove(key));
    if kept.is_empty() {
        return CalendarAnswer::Nothing;
    }
    let Some(found) = inner.calendars.found(key) else { return gone() };
    let said = edits::changed_said(&title_of(&found.item));
    let answer = change(inner, &found, kept.clone(), ("Change", said), chosen).await;
    if matches!(answer, CalendarAnswer::Ask { .. }) {
        // Asked which events: kept until the answer comes with them.
        locked(&inner.calendar_edits.kept).insert(key.to_owned(), kept);
    }
    answer
}

fn discard(inner: &Arc<Inner>, key: &str) -> CalendarAnswer {
    locked(&inner.calendar_edits.scopes).remove(key);
    let kept = locked(&inner.calendar_edits.kept).remove(key).unwrap_or_default();
    if kept.is_empty() {
        return CalendarAnswer::Nothing;
    }
    let title = inner.calendars.found(key).map(|found| title_of(&found.item)).unwrap_or_default();
    CalendarAnswer::Done { said: edits::let_go(&title), undo: inner.calendar_edits.undoable(), key: None, seconds: 0 }
}

/// Where a drag leaves `when`: moved `days` and `minutes` on, its start at the nearest quarter and its length kept;
/// or, with `end_only`, its end dragged that far, at the nearest quarter and a quarter after its start at the least
/// (`cera_calendar::editing`, as GNOME's grid moves and resizes).
fn dragged_to(when: &Times, (days, minutes, end_only): (i32, i32, bool), zone: &TimeZone) -> Option<Times> {
    use cera_calendar::editing;
    let (days, minutes) = (i64::from(days), i64::from(minutes));
    if end_only {
        let Times::Timed { start, end } = when else {
            return editing::ending_at(when, editing::start_minutes(when, zone) + days * 1440, zone).ok();
        };
        let start_at = cera_calendar::view::minutes_of(start.with_time_zone(zone.clone()).datetime());
        let end_at = cera_calendar::view::minutes_of(end.with_time_zone(zone.clone()).datetime());
        return editing::ending_at(when, editing::resized(start_at, end_at + days * 1440 + minutes), zone).ok();
    }
    let moved = editing::by_days(when, days, zone).ok()?;
    if matches!(moved, Times::AllDay { .. }) {
        return Some(moved);
    }
    let start = editing::start_minutes(&moved, zone);
    editing::starting_at(&moved, editing::snap(start + minutes), zone).ok()
}

/// A drag as the grid gives it: by days and minutes (its end alone, or its start alone from the top edge), or to a
/// place (`to`: `all-day`, the all-day row of the day it was on; or `YYYY-MM-DDTHH:MM`, the hours at that time).
pub(super) struct Dragged {
    days: i32,
    minutes: i32,
    end_only: bool,
    start_only: bool,
    to: Option<String>,
}

/// Where a drag leaves `when`.
fn dragged_where(when: &Times, drag: &Dragged, zone: &TimeZone) -> Option<Times> {
    use cera_calendar::editing;
    match drag.to.as_deref() {
        Some("all-day") => {
            let moved = editing::by_days(when, i64::from(drag.days), zone).ok()?;
            let first = crate::calendar::found::first_day(&moved, zone);
            return Some(Times::AllDay { first, last: first });
        }
        Some(at) => {
            let at = cera_calendar::view::minutes_of(at.get(..16)?.parse().ok()?);
            let start = editing::snap(at);
            return match when {
                Times::AllDay { .. } => editing::timed(start, start + editing::DEFAULT_LENGTH, zone).ok(),
                Times::Timed { .. } => editing::starting_at(when, start, zone).ok(),
            };
        }
        None => {}
    }
    if drag.start_only {
        let Times::Timed { start, end } = when else { return None };
        let start_at = cera_calendar::view::minutes_of(start.with_time_zone(zone.clone()).datetime());
        let end_at = cera_calendar::view::minutes_of(end.with_time_zone(zone.clone()).datetime());
        let new_start = editing::snap(start_at + i64::from(drag.days) * 1440 + i64::from(drag.minutes)).min(end_at - editing::SNAP);
        return editing::timed(new_start, end_at, zone).ok();
    }
    dragged_to(when, (drag.days, drag.minutes, drag.end_only), zone)
}

/// A drag's move or resize of the event `key`, or a copy where it was dropped.
async fn dragged(inner: &Arc<Inner>, key: &str, drag: Dragged, copy: bool, scope: Option<&str>) -> CalendarAnswer {
    let Some(found) = inner.calendars.found(key) else { return gone() };
    let zone = zone_shown();
    let Some(when) = dragged_where(&found.item.occurrence.occurrence.when, &drag, &zone) else { return refused("That time does not read", false) };
    if when == found.item.occurrence.occurrence.when && !copy {
        return CalendarAnswer::Nothing;
    }
    let title = title_of(&found.item);
    let clock = clock_of(inner, &zone);
    let said = edits::moved_said(copy, &title, &when, &zone, &clock);
    if copy {
        return copy_to(inner, &found, when, ("Copy", said)).await;
    }
    if let Err(why) = edits::editable(&found.item.calendar, &found.item.occurrence) {
        return refused(why, false);
    }
    let (all_day, start, end) = pane::wire_when(&when, &zone);
    change(inner, &found, vec![EventEdit::When { all_day, start, end }], ("Move", said), scope_of(scope)).await
}

/// A move key on the event `key`: kept with the presses before it until the keys rest
/// ([`edits::NUDGE_REST`]), then made as one change, as GNOME's window makes a burst. A press another comes after is
/// answered with Nothing; asked again with `scope` after the series' question, the move kept is made at once.
async fn nudge(inner: &Arc<Inner>, key: &str, by: &str, scope: Option<&str>) -> CalendarAnswer {
    let Some(found) = inner.calendars.found(key) else { return gone() };
    if let Err(why) = edits::editable(&found.item.calendar, &found.item.occurrence) {
        return refused(why, false);
    }
    let zone = zone_shown();
    if scope.is_some() {
        let kept = locked(&inner.calendar_edits.nudging).remove(key).filter(|kept| kept.asked);
        if let Some(kept) = kept {
            return nudge_made(inner, &found, kept.when, scope).await;
        }
    }
    let Some(by) = edits::nudge_of(by) else { return CalendarAnswer::Nothing };
    let press = {
        let mut nudging = locked(&inner.calendar_edits.nudging);
        let (from, press) = match nudging.get(key) {
            Some(kept) if !kept.asked => (kept.when.clone(), kept.press + 1),
            _ => (found.item.occurrence.occurrence.when.clone(), 0),
        };
        let Some(when) = edits::nudged(&from, by, &zone) else { return refused("That time does not read", false) };
        ghost(inner, key, Some(&when));
        nudging.insert(key.to_owned(), Nudging { when, press, asked: false });
        press
    };
    tokio::time::sleep(edits::NUDGE_REST).await;
    let when = {
        let mut nudging = locked(&inner.calendar_edits.nudging);
        match nudging.get(key) {
            Some(kept) if kept.press == press && !kept.asked => nudging.remove(key).map(|kept| kept.when),
            _ => None,
        }
    };
    let Some(when) = when else { return CalendarAnswer::Nothing };
    // Read again: the event as it stands once the keys rest.
    let Some(found) = inner.calendars.found(key) else {
        ghost(inner, key, None);
        return gone();
    };
    let answer = nudge_made(inner, &found, when, scope).await;
    ghost(inner, key, None);
    answer
}

/// The keys' move of the event `found` to `when`, made as a drag's move is; kept where the series' question comes first.
async fn nudge_made(inner: &Arc<Inner>, found: &Found, when: Times, scope: Option<&str>) -> CalendarAnswer {
    if when == found.item.occurrence.occurrence.when {
        return CalendarAnswer::Nothing;
    }
    let zone = zone_shown();
    let clock = clock_of(inner, &zone);
    let said = edits::moved_said(false, &title_of(&found.item), &when, &zone, &clock);
    let (all_day, start, end) = pane::wire_when(&when, &zone);
    let answer = change(inner, found, vec![EventEdit::When { all_day, start, end }], ("Move", said), scope_of(scope)).await;
    if matches!(answer, CalendarAnswer::Ask { .. }) {
        let key = found.item.key(&zone);
        locked(&inner.calendar_edits.nudging).insert(key, Nudging { when, press: 0, asked: true });
    }
    answer
}

/// Copy of the event `key`: read once, as GNOME's window reads it, and kept for Paste.
async fn copy(inner: &Arc<Inner>, key: &str) -> CalendarAnswer {
    let Some(found) = inner.calendars.found(key) else { return gone() };
    let target = edits::target(&found.item.occurrence);
    let fields = match found.open.read_target(&target).await {
        Ok(fields) => fields,
        Err(problem) => return refused(edits::read_failed(&problem), true),
    };
    let title = title_of(&found.item);
    let said = edits::copied_said(&title);
    *locked(&inner.calendar_edits.copied) =
        Some(CopiedEvent { user_id: found.item.user_id.clone(), calendar_id: found.item.calendar.id.clone(), fields: copied(&fields), title });
    CalendarAnswer::Done { said, undo: inner.calendar_edits.undoable(), key: None, seconds: 0 }
}

/// Paste of the event copied in the period of `view` holding `date`: at the empty time chosen, else at its own time on
/// the day shown; in its own calendar while that shows, else the default; one write, undone as any event made.
async fn paste(inner: &Arc<Inner>, view: cera_wire::calendar::CalendarView, date: &str, slot: Option<&str>) -> CalendarAnswer {
    let Some(copied) = locked(&inner.calendar_edits.copied).clone() else { return refused(edits::COPY_FIRST, false) };
    let zone = zone_shown();
    let Ok(date) = date.parse::<jiff::civil::Date>() else { return refused("That time does not read", false) };
    let period = inner.calendars.period_of(inner, view, date);
    let slot = slot.and_then(|slot| slot.parse::<jiff::civil::DateTime>().ok()).map(cera_calendar::view::minutes_of);
    let times: Times = copied.fields.when.clone().into();
    let Some(when) = edits::paste_when(&times, slot, &period, &zone) else { return refused("That time does not read", false) };
    let Some((open, calendar)) = inner.calendars.paste_calendar(&copied.user_id, &copied.calendar_id) else { return refused(edits::NO_CALENDAR, false) };
    let clock = clock_of(inner, &zone);
    let said = edits::pasted_said(&copied.title, &when, &zone, &clock);
    let pasted = EventFields { when: when.into(), ..copied.fields };
    let _turn = inner.calendar_edits.turn.lock().await;
    made(inner, &open, ("Paste", &copied.title), said, open.make(&calendar.id, &pasted).await)
}

/// A copy of the event `found` at `when`, in its calendar: a single event, no one invited.
async fn copy_to(inner: &Arc<Inner>, found: &Found, when: Times, (what, said): (&'static str, String)) -> CalendarAnswer {
    let _turn = inner.calendar_edits.turn.lock().await;
    let target = edits::target(&found.item.occurrence);
    let fields = match found.open.read_target(&target).await {
        Ok(fields) => fields,
        Err(problem) => return refused(edits::read_failed(&problem), true),
    };
    let copy = EventFields { when: when.into(), ..copied(&fields) };
    let title = copy.title.clone();
    made(inner, &found.open, (what, &title), said, found.open.make(&found.item.calendar.id, &copy).await)
}

async fn duplicate(inner: &Arc<Inner>, key: &str) -> CalendarAnswer {
    let Some(found) = inner.calendars.found(key) else { return gone() };
    if let Err(why) = edits::editable(&found.item.calendar, &found.item.occurrence) {
        return refused(why, false);
    }
    let said = edits::duplicated_said(&title_of(&found.item));
    let when = found.item.occurrence.occurrence.when.clone();
    copy_to(inner, &found, when, ("Copy", said)).await
}

/// The event `key` dropped on the calendar `calendar` (`<account>/<calendar>`) of the sidebar with `modifier` held: what
/// it does (`drag::event_onto`, the words GNOME's window shows) with the event and the calendar it is for, or why not.
pub(super) fn event_dropped(inner: &Inner, key: &str, calendar: &str, modifier: DragModifier) -> Result<(Found, SheetAccount, CalendarInfo, Outcome), String> {
    let found = inner.calendars.found(crate::calendar_window::item_key(key)).ok_or_else(|| "That event is no longer shown".to_owned())?;
    let (user, id) = calendar.split_once('/').ok_or_else(|| "That calendar is gone".to_owned())?;
    let account = inner.calendars.listed().into_iter().flatten().find(|account| account.user_id == user).ok_or_else(|| "That calendar is gone".to_owned())?;
    let target = account.calendars.iter().find(|each| each.id == id).cloned().ok_or_else(|| "That calendar is gone".to_owned())?;
    let item = &found.item;
    let other = item.user_id != user;
    let event = EventDragged {
        title: title_of(item),
        with_people: item.occurrence.invited.is_some() || !item.occurrence.attendees.is_empty(),
        unchangeable: edits::editable(&item.calendar, &item.occurrence).err().map(str::to_owned),
        own_copy: edits::owns_copy(&item.calendar, &item.occurrence),
    };
    let onto = CalendarOnto { name: target.name.clone(), other_account: other.then(|| account.label.clone()), writable: target.writable, holds_it: !other && item.calendar.id == id };
    let outcome = event_onto(&event, &onto, match modifier {
        DragModifier::Plain => Modifier::Plain,
        DragModifier::Copy => Modifier::Copy,
        DragModifier::Move => Modifier::Move,
    });
    Ok((found, account, target, outcome))
}

/// Events dropped on a calendar of the sidebar: moved there within their account (every occurrence of one that
/// repeats), copied with ⌥ held or into another account (a single event, no one invited), as GNOME's window does
/// (`docs/design/drag-and-drop.md`, 5); the words `drag::event_done_words` says, its Undo kept for ⌘Z.
async fn onto_calendar(inner: &Arc<Inner>, carried: &[String], calendar: &str, modifier: DragModifier) -> CalendarAnswer {
    let keys: Vec<String> = carried.iter().filter_map(|text| cera_wire::drag::Carried::read(text)).filter(|item| item.kind == cera_wire::drag::DragKind::Events).map(|item| item.key).collect();
    if keys.is_empty() {
        return refused("Nothing here can be dropped on a calendar", false);
    }
    // One event at a time, as a calendar's row takes what it is given, each its own change and Undo.
    let mut last = CalendarAnswer::Nothing;
    for key in &keys {
        let (found, account, target, outcome) = match event_dropped(inner, key, calendar, modifier) {
            Ok(all) => all,
            Err(why) => return refused(why, false),
        };
        let carry = match outcome {
            Outcome::Refused(why) => return refused(why, false),
            Outcome::Do(carry, _) => carry,
        };
        let title = title_of(&found.item);
        let other = found.item.user_id != account.user_id;
        let said = event_done_words(carry, &title, &target.name, other.then_some(account.label.as_str()));
        let _turn = inner.calendar_edits.turn.lock().await;
        last = match carry {
            Carry::Move => {
                let event_target = edits::target(&found.item.occurrence);
                made(inner, &found.open, ("Calendar Change", &title), said, found.open.move_to(&event_target, &target.id).await)
            }
            _ => {
                let event_target = edits::target(&found.item.occurrence);
                let fields = match found.open.read_target(&event_target).await {
                    Ok(fields) => fields,
                    Err(problem) => return refused(edits::read_failed(&problem), true),
                };
                let copy = EventFields { when: found.item.occurrence.occurrence.when.clone().into(), ..copied(&fields) };
                let copy_title = copy.title.clone();
                made(inner, &account.open, ("Copy", &copy_title), said, account.open.make(&target.id, &copy).await)
            }
        };
        if matches!(last, CalendarAnswer::Refused { .. }) {
            return last;
        }
    }
    last
}

/// A change made at once: kept for Undo and said, or Proton's refusal said.
fn made(inner: &Arc<Inner>, open: &Arc<OpenAccount>, (what, title): (&'static str, &str), said: String, done: Result<Done, MailError>) -> CalendarAnswer {
    match done {
        Ok(done) => {
            let said = match done.undo {
                Some(undo) => {
                    inner.calendar_edits.push(open, what, Taking::Done(Box::new(undo)));
                    said
                }
                None => edits::cannot_be_undone(&said),
            };
            CalendarAnswer::Done { said, undo: inner.calendar_edits.undoable(), key: None, seconds: 0 }
        }
        Err(problem) => refused(edits::refusal_words(what, &edits::quoted(title), &problem), true),
    }
}

/// Holds a change that tells `told` (by name), shown meanwhile as `shown`, said at once with who is told and when, and
/// sends it once the wait is over (`making`), its end said to the Calendar apps where Proton refuses it.
async fn held<F>(inner: &Arc<Inner>, open: &Arc<OpenAccount>, (what, title, answer): (&'static str, &str, bool), said: String, told: Vec<String>, shown: Shown, making: F) -> CalendarAnswer
where
    F: std::future::Future<Output = Result<Done, MailError>> + Send + 'static,
{
    let hold = match open.hold(shown).await {
        Ok(hold) => hold,
        Err(problem) => return refused(edits::refusal_words(what, &edits::quoted(title), &problem), true),
    };
    inner.calendar_edits.push(open, what, Taking::Held { id: hold.id, title: title.to_owned(), answer });
    let words = crate::calendar::said_told(&said, crate::calendar::told_in(&told, hold.seconds).as_deref());
    let (weak, sending, title) = (Arc::downgrade(inner), Arc::clone(open), title.to_owned());
    tokio::spawn(async move {
        let ended = sending.after_hold(hold, making).await;
        let Some(inner) = Weak::upgrade(&weak) else { return };
        match ended {
            Ok(Telling::Sent(done)) => inner.calendar_edits.settled(hold.id, done.undo),
            Ok(Telling::Undone | Telling::Replaced) => {}
            Err(problem) => {
                inner.calendar_edits.settled(hold.id, None);
                let words = if answer { crate::calendar::not_sent(&title, &problem) } else { edits::refusal_words(what, &edits::quoted(&title), &problem) };
                say(&inner, words, true);
            }
        }
    });
    CalendarAnswer::Done { said: words, undo: true, key: None, seconds: hold.seconds }
}

/// Changes the event `found` as `edits` say, asking first which events of a series where the core's question says so
/// (`chosen` once answered); one that tells people waits for Undo.
async fn change(inner: &Arc<Inner>, found: &Found, changes: Vec<EventEdit>, (what, said): (&'static str, String), chosen: Option<Occurrences>) -> CalendarAnswer {
    let _turn = inner.calendar_edits.turn.lock().await;
    let zone = zone_shown();
    let (open, item) = (&found.open, &found.item);
    let target = edits::target(&item.occurrence);
    let (asking, mut fields) = match open.asking(&target, Doing::Change, false).await {
        Ok(read) => read,
        Err(problem) => return refused(edits::read_failed(&problem), true),
    };
    let before = fields.clone();
    let applying = Applying { zone: zone.clone(), week_start: inner.calendars.week_start(), details: open.kept_calendar_details(&item.calendar.id).await };
    for each in &changes {
        if !apply(&mut fields, each, &applying) {
            return refused("That time does not read", false);
        }
    }
    let asking = Asking { mailing: Some(mailing(&before, &fields)), ..asking };
    let named = if fields.title.trim().is_empty() { title_of(item) } else { fields.title.trim().to_owned() };
    let names = CardNames::read(std::slice::from_ref(open)).await;
    let told = crate::calendar::told(&before, &fields, |email| names.name(Some(&item.user_id), "", email));
    let with_people = !before.attendees.is_empty() || !fields.attendees.is_empty();
    let verb = if what == "Move" { "Move" } else { "Change" };
    let which = match chosen.or_else(|| occurrences_for(asking)) {
        Some(which) => which,
        None => match series_question(asking, &named, verb) {
            Some(question) => return asked(&question),
            None => Occurrences::All,
        },
    };
    // Proton keeps people on the series: people changed on one event of it are the whole series', and the change says so.
    let (which, said) = if edits::people_go_to_series(which, asking.repeats, edits::people_changed(&before.attendees, &fields.attendees)) {
        (Occurrences::All, edits::series_said(&said))
    } else {
        (which, said)
    };
    let times = match (asking.repeats, asking.new_rule) {
        (false, _) => HeldTimes::Own,
        (true, true) => HeldTimes::Kept,
        (true, false) => HeldTimes::Moved { was: before.when.clone() },
    };
    // The first people added to an event with none, where Proton's Add Proton Meet Links Automatically is on, give
    // it a link with the change, as GNOME's pane adds one.
    let first_people = before.attendees.is_empty() && !fields.attendees.is_empty();
    if told.is_empty() {
        let said = crate::calendar::said_told(&said, crate::calendar::told_words(&told, with_people).as_deref());
        return made(inner, open, (what, &named), said, open.change(&target, which, &fields).await);
    }
    let shown = Shown::Changed { calendar_id: target.calendar_id.clone(), event_id: target.event_id.clone(), fields: fields.clone(), times };
    let writing = Arc::clone(open);
    let sending = async move {
        let mut fields = fields;
        if first_people && writing.adds_meet_link(&target.calendar_id, &before.attendees, &fields).await.unwrap_or(false) {
            fields.conference = Some(writing.create_meet_link(&target.calendar_id, &fields.title).await?);
        }
        writing.change(&target, which, &fields).await
    };
    held(inner, open, (what, &named, false), said, told, shown, sending).await
}

/// The series' question as the app asks it, in a popover on the event.
fn asked(question: &crate::calendar::SeriesQuestion) -> CalendarAnswer {
    let choices = question.choices.iter().map(|(which, words)| PaneAct { act: scope_act(*which).to_owned(), title: (*words).to_owned(), ..PaneAct::default() }).collect();
    CalendarAnswer::Ask { heading: question.heading.clone(), choices }
}

/// Deletes the event `key`: which events asked first for a series with no one invited; one whose people are told, or a
/// series deleted whole, which nothing could put back, waits for Undo.
async fn delete(inner: &Arc<Inner>, key: &str, scope: Option<&str>) -> CalendarAnswer {
    let Some(found) = inner.calendars.found(key) else { return gone() };
    let item = &found.item;
    if edits::editable(&item.calendar, &item.occurrence).is_err() && edits::removable(&item.calendar, &item.occurrence).is_ok() {
        return remove(inner, key).await;
    }
    if let Err(why) = edits::editable(&item.calendar, &item.occurrence) {
        return refused(why, false);
    }
    let _turn = inner.calendar_edits.turn.lock().await;
    let (open, title) = (&found.open, title_of(item));
    let target = edits::target(&item.occurrence);
    let asking = match open.asking(&target, Doing::Delete, false).await {
        Ok((asking, _)) => asking,
        Err(problem) => return refused(edits::read_failed(&problem), true),
    };
    let which = match scope_of(scope) {
        Some(which) => which,
        None => match series_question(asking, &title, "Delete") {
            Some(question) => return asked(&question),
            None => occurrences_for(asking).unwrap_or(Occurrences::All),
        },
    };
    let names = CardNames::read(std::slice::from_ref(open)).await;
    let name_of = names_of(&names, &item.user_id);
    let people: Vec<String> = item.occurrence.attendees.iter().map(|attendee| name_of(&attendee.person)).collect();
    let said = edits::deleted_said(&title);
    if !people.is_empty() || (asking.repeats && which == Occurrences::All) {
        let shown = Shown::Deleted { calendar_id: target.calendar_id.clone(), event_id: target.event_id.clone(), from: target.moment, which };
        let writing = Arc::clone(open);
        return held(inner, open, ("Delete", &title, false), said, people, shown, async move { writing.remove(&target, which).await }).await;
    }
    made(inner, open, ("Delete", &title), said, open.remove(&target, which).await)
}

/// Takes the invitation `key` off the person's calendar: a cancelled one at once, telling no one; else waiting for Undo,
/// the organiser told that the person declines where they had said yes or maybe.
async fn remove(inner: &Arc<Inner>, key: &str) -> CalendarAnswer {
    let Some(found) = inner.calendars.found(key) else { return gone() };
    let item = &found.item;
    if let Err(why) = edits::removable(&item.calendar, &item.occurrence) {
        return refused(why, false);
    }
    let _turn = inner.calendar_edits.turn.lock().await;
    let (open, title) = (&found.open, title_of(item));
    let target = edits::target(&item.occurrence);
    if item.occurrence.cancelled {
        let said = cera_calendar::invitee::removed_words(&title);
        return made(inner, open, ("Remove from Calendar", &title), said, open.remove_cancelled_copy(&target).await);
    }
    let answer = item.occurrence.invited.and_then(|invited| invited.answer);
    let tells = matches!(answer, Some(Answer::Yes | Answer::Maybe));
    let names = CardNames::read(std::slice::from_ref(open)).await;
    let name_of = names_of(&names, &item.user_id);
    let organiser: Vec<String> = item.occurrence.organizer.iter().filter(|_| tells).map(name_of).collect();
    let shown = Shown::Deleted { calendar_id: target.calendar_id.clone(), event_id: target.event_id.clone(), from: None, which: Occurrences::All };
    let writing = Arc::clone(open);
    held(inner, open, ("Remove from Calendar", &title, false), edits::removed_said(&title), organiser, shown, async move { writing.remove_from_calendar(&target).await }).await
}

/// Answers the invitation `key`, shown at once and waiting for Undo, the organiser named.
async fn answer(inner: &Arc<Inner>, key: &str, act: &str, note: Option<String>) -> CalendarAnswer {
    let Some(found) = inner.calendars.found(key) else { return gone() };
    let Some(answer) = pane::answer_of(act) else { return refused("That is not an answer", false) };
    let item = &found.item;
    if item.occurrence.invited.is_none() || item.occurrence.cancelled {
        return refused("There is nothing to answer", false);
    }
    let note = note.map(|note| note.trim().chars().take(cera_calendar::invitee::NOTE_LONGEST).collect::<String>()).filter(|note| !note.is_empty());
    let _turn = inner.calendar_edits.turn.lock().await;
    let (open, title) = (&found.open, title_of(item));
    let names = CardNames::read(std::slice::from_ref(open)).await;
    let organiser = open.invitation_organiser(&item.calendar, &item.occurrence.event_id).await.map(|person| names_of(&names, &item.user_id)(&person));
    let answered = crate::calendar::answered_words(answer, &title);
    let said = if note.is_some() { cera_calendar::invitee::with_note(&answered) } else { answered };
    let shown = Shown::Answered { calendar_id: item.calendar.id.clone(), event_id: item.occurrence.event_id.clone(), answer };
    let (writing, calendar, event) = (Arc::clone(open), item.calendar.clone(), item.occurrence.event_id.clone());
    let sending = async move {
        writing.answer_event_noted(&calendar, &event, answer, note).await?;
        Ok(Done { calendar_id: calendar.id.clone(), event_id: event, undo: None })
    };
    held(inner, open, ("Answer", &title, true), said, organiser.into_iter().collect(), shown, sending).await
}

/// The account's contacts as the sentence reads names, from the store (no request), as GNOME's window keeps them.
async fn directory(open: &OpenAccount) -> Directory {
    let suggestions = open.recipient_suggestions().await.unwrap_or_default();
    Directory::new(edits::contacts_of(suggestions).into_iter().map(|(name, email)| Contact { name, email }).collect())
}

/// The sentence `text` read for `open`'s account over the time chosen.
fn read(inner: &Inner, text: &str, chosen: Option<&Chosen>, directory: &Directory, week_start: jiff::civil::Weekday, zone: &TimeZone) -> quick::Reading {
    let now = Zoned::now().with_time_zone(zone.clone());
    // The clock's words for three in the afternoon say whether it is a 12-hour clock.
    let afternoon = jiff::civil::date(2026, 1, 1).at(15, 0, 0, 0).to_zoned(zone.clone()).map(|at| (inner.serving.clock)(&at)).unwrap_or_default();
    let settings = quick::Settings { now: &now, week_start, twelve_hour: !afternoon.contains("15"), day_first: true, chosen, directory, dismissed: &[] };
    quick::read(text, &settings)
}

/// The time the grid chose, `start` and `end` where the pointer went down and came up (`Some(None)` where none was:
/// the sentence's own, else an hour from the next whole hour); none where the times do not read.
fn chosen_of((all_day, start, end): (bool, &str, &str), zone: &TimeZone) -> Option<Option<Chosen>> {
    if start.is_empty() {
        return Some(None);
    }
    if all_day {
        let first = start.get(..10)?.parse().ok()?;
        return Some(Some(Chosen::Day(first)));
    }
    // The grid's pointer: a drag across empty time takes every quarter it touched; a click (the same time twice) an
    // hour from its quarter (`cera_calendar::editing`, as GNOME's grid makes them).
    use cera_calendar::editing;
    let read = |text: &str| -> Option<i64> { Some(cera_calendar::view::minutes_of(text.get(..16)?.parse().ok()?)) };
    let (from, to) = (read(start)?, read(end)?);
    let (first, last) = if from == to { editing::hour_at(from) } else { editing::swept(from, to) };
    Some(Some(Chosen::Slot { start: editing::zoned(first, zone).ok()?, end: editing::zoned(last, zone).ok()? }))
}

/// The time a seeded card takes where the grid chose none: the seed's own (a time a message's subject says).
fn seeded_times<'a>(times: (bool, &'a str, &'a str), seed: Option<&'a NewSeed>) -> (bool, &'a str, &'a str) {
    match seed.and_then(|seed| Some((seed.start.as_deref()?, seed.end.as_deref()?))) {
        // A day alone (a drop on the all-day row or in Month) is all day.
        Some((start, end)) if times.1.is_empty() => (start.len() == 10, start, end),
        _ => times,
    }
}

/// The sentence `text` read over the time chosen, with what the card began from (`seed`): its title where the sentence
/// gives none, its people invited first (`crate::calendar::seeded`).
fn read_seeded(inner: &Inner, text: &str, chosen: Option<&Chosen>, directory: &Directory, week_start: jiff::civil::Weekday, zone: &TimeZone, seed: Option<&NewSeed>) -> quick::Reading {
    let mut reading = read(inner, text, chosen, directory, week_start, zone);
    if let Some(seed) = seed {
        let people: Vec<Contact> = seed.people.iter().map(|person| Contact { name: person.name.clone(), email: person.address.clone() }).collect();
        crate::calendar::seeded(&mut reading, seed.title.as_deref(), &people);
    }
    reading
}

/// The time a message's subject says, as New Event from Message… starts an event at (`calendar::time_in_subject`):
/// `YYYY-MM-DDTHH:MM` in the person's zone, start and end; none where it says no time to come.
pub(super) async fn subject_time(inner: &Arc<Inner>, open: &OpenAccount, subject: &str, account: &str) -> Option<(String, String)> {
    let (_, _, week_start) = inner.calendars.new_event_calendar_in(Some(account))?;
    let zone = zone_shown();
    let directory = directory(open).await;
    let reading = read(inner, subject, None, &directory, week_start, &zone);
    match crate::calendar::time_in_subject(&reading, jiff::Timestamp::now())? {
        crate::calendar::When::Timed { start, end } => {
            let written = |at: &Zoned| at.with_time_zone(zone.clone()).strftime("%Y-%m-%dT%H:%M").to_string();
            Some((written(&start), written(&end)))
        }
        crate::calendar::When::AllDay { .. } => None,
    }
}

/// The new event's card for the sentence typed so far, from `seed` where it began from one.
pub(super) async fn new_card(inner: &Arc<Inner>, text: &str, times: (bool, &str, &str), seed: Option<&NewSeed>) -> CalendarAnswer {
    let Some((open, calendar, week_start)) = inner.calendars.new_event_calendar_in(seed.and_then(|seed| seed.account.as_deref())) else {
        return CalendarAnswer::NewCard { card: NewCard { refused: Some(edits::NO_CALENDAR.to_owned()), ..NewCard::default() } };
    };
    let zone = zone_shown();
    let Some(chosen) = chosen_of(seeded_times(times, seed), &zone) else { return refused("That time does not read", false) };
    let directory = directory(&open).await;
    let reading = read_seeded(inner, text, chosen.as_ref(), &directory, week_start, &zone, seed);
    let clock = clock_of(inner, &zone);
    let today = Zoned::now().with_time_zone(zone.clone()).date();
    let added = cera_calendar::new_card::Added::default();
    let people = added.people(&reading);
    let meet = cera_calendar::new_card::meet(&reading, &added, false, people.len(), reading.place.as_deref().unwrap_or_default(), "");
    let first = crate::calendar::found::first_day(&reading.when, &zone);
    let from_words = |read: bool| read.then(|| cera_calendar::new_card::FROM_WORDS.to_owned());
    let mut lines = Vec::new();
    for kind in cera_calendar::new_card::lines(&reading) {
        use cera_calendar::new_card::LineKind;
        let line = match kind {
            LineKind::When => {
                let (day, times) = cera_calendar::card::when_lines(&reading.when, &zone, today, &clock, &inner.serving.names);
                PaneGroup { group: "when".into(), text: day, under: Some(times), ..PaneGroup::default() }
            }
            LineKind::Repeat => PaneGroup { group: "repeat".into(), text: reading.repeat.as_ref().map(|repeat| repeat.words(first)).unwrap_or_default(), under: from_words(true), ..PaneGroup::default() },
            LineKind::People => PaneGroup {
                group: "people".into(),
                heading: cera_calendar::pane::PEOPLE.into(),
                text: if people.is_empty() { cera_calendar::new_card::ADD_PEOPLE.to_owned() } else { String::new() },
                people: people.iter().map(|person| {
                    let (name, second) = person.words();
                    cera_wire::calendar::PanePerson { name, second, mark: "waiting".into(), email: person.email.clone(), removable: false, ..cera_wire::calendar::PanePerson::default() }
                }).collect(),
                ..PaneGroup::default()
            },
            LineKind::Reminders => {
                let all_day = matches!(reading.when, Times::AllDay { .. });
                let said = reading.reminders.iter().map(|minutes| cera_calendar::editing::reminder_words(*minutes, all_day, &clock)).collect::<Vec<_>>().join(", ");
                PaneGroup { group: "reminders".into(), heading: cera_calendar::pane::REMINDERS.into(), text: said, under: from_words(true), ..PaneGroup::default() }
            }
            LineKind::Calendar => PaneGroup { group: "calendar".into(), text: calendar.name.clone(), spoken: format!("Calendar: {}", calendar.name), ..PaneGroup::default() },
            LineKind::Meet => {
                let (said, under) = meet.words();
                PaneGroup { group: "meet".into(), text: said.to_owned(), under: (!under.is_empty()).then(|| under.to_owned()), ..PaneGroup::default() }
            }
            LineKind::Place => {
                let Some(place) = reading.place.clone() else { continue };
                PaneGroup { group: "place".into(), text: place, under: from_words(true), ..PaneGroup::default() }
            }
            LineKind::Notes => continue,
        };
        lines.push(line);
    }
    // The line naming the message an event is made from, as its notes will begin.
    if let Some(notes) = seed.and_then(|seed| seed.notes.clone()).filter(|notes| !notes.trim().is_empty()) {
        lines.push(PaneGroup { group: "notes".into(), text: notes, ..PaneGroup::default() });
    }
    // A card begun from a message or a person is something to add, typed or not.
    let changed = !text.trim().is_empty() || seed.is_some();
    let card = NewCard {
        title: reading.event_title().to_owned(),
        title_said: cera_calendar::new_card::TITLE_SAID.to_owned(),
        hint: cera_calendar::new_card::HINT.to_owned(),
        lines,
        button: cera_calendar::new_card::add_words(&people),
        button_said: cera_calendar::new_card::add_said(changed, &people, meet),
        date: first.to_string(),
        refused: None,
        people_settled: !people.is_empty() && cera_calendar::new_card::last_word_settled(text),
        text: String::new(),
        seed: seed.cloned(),
        reminder_title: reading.title.clone(),
        starts: match &reading.when {
            Times::Timed { start, .. } => start.with_time_zone(zone.clone()).strftime("%Y-%m-%dT%H:%M").to_string(),
            Times::AllDay { first, .. } => first.to_string(),
        },
    };
    CalendarAnswer::NewCard { card }
}

/// Makes the event the new event's card shows: with a Proton Meet link where the sentence asked for one or Proton's
/// setting adds one; one that invites people waits for Undo before anyone is told.
async fn make(inner: &Arc<Inner>, text: &str, times: (bool, &str, &str), seed: Option<&NewSeed>) -> CalendarAnswer {
    let Some((open, calendar, week_start)) = inner.calendars.new_event_calendar_in(seed.and_then(|seed| seed.account.as_deref())) else { return refused(edits::NO_CALENDAR, false) };
    let zone = zone_shown();
    let Some(chosen) = chosen_of(seeded_times(times, seed), &zone) else { return refused("That time does not read", false) };
    let directory = directory(&open).await;
    let reading = read_seeded(inner, text, chosen.as_ref(), &directory, week_start, &zone, seed);
    let mut fields = crate::calendar::fields_of_reading(&reading);
    if let Some(notes) = seed.and_then(|seed| seed.notes.as_deref()).filter(|notes| !notes.trim().is_empty()) {
        fields.description = if fields.description.is_empty() { notes.to_owned() } else { format!("{notes}\n\n{}", fields.description) };
    }
    let clock = clock_of(inner, &zone);
    let said = edits::made_said(&fields.title, &reading.when, &zone, &clock);
    let names = CardNames::read(std::slice::from_ref(&open)).await;
    let nobody = EventFields { attendees: Vec::new(), ..fields.clone() };
    let invited = newly_invited(&nobody, &fields, |email| names.name(Some(&open.user_id), "", email));
    let asked_meet = reading.meet;
    let _turn = inner.calendar_edits.turn.lock().await;
    let (writing, calendar_id, title) = (Arc::clone(&open), calendar.id.clone(), fields.title.clone());
    let making = {
        let mut fields = fields.clone();
        async move {
            let meet = if asked_meet { fields.conference.is_none() } else { !fields.attendees.is_empty() && writing.adds_meet_link(&calendar_id, &[], &fields).await.unwrap_or(false) };
            if meet {
                fields.conference = Some(writing.create_meet_link(&calendar_id, &fields.title).await?);
            }
            writing.make(&calendar_id, &fields).await
        }
    };
    if invited.is_empty() {
        let answer = made(inner, &open, ("New Event", &title), said, making.await);
        return answer;
    }
    let shown = Shown::Made { calendar_id: calendar.id.clone(), fields };
    held(inner, &open, ("New Event", &title, false), said, invited, shown, making).await
}

/// Takes back the last change: one still waiting to tell people with nothing sent; one made that told people tells them
/// again, waiting as any such change does.
async fn undo(inner: &Arc<Inner>) -> CalendarAnswer {
    let _turn = inner.calendar_edits.turn.lock().await;
    let Some(last) = locked(&inner.calendar_edits.undos).pop() else { return refused(edits::NOTHING_TO_UNDO, false) };
    let Undoable { open, what, taking } = last;
    let undo = match taking {
        Taking::Held { id, title, answer } => {
            if open.undo_hold(id) {
                let said = if answer { crate::calendar::answer_taken_back(&title) } else { crate::calendar::put_back(&title) };
                return CalendarAnswer::Done { said, undo: inner.calendar_edits.undoable(), key: None, seconds: 0 };
            }
            // On its way already: once Proton has it, Undo puts it back as any change made.
            locked(&inner.calendar_edits.undos).put_back(Undoable { open, what, taking: Taking::Held { id, title, answer } });
            return refused(edits::ON_ITS_WAY, true);
        }
        Taking::Done(undo) => *undo,
    };
    if undo.invitees() > 0 {
        let names = CardNames::read(std::slice::from_ref(&open)).await;
        let (shown, told, (calendar_id, event_id)) = edits::undo_told(&undo, |email| names.name(Some(&open.user_id), "", email));
        let title = match &undo {
            Undo::Rewrite { fields, .. } | Undo::Remake { fields, .. } => fields.title.clone(),
            _ => String::new(),
        };
        let writing = Arc::clone(&open);
        drop(_turn);
        let putting = async move { writing.undo(&undo).await.map(|()| Done { calendar_id, event_id, undo: None }) };
        return held(inner, &open, (what, &title, false), edits::undid(what), told, shown, putting).await;
    }
    match open.undo(&undo).await {
        Ok(()) => CalendarAnswer::Done { said: edits::undid(what), undo: inner.calendar_edits.undoable(), key: None, seconds: 0 },
        Err(problem) => refused(edits::undo_refused(&problem), true),
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: i8, minute: i8) -> Zoned {
        jiff::civil::date(2026, 12, 28).at(hour, minute, 0, 0).to_zoned(TimeZone::UTC).expect("a time")
    }

    #[test]
    fn a_drag_snaps_to_a_quarter_and_keeps_the_length_or_moves_the_end_alone() {
        let zone = TimeZone::UTC;
        let when = Times::Timed { start: at(10, 0), end: at(11, 0) };
        assert_eq!(dragged_to(&when, (0, 118, false), &zone), Some(Times::Timed { start: at(12, 0), end: at(13, 0) }));
        assert_eq!(dragged_to(&when, (1, -7, false), &zone), Some(Times::Timed { start: at(10, 0).checked_add(jiff::Span::new().days(1)).expect("a day"), end: at(11, 0).checked_add(jiff::Span::new().days(1)).expect("a day") }));
        assert_eq!(dragged_to(&when, (0, 22, true), &zone), Some(Times::Timed { start: at(10, 0), end: at(11, 15) }));
        assert_eq!(dragged_to(&when, (0, -120, true), &zone), Some(Times::Timed { start: at(10, 0), end: at(10, 15) }), "a quarter at the least");
    }
}

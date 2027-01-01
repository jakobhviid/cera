//! The Calendar app's other requests about events (DESIGN.md, "Invitations", "The event's pane", "Making and changing
//! events"): the toolbar's Invitations, Reply with a Note's field, the mail an event names (Show Invitation, Show
//! Message, Email Attendees…), Repeat's Custom… page, "Up next today" in Day, the keyboard's empty time and New Event
//! With…. Each reads what GNOME's window reads and asks Proton nothing more (`tests/core/guard.rs`): the invitations
//! as the sidebar's reading keeps them, the mail on this computer, and the rest nothing at all.

use std::sync::Arc;

use cera_calendar::recurrence::When as Times;
use cera_wire::calendar::{CalendarView, ChosenTime, Invitations, NewSeed, NoteState, RepeatChosen, SeedPerson};
use cera_wire::hello::App;
use cera_wire::messages::{CalendarAnswer, Route};
use jiff::Zoned;

use super::Inner;
use super::calendar::{Found, zone_shown};
use super::calendar_edit::clock_of;
use crate::calendar_edits as edits;
use crate::calendar_invitations as words;
use crate::calendar_pane::{self as pane, Making};
use crate::card_names::CardNames;

fn refused(words: impl Into<String>, retry: bool) -> CalendarAnswer {
    CalendarAnswer::Refused { words: words.into(), retry }
}

fn gone() -> CalendarAnswer {
    refused("That event is no longer shown", false)
}

fn app_name(app: App) -> String {
    match app {
        App::Mail => "mail",
        App::Calendar => "calendar",
        App::Contacts => "contacts",
        App::Tool => "tool",
    }
    .to_owned()
}

/// The toolbar's Invitations: the invitations waiting as the sidebar's reading last read them, soonest first, each
/// with its organiser by the card's name and what an update changed since the person answered (the store only).
pub(super) async fn invitations(inner: &Arc<Inner>) -> CalendarAnswer {
    let zone = zone_shown();
    let clock = clock_of(inner, &zone);
    let mut items = inner.calendars.invitations().unwrap_or_default();
    items.sort_by_key(|item| crate::calendar::found::first_day(&item.occurrence.occurrence.when, &zone));
    let today = Zoned::now().with_time_zone(zone.clone()).date();
    let mut rows = Vec::with_capacity(items.len());
    for item in &items {
        let Some(Found { open, .. }) = inner.calendars.found(&item.key(&zone)) else { continue };
        let names = CardNames::read(std::slice::from_ref(&open)).await;
        let organiser = item.occurrence.organizer.as_ref().map(|person| {
            let name = names.name(Some(&item.user_id), person.name.as_deref().unwrap_or_default(), &person.email);
            if name.trim().is_empty() { person.email.clone() } else { name }
        });
        let copy = open.own_copy(&item.calendar, &item.occurrence.event_id).await.ok();
        let changed = copy.as_ref().and_then(|copy| copy.changed.as_ref()).and_then(|(was, now)| cera_calendar::invitee::changed_words(was, now, &zone, today, &clock, &inner.serving.names));
        // What it overlaps among the person's own events, from the store (no request).
        let overlaps = open.clashes_of(&item.occurrence).await.ok().and_then(|titles| words::overlaps_line(&titles));
        rows.push(words::row(item, item.key(&zone), organiser.as_deref(), changed, overlaps, &zone, &clock));
    }
    CalendarAnswer::Invitations { invitations: Invitations { title: words::TITLE.into(), empty: words::NONE_WAITING.into(), rows } }
}

/// Reply with a Note's field as typed: its count, and whether Send may go with the answer chosen (`answer`, none yet),
/// as the web calendar's Send is enabled against what the person's copy holds.
pub(super) async fn note(inner: &Arc<Inner>, key: &str, note: &str, answer: Option<&str>) -> CalendarAnswer {
    let Some(found) = inner.calendars.found(key) else { return gone() };
    let item = &found.item;
    let given = item.occurrence.invited.and_then(|invited| invited.answer);
    let copy = found.open.own_copy(&item.calendar, &item.occurrence.event_id).await.ok();
    let given_note = copy.as_ref().and_then(|copy| copy.notes.get(&item.calendar.email.to_lowercase()).cloned());
    let said = |answer: crate::invitations::Answer| match answer {
        crate::invitations::Answer::Yes => cera_calendar::pane::Answer::Going,
        crate::invitations::Answer::Maybe => cera_calendar::pane::Answer::Maybe,
        crate::invitations::Answer::No => cera_calendar::pane::Answer::NotGoing,
    };
    let chosen = answer.and_then(pane::answer_of);
    let ready = cera_calendar::invitee::can_send_note(note, chosen.map(said), given.map(said), given_note.as_deref());
    CalendarAnswer::Note { state: NoteState { count: cera_calendar::invitee::note_count(note), ready } }
}

/// The mail the event `key` names: its invitation's message (`show-invitation`), the message it was made from
/// (`show-message`), or a new message to its people (`email-attendees`), found in the mail on this computer as GNOME's
/// window finds it.
pub(super) async fn mail(inner: &Arc<Inner>, key: &str, act: &str) -> CalendarAnswer {
    let Some(found) = inner.calendars.found(key) else { return gone() };
    let (open, item) = (&found.open, &found.item);
    // The message wherever it is kept (Archive, a folder), not only where the Inbox lists it: opened as a search's row
    // opens, in the conversation pane with the list's selection let go.
    let show_message = |row: crate::mail::MessageRow| CalendarAnswer::Show {
        app: app_name(App::Mail),
        route: Route::Found { key: super::search::found_key(&item.user_id, row.id) },
    };
    match act {
        "show-invitation" => {
            let organiser = item.occurrence.organizer.as_ref().map(|organiser| organiser.email.clone());
            match open.invitation_message(&item.calendar.id, &item.occurrence.event_id, organiser.as_deref()).await {
                Ok(Some(row)) => show_message(row),
                Ok(None) => refused(words::INVITATION_NOT_HERE, false),
                Err(problem) => refused(words::invitation_unfound(&problem), true),
            }
        }
        "show-message" => match open.message_named_in(item.occurrence.description.as_deref().unwrap_or_default()).await {
            Ok(Some(row)) => show_message(row),
            Ok(None) => refused(words::MESSAGE_NOT_HERE, false),
            Err(problem) => refused(words::message_unfound(&problem), true),
        },
        "email-attendees" => match open.attendees_to_email(&item.occurrence).await {
            Ok(to) if !to.is_empty() => CalendarAnswer::Show {
                app: app_name(App::Mail),
                route: Route::NewMessageTo { account: item.user_id.clone(), to, subject: item.occurrence.summary.trim().to_owned() },
            },
            Ok(_) => refused(words::NO_ONE_ELSE, false),
            Err(problem) => refused(words::attendees_unread(&problem), true),
        },
        _ => CalendarAnswer::Nothing,
    }
}

/// Repeat's Custom… page for the event `key`: from what is chosen so far, else the event's own rule, else weekly on
/// its day, held to what the page allows.
pub(super) async fn repeat(inner: &Arc<Inner>, key: &str, chosen: Option<RepeatChosen>) -> CalendarAnswer {
    let Some(found) = inner.calendars.found(key) else { return gone() };
    let zone = zone_shown();
    let when = &found.item.occurrence.occurrence.when;
    let start = crate::calendar::found::first_day(when, &zone);
    let week_start = inner.calendars.week_start();
    let custom = match chosen {
        Some(chosen) => crate::calendar_repeat::custom_of(&chosen, start),
        None => {
            let target = edits::target(&found.item.occurrence);
            let rule = found.open.read_target(&target).await.ok().and_then(|fields| fields.repeat);
            rule.and_then(|rule| cera_calendar::custom::Custom::from_rule(&rule, start, &zone)).unwrap_or_else(|| cera_calendar::custom::Custom::new(start))
        }
    };
    CalendarAnswer::Repeat { page: crate::calendar_repeat::page(&custom, start, week_start) }
}

/// The inspector with nothing chosen in Day on today: the event up next, headed "Up next today", else "Nothing more
/// today", as GNOME's pane shows them; any other day says what the inspector says with nothing chosen.
pub(super) async fn up_next(inner: &Arc<Inner>, date: &str) -> CalendarAnswer {
    let zone = zone_shown();
    let now = Zoned::now().with_time_zone(zone.clone());
    let Ok(day) = date.parse::<jiff::civil::Date>() else { return refused("That day does not read", false) };
    if day != now.date() {
        return CalendarAnswer::Words { words: cera_calendar::pane::CHOOSE_AN_EVENT.into() };
    }
    let items = inner.calendars.items_on(day).unwrap_or_default();
    let today: Vec<_> = items
        .iter()
        .filter(|item| {
            let occurrence = &item.occurrence;
            let declined = occurrence.invited.and_then(|invited| invited.answer) == Some(crate::invitations::Answer::No);
            matches!(occurrence.occurrence.when, Times::Timed { .. }) && !occurrence.cancelled && !declined && crate::calendar::found::first_day(&occurrence.occurrence.when, &zone) == day
        })
        .collect();
    let minutes = |at: &Zoned| cera_calendar::view::minutes_of(at.with_time_zone(zone.clone()).datetime());
    let spans: Vec<(i64, i64)> = today
        .iter()
        .filter_map(|item| match &item.occurrence.occurrence.when {
            Times::Timed { start, end } => Some((minutes(start), minutes(end))),
            Times::AllDay { .. } => None,
        })
        .collect();
    let Some(item) = cera_calendar::pane::up_next(&spans, minutes(&now)).and_then(|at| today.get(at)) else {
        return CalendarAnswer::Words { words: cera_calendar::pane::NOTHING_MORE_TODAY.into() };
    };
    let key = item.key(&zone);
    let Some(found) = inner.calendars.found(&key) else { return CalendarAnswer::Words { words: cera_calendar::pane::NOTHING_MORE_TODAY.into() } };
    let target = edits::target(&found.item.occurrence);
    let fields = found.open.read_target(&target).await.ok();
    let details = found.open.kept_calendar_details(&found.item.calendar.id).await;
    let names = CardNames::read(std::slice::from_ref(&found.open)).await;
    let clock = clock_of(inner, &zone);
    let name_of = |person: &crate::invitations::Person| {
        let name = names.name(Some(&found.item.user_id), person.name.as_deref().unwrap_or_default(), &person.email);
        if name.trim().is_empty() { person.email.clone() } else { name }
    };
    let making = Making {
        item: &found.item,
        fields: fields.as_ref(),
        details: details.as_ref(),
        calendars: &found.calendars,
        zone: &zone,
        now: &now,
        week_start: inner.calendars.week_start(),
        clock: &clock,
        names: &inner.serving.names,
        name_of: &name_of,
        held: None,
        scope: None,
        given_note: None,
        changed: None,
    };
    let mut shown = pane::pane(&making);
    shown.up_next = Some(cera_calendar::pane::UP_NEXT.into());
    CalendarAnswer::Pane { pane: shown }
}

/// The empty time chosen in the grid of `view` holding `date`, as GNOME's grid keeps it: a click's hour at its
/// quarter (or its day, in Month and the all-day row), a key's step from the time chosen now (the first: 9:00 today, or
/// of the period's first day), let go with `clear`.
pub(super) fn slot(inner: &Arc<Inner>, view: CalendarView, date: &str, chosen: Option<&ChosenTime>, at: Option<&str>, by: &str) -> CalendarAnswer {
    use cera_calendar::view::{minutes_of, start_of};
    let zone = zone_shown();
    let clock = clock_of(inner, &zone);
    let month = view == CalendarView::Month;
    let Ok(date) = date.parse::<jiff::civil::Date>() else { return refused("That day does not read", false) };
    let read = |text: &str| -> Option<i64> {
        if text.len() == 10 {
            return Some(start_of(text.parse().ok()?));
        }
        Some(minutes_of(text.get(..16)?.parse().ok()?))
    };
    let span = match by {
        "clear" => return CalendarAnswer::Slot { chosen: None },
        "click" => {
            let Some(text) = at else { return refused("That time does not read", false) };
            let Some(minute) = read(text) else { return refused("That time does not read", false) };
            // A day alone (Month, the all-day row) is the day; a time in the hours an hour from its quarter.
            if month || text.len() == 10 { (minute, minute) } else { cera_calendar::editing::hour_at(minute) }
        }
        key => {
            let Some(key) = edits::SlotKey::named(key) else { return CalendarAnswer::Nothing };
            let now = chosen.and_then(|chosen| Some((read(&chosen.start)?, read(&chosen.end)?)));
            match now {
                Some(span) => match edits::slot_stepped(key, month || chosen.is_some_and(|chosen| chosen.all_day), span) {
                    Some(span) => span,
                    None => span,
                },
                None => {
                    let period = inner.calendars.period_of(inner, view, date);
                    edits::slot_first(&period, Zoned::now().with_time_zone(zone.clone()).date(), month)
                }
            }
        }
    };
    let all_day = month || span.0 == span.1;
    let write = |at: i64| {
        let civil = cera_calendar::editing::civil(at);
        if all_day { civil.date().to_string() } else { civil.strftime("%Y-%m-%dT%H:%M").to_string() }
    };
    let words = edits::slot_words(span, all_day, &clock);
    CalendarAnswer::Slot { chosen: Some(ChosenTime { all_day, start: write(span.0), end: write(span.1), spoken: edits::chosen_said(&words) }) }
}

/// New Event With…: the new event's card with `address` (called `name`) invited, at the next whole hour, in the
/// calendar of the account `account` they were met in where it has one that takes new events (else where a new event
/// goes), as GNOME's window opens one (`crate::calendar::invitees`).
pub(super) async fn new_event_with(inner: &Arc<Inner>, name: &str, address: &str, account: Option<String>) -> CalendarAnswer {
    let people = crate::calendar::invitees([(name.to_owned(), address.to_owned())]);
    if people.is_empty() {
        return refused("There is no one to invite", false);
    }
    let seed = NewSeed {
        account,
        people: people.into_iter().map(|person| SeedPerson { name: person.name, address: person.email }).collect(),
        ..NewSeed::default()
    };
    Box::pin(super::calendar_edit::new_card(inner, "", (false, "", ""), Some(&seed))).await
}

/// New Event from Message…: the new event's card for the message `message` of `account`, read from the store
/// (`OpenAccount::event_from_message`): titled by its subject, its people invited (the sender, To and Cc, never the
/// person or a blind copy), its notes beginning with the line naming it, at the time its subject says or the next whole
/// hour, in that account's calendar. Nothing is made until the card's Add.
pub(super) async fn from_message(inner: &Arc<Inner>, account: &str, message: u64) -> CalendarAnswer {
    let open = inner.accounts.borrow().iter().find(|served| served.account.user_id == account).and_then(|served| served.open.clone());
    let Some(open) = open else { return refused("That account is not open", false) };
    let made = match open.event_from_message(message, &zone_shown()).await {
        Ok(made) => made,
        Err(problem) => return refused(format!("The message could not be read: {problem}"), false),
    };
    let time = super::calendar_edit::subject_time(inner, &open, &made.subject, account).await;
    let seed = NewSeed {
        account: Some(account.to_owned()),
        title: Some(made.title.clone()),
        people: made.people.iter().map(|person| SeedPerson { name: person.name.clone(), address: person.address.clone() }).collect(),
        notes: Some(made.line.clone()),
        start: time.as_ref().map(|(start, _)| start.clone()),
        end: time.map(|(_, end)| end),
    };
    Box::pin(super::calendar_edit::new_card(inner, "", (false, "", ""), Some(&seed))).await
}

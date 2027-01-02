//! The Calendar app's other requests about events (DESIGN.md, "Invitations", "The event's pane", "Making and changing
//! events"): the toolbar's Invitations, Reply with a Note's field, the mail an event names (Show Invitation, Show
//! Message, Email Attendees…), Repeat's Custom… page, the keyboard's empty time and New Event With…. Each reads what GNOME's window reads and asks Proton nothing more (`tests/core/guard.rs`): the invitations
//! as the sidebar's reading keeps them, the mail on this computer, and the rest nothing at all.

use std::sync::Arc;

use base64::Engine;
use cera_wire::calendar::{CalendarView, ChosenTime, Invitations, NewSeed, NoteState, RepeatChosen, SeedPerson};
use cera_wire::hello::App;
use cera_wire::messages::{CalendarAnswer, Route};
use jiff::Zoned;

use super::Inner;
use super::calendar::{Found, zone_shown};
use super::calendar_edit::clock_of;
use crate::calendar_edits as edits;
use crate::calendar_invitations as words;
use crate::calendar_pane as pane;
use crate::card_names::CardNames;
use crate::core::OpenAccount;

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
    // Every open account's calendars: what an invitation overlaps is read across them (D-0063), each from its store.
    let accounts: Vec<Arc<OpenAccount>> = inner.calendars.listed().unwrap_or_default().into_iter().map(|account| account.open).collect();
    for item in &items {
        let Some(Found { open, .. }) = inner.calendars.found(&item.key(&zone)) else { continue };
        let names = CardNames::read(std::slice::from_ref(&open)).await;
        let organiser = item.occurrence.organizer.as_ref().map(|person| {
            let name = names.name(Some(&item.user_id), person.name.as_deref().unwrap_or_default(), &person.email);
            if name.trim().is_empty() { person.email.clone() } else { name }
        });
        let copy = open.own_copy(&item.calendar, &item.occurrence.event_id).await.ok();
        let changed = copy.as_ref().and_then(|copy| copy.changed.as_ref()).and_then(|(was, now)| cera_calendar::invitee::changed_words(was, now, &zone, today, &clock, &inner.serving.names));
        // What it overlaps among the person's own events in every account, from the stores (no request).
        let overlaps = OpenAccount::clashes_across(&accounts, &item.occurrence).await.ok().and_then(|titles| words::overlaps_line(&titles));
        let mut row = words::row(item, item.key(&zone), organiser.as_deref(), (changed, overlaps), &zone, &clock, &inner.serving.names);
        // The organiser's own contact picture, from the store of this account first and then of the others (no request).
        if let Some(person) = &item.occurrence.organizer {
            let address = person.email.to_lowercase();
            for account in std::iter::once(&open).chain(accounts.iter().filter(|other| !Arc::ptr_eq(other, &open))) {
                if let Some(photo) = account.contact_photo(&address).await {
                    row.picture = photo.map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes));
                    break;
                }
            }
        }
        rows.push(row);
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

/// The busy times of the event `key`'s invitees for the Mac's popover (`CalendarRequest::Busy`): only for an event the
/// person organises with people on it, and as [`busy_of`] gives them. Asked only when the person goes to the event's
/// people; the store rings change nothing here.
pub(super) async fn busy(inner: &Arc<Inner>, key: &str, view: CalendarView, date: &str, sideways: Option<&str>) -> CalendarAnswer {
    let Some(found) = inner.calendars.found(key) else { return gone() };
    let (open, item) = (&found.open, &found.item);
    let occurrence = &item.occurrence;
    if occurrence.invited.is_some() || occurrence.cancelled {
        return CalendarAnswer::Busy { people: Vec::new(), find: None };
    }
    let own = item.calendar.email.to_lowercase();
    let emails: Vec<String> = occurrence.attendees.iter().map(|attendee| attendee.person.email.clone()).filter(|email| email.to_lowercase() != own).collect();
    let taken: Vec<String> = found.calendars.iter().map(|calendar| calendar.color.clone()).collect();
    let zone = zone_shown();
    let first = crate::calendar::found::first_day(&occurrence.occurrence.when, &zone);
    // Find a Time is for a timed event: its length is the length it keeps.
    let minutes = match &inner.calendar_edits.times_held(key, &occurrence.occurrence.when, &zone) {
        cera_calendar::recurrence::When::Timed { start, end } => Some((end.timestamp().as_second() - start.timestamp().as_second()) / 60),
        cera_calendar::recurrence::When::AllDay { .. } => None,
    };
    busy_of(inner, open, &emails, &taken, (view, date, first, sideways), minutes).await
}

/// The same for the people a new event's card names once they are settled (`CalendarRequest::BusyNew`): the event goes
/// to the default calendar of `account`, as the card's does, and the days are those of `view` holding `date`.
pub(super) async fn busy_new(inner: &Arc<Inner>, account: Option<&str>, people: &[String], view: CalendarView, date: &str, sideways: Option<&str>) -> CalendarAnswer {
    let Some((open, calendar, _)) = inner.calendars.new_event_calendar_in(account) else { return CalendarAnswer::Busy { people: Vec::new(), find: None } };
    let own = calendar.email.to_lowercase();
    let emails: Vec<String> = people.iter().filter(|email| email.to_lowercase() != own).cloned().collect();
    let taken: Vec<String> = inner.calendars.listed().unwrap_or_default().iter().filter(|each| Arc::ptr_eq(&each.open, &open)).flat_map(|each| each.calendars.iter().map(|calendar| calendar.color.clone())).collect();
    let Ok(first) = date.parse::<jiff::civil::Date>() else { return refused("That day does not read", false) };
    busy_of(inner, &open, &emails, &taken, (view, date, first, sideways), None).await
}

/// The busy times of `emails` in the days of `view` holding `date` in Day and Week, else on `first`: only on a plan with
/// busy slots (one read of the entitlements, none on a free plan), for those people and days the core does not already
/// keep (each person four requests, `OpenAccount::read_busy_times`); each person's words and colour
/// (`calendar_busy::people`), `taken` the account's calendars' colours.
async fn busy_of(
    inner: &Arc<Inner>,
    open: &OpenAccount,
    emails: &[String],
    taken: &[String],
    (view, date, first, sideways): (CalendarView, &str, jiff::civil::Date, Option<&str>),
    minutes: Option<i64>,
) -> CalendarAnswer {
    use cera_calendar::view::View;
    let none = || CalendarAnswer::Busy { people: Vec::new(), find: None };
    if emails.is_empty() {
        return none();
    }
    let Ok(anchor) = date.parse::<jiff::civil::Date>() else { return refused("That day does not read", false) };
    let zone = zone_shown();
    // The Mac's Week scrolled sideways: the seven days from its first shown (`calendar_window::shown_and_laid`).
    let (period, _, _) = crate::calendar_window::shown_and_laid(inner.calendars.period_of(inner, view, anchor), sideways.and_then(|first| first.parse().ok()), 0);
    let days: Vec<jiff::civil::Date> = if matches!(period.view, View::Day | View::Week) { (0..period.days).map(|index| period.day(index)).collect() } else { vec![first] };
    let (Some(start), Some(last)) = (days.first(), days.last()) else { return none() };
    let (Ok(from), Ok(to)) = (start.to_zoned(zone.clone()), last.tomorrow().and_then(|after| after.to_zoned(zone.clone()))) else { return none() };
    let range = crate::calendar::BusyRange { from: from.timestamp().as_second(), to: to.timestamp().as_second(), zone: zone.iana_name().unwrap_or("UTC").to_owned() };
    if !open.busy_slots_offered().await {
        return none();
    }
    let read = open.read_busy_times(emails, &range).await;
    let clock = clock_of(inner, &zone);
    // Find a Time, for a timed event: from the times just read, no request more.
    // The person's own busy events, from the store (D-0132): no request.
    let own = if minutes.is_some() { open.own_busy_slots(&range).await } else { Vec::new() };
    let find = minutes.map(|minutes| {
        let hours = inner.serving.data.as_deref().map(|data| crate::preferences::Preferences::load(&data.join(crate::preferences::FILE))).unwrap_or_default();
        crate::calendar_busy::find(emails, &read, &own, (minutes, jiff::Timestamp::now().as_second()), (&days, &zone, (hours.day_starts, hours.day_ends)), &clock)
    });
    CalendarAnswer::Busy { people: crate::calendar_busy::people(emails, &read, taken, &days, &zone, &clock), find }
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

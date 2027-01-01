//! An event's card and inspector as words (DESIGN.md, "The event's card", "The event's pane"): the event's lines in
//! the pane's order (`cera_calendar::pane::ORDER`), each as GNOME's card says it, made from the event a period lays out
//! and what the store keeps of it, for the Mac's popover and inspector (`remote::calendar_edit`). The rules and words
//! are the shared ones (`cera_calendar::pane`, `card`, `invitee`, `links`, `one_list::event_menu`); what GNOME's card
//! worked out itself (the event's own zone beside the times, the reminders in words) is here, and GNOME reads it.
//!
//! Making it asks Proton nothing: the event as the period has it, the fields the store keeps, the calendar's own
//! reminders the core keeps with the calendar.

use cera_calendar::pane::{self as words, Answer as PaneAnswer, Group, PersonRow};
use cera_calendar::recurrence::When;
use cera_calendar::view::DateNames;
use cera_wire::calendar::{EventPane, HeldBar, PaneAct, PaneGroup, PanePerson};
use jiff::Zoned;
use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;

use crate::calendar::{CalendarDetails, CalendarInfo, EventFields, Occurrences, Reminder};
use crate::calendar_edits;
use crate::calendar_window::Item;
use crate::commands::Platform;
use crate::invitations::{Answer, Person};
use crate::one_list::EventFacts;

/// Whether two zones are the same for the person, as Proton names zones.
pub fn same_zone(first: &TimeZone, second: &TimeZone) -> bool {
    let name = |zone: &TimeZone| cera_calendar::zones::proton_zone(zone.iana_name().unwrap_or("UTC")).to_owned();
    name(first) == name(second)
}

/// The pane's people are "Invitees", as Calendar.app names them (DESIGN.md, "Words"): the pane is the Mac's, drawn from
/// the wire; GNOME's card says "Attendees" in its own words, as GNOME Calendar does.
pub const INVITEES: &str = "Invitees";
pub const ADD_INVITEES: &str = "Add Invitees";
/// The Repeat row's label in the popover's time box.
pub const REPEAT: &str = "Repeat";
/// What the popover's time box, closed, says can be added where nothing of it is set yet (Calendar.app's "Add Alert,
/// Repeat, or Travel Time").
pub const ADD_TIME_DETAILS: &str = "Add Reminder, Repeat or Time Zone";

/// The Mac's time box while closed (Calendar.app's lines under the time): under the day and the times (which already
/// say a repeat and the event's own zone), its reminders in words where it has any; where the event can change
/// (`can_change`) and has nothing of the box set (no repeat, no zone of its own, no reminders), what can be added.
/// `reminders` is the Reminders line as [`reminders_said`] says it.
pub fn time_lines(reminders: &str, can_change: bool, repeats: bool, own_zone: bool) -> Vec<String> {
    let mut lines = Vec::new();
    if !reminders.is_empty() && reminders != words::NO_REMINDERS && reminders != words::FROM_CALENDAR_UNKNOWN {
        lines.push(format!("{}: {reminders}", words::REMINDERS));
    }
    if can_change && lines.is_empty() && !repeats && !own_zone {
        lines.push(ADD_TIME_DETAILS.to_owned());
    }
    lines
}

/// The event's own zone beside its times, where it differs from the person's: "09:00 to 10:00 in New York", its day
/// first where that differs. `kept` is the occurrence as Proton keeps it (its zone), `when` the times shown.
pub fn other_zone(kept: &When, when: &When, zone: &TimeZone, clock: &dyn Fn(Time) -> String, names: &DateNames) -> Option<String> {
    let When::Timed { start: kept, .. } = kept else { return None };
    let When::Timed { start, end } = when else { return None };
    let own = kept.time_zone();
    if own.iana_name().is_none() || same_zone(own, zone) {
        return None;
    }
    let start = &start.with_time_zone(own.clone());
    let name = own.iana_name().unwrap_or_default().replace('_', " ");
    let name = name.rsplit('/').next().unwrap_or(&name).to_owned();
    let day = if start.date() == start.with_time_zone(zone.clone()).date() { String::new() } else { format!("{}, ", names.short_day(start.date(), false)) };
    Some(format!("{day}{} to {} in {name}", clock(start.time()), clock(end.with_time_zone(own.clone()).time())))
}

/// The When line's two lines for `when`: the day, then the times, the length, the repeat (`repeat`, its words once
/// read, where `repeats`) and the event's own zone where it differs (`kept`, the occurrence as Proton keeps it).
#[allow(clippy::too_many_arguments)]
pub fn when_words(kept: &When, when: &When, repeats: bool, repeat: Option<&str>, zone: &TimeZone, today: Date, clock: &dyn Fn(Time) -> String, names: &DateNames) -> (String, String) {
    let (day, mut times) = cera_calendar::card::when_lines(when, zone, today, clock, names);
    if repeats {
        times = format!("{times} · {}", cera_calendar::card::repeat_tail(repeat));
    }
    if let Some(there) = other_zone(kept, when, zone, clock, names) {
        times = format!("{times}\n{there}");
    }
    (day, times)
}

/// The reminders' line and the line under it: the event's own (`own`, `Some(None)` where it keeps the calendar's,
/// `None` while not read), else the calendar's (`calendar`, what the core keeps of it), each in words.
pub fn reminders_said(own: Option<Option<&[Reminder]>>, calendar: Option<&CalendarDetails>, all_day: bool, clock: &dyn Fn(Time) -> String) -> (String, String) {
    let said = |reminders: &[Reminder]| {
        reminders
            .iter()
            .map(|reminder| {
                let words = cera_calendar::editing::reminder_words(reminder.minutes_before, all_day, clock);
                if reminder.by_email { format!("{words} by email") } else { words }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let none = words::NO_REMINDERS.to_owned();
    match (own, calendar) {
        (Some(Some([])), _) => (none, String::new()),
        (Some(Some(own)), _) => (said(own), String::new()),
        (Some(None), Some(calendar)) => {
            let theirs = if all_day { &calendar.all_day_reminders } else { &calendar.timed_reminders };
            (if theirs.is_empty() { none } else { said(theirs) }, words::FROM_CALENDAR.to_owned())
        }
        _ => (words::FROM_CALENDAR_UNKNOWN.to_owned(), String::new()),
    }
}

/// What an event's card is made from.
pub struct Making<'a> {
    pub item: &'a Item,
    /// What the store keeps of the event, once read: its rule, reminders and people as Proton keeps them.
    pub fields: Option<&'a EventFields>,
    /// The calendar's own reminders, as the core keeps them.
    pub details: Option<&'a CalendarDetails>,
    /// The account's calendars, for the calendar line's choices.
    pub calendars: &'a [CalendarInfo],
    pub zone: &'a TimeZone,
    pub now: &'a Zoned,
    pub week_start: Weekday,
    pub clock: &'a dyn Fn(Time) -> String,
    /// The days' and months' names in the person's language.
    pub names: &'a DateNames,
    /// A person's name as the event's lines say it (the card's name where their address is on one).
    pub name_of: &'a dyn Fn(&Person) -> String,
    /// What the card keeps until it leaves the event, said at its foot.
    pub held: Option<HeldBar>,
    /// Which events of a series the inspector's changes are for, as chosen.
    pub scope: Option<Occurrences>,
    /// For an invitation: the note the person gave with their answer, and what the organiser's last update changed
    /// (`cera_calendar::invitee::changed_words`), as the store keeps the person's copy.
    pub given_note: Option<&'a str>,
    pub changed: Option<String>,
}

/// A time as the wire writes it, in `zone`: `YYYY-MM-DDTHH:MM`.
pub fn wire_time(at: &Zoned, zone: &TimeZone) -> String {
    at.with_time_zone(zone.clone()).strftime("%Y-%m-%dT%H:%M").to_string()
}

/// The start and end of `when` as the wire writes them: `YYYY-MM-DD` and the last day for all day.
pub fn wire_when(when: &When, zone: &TimeZone) -> (bool, String, String) {
    match when {
        When::AllDay { first, last } => (true, first.to_string(), last.to_string()),
        When::Timed { start, end } => (false, wire_time(start, zone), wire_time(end, zone)),
    }
}

/// The times the wire wrote, read in `zone` (`wire_when`'s other way): none where they do not read, or where the end
/// is before the start.
pub fn when_of(all_day: bool, start: &str, end: &str, zone: &TimeZone) -> Option<When> {
    if all_day {
        let (first, last): (Date, Date) = (start.get(..10)?.parse().ok()?, end.get(..10)?.parse().ok()?);
        return (last >= first).then_some(When::AllDay { first, last });
    }
    let read = |text: &str| -> Option<Zoned> { text.parse::<jiff::civil::DateTime>().ok()?.to_zoned(zone.clone()).ok() };
    let (start, end) = (read(start)?, read(end)?);
    (end.timestamp() > start.timestamp()).then_some(When::Timed { start, end })
}

fn group(group: Group) -> &'static str {
    match group {
        Group::Title => "title",
        Group::Answer => "answer",
        Group::When => "when",
        Group::Zone => "zone",
        Group::Repeat => "repeat",
        Group::Meeting => "meeting",
        Group::Place => "place",
        Group::Calendar => "calendar",
        Group::People => "people",
        Group::Reminders => "reminders",
        Group::Notes => "notes",
    }
}

fn line(of: Group, text: impl Into<String>) -> PaneGroup {
    PaneGroup { group: group(of).to_owned(), text: text.into(), ..PaneGroup::default() }
}

/// The three answers, in the order every place shows them, with their acts and words.
pub const ANSWERS: [(Answer, &str, &str); 3] = [(Answer::Yes, "accept", "Accept"), (Answer::Maybe, "maybe", "Maybe"), (Answer::No, "decline", "Decline")];

/// The answer an act names (`accept`, `maybe`, `decline`).
pub fn answer_of(act: &str) -> Option<Answer> {
    ANSWERS.iter().find(|(_, name, _)| *name == act).map(|(answer, ..)| *answer)
}

/// The facts an event's actions are decided over (`one_list::event_actions`, `event_menu`).
pub fn facts_of(item: &Item) -> EventFacts {
    let occurrence = &item.occurrence;
    EventFacts {
        link: occurrence.link.is_some(),
        invited: occurrence.invited.map(|invited| invited.answer),
        cancelled: occurrence.cancelled,
        can_change: calendar_edits::editable(&item.calendar, occurrence).is_ok(),
        can_remove: calendar_edits::removable(&item.calendar, occurrence).is_ok(),
        attendees: occurrence.organizer.is_some() || !occurrence.attendees.is_empty(),
        from_message: occurrence.description.as_deref().is_some_and(|notes| crate::calendar::named_message(notes).is_some()),
    }
}

/// The entries of an event's menu the Mac's card does.
pub const MAC_DOES: &[&str] =
    &["open-event", "join", "edit", "duplicate", "copy", "accept", "maybe", "decline", "show-invitation", "show-message", "email-attendees", "delete", "remove"];

/// The line a change made offline leaves on the card, in the core's words: waiting to be sent, on its way, or refused by
/// Proton (with `why`, Proton's own words) and Dismiss.
pub const WAITING_LINE: &str = "Waiting to be sent: Cera sends the change once it is online";
pub const SENDING_LINE: &str = "Not yet at Proton: shown as it will be once Proton has it";
pub const DISMISS: &str = "Dismiss";
pub const DISMISS_SPOKEN: &str = "Dismiss the refusal";

pub fn refused_line(why: &str) -> String {
    format!("Proton refused the change made offline, so the event is as Proton keeps it: {why}")
}

/// What a change made offline has come to for `item`: the card's mark line, none for an event with nothing pending.
pub fn mark_of(item: &Item) -> Option<cera_wire::calendar::PaneMark> {
    let occurrence = &item.occurrence;
    let mark = |kind: &str, words: String, dismiss: bool| cera_wire::calendar::PaneMark {
        kind: kind.to_owned(),
        words,
        dismiss: if dismiss { DISMISS.to_owned() } else { String::new() },
        dismiss_spoken: if dismiss { DISMISS_SPOKEN.to_owned() } else { String::new() },
    };
    if let Some(why) = &occurrence.refused {
        Some(mark("refused", refused_line(why), true))
    } else if occurrence.waiting {
        Some(mark("waiting", WAITING_LINE.to_owned(), false))
    } else if occurrence.sending {
        Some(mark("sending", SENDING_LINE.to_owned(), false))
    } else {
        None
    }
}

/// The reminders' kinds as an event's rows say them (GNOME's pane).
pub const REMINDER_KINDS: [&str; 2] = ["Notification", "By email"];
/// What a reminder's and a person's remove buttons say.
pub const REMOVE_REMINDER: &str = "Remove Reminder";
pub const REMOVE_PERSON: &str = "Remove";

/// The event's card and inspector.
pub fn pane(making: &Making<'_>) -> EventPane {
    let Making { item, fields, details, calendars, zone, now, week_start, clock, name_of, .. } = making;
    let occurrence = &item.occurrence;
    let today = now.with_time_zone((*zone).clone()).date();
    let can_change = calendar_edits::editable(&item.calendar, occurrence).is_ok();
    let owns = calendar_edits::owns_copy(&item.calendar, occurrence);
    let repeats = occurrence.recurring || occurrence.changed_occurrence;
    let title = if occurrence.summary.trim().is_empty() { crate::calendar::UNNAMED.to_owned() } else { occurrence.summary.clone() };
    let when = &occurrence.occurrence.when;
    let mut groups = Vec::new();
    for each in words::ORDER {
        match each {
            Group::Title => groups.push(PaneGroup {
                edit: if can_change { "text".into() } else { String::new() },
                value: occurrence.summary.clone(),
                card: true,
                ..line(each, title.clone())
            }),
            Group::Answer => {
                let Some(invited) = occurrence.invited else { continue };
                let organiser = occurrence.organizer.as_ref().map(name_of);
                if occurrence.cancelled {
                    groups.push(PaneGroup { card: true, ..line(each, cera_calendar::invitee::cancelled_by(organiser.as_deref())) });
                    continue;
                }
                let choices = ANSWERS.iter().map(|(answer, act, words)| PaneAct { act: (*act).into(), title: (*words).into(), on: invited.answer == Some(*answer), ..PaneAct::default() }).collect();
                groups.push(PaneGroup {
                    edit: "answer".into(),
                    choices,
                    card: true,
                    under: making.changed.as_deref().map(crate::calendar_invitations::changed_line),
                    note: Some(crate::calendar_invitations::note_field(making.given_note)),
                    ..line(each, cera_calendar::invitee::invited_by(organiser.as_deref()))
                });
            }
            Group::When => {
                let rule_words = fields.and_then(|fields| fields.repeat.as_deref()).and_then(|rule| {
                    let start = crate::calendar::found::first_day(when, zone);
                    cera_calendar::custom::Custom::from_rule(rule, start, zone).map(|custom| custom.words_in(start, *week_start))
                });
                let (day, times) = when_words(when, when, repeats, rule_words.as_deref(), zone, today, clock, making.names);
                let (all_day, start, end) = wire_when(when, zone);
                groups.push(PaneGroup {
                    edit: if can_change { "when".into() } else { String::new() },
                    under: Some(times),
                    all_day,
                    start,
                    end,
                    card: true,
                    ..line(each, day)
                });
            }
            Group::Zone => {
                let When::Timed { start, end } = when else { continue };
                let name = |at: &Zoned| at.time_zone().iana_name().unwrap_or("UTC").replace('_', " ");
                let (first, last) = (name(start), name(end));
                // Its zones as the zone picker names them, for the picker's current row.
                let proton = |at: &Zoned| cera_calendar::zones::proton_zone(at.time_zone().iana_name().unwrap_or("UTC")).to_owned();
                let mut group = PaneGroup { edit: if can_change { "zone".into() } else { String::new() }, start: proton(start), end: proton(end), ..line(each, first.clone()) };
                if first == last {
                    group.heading = words::TIME_ZONE.into();
                    // One zone for both ends: the line under it asks for an end's own, as GNOME's page does.
                    if can_change {
                        group.under = Some(words::SET_END_TIME_ZONE.into());
                    }
                } else {
                    group.heading = words::START_TIME_ZONE.into();
                    group.under = Some(format!("{}: {last}", words::END_TIME_ZONE));
                }
                groups.push(group);
            }
            Group::Repeat => {
                // Changed where the event is the person's to change and its rule is read; one event of a series
                // changed alone has no rule of its own to change.
                let chooses = can_change && !occurrence.changed_occurrence && fields.is_some();
                if !repeats && !chooses {
                    continue;
                }
                let start = crate::calendar::found::first_day(when, zone);
                let rule = fields.and_then(|fields| fields.repeat.as_deref());
                let rule_words = rule.and_then(|rule| cera_calendar::custom::Custom::from_rule(rule, start, zone).map(|custom| custom.words_in(start, *week_start)));
                let text = words::repeat_line(rule_words.as_deref(), occurrence.changed_occurrence);
                if chooses {
                    groups.push(PaneGroup {
                        heading: REPEAT.into(),
                        edit: "repeat".into(),
                        choices: crate::calendar_repeat::choices(start, *week_start, rule, zone),
                        spoken: crate::calendar_repeat::repeat_said(&text),
                        ..line(each, text)
                    });
                } else {
                    groups.push(PaneGroup { heading: REPEAT.into(), ..line(each, text) });
                }
            }
            Group::Meeting => {
                let Some(link) = occurrence.link.clone().filter(|_| !occurrence.cancelled) else { continue };
                let times = match when {
                    When::Timed { start, end } => Some((start, end)),
                    When::AllDay { .. } => None,
                };
                let meeting = cera_calendar::links::meeting_line(&link, times, now);
                groups.push(PaneGroup { under: meeting.when.clone(), join: meeting.join.clone(), mark: meeting.mark.to_owned(), prominent: meeting.prominent, link: Some(link), card: true, ..line(each, meeting.service) });
            }
            Group::Place => {
                let place = occurrence.location.as_deref().unwrap_or_default();
                let shown = cera_calendar::links::place_shown(place, occurrence.link.as_deref()).unwrap_or_default();
                if shown.is_empty() && !can_change {
                    continue;
                }
                let shown = if shown.is_empty() { words::ADD_PLACE } else { shown };
                groups.push(PaneGroup { edit: if can_change { "text".into() } else { String::new() }, value: place.to_owned(), card: true, ..line(each, shown) });
            }
            Group::Calendar => {
                let name = match &item.whose {
                    Some(whose) => format!("{} · {whose}", item.calendar.name),
                    None => item.calendar.name.clone(),
                };
                let choices: Vec<PaneAct> = if can_change || owns {
                    calendars
                        .iter()
                        .filter(|calendar| calendar.writable)
                        .map(|calendar| PaneAct {
                            act: format!("{}/{}", item.user_id, calendar.id),
                            title: calendar.name.clone(),
                            on: calendar.id == item.calendar.id,
                            colour: Some(calendar.color.clone()),
                            ..PaneAct::default()
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                let moves = choices.len() > 1;
                groups.push(PaneGroup {
                    edit: if moves { "calendar".into() } else { String::new() },
                    value: format!("{}/{}", item.user_id, item.calendar.id),
                    under: (owns && moves).then(|| cera_calendar::invitee::YOURS_TO_MOVE.to_owned()),
                    choices: if moves { choices } else { Vec::new() },
                    spoken: format!("Calendar: {name}"),
                    card: true,
                    ..line(each, name)
                });
            }
            Group::People => {
                let organising = occurrence.invited.is_none();
                let adds = can_change && organising && !occurrence.cancelled;
                let rows = people(making, adds);
                if rows.is_empty() && !adds {
                    continue;
                }
                let names: Vec<String> = occurrence.attendees.iter().map(|attendee| name_of(&attendee.person)).collect();
                let count = |answer| occurrence.attendees.iter().filter(|attendee| attendee.answer == answer).count();
                let answers = if occurrence.cancelled {
                    String::new()
                } else {
                    cera_calendar::card::answers_counted(count(Some(Answer::Yes)), count(Some(Answer::Maybe)), count(Some(Answer::No)), count(None))
                };
                let by = occurrence.organizer.as_ref().filter(|_| !organising).map(|organiser| format!("Organised by {}", name_of(organiser)));
                let primary = if names.is_empty() { by.clone().unwrap_or_default() } else { crate::calendar::invitees_summary(&names) };
                let secondary = [by.filter(|_| !names.is_empty()), Some(answers).filter(|answers| !answers.is_empty())].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                groups.push(PaneGroup {
                    heading: INVITEES.into(),
                    under: (!secondary.is_empty()).then_some(secondary),
                    people: rows,
                    card: true,
                    edit: if adds { "people".into() } else { String::new() },
                    add: if adds { ADD_INVITEES.into() } else { String::new() },
                    remove: if adds { REMOVE_PERSON.into() } else { String::new() },
                    page: Some(cera_wire::calendar::PersonPageWords {
                        in_event: words::IN_THIS_EVENT.into(),
                        remove: words::REMOVE_FROM_EVENT.into(),
                        optional: words::OPTIONAL.into(),
                    }),
                    ..line(each, primary)
                });
            }
            Group::Reminders => {
                let own = fields.map(|fields| fields.reminders.as_deref());
                let all_day = matches!(when, When::AllDay { .. });
                let (said, under) = reminders_said(own, *details, all_day, clock);
                let under = if owns { cera_calendar::invitee::with_yours_to_set(&under) } else { under };
                let mut group = PaneGroup { heading: words::REMINDERS.into(), under: (!under.is_empty()).then_some(under), card: fields.is_some(), ..line(each, said) };
                // The event's own reminders changed in place, once read: each row's time and kind, Add Reminder,
                // and Use the Calendar's where it has its own; an invitation's too, which are the person's alone.
                if let Some(fields) = fields.filter(|_| can_change || owns) {
                    let shown: Vec<Reminder> = match (&fields.reminders, details) {
                        (Some(own), _) => own.clone(),
                        (None, Some(calendar)) => if all_day { calendar.all_day_reminders.clone() } else { calendar.timed_reminders.clone() },
                        (None, None) => Vec::new(),
                    };
                    group.edit = "reminders".into();
                    group.reminders = crate::calendar_sheets::reminder_rows(&shown, all_day, clock);
                    group.kinds = REMINDER_KINDS.iter().enumerate().map(|(at, words)| cera_wire::calendar::SheetChoice { value: at.to_string(), words: (*words).to_owned() }).collect();
                    group.add = words::ADD_REMINDER.into();
                    group.remove = REMOVE_REMINDER.into();
                    group.reset = if fields.reminders.is_some() { words::USE_CALENDARS.into() } else { String::new() };
                }
                groups.push(group);
            }
            Group::Notes => {
                let notes = fields.map_or_else(|| occurrence.description.clone().unwrap_or_default(), |fields| fields.description.clone());
                if notes.trim().is_empty() && !can_change {
                    continue;
                }
                let shown = if notes.trim().is_empty() { words::ADD_NOTES.to_owned() } else { notes.clone() };
                groups.push(PaneGroup { edit: if can_change { "notes".into() } else { String::new() }, value: notes, card: true, ..line(each, shown) });
            }
        }
    }
    let delete = words::delete_button_of(can_change, calendar_edits::removable(&item.calendar, occurrence).is_ok(), occurrence.cancelled, repeats, !occurrence.attendees.is_empty()).map(|button| {
        let act = match button.act {
            words::Deleting::Delete => "delete",
            words::Deleting::DeleteAsking => "delete-asking",
            words::Deleting::Remove => "remove",
            words::Deleting::RemoveCancelled => "remove-cancelled",
        };
        PaneAct { act: act.into(), title: button.words.into(), key: crate::one_list::key_in(crate::one_list::Here::Calendar, button.command, Platform::Mac), served: true, ..PaneAct::default() }
    });
    let menu = crate::one_list::event_menu(facts_of(item), calendar_edits::asks_scope(occurrence) && can_change)
        .into_iter()
        .map(|group| {
            group
                .into_iter()
                .map(|(id, title)| {
                    let act = id.trim_start_matches("act:").to_owned();
                    PaneAct { key: crate::one_list::event_menu_key(&id, Platform::Mac), served: MAC_DOES.contains(&act.as_str()), act, title: crate::one_list::mac_title(&title), ..PaneAct::default() }
                })
                .collect()
        })
        .collect();
    let scope = if can_change && calendar_edits::asks_scope(occurrence) {
        let chosen = making.scope.unwrap_or(Occurrences::This);
        calendar_edits::SCOPES
            .iter()
            .map(|(act, title)| PaneAct { act: (*act).into(), title: (*title).into(), on: (*act == "all") == (chosen == Occurrences::All), ..PaneAct::default() })
            .collect()
    } else {
        Vec::new()
    };
    let reminders = groups.iter().find(|group| group.group == "reminders").map(|group| group.text.as_str()).unwrap_or_default();
    let own_zone = other_zone(when, when, zone, clock, making.names).is_some();
    let time_lines = time_lines(reminders, can_change, repeats, own_zone);
    EventPane {
        key: item.key(zone),
        spoken: title.clone(),
        title,
        colour: (!item.calendar.color.is_empty()).then(|| item.calendar.color.clone()),
        can_change,
        why_not: calendar_edits::editable(&item.calendar, occurrence).err().filter(|_| !owns).map(str::to_owned),
        groups,
        delete,
        menu,
        scope_said: if scope.is_empty() { String::new() } else { calendar_edits::SCOPES_SAID.to_owned() },
        scope,
        held: making.held.clone(),
        time_lines,
        mark: mark_of(item),
        booked: None,
    }
}

/// The event's people as rows, the organiser first: by name, "(you)" for the person, their answer in words.
fn people(making: &Making<'_>, removable: bool) -> Vec<PanePerson> {
    let occurrence = &making.item.occurrence;
    let own = making.item.calendar.email.as_str();
    let optional = |email: &str| making.fields.is_some_and(|fields| fields.attendees.iter().any(|invitee| invitee.optional && invitee.email.eq_ignore_ascii_case(email)));
    let mut rows: Vec<PersonRow> = Vec::new();
    if let Some(organiser) = &occurrence.organizer
        && (occurrence.invited.is_some() || !occurrence.attendees.is_empty())
    {
        rows.push(PersonRow { name: (making.name_of)(organiser), email: organiser.email.clone(), answer: None, optional: false, organiser: true, you: organiser.email.eq_ignore_ascii_case(own) });
    }
    for attendee in &occurrence.attendees {
        let answer = attendee.answer.map(|answer| match answer {
            Answer::Yes => PaneAnswer::Going,
            Answer::Maybe => PaneAnswer::Maybe,
            Answer::No => PaneAnswer::NotGoing,
        });
        let email = &attendee.person.email;
        rows.push(PersonRow { name: (making.name_of)(&attendee.person), email: email.clone(), answer, optional: optional(email), organiser: false, you: email.eq_ignore_ascii_case(own) });
    }
    words::people_order(&mut rows);
    rows.iter()
        .map(|row| {
            let (name, second) = row.words();
            let mark = match (row.organiser, row.answer) {
                (true, _) => "organiser",
                (false, Some(PaneAnswer::Going)) => "going",
                (false, Some(PaneAnswer::Maybe)) => "maybe",
                (false, Some(PaneAnswer::NotGoing)) => "not-going",
                (false, None) => "waiting",
            };
            PanePerson { name, second, mark: mark.to_owned(), email: row.email.clone(), removable: removable && !row.organiser, answer: row.answer_words().to_owned(), optional: row.optional }
        })
        .collect()
}

/// The held line for the changes `changed` (each named as `held_words` names them) of the event `item`, `people_after`
/// its people's addresses as the changes leave them where they change them; `inspector` where it is the inspector's.
pub fn held_bar(item: &Item, changed: &[&str], people_after: Option<&[String]>, inspector: bool, name_of: &dyn Fn(&Person) -> String) -> HeldBar {
    let occurrence = &item.occurrence;
    let before: Vec<String> = occurrence.attendees.iter().map(|attendee| attendee.person.email.clone()).collect();
    let told: Vec<String> = words::held_told(changed, &before, people_after)
        .iter()
        .map(|email| match occurrence.attendees.iter().find(|attendee| attendee.person.email.eq_ignore_ascii_case(email)) {
            Some(attendee) => name_of(&attendee.person),
            None => name_of(&Person { name: None, email: email.clone() }),
        })
        .collect();
    HeldBar {
        words: words::held_words(changed, !told.is_empty()),
        under: words::held_under(&told, false, inspector),
        send: words::held_button(!told.is_empty()).to_owned(),
        discard: words::DISCARD.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use cera_calendar::recurrence::{Moment, Occurrence};
    use jiff::civil::date;

    use crate::calendar::{Attendee, CalendarKind, EventOccurrence, Invited};

    fn clock(time: Time) -> String {
        time.strftime("%H:%M").to_string()
    }

    fn calendar(id: &str, writable: bool) -> CalendarInfo {
        CalendarInfo {
            id: id.into(),
            name: id.into(),
            color: "#273EB2".into(),
            kind: CalendarKind::Mine,
            email: "me@example.com".into(),
            owner: "me@example.com".into(),
            shown_at_proton: true,
            member_id: "m".into(),
            description: String::new(),
            writable,
            disabled: false,
        }
    }

    fn item(invited: bool) -> Item {
        let zone = TimeZone::UTC;
        let start = date(2027, 2, 5).at(14, 0, 0, 0).to_zoned(zone.clone()).expect("start");
        let end = date(2027, 2, 5).at(15, 0, 0, 0).to_zoned(zone).expect("end");
        let person = |name: &str, email: &str| Person { name: Some(name.into()), email: email.into() };
        Item {
            user_id: "u".into(),
            calendar: calendar("work", true),
            whose: None,
            occurrence: EventOccurrence {
                calendar_id: "work".into(),
                uid: None,
                event_id: "e".into(),
                summary: "Design review".into(),
                location: Some("Room 4".into()),
                description: Some("Bring the drafts".into()),
                recurring: false,
                changed_occurrence: false,
                cancelled: false,
                occurrence: Occurrence { moment: Moment::At(start.timestamp()), when: When::Timed { start, end } },
                organizer: invited.then(|| person("Jane Doe", "jane@example.com")),
                attendees: if invited { vec![Attendee { person: person("Me", "me@example.com"), answer: None }] } else { Vec::new() },
                invited: invited.then_some(Invited { answer: None }),
                link: Some("https://meet.proton.me/join/id-abc#pwd-x".into()),
                conference: true,
                waiting: false,
                sending: false,
                created: 0,
                refused: None,
                booked: None,
            },
        }
    }

    fn made(item: &Item) -> EventPane {
        let zone = TimeZone::UTC;
        let now = date(2027, 2, 5).at(13, 55, 0, 0).to_zoned(zone.clone()).expect("now");
        let calendars = [calendar("work", true), calendar("home", true), calendar("holidays", false)];
        let name_of = |person: &Person| person.name.clone().unwrap_or_else(|| person.email.clone());
        pane(&Making { item, fields: None, details: None, calendars: &calendars, zone: &zone, now: &now, week_start: Weekday::Monday, clock: &clock, names: &DateNames::default(), name_of: &name_of, held: None, scope: None, given_note: None, changed: None })
    }

    /// The card says the event in the pane's order, its own fields editable, Join prominent from ten minutes before.
    #[test]
    fn the_card_says_the_event_in_the_panes_order() {
        let pane = made(&item(false));
        let order: Vec<&str> = pane.groups.iter().map(|group| group.group.as_str()).collect();
        assert_eq!(order, ["title", "when", "zone", "meeting", "place", "calendar", "people", "reminders", "notes"], "Add People for the person's own event with no one");
        let when = &pane.groups[1];
        assert_eq!((when.edit.as_str(), when.start.as_str(), when.end.as_str()), ("when", "2027-02-05T14:00", "2027-02-05T15:00"));
        assert_eq!(when.under.as_deref(), Some("14:00 to 15:00 · 1 hour"));
        let meeting = pane.groups.iter().find(|group| group.group == "meeting").expect("a meeting");
        assert!(meeting.prominent && meeting.join.starts_with("Join "), "{meeting:?}");
        let calendar = pane.groups.iter().find(|group| group.group == "calendar").expect("the calendar");
        assert_eq!(calendar.choices.len(), 2, "the calendars it may move to: the writable ones");
        assert_eq!(pane.delete.as_ref().map(|button| button.act.as_str()), Some("delete"));
        assert!(pane.can_change && pane.why_not.is_none());
    }

    /// The inspector changes the time zone, Repeat, the people and the reminders of the person's own event once its
    /// fields are read; an invitation's answers carry Reply with a Note.
    #[test]
    fn the_inspector_changes_zone_repeat_people_and_reminders() {
        let event = item(false);
        let zone = TimeZone::UTC;
        let now = date(2027, 2, 5).at(13, 55, 0, 0).to_zoned(zone.clone()).expect("now");
        let fields = EventFields {
            title: "Design review".into(),
            location: String::new(),
            description: String::new(),
            when: event.occurrence.occurrence.when.clone().into(),
            repeat: None,
            reminders: Some(vec![Reminder { minutes_before: 10, by_email: false }]),
            attendees: Vec::new(),
            conference: None,
        };
        let name_of = |person: &Person| person.email.clone();
        let calendars = [calendar("work", true)];
        let made = pane(&Making { item: &event, fields: Some(&fields), details: None, calendars: &calendars, zone: &zone, now: &now, week_start: Weekday::Monday, clock: &clock, names: &DateNames::default(), name_of: &name_of, held: None, scope: None, given_note: None, changed: None });
        let group = |name: &str| made.groups.iter().find(|group| group.group == name).unwrap_or_else(|| panic!("no {name}"));
        assert_eq!(group("zone").edit, "zone");
        assert_eq!(group("zone").under.as_deref(), Some(words::SET_END_TIME_ZONE), "both ends in one zone: the line to give the end its own");
        let repeat = group("repeat");
        assert_eq!(repeat.edit, "repeat");
        assert_eq!(repeat.choices.first().map(|choice| (choice.act.as_str(), choice.on)), Some(("none", true)));
        assert_eq!(repeat.choices.last().map(|choice| choice.act.as_str()), Some("custom"));
        let people = group("people");
        assert_eq!((people.edit.as_str(), people.add.as_str(), people.heading.as_str()), ("people", ADD_INVITEES, INVITEES));
        let reminders = group("reminders");
        assert_eq!((reminders.edit.as_str(), reminders.reminders.len(), reminders.reset.as_str()), ("reminders", 1, words::USE_CALENDARS));
        let invitation = made_with_note(&item(true));
        let answer = invitation.groups.iter().find(|group| group.group == "answer").expect("the answers");
        assert_eq!(answer.note.as_ref().map(|note| note.given.as_str()), Some("Late by ten"));
    }

    /// The time box, closed, says the reminders it has, else what can be added, and nothing where the event cannot
    /// change or already says a repeat or its own zone in its times.
    #[test]
    fn the_closed_time_box_says_reminders_else_what_can_be_added() {
        assert_eq!(time_lines("10 minutes before", true, false, false), ["Reminders: 10 minutes before"]);
        assert_eq!(time_lines(words::NO_REMINDERS, true, false, false), [ADD_TIME_DETAILS]);
        assert_eq!(time_lines(words::FROM_CALENDAR_UNKNOWN, true, false, false), [ADD_TIME_DETAILS]);
        assert!(time_lines(words::NO_REMINDERS, false, false, false).is_empty(), "an invitation adds nothing");
        assert!(time_lines(words::NO_REMINDERS, true, true, false).is_empty(), "a repeat is in the times already");
        assert!(time_lines(words::NO_REMINDERS, true, false, true).is_empty(), "so is its own zone");
    }

    fn made_with_note(item: &Item) -> EventPane {
        let zone = TimeZone::UTC;
        let now = date(2027, 2, 5).at(13, 55, 0, 0).to_zoned(zone.clone()).expect("now");
        let name_of = |person: &Person| person.email.clone();
        pane(&Making { item, fields: None, details: None, calendars: &[], zone: &zone, now: &now, week_start: Weekday::Monday, clock: &clock, names: &DateNames::default(), name_of: &name_of, held: None, scope: None, given_note: Some("Late by ten"), changed: None })
    }

    /// An invitation answers first, reads only, and is removed rather than deleted.
    #[test]
    fn an_invitation_answers_first_and_reads_only() {
        let pane = made(&item(true));
        assert_eq!(pane.groups[1].group, "answer");
        assert_eq!(pane.groups[1].text, "Jane Doe invited you");
        assert_eq!(pane.groups[1].choices.iter().map(|choice| choice.title.as_str()).collect::<Vec<_>>(), ["Accept", "Maybe", "Decline"]);
        assert!(!pane.can_change && pane.why_not.is_none(), "the person's own copy says nothing against it");
        assert_eq!(pane.delete.as_ref().map(|button| button.title.as_str()), Some("Remove from Calendar"));
        let people = pane.groups.iter().find(|group| group.group == "people").expect("people");
        assert_eq!(people.people[0].second, "Organiser");
        assert_eq!(people.people[1].name, "Me (you)");
    }

    /// The wire's times read back as they were written, in the person's zone.
    #[test]
    fn times_cross_the_wire_and_back() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let when = when_of(false, "2027-02-05T14:00", "2027-02-05T15:30", &zone).expect("read");
        assert_eq!(wire_when(&when, &zone), (false, "2027-02-05T14:00".into(), "2027-02-05T15:30".into()));
        assert!(when_of(false, "2027-02-05T14:00", "2027-02-05T13:00", &zone).is_none(), "an end before the start");
        let day = when_of(true, "2027-02-05", "2027-02-06", &zone).expect("all day");
        assert_eq!(wire_when(&day, &zone), (true, "2027-02-05".into(), "2027-02-06".into()));
    }
}

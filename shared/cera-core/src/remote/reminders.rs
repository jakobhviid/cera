//! The Mac's Calendar app and this computer's reminders (DESIGN.md, "Reminders", D-0082; `crate::reminders`): the
//! requests that name a reminder (its popover, the ring, a field, Delete, Show in Reminders, a drag of its row, a new
//! one) and the window's one Undo, which takes back whichever of the events' and the reminders' changes came last.
//! Everything is the core's [`Reminders`] over EventKit (the bridge's `SystemReminders`); nothing is asked of Proton.

use std::sync::Arc;

use cera_calendar::reminders::{Drop, Due, Priority, Repeat};
use cera_wire::messages::{CalendarAnswer, CalendarRequest, ReminderAct, ReminderEdit};
use jiff::civil::{Date, DateTime, Time};
use jiff::Zoned;

use super::Inner;
use super::calendar::zone_shown;
use super::calendar_edit::clock_of;
use crate::calendar_window::reminder_id;
use crate::reminders::{Edit, New, Pane, Reminders};

/// The core process's reminders, where the platform keeps any.
pub(super) fn of(inner: &Inner) -> Option<Arc<Reminders>> {
    inner.serving.system.as_ref().and_then(|system| system.reminders.clone())
}

fn refused(words: impl Into<String>) -> CalendarAnswer {
    CalendarAnswer::Refused { words: words.into(), retry: false }
}

/// The popover for the wire.
pub(super) fn wire_pane(pane: Pane, key: &str) -> cera_wire::calendar::ReminderPane {
    let choices = |choices: Vec<crate::reminders::Choice>| {
        choices.into_iter().map(|choice| cera_wire::calendar::ReminderChoice { key: choice.key, words: choice.words, colour: choice.colour }).collect()
    };
    cera_wire::calendar::ReminderPane {
        key: key.to_owned(),
        title: pane.title,
        placeholder: pane.placeholder.to_owned(),
        date: pane.date,
        time: pane.time,
        time_words: pane.time_words,
        list: pane.list,
        lists: choices(pane.lists),
        notes: pane.notes,
        url: pane.url,
        priority: pane.priority,
        priorities: choices(pane.priorities),
        flagged: pane.flagged,
        flaggable: pane.flaggable,
        repeat: pane.repeat,
        repeats: choices(pane.repeats),
        done: pane.done,
        show_in: pane.show_in,
        read_only: pane.read_only,
        labels: pane.labels,
        spoken: pane.spoken,
    }
}

/// A popover field's change in the core's terms; none where it does not read.
pub(super) fn edit_of(edit: ReminderEdit) -> Option<Edit> {
    Some(match edit {
        ReminderEdit::Title { text } => Edit::Title(text),
        ReminderEdit::Date { date } => Edit::Date(date.parse::<Date>().ok()?),
        // An empty time is At a Time turned on: the rules' time.
        ReminderEdit::Time { time } => Edit::Time(match time {
            Some(time) if time.is_empty() => Some(cera_calendar::reminders::AT_A_TIME),
            Some(time) => Some(time.parse::<Time>().ok()?),
            None => None,
        }),
        ReminderEdit::List { list } => Edit::List(list),
        ReminderEdit::Notes { text } => Edit::Notes(text),
        ReminderEdit::Url { text } => Edit::Url(text),
        ReminderEdit::Priority { priority } => Edit::Priority(Priority::from_key(&priority)?),
        ReminderEdit::Flagged { on } => Edit::Flagged(on),
        ReminderEdit::Repeat { repeat } => Edit::Repeat(Repeat::from_key(&repeat)?),
    })
}

/// Where a new reminder is due from the wire's `at`: a day, a time, or the next hour.
pub(super) fn due_of(at: Option<&str>, now: &Zoned) -> Option<Due> {
    let chosen = match at {
        None => None,
        Some(at) if at.len() == 10 => Some(Due::Day(at.parse::<Date>().ok()?)),
        Some(at) => Some(Due::Timed(at.parse::<DateTime>().ok()?.to_zoned(now.time_zone().clone()).ok()?)),
    };
    Some(cera_calendar::reminders::new_due(chosen, now))
}

/// A drag of a reminder's row as the wire says it (`CalendarRequest::Drag`): onto the all-day row (`to` `all-day`,
/// its day moved `days`), into the hours at a time (`to` a time), or along them.
pub(super) fn drop_of(due: Option<&Due>, days: i32, minutes: i32, to: Option<&str>, zone: &jiff::tz::TimeZone) -> Option<Drop> {
    match to {
        Some("all-day") => {
            let day = due?.date(zone).checked_add(jiff::ToSpan::days(i64::from(days))).ok()?;
            Some(Drop::Day(day))
        }
        Some(at) => Some(Drop::At(at.parse::<DateTime>().ok()?.to_zoned(zone.clone()).ok()?)),
        None => Some(Drop::By { days: i64::from(days), minutes: i64::from(minutes) }),
    }
}

/// The requests that are the reminders', answered here; any other is the events' (none).
pub(super) async fn run(inner: &Arc<Inner>, request: &CalendarRequest) -> Option<CalendarAnswer> {
    match request {
        CalendarRequest::Reminder { key, act } => Some(act_on(inner, key, act.clone()).await),
        CalendarRequest::NewReminder { title, at, list } => Some(new_reminder(inner, title, at.as_deref(), list.clone()).await),
        CalendarRequest::Drag { key, days, minutes, to, .. } if reminder_id(key).is_some() => Some(dragged(inner, key, *days, *minutes, to.as_deref()).await),
        CalendarRequest::Undo => {
            let reminders = of(inner)?;
            let theirs = reminders.last_change()?;
            let events = inner.calendar_edits.last_change();
            if events.is_some_and(|events| events > theirs) {
                return None;
            }
            match reminders.undo().await? {
                Ok(said) => Some(CalendarAnswer::Done { said: said.words, undo: said.undo || inner.calendar_edits.undoable(), key: None, seconds: 0 }),
                Err(words) => Some(refused(words)),
            }
        }
        _ => None,
    }
}

fn done(inner: &Inner, said: crate::reminders::Said) -> CalendarAnswer {
    if said.words.is_empty() {
        return CalendarAnswer::Nothing;
    }
    CalendarAnswer::Done { said: said.words, undo: said.undo || inner.calendar_edits.undoable(), key: None, seconds: 0 }
}

async fn act_on(inner: &Arc<Inner>, key: &str, act: ReminderAct) -> CalendarAnswer {
    let Some(reminders) = of(inner) else { return refused(crate::reminders::GONE) };
    let Some(id) = reminder_id(key) else { return refused(crate::reminders::GONE) };
    let zone = zone_shown();
    let clock = clock_of(inner, &zone);
    let now = Zoned::now().with_time_zone(zone.clone());
    let pane = |said: Option<crate::reminders::Said>| match reminders.pane(id, &now, &clock) {
        Some(pane) => CalendarAnswer::Reminder {
            pane: wire_pane(pane, key),
            undo: said.as_ref().is_some_and(|said| said.undo) || inner.calendar_edits.undoable(),
            said: said.map(|said| said.words).filter(|words| !words.is_empty()),
        },
        None => refused(crate::reminders::GONE),
    };
    match act {
        ReminderAct::Pane => pane(None),
        ReminderAct::Ring => match reminders.ring(id, &zone, &clock).await {
            Ok(said) => done(inner, said),
            Err(words) => refused(words),
        },
        ReminderAct::Edit { edit } => {
            let Some(edit) = edit_of(edit) else { return refused("That does not read") };
            match reminders.edit(id, edit, &zone).await {
                Ok(said) => pane(Some(said)),
                Err(words) => refused(words),
            }
        }
        ReminderAct::Delete => match reminders.delete(id).await {
            Ok(said) => done(inner, said),
            Err(words) => refused(words),
        },
        ReminderAct::Show => match reminders.show(id).await {
            Ok(()) => CalendarAnswer::Nothing,
            Err(words) => refused(words),
        },
    }
}

async fn new_reminder(inner: &Arc<Inner>, title: &str, at: Option<&str>, list: Option<String>) -> CalendarAnswer {
    let Some(reminders) = of(inner) else { return refused(crate::reminders::NO_LIST) };
    let zone = zone_shown();
    let clock = clock_of(inner, &zone);
    let now = Zoned::now().with_time_zone(zone.clone());
    let Some(due) = due_of(at, &now) else { return refused("That time does not read") };
    if !reminders.on() {
        // Made from New Reminder while they are off: turned on, as Apple's Calendar shows the new one.
        if let Err(words) = reminders.turn(true).await {
            return refused(words);
        }
    }
    match reminders.make(New { title: title.to_owned(), due, list }, &zone, &clock).await {
        // Its ID, which its row's key ends with, so the window opens its popover once the period lays it out.
        Ok((id, said)) => CalendarAnswer::Done { said: said.words, undo: true, key: Some(format!("r:{id}")), seconds: 0 },
        Err(words) => refused(words),
    }
}

async fn dragged(inner: &Arc<Inner>, key: &str, days: i32, minutes: i32, to: Option<&str>) -> CalendarAnswer {
    let Some(reminders) = of(inner) else { return refused(crate::reminders::GONE) };
    let Some(id) = reminder_id(key) else { return refused(crate::reminders::GONE) };
    let zone = zone_shown();
    let clock = clock_of(inner, &zone);
    let due = reminders.due(id);
    let Some(drop) = drop_of(due.as_ref(), days, minutes, to, &zone) else { return refused("That time does not read") };
    match reminders.dropped(id, &drop, &zone, &clock).await {
        Ok(said) => done(inner, said),
        Err(words) => refused(words),
    }
}

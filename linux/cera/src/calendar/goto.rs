//! Events in Go To, from every window (DESIGN.md, "What Go To is for, and its rules", rule 3): each event found by its
//! title, one row per event with its next occurrence (or its last, when all are past), its time and calendar under
//! it, and "›": Enter opens its actions, the event at the top, then Open (the Calendar window at the event, its
//! popover open) and Join Meeting when it has a link. Accept, Maybe and Decline wait for answering in the window.
//!
//! What is searched is gathered before the list opens (rule 7): the events the Calendar window last read, and the
//! weeks around today in every shown calendar, read in the background when Go To opens (from the store; Proton asked
//! only for weeks not kept), so the next opening finds them, as people are.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use cera_calendar::view::event_of;
use cera_core::calendar::shown::{FILE as SHOWN_FILE, Shown};
use cera_core::goto::{Row, event_actions, event_row};
use gtk::gio;
use jiff::ToSpan as _;
use jiff::civil::Date;

use super::views::{first_day, short_day, title_of, when_text};
use super::{Item, today, zone};
use crate::goto::{Before, Learned, Level};
use crate::model::{Model, label};
use crate::tasks;

/// How far back and ahead Go To's events are read.
const BACK_DAYS: i64 = 28;
const AHEAD_DAYS: i64 = 84;
/// The background read is done again at most this often.
const AGAIN: Duration = Duration::from_secs(60);

/// An event as Go To shows it.
#[derive(Clone)]
struct Found {
    /// Its occurrence shown (`Item::key`), for Open.
    occurrence: String,
    title: String,
    when: String,
    calendar: String,
    link: Option<String>,
    date: Date,
    /// Its start and end in the layout's minutes, which occurrence is shown being decided by them.
    start: i64,
    end: i64,
}

thread_local! {
    static FOUND: RefCell<HashMap<String, Found>> = RefCell::new(HashMap::new());
    static READ_AT: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Now in the layout's minutes.
fn now_minutes() -> i64 {
    cera_calendar::view::minutes_of(jiff::Timestamp::now().to_zoned(zone()).datetime())
}

fn found_of(item: &Item) -> Found {
    let zone = zone();
    let when = &item.occurrence.occurrence.when;
    let day = first_day(when, &zone);
    // A day and its time, or the days an event over several takes.
    let said = when_text(when, &zone);
    let time = match when {
        cera_calendar::recurrence::When::AllDay { first, last } if first == last => format!("{}, all day", short_day(day)),
        _ if said.contains(&short_day(day)) => said,
        _ => format!("{}, {said}", short_day(day)),
    };
    let calendar = match &item.whose {
        Some(whose) => format!("{} · {whose}", item.calendar.name),
        None => item.calendar.name.clone(),
    };
    Found {
        occurrence: item.key(),
        title: title_of(item),
        when: time,
        calendar,
        link: item.occurrence.link.clone(),
        date: day,
        start: item.laid.start,
        end: item.laid.end,
    }
}

fn keep(found: &mut HashMap<String, Found>, items: &[Item]) {
    let now = now_minutes();
    for item in items {
        let new = found_of(item);
        match found.get(&item.event_key()) {
            Some(kept) if !cera_calendar::view::shows_instead((kept.start, kept.end), (new.start, new.end), now) => {}
            _ => {
                found.insert(item.event_key(), new);
            }
        }
    }
}

/// The events the Calendar window read: found at once.
pub fn seen(items: &[Item]) {
    FOUND.with(|found| keep(&mut found.borrow_mut(), items));
}

/// Reads the weeks around today in every shown calendar of `model`'s accounts, in the background, at most once a
/// minute; the next opening of Go To finds them.
pub fn refresh(model: &Rc<Model>) {
    if READ_AT.with(Cell::get).is_some_and(|at| at.elapsed() < AGAIN) {
        return;
    }
    READ_AT.with(|at| at.set(Some(Instant::now())));
    let accounts = model.open_accounts();
    let several = accounts.len() > 1;
    let shown = cera_linux::paths::paths().map(|paths| Shown::load(&paths.data.join(SHOWN_FILE))).unwrap_or_default();
    let zone = zone();
    let today = today(&zone);
    let (Ok(from), Ok(to)) = (
        today.checked_sub(BACK_DAYS.days()).unwrap_or(today).to_zoned(zone.clone()),
        today.checked_add(AHEAD_DAYS.days()).unwrap_or(today).to_zoned(zone.clone()),
    ) else {
        return;
    };
    tasks::run(
        async move {
            let mut items = Vec::new();
            for (account, open) in accounts {
                let Ok(calendars) = open.calendars().await else { continue };
                let visible: Vec<_> = calendars.into_iter().filter(|calendar| shown.is_shown(&account.user_id, calendar)).collect();
                if visible.is_empty() {
                    continue;
                }
                let Ok(found) = open.period(&visible, &from, &to).await else { continue };
                for occurrence in found {
                    let Some(calendar) = visible.iter().find(|calendar| calendar.id == occurrence.calendar_id).cloned() else { continue };
                    let declined = occurrence
                        .invited
                        .is_some_and(|invited| invited.answer == Some(cera_core::invitations::Answer::No));
                    if declined {
                        continue;
                    }
                    let laid = event_of(&occurrence.occurrence.when, &zone);
                    items.push(Item {
                        user_id: account.user_id.clone(),
                        calendar,
                        whose: several.then(|| label(&account)),
                        occurrence,
                        laid,
                    });
                }
            }
            items
        },
        |items: Vec<Item>| {
            let mut found = HashMap::new();
            keep(&mut found, &items);
            FOUND.with(|kept| kept.replace(found));
        },
    );
}

/// Go To's event rows, soonest first.
pub fn event_rows() -> Vec<Row> {
    let mut found: Vec<(String, Found)> = FOUND.with(|found| found.borrow().iter().map(|(key, found)| (key.clone(), found.clone())).collect());
    found.sort_by_key(|(_, found)| found.start);
    found.iter().map(|(key, found)| event_row(key, &found.title, &found.when, &found.calendar)).collect()
}

/// An event's actions (rule 3), the event at the top: Open, and Join Meeting when it has a link.
pub fn event_level(key: &str, learned: &Rc<Learned>) -> Option<Level> {
    let found = FOUND.with(|found| found.borrow().get(key).cloned())?;
    let header = (found.title.clone(), format!("{} · {}", found.when, found.calendar));
    Some(Level {
        title: found.title.clone(),
        placeholder: format!("Actions for {}", found.title),
        header: Some(header),
        rows: event_actions(found.link.is_some()),
        before: Before::All,
        create: None,
        search: None,
        suggest: false,
        learned: Rc::clone(learned),
        act: Rc::new(move |row, _| {
            match row.id.as_str() {
                "act:open-event" => open(&found),
                "act:join" => {
                    if let Some(link) = &found.link {
                        let parent = gio::Application::default().and_downcast::<gtk::Application>().and_then(|app| app.active_window());
                        gtk::UriLauncher::new(link).launch(parent.as_ref(), gio::Cancellable::NONE, |_| {});
                    }
                }
                _ => {}
            }
            None
        }),
    })
}

/// Opens the Calendar window at the event, its popover open.
fn open(found: &Found) {
    if let Some(app) = gio::Application::default() {
        app.activate_action("calendar", None);
    }
    if let Some(window) = super::open_window() {
        window.open_occurrence(&found.occurrence, found.date);
    }
}

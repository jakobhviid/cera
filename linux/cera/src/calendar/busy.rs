//! Busy Times in the Calendar window (DESIGN.md, "Busy Times"; the words, colours and rules are
//! `cera_calendar::busy`'s, the asking `OpenAccount::read_busy_times`): while the person invites (the event's pane at
//! the people of an event they organise, or the new event's card with people settled), the people's busy times in the
//! days shown are drawn behind the events in Day and Week, each person in their colour, and said on their rows and
//! their sub-page.
//!
//! The window holds one such set of people at a time: [`invite`] names them (asking Proton, through the core, only for
//! those and days it does not keep), [`stop`] ends it as the pane or card leaves the event. A step to other days asks
//! for them as the grid is drawn for them ([`follow`]); a store change draws the same days again and asks nothing.
//! Where the account's plan has no busy slots nothing shows and nothing is asked after the plan's one read; in Month,
//! Year and Agenda, and under 600sp, where the grid has no hours beside the pane, nothing is drawn or asked.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use cera_calendar::busy::{self as words, Slot};
use cera_calendar::view::{Period, View};
use cera_core::calendar::{BusyRange, BusyTimes, CALENDAR_COLOURS};
use jiff::ToSpan as _;
use jiff::civil::Date;

use super::{CalendarWindow, edit};
use crate::tasks;

/// What the window shows of other people's busy times.
#[derive(Default)]
pub struct Busy(RefCell<State>);

#[derive(Default)]
struct State {
    /// The account of the event being invited to, the event (`Item::event_key`, or the new event's card's own), and the
    /// people, in the event's order.
    user_id: Option<String>,
    event: Option<String>,
    people: Vec<String>,
    /// Told when what is said of the people changes (their rows, a sub-page open on one).
    listeners: Vec<Weak<dyn Fn()>>,
    /// Whether each account's plan has busy slots, once the core has said.
    offered: HashMap<String, bool>,
    /// The days the times are for, and the times read for them.
    range: Option<BusyRange>,
    times: Vec<BusyTimes>,
    /// A read is on its way for these days.
    asking: bool,
    /// Each person's colour, by address in lower case, kept while the same event is invited to.
    colours: HashMap<String, String>,
}

/// What a person's row and sub-page say of their busy times.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// Nothing: the plan has none, or the event is not being invited to.
    Hidden,
    /// Not in Day or Week, or under 600sp: where to see them.
    NotHere,
    Asking,
    Unknown,
    /// Known, in the person's colour where drawn (at most [`words::MOST_DRAWN`] are).
    Known { colour: Option<String>, slots: Vec<Slot> },
}

/// The days the grid shows busy times for, where it shows them: Day and Week, beside the pane (not the sheet under
/// 600sp, where the web calendar shows none either).
fn range_of(window: &CalendarWindow) -> Option<BusyRange> {
    let period = window.period();
    if !matches!(period.view, View::Day | View::Week) || super::pane::is_sheet(window) {
        return None;
    }
    let zone = window.zone_of();
    let from = period.first.to_zoned(zone.clone()).ok()?.timestamp().as_second();
    let to = period.first.checked_add(period.days.days()).ok()?.to_zoned(zone.clone()).ok()?.timestamp().as_second();
    Some(BusyRange { from, to, zone: zone.iana_name().unwrap_or("UTC").to_owned() })
}

/// The days shown, for a sub-page's words.
pub fn days_shown(window: &CalendarWindow) -> Vec<Date> {
    let period = window.period();
    (0..period.days).map(|index| period.day(index)).collect()
}

/// Names the people being invited to `event` of account `user_id` (in the event's order), `listener` told as what is
/// said of them changes: asks for those the core does not keep for the days shown. The same people again ask nothing.
pub fn invite(window: &CalendarWindow, user_id: &str, event: &str, people: Vec<String>, listener: &Rc<dyn Fn()>) {
    {
        let mut state = window.busy().0.borrow_mut();
        if state.user_id.as_deref() != Some(user_id) || state.event.as_deref() != Some(event) {
            state.colours.clear();
            state.range = None;
            state.times.clear();
            state.listeners.clear();
        }
        state.user_id = Some(user_id.to_owned());
        state.event = Some(event.to_owned());
        let changed = state.people != people;
        state.people = people;
        state.listeners.retain(|each| each.strong_count() > 0);
        if !state.listeners.iter().any(|each| std::ptr::addr_eq(each.as_ptr(), Rc::as_ptr(listener))) {
            state.listeners.push(Rc::downgrade(listener));
        }
        if changed {
            // A person added asks for them alone: the range asked again, the core keeping the others.
            state.range = None;
        }
        let taken: Vec<String> = window
            .accounts()
            .into_iter()
            .find(|calendars| calendars.account.user_id == user_id)
            .map(|calendars| calendars.calendars.iter().map(|calendar| calendar.color.clone()).collect())
            .unwrap_or_default();
        let new: Vec<String> = state.people.iter().map(|email| email.to_lowercase()).filter(|email| !state.colours.contains_key(email)).collect();
        let kept: Vec<String> = state.colours.values().cloned().collect();
        let taken: Vec<String> = taken.into_iter().chain(kept).collect();
        for (email, colour) in new.iter().zip(words::colours(new.len(), &CALENDAR_COLOURS, &taken)) {
            state.colours.insert(email.clone(), colour);
        }
    }
    follow(window);
}

/// Whether busy times are shown for `event`: the pane showing it again after a change keeps them shown.
pub fn invites(window: &CalendarWindow, event: &str) -> bool {
    window.busy().0.borrow().event.as_deref() == Some(event)
}

/// The pane or the card shows another event than `event`, or none: busy times shown for one before end.
pub fn stop_unless(window: &CalendarWindow, event: Option<&str>) {
    let other = window.busy().0.borrow().event.as_deref().is_some_and(|shown| Some(shown) != event);
    if other {
        stop(window);
    }
}

/// The pane or the card has left the event: nothing is shown any more.
pub fn stop(window: &CalendarWindow) {
    let had = {
        let mut state = window.busy().0.borrow_mut();
        let had = !state.times.is_empty();
        state.user_id = None;
        state.event = None;
        state.people.clear();
        state.listeners.clear();
        state.range = None;
        state.times.clear();
        state.asking = false;
        state.colours.clear();
        had
    };
    if had {
        let weak = window.downgrade();
        gtk::glib::idle_add_local_once(move || {
            if let Some(window) = CalendarWindow::upgrade(&weak) {
                window.draw_grid_again();
            }
        });
    }
}

/// The grid is drawn for the days shown: where people are being invited and these days are not the ones read, their
/// times are read for them (the store's at once, Proton asked for the rest). The same days drawn again ask nothing.
pub fn follow(window: &CalendarWindow) {
    let range = range_of(window);
    let (user_id, people) = {
        let mut state = window.busy().0.borrow_mut();
        let Some(user_id) = state.user_id.clone() else { return };
        if state.people.is_empty() || state.range == range {
            return;
        }
        if state.offered.get(&user_id) == Some(&false) {
            return;
        }
        state.range = range.clone();
        state.times.clear();
        state.asking = range.is_some();
        (user_id, state.people.clone())
    };
    let Some(range) = range else {
        tell(window);
        return;
    };
    let Some(open) = edit::account(window, &user_id) else { return };
    {
        // What the core keeps, drawn at once.
        let kept = open.kept_busy_times(&people, &range);
        let mut state = window.busy().0.borrow_mut();
        state.times = kept;
    }
    tell(window);
    let weak = window.downgrade();
    let (asked_people, asked_range, asked_user) = (people.clone(), range.clone(), user_id.clone());
    tasks::run(
        async move {
            let offered = open.busy_slots_offered().await;
            let read = if offered { open.read_busy_times(&people, &range).await } else { Vec::new() };
            (offered, read)
        },
        move |(offered, read)| {
            let Some(window) = CalendarWindow::upgrade(&weak) else { return };
            {
                let mut state = window.busy().0.borrow_mut();
                state.offered.insert(asked_user.clone(), offered);
                // Still the same people and days: else a newer read has them.
                if state.user_id.as_deref() != Some(asked_user.as_str()) || state.people != asked_people || state.range.as_ref() != Some(&asked_range) {
                    return;
                }
                state.times = read;
                state.asking = false;
            }
            tell(&window);
        },
    );
}

/// Tells the rows and sub-pages, and draws the grid again, once what called it is done (the grid's drawing calls
/// [`follow`], so never from inside it).
fn tell(window: &CalendarWindow) {
    let weak = window.downgrade();
    gtk::glib::idle_add_local_once(move || {
        let Some(window) = CalendarWindow::upgrade(&weak) else { return };
        let listeners: Vec<Rc<dyn Fn()>> = window.busy().0.borrow().listeners.iter().filter_map(Weak::upgrade).collect();
        for listener in listeners {
            listener();
        }
        window.draw_grid_again();
    });
}

/// What is said of `email`'s busy times, among the people being invited.
pub fn said(window: &CalendarWindow, email: &str) -> Said {
    let state = window.busy().0.borrow();
    let Some(user_id) = &state.user_id else { return Said::Hidden };
    if state.offered.get(user_id) != Some(&true) || !state.people.iter().any(|each| each.eq_ignore_ascii_case(email)) {
        return Said::Hidden;
    }
    if state.range.is_none() {
        return Said::NotHere;
    }
    let drawn = drawn(&state);
    match state.times.iter().position(|times| times.email.eq_ignore_ascii_case(email)) {
        Some(at) if !state.times[at].accessible => Said::Unknown,
        Some(at) => Said::Known { colour: drawn[at].then(|| state.colours.get(&email.to_lowercase()).cloned()).flatten(), slots: state.times[at].slots.clone() },
        None if state.asking => Said::Asking,
        None => Said::Hidden,
    }
}

/// Which of the times read are drawn: the first ten Proton can give.
fn drawn(state: &State) -> Vec<bool> {
    words::drawn(&state.times.iter().map(|times| times.accessible).collect::<Vec<_>>())
}

/// A busy block on the grid: the day's index in the period, its minutes from the day's midnight, its colour, and its
/// person's place among those drawn (for the edge that tells them apart).
pub struct Block {
    pub day: i64,
    pub start: i64,
    pub end: i64,
    pub colour: String,
    pub lane: usize,
}

/// The busy blocks of the days of `period` in the window's zone, behind the events: none where nothing is drawn.
pub fn blocks(window: &CalendarWindow, period: &Period) -> Vec<Block> {
    let state = window.busy().0.borrow();
    let (Some(user_id), Some(_)) = (&state.user_id, &state.range) else { return Vec::new() };
    if state.offered.get(user_id) != Some(&true) || !matches!(period.view, View::Day | View::Week) {
        return Vec::new();
    }
    let zone = window.zone_of();
    let drawn = drawn(&state);
    let people: Vec<(&[words::Slot], bool)> = state.times.iter().zip(drawn).map(|(times, shown)| (times.slots.as_slice(), shown)).collect();
    let days: Vec<jiff::civil::Date> = (0..period.days).map(|day| period.day(day)).collect();
    words::blocks(&people, &days, &zone)
        .into_iter()
        .map(|block| Block {
            day: i64::try_from(block.day).unwrap_or(0),
            start: block.start,
            end: block.end,
            colour: state.colours.get(&state.times[block.person].email.to_lowercase()).cloned().unwrap_or_default(),
            lane: block.lane,
        })
        .collect()
}

/// The words a person's row adds for their busy times, after their answer: "Availability unknown" where Proton cannot
/// give them; nothing else (the dot says the rest).
pub fn row_words(said: &Said) -> Option<&'static str> {
    matches!(said, Said::Unknown).then_some(words::AVAILABILITY_UNKNOWN)
}

/// A person's busy times in words for their sub-page, in the days shown.
pub fn sub_page_words(window: &CalendarWindow, said: &Said) -> Option<String> {
    match said {
        Said::Hidden => None,
        Said::NotHere => Some(words::SHOWN_IN_DAY_AND_WEEK.to_owned()),
        Said::Asking => Some(words::ASKING.to_owned()),
        Said::Unknown => Some(words::AVAILABILITY_UNKNOWN.to_owned()),
        Said::Known { slots, .. } => {
            let zone = window.zone_of();
            let lines = words::said(
                slots,
                &days_shown(window),
                &zone,
                8,
                |day| day.strftime("%a").to_string(),
                |minute| super::views::clock(jiff::civil::Time::constant(((minute / 60) % 24) as i8, (minute % 60) as i8, 0, 0)),
            );
            Some(if lines.is_empty() { words::FREE_WHILE_SHOWN.to_owned() } else { lines.join("\n") })
        }
    }
}

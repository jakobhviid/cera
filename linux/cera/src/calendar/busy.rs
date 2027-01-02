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
use std::collections::{HashMap, HashSet};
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
    /// The person's own busy events in the same days, from the store (D-0132): Find a Time counts them.
    own: Vec<words::Slot>,
    /// A read is on its way for these days.
    asking: bool,
    /// Each person's colour, by address in lower case, kept while the same event is invited to.
    colours: HashMap<String, String>,
    /// The people whose busy times are hidden on the grid (Hide Busy Times), by address in lower case, kept while the same
    /// event is invited to: the web calendar's own, one person at a time, never for all.
    hidden: HashSet<String>,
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
    /// Known, in the person's colour where drawn (at most [`words::MOST_DRAWN`] are), `hidden` while the person chose Hide
    /// Busy Times for them: the dot a ring, nothing drawn on the grid.
    Known { colour: Option<String>, slots: Vec<Slot>, hidden: bool },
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
            state.hidden.clear();
            state.range = None;
            state.times.clear();
            state.own.clear();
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
        state.own.clear();
        state.asking = false;
        state.colours.clear();
        state.hidden.clear();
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
        state.own.clear();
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
            let own = if offered { open.own_busy_slots(&range).await } else { Vec::new() };
            (offered, read, own)
        },
        move |(offered, read, own)| {
            let Some(window) = CalendarWindow::upgrade(&weak) else { return };
            {
                let mut state = window.busy().0.borrow_mut();
                state.offered.insert(asked_user.clone(), offered);
                // Still the same people and days: else a newer read has them.
                if state.user_id.as_deref() != Some(asked_user.as_str()) || state.people != asked_people || state.range.as_ref() != Some(&asked_range) {
                    return;
                }
                state.times = read;
                state.own = own;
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
        Some(at) => Said::Known {
            colour: drawn[at].then(|| state.colours.get(&email.to_lowercase()).cloned()).flatten(),
            slots: state.times[at].slots.clone(),
            hidden: state.hidden.contains(&email.to_lowercase()),
        },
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
        // Hidden: no block, the person's place among the others kept (the core's lanes) so their edges stay where they were.
        .filter(|block| !state.hidden.contains(&state.times[block.person].email.to_lowercase()))
        .map(|block| Block {
            day: i64::try_from(block.day).unwrap_or(0),
            start: block.start,
            end: block.end,
            colour: state.colours.get(&state.times[block.person].email.to_lowercase()).cloned().unwrap_or_default(),
            lane: block.lane,
        })
        .collect()
}

/// Hide Busy Times or Show Busy Times for `email` alone (their row's menu, their sub-page): their blocks leave the grid or
/// come back, their dot a ring while hidden; the others' stay as they are, and nothing is asked of Proton.
pub fn toggle(window: &CalendarWindow, email: &str) {
    {
        let mut state = window.busy().0.borrow_mut();
        let key = email.to_lowercase();
        if !state.hidden.remove(&key) {
            state.hidden.insert(key);
        }
    }
    tell(window);
}

/// The line of the row's menu and the sub-page that changes the person's busy times: the action it does, where their times
/// are drawn (said known and in a colour), else none.
pub fn toggle_words(said: &Said) -> Option<&'static str> {
    match said {
        Said::Known { colour: Some(_), hidden, .. } => Some(words::toggle_words(*hidden)),
        _ => None,
    }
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

/// Find a Time's line for an event `minutes` long (DESIGN.md, "Busy Times", "Find a Time"): the earliest time after now, in
/// the days shown and the working hours, at which every invitee whose times were read is free, or why there is none
/// (`cera_core::calendar_busy::find`, made of what the window already holds, asking nothing). None where busy times are not
/// shown (the plan has none, the days shown are not Day or Week beside the pane, Proton is being asked, or the event is not
/// being invited to).
pub fn find(window: &CalendarWindow, event: &str, minutes: i64) -> Option<cera_wire::calendar::FindTime> {
    let (people, times, own) = {
        let state = window.busy().0.borrow();
        let user_id = state.user_id.as_ref()?;
        if state.event.as_deref() != Some(event) || state.offered.get(user_id) != Some(&true) || state.range.is_none() || state.asking || state.people.is_empty() {
            return None;
        }
        (state.people.clone(), state.times.clone(), state.own.clone())
    };
    let hours = crate::settings::get();
    let zone = window.zone_of();
    let clock = |time: jiff::civil::Time| super::views::clock(time);
    Some(cera_core::calendar_busy::find(&people, &times, &own, (minutes, jiff::Timestamp::now().as_second()), (&days_shown(window), &zone, (hours.day_starts, hours.day_ends)), &clock))
}

/// What a test sets of the busy times of `people` (each with whether Proton can give their times) being invited to
/// `event` of `user_id`, as if the plan had busy slots and the core had read them for the days shown: one slot each for
/// those it can give.
#[cfg(test)]
pub(super) fn set_for_test(window: &CalendarWindow, user_id: &str, event: &str, people: &[(&str, bool)]) {
    let range = range_of(window).expect("Day or Week beside the pane");
    let mut state = window.busy().0.borrow_mut();
    state.user_id = Some(user_id.to_owned());
    state.event = Some(event.to_owned());
    state.people = people.iter().map(|(email, _)| (*email).to_owned()).collect();
    state.offered.insert(user_id.to_owned(), true);
    state.colours.clear();
    state.hidden.clear();
    for (email, colour) in people.iter().zip(words::colours(people.len(), &CALENDAR_COLOURS, &[])) {
        state.colours.insert(email.0.to_lowercase(), colour);
    }
    state.times = people
        .iter()
        .map(|(email, accessible)| BusyTimes {
            email: (*email).to_owned(),
            accessible: *accessible,
            slots: if *accessible { vec![Slot { start: range.from + 9 * 3600, end: range.from + 10 * 3600, all_day: false }] } else { Vec::new() },
        })
        .collect();
    state.range = Some(range);
    state.asking = false;
}

#[cfg(test)]
mod tests {
    use gtk::gio::prelude::ApplicationExt as _;
    use gtk::prelude::GtkWindowExt as _;

    use super::*;

    /// A person's busy times hide and show alone: hidden, their blocks leave the grid and the others' stay, the row's
    /// dot becomes a ring, and nothing changes for anyone else; the same again shows them.
    #[test]
    fn hiding_one_persons_busy_times_takes_their_blocks_off_the_grid_alone() {
        crate::gtk_test::run("hiding_one_persons_busy_times_takes_their_blocks_off_the_grid_alone", || {
            let app = adw::Application::builder().application_id("dk.hviid.cera.test.calendar.busy.hide").build();
            let _ = app.register(gtk::gio::Cancellable::NONE);
            let window = CalendarWindow::new(&app);
            window.window().set_default_size(1280, 800);
            window.present();
            crate::gtk_test::spin(std::time::Duration::from_millis(300));
            set_for_test(&window, "u", "e", &[("anna@example.com", true), ("bo@example.com", true), ("cy@example.org", false)]);
            let period = window.period();
            let shown = |window: &CalendarWindow| blocks(window, &period).iter().map(|block| block.lane).collect::<Vec<_>>();
            assert_eq!(shown(&window), [0, 1], "two people drawn, the one Proton cannot give is not");
            assert!(matches!(said(&window, "anna@example.com"), Said::Known { hidden: false, colour: Some(_), .. }));
            assert_eq!(toggle_words(&said(&window, "anna@example.com")), Some("Hide Busy Times"));
            assert_eq!(toggle_words(&said(&window, "cy@example.org")), None, "nothing to hide where Proton gives no times");
            toggle(&window, "Anna@example.com");
            assert_eq!(shown(&window), [1], "Anna's blocks left the grid, Bo's stay where they were");
            assert!(matches!(said(&window, "anna@example.com"), Said::Known { hidden: true, colour: Some(_), .. }), "still known, in her colour: the dot is a ring");
            assert_eq!(toggle_words(&said(&window, "anna@example.com")), Some("Show Busy Times"));
            assert_eq!(toggle_words(&said(&window, "bo@example.com")), Some("Hide Busy Times"), "Bo's is his own");
            toggle(&window, "anna@example.com");
            assert_eq!(shown(&window), [0, 1]);
            window.window().close();
        });
    }

    /// Find a Time is made of the times the window holds: a line for the event being invited to (its words the core's,
    /// the time a start and an end, or why none), none for another event, and where no one's times are known it says so.
    #[test]
    fn find_a_time_is_the_cores_line_from_the_times_held() {
        crate::gtk_test::run("find_a_time_is_the_cores_line_from_the_times_held", || {
            let app = adw::Application::builder().application_id("dk.hviid.cera.test.calendar.busy.find").build();
            let _ = app.register(gtk::gio::Cancellable::NONE);
            let window = CalendarWindow::new(&app);
            window.window().set_default_size(1280, 800);
            window.present();
            crate::gtk_test::spin(std::time::Duration::from_millis(300));
            set_for_test(&window, "u", "e", &[("anna@example.com", true), ("bo@example.com", true), ("cy@example.org", false)]);
            let line = find(&window, "e", 60).expect("a line where the times are known");
            assert_eq!(line.title, "Find a Time");
            assert_eq!(line.start.is_empty(), line.end.is_empty());
            if line.start.is_empty() {
                assert_eq!(line.said, "No time in the days shown is free for everyone");
            } else {
                assert!(line.said.ends_with("Availability unknown for 1 person"), "Cy's times are not known: {}", line.said);
            }
            assert!(find(&window, "another", 60).is_none(), "only for the event being invited to");
            set_for_test(&window, "u", "e", &[("cy@example.org", false)]);
            let unknown = find(&window, "e", 60).expect("a line");
            assert_eq!((unknown.start.as_str(), unknown.said.as_str()), ("", "Availability unknown for everyone invited"));
            stop(&window);
            assert!(find(&window, "e", 60).is_none(), "not while the event is not invited to");
            window.window().close();
        });
    }
}

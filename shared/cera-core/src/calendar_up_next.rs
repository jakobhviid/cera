//! **Up Next in the Calendar's sidebar, its rows and words** (DESIGN.md, "The Calendar window", Up Next; D-0072): a list
//! of today's events still to come, each with Join where its meeting has a link. The list, its order, which event is
//! the next and each Join are `cera_calendar::up_next`'s, the same list the Mac's menu bar panel draws; this turns it
//! into rows with their words, which GNOME's sidebar and (through `calendar_window`'s `up-next` rows) the Mac's draw.
//! No toolkit: the events come from whoever read them, from the store alone, so the list asks Proton nothing.
//!
//! It is off until the person turns it on (`Preferences::show_up_next`, Settings, Calendar, View: "Show Up Next"; the
//! View menu's and GNOME's main menu's entry of the same name).

use cera_calendar::up_next;
use jiff::Zoned;

use crate::tray::{Clock, in_words};

/// The list's heading.
pub const HEADING: &str = "Up Next";

/// What the list says when today holds nothing more.
pub const NOTHING: &str = "Nothing more today";

/// The time of an all-day event.
pub const ALL_DAY: &str = "All Day";

/// The menu entry and setting that turn it on, as the View menu and Settings word it.
pub const SHOW: &str = "Show Up Next";

/// What the list needs of one event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// What the row hands back when chosen (the occurrence's key, or whatever the caller can find the event by).
    pub key: String,
    pub title: String,
    pub start: Zoned,
    pub end: Zoned,
    pub all_day: bool,
    /// Its meeting link, where it has one.
    pub link: Option<String>,
    /// Where it is, as the event says it.
    pub place: Option<String>,
    /// Its calendar's colour, `#rrggbb`.
    pub colour: Option<String>,
}

/// A meeting's Join as the row offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Join {
    /// "Join Proton Meet", "Join Zoom Meeting", "Join Meeting".
    pub title: String,
    /// The link Join opens, by the core's one route.
    pub link: String,
    /// The accent's filled button from ten minutes before the meeting until it ends, for a service Cera names.
    pub prominent: bool,
}

/// One event of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Its place among the candidates given.
    pub index: usize,
    pub key: String,
    pub title: String,
    /// "14:00 to 15:00", with " · in 8 min" (" · now" once begun) on the next event alone; "All Day".
    pub when: String,
    pub place: Option<String>,
    pub colour: Option<String>,
    /// It has begun and is not over.
    pub begun: bool,
    /// The first timed event not over: the one the countdown is for.
    pub next: bool,
    pub join: Option<Join>,
    /// What a screen reader says of the row ("Design review, 14:00 to 15:00, in 8 min, Room 4"), its Join a button of
    /// its own after it.
    pub spoken: String,
}

/// Today's events still to come at `now`, in the list's order (timed ones by their start, all-day ones after).
/// `clock` says a time of day as the platform's clock does, in the person's zone.
pub fn rows(events: &[Candidate], now: &Zoned, clock: Clock<'_>) -> Vec<Row> {
    let whens: Vec<up_next::When> = events.iter().map(|event| up_next::When { start: event.start.clone(), end: event.end.clone(), all_day: event.all_day, link: event.link.clone() }).collect();
    let today = now.date();
    // The next is today's only: with none left today the list says so, as the panel's Today heading has no row.
    let next = up_next::next(&whens, now).filter(|at| whens[*at].start.with_time_zone(now.time_zone().clone()).date() <= today);
    let mine = |time: &Zoned| clock(&time.with_time_zone(now.time_zone().clone()));
    up_next::today(&whens, now)
        .into_iter()
        .filter_map(|entry| {
            let event = events.get(entry.index)?;
            let is_next = next == Some(entry.index);
            let when = if event.all_day {
                ALL_DAY.to_owned()
            } else {
                let times = format!("{} to {}", mine(&event.start), mine(&event.end));
                if is_next { format!("{times} · {}", in_words(&event.start, now)) } else { times }
            };
            let join = event.link.as_ref().zip(entry.join).map(|(link, offered)| Join { title: offered.title, link: link.clone(), prominent: offered.prominent });
            let spoken = [Some(event.title.clone()), Some(when.replace(" · ", ", ")), event.place.clone()].into_iter().flatten().collect::<Vec<_>>().join(", ");
            Some(Row {
                index: entry.index,
                key: event.key.clone(),
                title: event.title.clone(),
                when,
                place: event.place.clone(),
                colour: event.colour.clone(),
                begun: entry.begun,
                next: is_next,
                join,
                spoken,
            })
        })
        .collect()
}

/// [`rows`] for the tray's events (GNOME's sidebar reads the tray's summary, which is the store's alone): each row's
/// key names the event as the Calendar window opens it (`account/calendar/event/second`).
pub fn rows_of_tray(events: &[crate::tray::Event], now: &Zoned, clock: Clock<'_>) -> Vec<Row> {
    let candidates: Vec<Candidate> = events
        .iter()
        .map(|event| Candidate {
            key: format!("{}/{}/{}/{}", event.account, event.calendar_id, event.event_id, event.start.timestamp().as_second()),
            title: event.title.clone(),
            start: event.start.clone(),
            end: event.end.clone(),
            all_day: event.all_day,
            link: event.link.clone(),
            place: event.place.clone(),
            colour: event.colour.clone(),
        })
        .collect();
    rows(&candidates, now, clock)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: &str) -> Zoned {
        format!("2027-01-12T{time}[Europe/Copenhagen]").parse().expect("a time")
    }

    fn clock(time: &Zoned) -> String {
        format!("{:02}:{:02}", time.hour(), time.minute())
    }

    fn event(title: &str, start: &str, end: &str, link: Option<&str>) -> Candidate {
        Candidate {
            key: format!("k-{title}"),
            title: title.into(),
            start: at(start),
            end: at(end),
            all_day: false,
            link: link.map(str::to_owned),
            place: None,
            colour: Some("#3366cc".into()),
        }
    }

    fn day() -> Vec<Candidate> {
        let mut holiday = event("Holiday", "00:00:00", "23:59:00", None);
        holiday.all_day = true;
        let mut room = event("Budget", "16:00:00", "16:30:00", None);
        room.place = Some("Room 4".into());
        vec![event("Design review", "14:00:00", "15:00:00", Some("https://meet.proton.me/join/id")), event("Standup", "09:00:00", "09:15:00", None), holiday, room]
    }

    #[test]
    fn the_list_is_the_events_not_over_timed_first_the_next_with_its_countdown() {
        let list = rows(&day(), &at("13:50:00"), &clock);
        let titles: Vec<&str> = list.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["Design review", "Budget", "Holiday"], "the morning's standup is over; all-day after the timed");
        assert_eq!(list[0].when, "14:00 to 15:00 · in 10 min");
        assert!(list[0].next && !list[1].next && !list[2].next);
        assert_eq!(list[1].when, "16:00 to 16:30", "no countdown but the next's");
        assert_eq!(list[2].when, ALL_DAY);
        assert_eq!(list[0].spoken, "Design review, 14:00 to 15:00, in 10 min");
        assert_eq!(list[1].spoken, "Budget, 16:00 to 16:30, Room 4");
    }

    #[test]
    fn join_is_on_a_meeting_prominent_in_its_time_and_a_running_event_says_now() {
        let soon = rows(&day(), &at("13:55:00"), &clock);
        let join = soon[0].join.as_ref().expect("a meeting link, a Join");
        assert_eq!((join.title.as_str(), join.prominent), ("Join Proton Meet", true), "ten minutes before");
        assert_eq!(join.link, "https://meet.proton.me/join/id");
        assert!(soon[1].join.is_none(), "no link, no Join");
        let early = rows(&day(), &at("11:00:00"), &clock);
        assert_eq!(early[0].join.as_ref().map(|join| join.prominent), Some(false), "a plain Join until then");
        let running = rows(&day(), &at("14:20:00"), &clock);
        assert!(running[0].begun);
        assert_eq!(running[0].when, "14:00 to 15:00 · now");
    }

    #[test]
    fn with_today_over_the_list_is_empty_and_tomorrow_is_not_today() {
        let mut later = day();
        later.push(event("Tomorrow's", "09:00:00", "10:00:00", None));
        later[4].start = at("09:00:00").checked_add(jiff::Span::new().days(1)).expect("a day on");
        later[4].end = at("10:00:00").checked_add(jiff::Span::new().days(1)).expect("a day on");
        assert!(rows(&later, &at("23:00:00"), &clock).iter().all(|row| row.title != "Tomorrow's"));
        assert!(rows(&[], &at("10:00:00"), &clock).is_empty());
    }
}

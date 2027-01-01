//! Up Next (DESIGN.md, "Up Next", D-0072; the Mac's menu bar panel, D-0064): the one list of today's events
//! still to come, each with Join where its meeting has a link, and which of them is the next. The Mac's menu bar panel
//! and the Calendar's sidebar on GNOME and the Mac draw it (`cera_core::calendar_up_next` makes the rows). No toolkit, no store:
//! the events come from whoever read them, the rule is here.
//!
//! - **The list:** the events of today not over (those that started earlier and still run included), timed ones by
//!   their start, all-day ones after, as a day's list reads.
//! - **The next:** the first timed event of today not over; with none left today, the first timed event of tomorrow.
//!   An all-day event is never the next.
//! - **Join:** on every event with a meeting link, named by its service ("Join Proton Meet"); the prominent button from
//!   [`links::JOIN_STRONG_BEFORE_MINUTES`] before it starts until it ends, and only for a service Cera can name
//!   ([`links::service`]), as the event's card offers it.

use jiff::Zoned;

use crate::links;

/// What the rule needs of one event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct When {
    pub start: Zoned,
    pub end: Zoned,
    pub all_day: bool,
    /// Its meeting link, where it has one.
    pub link: Option<String>,
}

/// One event of the list, by its place in the events given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub index: usize,
    /// It has begun and is not over.
    pub begun: bool,
    pub join: Option<Join>,
}

/// A meeting's Join as the list offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Join {
    /// "Join Proton Meet", "Join Zoom Meeting", "Join Meeting".
    pub title: String,
    /// The prominent button: a meeting Cera can name, from ten minutes before it starts until it ends.
    pub prominent: bool,
}

/// Whether a meeting is in its Join time at `now`: from [`links::JOIN_STRONG_BEFORE_MINUTES`] before it starts until it
/// ends (an all-day event never is).
pub fn join_time(when: &When, now: &Zoned) -> bool {
    !when.all_day && now.timestamp().as_second() + links::JOIN_STRONG_BEFORE_MINUTES * 60 >= when.start.timestamp().as_second() && now.timestamp() < when.end.timestamp()
}

/// The Join an event offers at `now`, none without a link.
pub fn join(when: &When, now: &Zoned) -> Option<Join> {
    let link = when.link.as_deref()?;
    let service = links::service(link);
    Some(Join { title: service.join, prominent: service.known && join_time(when, now) })
}

fn day_of(when: &When, now: &Zoned) -> jiff::civil::Date {
    when.start.with_time_zone(now.time_zone().clone()).date()
}

/// Today's events still to come at `now`, in the list's order.
pub fn today(events: &[When], now: &Zoned) -> Vec<Entry> {
    on_day(events, now, now.date())
}

/// The events of `day` not over at `now`, timed by their start, all-day after (for the panel's Tomorrow too).
pub fn on_day(events: &[When], now: &Zoned, day: jiff::civil::Date) -> Vec<Entry> {
    let today = now.date();
    let mut found: Vec<usize> = (0..events.len())
        .filter(|&index| {
            let when = &events[index];
            let first = day_of(when, now);
            when.end.timestamp() > now.timestamp() && if day == today { first <= today } else { first == day }
        })
        .collect();
    found.sort_by_key(|&index| (events[index].all_day, events[index].start.timestamp()));
    found
        .into_iter()
        .map(|index| {
            let when = &events[index];
            Entry { index, begun: when.start.timestamp() <= now.timestamp(), join: join(when, now) }
        })
        .collect()
}

/// The next event at `now`: the first timed event of today not over, else the first timed event of tomorrow; by its
/// place in the events given.
pub fn next(events: &[When], now: &Zoned) -> Option<usize> {
    let today = now.date();
    let tomorrow = today.tomorrow().unwrap_or(today);
    let timed = |day: jiff::civil::Date| on_day(events, now, day).into_iter().find(|entry| !events[entry.index].all_day).map(|entry| entry.index);
    timed(today).or_else(|| timed(tomorrow))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u8, time: &str) -> Zoned {
        format!("2027-01-{day:02}T{time}[Europe/Copenhagen]").parse().expect("a time")
    }

    fn timed(day: u8, start: &str, end: &str, link: Option<&str>) -> When {
        When { start: at(day, start), end: at(day, end), all_day: false, link: link.map(str::to_owned) }
    }

    fn events() -> Vec<When> {
        vec![
            timed(12, "14:00:00", "15:00:00", Some("https://meet.proton.me/join/id")),
            timed(12, "09:00:00", "09:30:00", None),
            When { start: at(12, "00:00:00"), end: at(13, "00:00:00"), all_day: true, link: None },
            timed(12, "13:00:00", "13:45:00", Some("https://meet.example.org/room")),
            timed(13, "09:00:00", "10:00:00", None),
        ]
    }

    #[test]
    fn the_list_is_today_s_events_not_over_timed_first_then_all_day() {
        let now = at(12, "13:20:00");
        let list = today(&events(), &now);
        assert_eq!(list.iter().map(|entry| entry.index).collect::<Vec<_>>(), [3, 0, 2], "the morning's is over, tomorrow's is not today's");
        assert!(list[0].begun && !list[1].begun);
        assert_eq!(next(&events(), &now), Some(3), "the one running is the next");
    }

    #[test]
    fn join_is_on_every_meeting_prominent_in_its_time_and_only_for_a_service_cera_names() {
        let events = events();
        let early = today(&events, &at(12, "13:20:00"));
        assert_eq!(early[1].join, Some(Join { title: "Join Proton Meet".into(), prominent: false }));
        assert_eq!(early[0].join, Some(Join { title: "Join Meeting".into(), prominent: false }), "an unknown service's is never prominent");
        let soon = today(&events, &at(12, "13:50:00"));
        assert_eq!(soon[0].join.as_ref().map(|join| join.prominent), Some(true), "ten minutes before (the 13:00 is over)");
        assert_eq!(today(&events, &at(12, "13:20:00"))[2].join, None, "no link, no Join");
    }

    #[test]
    fn with_today_done_the_next_is_tomorrow_s_first_timed() {
        let events = events();
        assert_eq!(next(&events, &at(12, "20:00:00")), Some(4));
        assert_eq!(on_day(&events, &at(12, "20:00:00"), at(13, "00:00:00").date()).len(), 1);
        assert_eq!(next(&events[..3], &at(12, "20:00:00")), None, "nothing timed left");
    }
}

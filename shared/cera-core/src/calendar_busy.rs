//! What the Mac's event popover says of the invitees' busy times (DESIGN.md, "Busy Times"): the words of each person's
//! lines and of their row, made from what the core read (`OpenAccount::read_busy_times`). GNOME's window says the same
//! in its pane's rows and the person's sub-page (`linux/cera/src/calendar/busy.rs`); the words, the order and the
//! limits are `cera_calendar::busy`'s.

use cera_calendar::busy::{self as words, Slot};
use cera_wire::calendar::{BusyBlock, BusyPerson, FindTime};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use crate::calendar::BusyTimes;

/// The most lines of busy times a person's words hold.
pub const MOST_LINES: usize = 8;

/// One invitee's words, given what was read of them (none where they were not asked about: past the ten who are drawn,
/// or a read that failed, which is asked again at the next need): their busy times in the `days` shown as
/// "Tue 09:00 to 10:30" (`clock` says a time of the day), "Free in the days shown" where they have none, and "Availability
/// unknown" where Proton cannot give their times, which their row says after their answer too.
pub fn person(email: &str, read: Option<&BusyTimes>, days: &[Date], zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> BusyPerson {
    let Some(read) = read else { return BusyPerson { email: email.to_owned(), ..BusyPerson::default() } };
    if !read.accessible {
        return BusyPerson { email: email.to_owned(), lines: vec![words::AVAILABILITY_UNKNOWN.to_owned()], after_answer: words::AVAILABILITY_UNKNOWN.to_owned(), ..BusyPerson::default() };
    }
    let lines = said(&read.slots, days, zone, clock);
    BusyPerson { email: email.to_owned(), lines: if lines.is_empty() { vec![words::FREE_WHILE_SHOWN.to_owned()] } else { lines }, ..BusyPerson::default() }
}

/// Everyone's words, in the event's order, each with their colour where their times are drawn: the first ten whose times
/// Proton can give, each the first of Proton's calendar colours that none of the account's calendars (`taken`) and no one
/// before them has (`cera_calendar::busy::colours`, the web calendar's rule). `read` is what the core gave for `emails`.
pub fn people(emails: &[String], read: &[BusyTimes], taken: &[String], days: &[Date], zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> Vec<BusyPerson> {
    let found: Vec<Option<&BusyTimes>> = emails.iter().map(|email| read.iter().find(|times| times.email.eq_ignore_ascii_case(email))).collect();
    let drawn = words::drawn(&found.iter().map(|times| times.is_some_and(|times| times.accessible)).collect::<Vec<_>>());
    let colours = words::colours(emails.len(), &crate::calendar::CALENDAR_COLOURS, taken);
    // Each drawn person's blocks on the grid, in their lane (`cera_calendar::busy::blocks`, as GNOME's grid draws them).
    let slots: Vec<(&[Slot], bool)> = found.iter().zip(&drawn).map(|(times, drawn)| (times.map_or(&[][..], |times| times.slots.as_slice()), *drawn)).collect();
    let mut blocks: Vec<Vec<BusyBlock>> = vec![Vec::new(); emails.len()];
    for block in words::blocks(&slots, days, zone) {
        let minutes = |minute: i64| u32::try_from(minute.max(0)).unwrap_or(0);
        blocks[block.person].push(BusyBlock {
            date: days[block.day].strftime("%Y-%m-%d").to_string(),
            start: minutes(block.start),
            end: minutes(block.end),
            lane: u32::try_from(block.lane).unwrap_or(0),
        });
    }
    emails
        .iter()
        .zip(found)
        .zip(drawn.into_iter().zip(colours))
        .zip(blocks)
        .map(|(((email, times), (drawn, colour)), blocks)| {
            let colour = drawn.then_some(colour).filter(|colour| !colour.is_empty());
            // Where their times are drawn they can be hidden and shown again, each person alone.
            let (hide, show) = if colour.is_some() { (words::toggle_words(false).to_owned(), words::toggle_words(true).to_owned()) } else { Default::default() };
            BusyPerson { colour, blocks, hide, show, ..person(email, times, days, zone, clock) }
        })
        .collect()
}

/// Find a Time's line for an event `minutes` long (DESIGN.md, "Busy Times", "Find a Time"): the earliest time, no sooner
/// than `now` (Unix seconds), on the `days` shown and between the working `hours`, at which every invitee whose times
/// were read is free, and so is the person themself: `own` are their own busy slots (`OpenAccount::own_busy_slots`, D-0132) (`cera_calendar::busy::find_a_time`), or why there is none. An invitee with no entry in `read`, or
/// whose times Proton cannot give, counts as unknown. Made from what the core already holds: no request goes to Proton.
pub fn find(emails: &[String], read: &[BusyTimes], own: &[Slot], (minutes, now): (i64, i64), (days, zone, hours): (&[Date], &TimeZone, (u8, u8)), clock: &dyn Fn(Time) -> String) -> FindTime {
    let people: Vec<words::Invitee<'_>> = emails
        .iter()
        .map(|email| match read.iter().find(|times| times.email.eq_ignore_ascii_case(email)) {
            Some(times) => words::Invitee { slots: &times.slots, known: times.accessible },
            None => words::Invitee { slots: &[], known: false },
        })
        .collect();
    let found = words::find_a_time(&words::FindATime { people: &people, own, minutes, from: now, days, zone, hours });
    let said = words::find_words(
        &found,
        zone,
        |day| day.strftime("%a").to_string(),
        |minute| clock(Time::constant(i8::try_from((minute / 60) % 24).unwrap_or(0), i8::try_from(minute % 60).unwrap_or(0), 0, 0)),
    );
    let local = |seconds: i64| jiff::Timestamp::from_second(seconds).map(|at| at.to_zoned(zone.clone()).strftime("%Y-%m-%dT%H:%M").to_string()).unwrap_or_default();
    let (start, end) = match found {
        words::Found::At { start, end, .. } => (local(start), local(end)),
        words::Found::None(_) => Default::default(),
    };
    FindTime { title: words::FIND_A_TIME.to_owned(), said, start, end }
}

fn said(slots: &[Slot], days: &[Date], zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> Vec<String> {
    words::said(
        slots,
        days,
        zone,
        MOST_LINES,
        |day| day.strftime("%a").to_string(),
        |minute| clock(Time::constant(i8::try_from((minute / 60) % 24).unwrap_or(0), i8::try_from(minute % 60).unwrap_or(0), 0, 0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(time: Time) -> String {
        format!("{:02}:{:02}", time.hour(), time.minute())
    }

    #[test]
    fn a_persons_words_say_their_times_their_freedom_or_that_it_is_unknown() {
        let zone = TimeZone::UTC;
        let monday = jiff::civil::date(2027, 1, 4);
        let days = [monday, monday.tomorrow().unwrap()];
        let at = |day: Date, hour: i64| day.to_zoned(zone.clone()).unwrap().timestamp().as_second() + hour * 3600;
        let busy = BusyTimes {
            email: "Anna@example.com".into(),
            accessible: true,
            slots: vec![Slot { start: at(monday, 9), end: at(monday, 10) + 1800, all_day: false }, Slot { start: at(days[1], 0), end: at(days[1], 24), all_day: false }],
        };
        let said = person("Anna@example.com", Some(&busy), &days, &zone, &clock);
        assert_eq!(said.lines, ["Mon 09:00 to 10:30", "Tue all day"]);
        assert_eq!(said.after_answer, "");
        let free = BusyTimes { slots: Vec::new(), ..busy.clone() };
        assert_eq!(person("a", Some(&free), &days, &zone, &clock).lines, [words::FREE_WHILE_SHOWN]);
        let closed = BusyTimes { accessible: false, slots: Vec::new(), ..busy };
        let unknown = person("a", Some(&closed), &days, &zone, &clock);
        assert_eq!((unknown.lines, unknown.after_answer), (vec![words::AVAILABILITY_UNKNOWN.to_owned()], words::AVAILABILITY_UNKNOWN.to_owned()));
        assert_eq!(person("a", None, &days, &zone, &clock), BusyPerson { email: "a".into(), ..BusyPerson::default() }, "not asked about: nothing said");
    }

    #[test]
    fn colours_go_to_those_drawn_each_the_first_none_has() {
        let zone = TimeZone::UTC;
        let days = [jiff::civil::date(2027, 1, 4)];
        let times = |email: &str, accessible| BusyTimes { email: email.into(), accessible, slots: Vec::new() };
        let emails: Vec<String> = ["a@x", "b@x", "c@x"].iter().map(|email| (*email).to_owned()).collect();
        let read = [times("a@x", true), times("b@x", false), times("c@x", true)];
        let taken = vec![crate::calendar::CALENDAR_COLOURS[0].to_owned()];
        let said = people(&emails, &read, &taken, &days, &zone, &clock);
        assert_eq!(said[0].colour.as_deref(), Some(crate::calendar::CALENDAR_COLOURS[1]), "the first the person's calendars have not");
        assert_eq!((said[0].hide.as_str(), said[0].show.as_str()), ("Hide Busy Times", "Show Busy Times"), "drawn: can be hidden, and shown again");
        assert_eq!((said[1].hide.as_str(), said[1].show.as_str()), ("", ""), "not drawn: nothing to hide");
        assert_eq!(said[1].colour, None, "unknown: not drawn, said on their row");
        assert_eq!(said[1].after_answer, words::AVAILABILITY_UNKNOWN);
        assert_eq!(said[2].colour.as_deref(), Some(crate::calendar::CALENDAR_COLOURS[3]), "one colour to each, the unknown one's kept");
    }

    /// Those drawn carry their blocks for the grid, each on its day in their lane; one not drawn carries none.
    #[test]
    fn those_drawn_carry_their_blocks_in_their_lanes() {
        let zone = TimeZone::UTC;
        let monday = jiff::civil::date(2027, 1, 4);
        let days = [monday, monday.tomorrow().unwrap()];
        let at = |day: Date, hour: i64| day.to_zoned(zone.clone()).unwrap().timestamp().as_second() + hour * 3600;
        let emails: Vec<String> = ["a@x", "b@x", "c@x"].iter().map(|email| (*email).to_owned()).collect();
        let read = [
            BusyTimes { email: "a@x".into(), accessible: true, slots: vec![Slot { start: at(monday, 9), end: at(monday, 10), all_day: false }] },
            BusyTimes { email: "b@x".into(), accessible: false, slots: Vec::new() },
            BusyTimes { email: "c@x".into(), accessible: true, slots: vec![Slot { start: at(days[1], 13), end: at(days[1], 14), all_day: false }] },
        ];
        let said = people(&emails, &read, &[], &days, &zone, &clock);
        assert_eq!(said[0].blocks, [BusyBlock { date: "2027-01-04".into(), start: 540, end: 600, lane: 0 }]);
        assert!(said[1].blocks.is_empty());
        assert_eq!(said[2].blocks, [BusyBlock { date: "2027-01-05".into(), start: 780, end: 840, lane: 1 }]);
    }

    #[test]
    fn at_most_eight_lines_are_said() {
        let zone = TimeZone::UTC;
        let first = jiff::civil::date(2027, 1, 4);
        let days: Vec<Date> = (0..7).map(|more| first.checked_add(jiff::ToSpan::days(more)).unwrap()).collect();
        let at = |day: Date, hour: i64| day.to_zoned(zone.clone()).unwrap().timestamp().as_second() + hour * 3600;
        let slots: Vec<Slot> = days.iter().flat_map(|day| [Slot { start: at(*day, 9), end: at(*day, 10), all_day: false }, Slot { start: at(*day, 13), end: at(*day, 14), all_day: false }]).collect();
        let read = BusyTimes { email: "a".into(), accessible: true, slots };
        assert_eq!(person("a", Some(&read), &days, &zone, &clock).lines.len(), MOST_LINES);
    }
}

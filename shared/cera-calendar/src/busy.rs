//! Busy Times (DESIGN.md, "Busy Times"; the overhaul's Decision 5): the times other people are busy, as Proton's busy
//! slots give them (`calendar/v1/{address}/busy-schedule`, WebClients `store/busySlots/`), drawn behind the events of
//! the days shown while the person invites them. Every word, colour and rule is here, so GNOME and the Mac say and
//! draw the same: the four kinds of slot Proton is asked for ([`KINDS`]), a slot's place on a day ([`on_day`]), who is
//! drawn ([`drawn`], at most [`MOST_DRAWN`]), each person's colour ([`colours`]) and the words.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan as _};

/// The four kinds of busy slot Proton keeps apart, each asked for on its own (`BUSY_TIME_SLOT_TYPE`): a timed event
/// starting inside the range asked or before it, and an all-day one starting inside or before. The web calendar asks
/// all four for each person and range, at once (`fetchAttendeeBusySlots`).
pub const KINDS: [u8; 4] = [0, 1, 2, 3];

/// Whether a slot of `kind` is an all-day one ([`KINDS`]: 2 and 3).
pub fn all_day_kind(kind: u8) -> bool {
    kind >= 2
}

/// How many people's busy times are drawn at once, as the web calendar draws (`BUSY_TIME_SLOTS_MAX_ATTENDEES_DISPLAYED`).
pub const MOST_DRAWN: usize = 10;

/// What a person's row says where Proton cannot give their busy times: someone outside Proton, or one who does not
/// share them (the web calendar's words).
pub const AVAILABILITY_UNKNOWN: &str = "Availability unknown";
/// The line of the person's sub-page, and the grid's blocks to a screen reader.
pub const BUSY_TIMES: &str = "Busy Times";
/// One person's busy times shown or hidden on the grid, in their row's menu and their sub-page (the web calendar's
/// "Show busy times" and "Hide busy times" of each participant, `BusyParticipantRow.tsx`), never for all at once.
pub const SHOW_BUSY_TIMES: &str = "Show Busy Times";
pub const HIDE_BUSY_TIMES: &str = "Hide Busy Times";

/// What a person's Show or Hide line says, given whether their busy times are hidden now: the action it does.
pub fn toggle_words(hidden: bool) -> &'static str {
    if hidden { SHOW_BUSY_TIMES } else { HIDE_BUSY_TIMES }
}

/// The sub-page's line while the days shown have no busy time for them.
pub const FREE_WHILE_SHOWN: &str = "Free in the days shown";
/// The sub-page's line while their times are asked.
pub const ASKING: &str = "Asking Proton…";
/// Where busy times are not shown at this width or in this view (Month and Year, or under 600sp): the sub-page says
/// how to see them.
pub const SHOWN_IN_DAY_AND_WEEK: &str = "Shown on the grid in Day and Week";

/// "Show others when I'm busy", a calendar's setting (`MakesUserBusy`), and what it means (the web calendar's
/// `BusySlotsLabelInfo`).
pub const SHOW_OTHERS: &str = "Show others when I\u{2019}m busy";
pub const SHOW_OTHERS_ABOUT: &str = "Others in your organisation see when this calendar\u{2019}s events make you busy, never what they are.";

/// One busy time, as Proton gives it: from `start` to `end` (Unix seconds); an all-day one's are the UTC midnights of its
/// first day and the day after its last, as Proton keeps all-day events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Slot {
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
}

/// The days an all-day slot covers, first and last.
fn all_day_dates(slot: &Slot) -> Option<(Date, Date)> {
    let first = Timestamp::from_second(slot.start).ok()?.to_zoned(TimeZone::UTC).date();
    let last = Timestamp::from_second((slot.end - 1).max(slot.start)).ok()?.to_zoned(TimeZone::UTC).date();
    Some((first, last))
}

/// The busy spans of `slots` on `day` in `zone`, as minutes from its midnight (0 to 1440), each slot cut to the day,
/// overlapping ones joined, in order. An all-day slot covers its days whole.
pub fn on_day(slots: &[Slot], day: Date, zone: &TimeZone) -> Vec<(i64, i64)> {
    let Ok(midnight) = day.to_zoned(zone.clone()) else { return Vec::new() };
    let Ok(next) = day.checked_add(1.day()).and_then(|next| next.to_zoned(zone.clone())) else { return Vec::new() };
    let (from, to) = (midnight.timestamp().as_second(), next.timestamp().as_second());
    let length = (to - from) / 60;
    let mut spans: Vec<(i64, i64)> = Vec::new();
    for slot in slots {
        if slot.all_day {
            if all_day_dates(slot).is_some_and(|(first, last)| first <= day && day <= last) {
                spans.push((0, length));
            }
            continue;
        }
        let (start, end) = (slot.start.max(from), slot.end.min(to));
        if end > start {
            spans.push(((start - from) / 60, ((end - from + 59) / 60).min(length)));
        }
    }
    spans.sort_unstable();
    let mut joined: Vec<(i64, i64)> = Vec::new();
    for (start, end) in spans {
        match joined.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => joined.push((start, end)),
        }
    }
    joined
}

/// Who of the people (in the event's order, each whether Proton can give their times) is drawn: the first
/// [`MOST_DRAWN`] whose times Proton can give, as the web calendar shows them; the others are listed, not drawn.
pub fn drawn(accessible: &[bool]) -> Vec<bool> {
    let mut count = 0;
    accessible
        .iter()
        .map(|can| {
            let shown = *can && count < MOST_DRAWN;
            count += usize::from(shown);
            shown
        })
        .collect()
}

/// A colour for each of `people` from `palette` (Proton's calendar colours), as the web calendar chooses them
/// (`getBusyAttendeesColor`): the first not used by one of the person's calendars (`taken`) nor by a person before;
/// once all are used, round the palette again.
pub fn colours(people: usize, palette: &[&str], taken: &[String]) -> Vec<String> {
    let mut chosen: Vec<String> = Vec::new();
    let mut round = 0;
    for _ in 0..people {
        let free = palette.iter().find(|colour| {
            !taken.iter().any(|used| used.eq_ignore_ascii_case(colour)) && !chosen.iter().any(|used| used.eq_ignore_ascii_case(colour))
        });
        match free {
            Some(colour) => chosen.push((*colour).to_owned()),
            None if !palette.is_empty() => {
                chosen.push(palette[round % palette.len()].to_owned());
                round += 1;
            }
            None => chosen.push(String::new()),
        }
    }
    chosen
}

/// The busy times of one person in the days shown, for their sub-page: "Tue 09:00 to 10:30", "Wed all day", at most
/// `most` of them, each day's spans in order; `day_name` names a day ("Tue"), `clock` a minute of the day ("09:00").
pub fn said(slots: &[Slot], days: &[Date], zone: &TimeZone, most: usize, day_name: impl Fn(Date) -> String, clock: impl Fn(i64) -> String) -> Vec<String> {
    let mut lines = Vec::new();
    for day in days {
        for (start, end) in on_day(slots, *day, zone) {
            let whole = start == 0 && end >= 24 * 60 - 1;
            lines.push(if whole { format!("{} all day", day_name(*day)) } else { format!("{} {} to {}", day_name(*day), clock(start), clock(end)) });
        }
    }
    lines.truncate(most);
    lines
}

/// A busy block on the grid (DESIGN.md, "Busy Times", "On the grid"): the day's index among the days shown, its minutes
/// from the day's midnight, and its person's place among those drawn (the lane, for the edge that tells them apart).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub day: usize,
    pub start: i64,
    pub end: i64,
    pub person: usize,
    pub lane: usize,
}

/// The blocks of the people drawn on `days` in `zone`: for each person in order whose `drawn` is set (their slots
/// beside it), every span of theirs on each day ([`on_day`]), the lane counting only the people drawn. GNOME's grid and
/// the Mac's draw these.
pub fn blocks(people: &[(&[Slot], bool)], days: &[Date], zone: &TimeZone) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lane = 0;
    for (person, (slots, drawn)) in people.iter().enumerate() {
        if !drawn {
            continue;
        }
        for (day, date) in days.iter().enumerate() {
            for (start, end) in on_day(slots, *date, zone) {
                blocks.push(Block { day, start, end, person, lane });
            }
        }
        lane += 1;
    }
    blocks
}

/// A busy block on the grid to a screen reader and in its tooltip: "Anna Berg: busy 09:00 to 10:30".
pub fn block_words(name: &str, start: &str, end: &str) -> String {
    format!("{name}: busy {start} to {end}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(date: Date, hour: i8, minute: i8, zone: &TimeZone) -> i64 {
        date.at(hour, minute, 0, 0).to_zoned(zone.clone()).expect("a time").timestamp().as_second()
    }

    /// A timed slot sits on its day in the zone shown, cut at midnight; slots that overlap join; an all-day slot covers
    /// its days whole (Proton's UTC dates), and the day after its end is free.
    #[test]
    fn a_slot_sits_on_its_days() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let monday = jiff::civil::date(2027, 1, 4);
        let tuesday = jiff::civil::date(2027, 1, 5);
        let slots = [
            Slot { start: at(monday, 9, 0, &zone), end: at(monday, 10, 30, &zone), all_day: false },
            Slot { start: at(monday, 10, 0, &zone), end: at(monday, 11, 0, &zone), all_day: false },
            Slot { start: at(monday, 23, 0, &zone), end: at(tuesday, 1, 0, &zone), all_day: false },
        ];
        assert_eq!(on_day(&slots, monday, &zone), [(540, 660), (1380, 1440)]);
        assert_eq!(on_day(&slots, tuesday, &zone), [(0, 60)]);
        let utc = |date: Date| date.to_zoned(TimeZone::UTC).expect("a day").timestamp().as_second();
        let day_off = [Slot { start: utc(monday), end: utc(tuesday), all_day: true }];
        assert_eq!(on_day(&day_off, monday, &zone), [(0, 1440)]);
        assert!(on_day(&day_off, tuesday, &zone).is_empty(), "the day after is free");
    }

    /// The blocks are each drawn person's spans on each day, the lane counting only those drawn.
    #[test]
    fn blocks_are_each_drawn_persons_spans_in_their_lane() {
        let zone = TimeZone::UTC;
        let monday = jiff::civil::date(2027, 1, 4);
        let tuesday = monday.tomorrow().expect("a day");
        let anna = [Slot { start: at(monday, 9, 0, &zone), end: at(monday, 10, 0, &zone), all_day: false }];
        let bo = [Slot { start: at(tuesday, 13, 0, &zone), end: at(tuesday, 14, 30, &zone), all_day: false }];
        let blocks = blocks(&[(&anna, true), (&[], false), (&bo, true)], &[monday, tuesday], &zone);
        assert_eq!(blocks, [Block { day: 0, start: 540, end: 600, person: 0, lane: 0 }, Block { day: 1, start: 780, end: 870, person: 2, lane: 1 }]);
    }

    /// The first ten people Proton can give times for are drawn; the rest, and those it cannot, are not.
    #[test]
    fn at_most_ten_are_drawn() {
        let mut people = vec![false];
        people.extend([true; 11]);
        let drawn = drawn(&people);
        assert!(!drawn[0], "availability unknown");
        assert_eq!(drawn.iter().filter(|shown| **shown).count(), MOST_DRAWN);
        assert!(!drawn[11], "the eleventh that can be drawn is listed only");
    }

    /// The line says the action it does: Hide while the times are shown, Show once hidden.
    #[test]
    fn the_toggle_says_what_it_does() {
        assert_eq!(toggle_words(false), "Hide Busy Times");
        assert_eq!(toggle_words(true), "Show Busy Times");
    }

    /// Each person gets a colour none of the person's calendars has and no one before them has, then the palette again.
    #[test]
    fn colours_are_the_calendars_left() {
        let palette = ["#a", "#b", "#c"];
        assert_eq!(colours(2, &palette, &["#A".to_owned()]), ["#b", "#c"]);
        assert_eq!(colours(4, &palette, &[]), ["#a", "#b", "#c", "#a"]);
    }

    /// A person's sub-page says their busy times in the days shown, whole days as "all day".
    #[test]
    fn busy_times_are_said_by_day() {
        let zone = TimeZone::UTC;
        let monday = jiff::civil::date(2027, 1, 4);
        let slots = [
            Slot { start: at(monday, 9, 0, &zone), end: at(monday, 10, 30, &zone), all_day: false },
            Slot { start: at(monday.tomorrow().expect("a day"), 0, 0, &zone), end: at(monday, 0, 0, &zone) + 2 * 86_400, all_day: true },
        ];
        let days = [monday, monday.tomorrow().expect("a day")];
        let clock = |minute: i64| format!("{:02}:{:02}", minute / 60, minute % 60);
        let said = said(&slots, &days, &zone, 5, |day| day.strftime("%a").to_string(), clock);
        assert_eq!(said, ["Mon 09:00 to 10:30", "Tue all day"]);
    }
}

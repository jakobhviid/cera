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

/// One invited person as Find a Time sees them: their busy slots as Proton gave them, and whether Proton could give them
/// at all (`known`). Someone whose times are not known (outside Proton, not sharing, beyond the ten asked, not read yet)
/// is counted, never guessed free or busy.
#[derive(Clone, Copy, Debug)]
pub struct Invitee<'a> {
    pub slots: &'a [Slot],
    pub known: bool,
}

/// What Find a Time is asked (DESIGN.md, "Busy Times", "Find a Time"): the earliest start, no sooner than `from` (Unix
/// seconds), on the `days` shown, between `hours` (the working day's first and last hour, 8 and 18), for an event
/// `minutes` long, at which every invitee whose times are known is free, and so is the person themself: `own` are their
/// own busy slots (the events of their calendars that make them busy, from the store), counted like an invitee's
/// (D-0132).
#[derive(Clone, Copy, Debug)]
pub struct FindATime<'a> {
    pub people: &'a [Invitee<'a>],
    pub own: &'a [Slot],
    pub minutes: i64,
    pub from: i64,
    pub days: &'a [Date],
    pub zone: &'a TimeZone,
    pub hours: (u8, u8),
}

/// Why no time is found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoTime {
    /// No one's times are known (or no one is invited): nothing to find a time from.
    Unknown,
    /// The event is longer than the working day.
    TooLong,
    /// In the days shown, between the hours, and from `from` on, there is no time all whose times are known are free.
    Busy,
}

/// The answer: a start and an end (Unix seconds) and how many invitees' times are not known (free or not is said of
/// the rest only), or why there is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    At { start: i64, end: i64, unknown: usize },
    None(NoTime),
}

/// Rounds a time up to a whole five minutes.
fn five_up(seconds: i64) -> i64 {
    (seconds + 299).div_euclid(300) * 300
}

/// The earliest time all invited whose busy times are known are free (DESIGN.md, "Find a Time"): from the busy slots
/// already held, no request more. Each day shown is searched in order between the working hours, no sooner than
/// `from`, for the first gap of the event's length among the joined busy spans of everyone known and of the person's
/// own events (`ask.own`); an all-day busy time
/// takes its day; a start is a whole five minutes.
pub fn find_a_time(ask: &FindATime<'_>) -> Found {
    let known: Vec<&Invitee<'_>> = ask.people.iter().filter(|person| person.known).collect();
    if known.is_empty() {
        return Found::None(NoTime::Unknown);
    }
    let unknown = ask.people.len() - known.len();
    let (first, last) = (i64::from(ask.hours.0), i64::from(ask.hours.1));
    if ask.minutes <= 0 || ask.minutes > (last - first) * 60 {
        return Found::None(NoTime::TooLong);
    }
    let at = |day: Date, hour: i64| -> Option<i64> {
        let (hour, extra) = if hour >= 24 { (0, 1) } else { (hour, 0) };
        let day = if extra == 1 { day.checked_add(1.day()).ok()? } else { day };
        Some(day.at(i8::try_from(hour).ok()?, 0, 0, 0).to_zoned(ask.zone.clone()).ok()?.timestamp().as_second())
    };
    for day in ask.days {
        let (Some(opens), Some(closes)) = (at(*day, first), at(*day, last)) else { continue };
        let all_day = known.iter().flat_map(|person| person.slots.iter()).chain(ask.own).any(|slot| slot.all_day && all_day_dates(slot).is_some_and(|(from, to)| from <= *day && *day <= to));
        if all_day {
            continue;
        }
        let mut busy: Vec<(i64, i64)> = known
            .iter()
            .flat_map(|person| person.slots.iter())
            .chain(ask.own)
            .filter(|slot| !slot.all_day && slot.end > opens && slot.start < closes)
            .map(|slot| (slot.start, slot.end))
            .collect();
        busy.sort_unstable();
        let mut start = five_up(opens.max(ask.from));
        for (from, to) in busy {
            if from >= start + ask.minutes * 60 {
                break;
            }
            start = start.max(five_up(to));
        }
        if start + ask.minutes * 60 <= closes {
            return Found::At { start, end: start + ask.minutes * 60, unknown };
        }
    }
    Found::None(NoTime::Busy)
}

/// What the Find a Time line says under its words (the person chooses by reading it; pressing it does what it says):
/// the time found, "Tue 09:00 to 10:30", and where some invitees' times are not known, "· Availability unknown for 2
/// people"; or why there is none. `day_name` names the day ("Tue"), `clock` a time of day ("09:00"), both of the zone
/// shown.
pub fn find_words(found: &Found, zone: &TimeZone, day_name: impl Fn(Date) -> String, clock: impl Fn(i64) -> String) -> String {
    match found {
        Found::At { start, end, unknown } => {
            let (Ok(from), Ok(to)) = (Timestamp::from_second(*start), Timestamp::from_second(*end)) else { return String::new() };
            let (from, to) = (from.to_zoned(zone.clone()), to.to_zoned(zone.clone()));
            let minutes = |at: &jiff::Zoned| i64::from(at.hour()) * 60 + i64::from(at.minute());
            let time = format!("{} {} to {}", day_name(from.date()), clock(minutes(&from)), clock(minutes(&to)));
            match unknown {
                0 => time,
                1 => format!("{time} \u{b7} {AVAILABILITY_UNKNOWN} for 1 person"),
                more => format!("{time} \u{b7} {AVAILABILITY_UNKNOWN} for {more} people"),
            }
        }
        Found::None(NoTime::Unknown) => format!("{AVAILABILITY_UNKNOWN} for everyone invited"),
        Found::None(NoTime::TooLong) => FIND_TOO_LONG.to_owned(),
        Found::None(NoTime::Busy) => FIND_NONE.to_owned(),
    }
}

/// The line's title, in the event's pane and popover.
pub const FIND_A_TIME: &str = "Find a Time";
/// Why no time is found: the event is longer than the working day; or everyone known is busy in the days shown.
pub const FIND_TOO_LONG: &str = "Longer than the working day";
pub const FIND_NONE: &str = "No time in the days shown is free for everyone";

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

    fn find<'a>(people: &'a [Invitee<'a>], days: &'a [Date], from: i64, minutes: i64, zone: &'a TimeZone) -> Found {
        find_a_time(&FindATime { people, own: &[], minutes, from, days, zone, hours: (8, 18) })
    }

    /// No one busy: the first hour of the working day, or the first five minutes from `from` that are inside it.
    #[test]
    fn find_a_time_with_no_one_busy_is_the_start_of_the_day() {
        let zone = TimeZone::UTC;
        let monday = jiff::civil::date(2027, 1, 4);
        let days = [monday, monday.tomorrow().expect("a day")];
        let people = [Invitee { slots: &[], known: true }, Invitee { slots: &[], known: true }];
        let long_ago = at(monday, 0, 0, &zone) - 86_400 * 30;
        assert_eq!(find(&people, &days, long_ago, 60, &zone), Found::At { start: at(monday, 8, 0, &zone), end: at(monday, 9, 0, &zone), unknown: 0 });
        assert_eq!(find(&people, &days, at(monday, 10, 2, &zone), 30, &zone), Found::At { start: at(monday, 10, 5, &zone), end: at(monday, 10, 35, &zone), unknown: 0 }, "no sooner than now, in whole five minutes");
        assert_eq!(find(&people, &days, at(monday, 17, 40, &zone), 30, &zone), Found::At { start: at(days[1], 8, 0, &zone), end: at(days[1], 8, 30, &zone), unknown: 0 }, "the day's end passed: the next day");
    }

    /// The person's own busy events count like an invitee's (D-0132): a time clashing with one is not offered, a
    /// whole day taken by an all-day one is passed, and with no one's times known there is still nothing to find from.
    #[test]
    fn find_a_time_counts_the_organisers_own_events() {
        let zone = TimeZone::UTC;
        let monday = jiff::civil::date(2027, 1, 4);
        let tuesday = monday.tomorrow().expect("a day");
        let days = [monday, tuesday];
        let long_ago = at(monday, 0, 0, &zone) - 86_400 * 30;
        let people = [Invitee { slots: &[], known: true }];
        let own = [Slot { start: at(monday, 8, 0, &zone), end: at(monday, 9, 30, &zone), all_day: false }];
        let ask = |own: &[Slot], people: &[Invitee<'_>]| find_a_time(&FindATime { people, own, minutes: 60, from: long_ago, days: &days, zone: &zone, hours: (8, 18) });
        assert_eq!(ask(&own, &people), Found::At { start: at(monday, 9, 30, &zone), end: at(monday, 10, 30, &zone), unknown: 0 }, "not while the organiser is busy");
        assert_eq!(ask(&[], &people), Found::At { start: at(monday, 8, 0, &zone), end: at(monday, 9, 0, &zone), unknown: 0 }, "free with no event of their own");
        let utc = |date: Date| date.to_zoned(TimeZone::UTC).expect("a day").timestamp().as_second();
        let day_off = [Slot { start: utc(monday), end: utc(tuesday), all_day: true }];
        assert_eq!(ask(&day_off, &people), Found::At { start: at(tuesday, 8, 0, &zone), end: at(tuesday, 9, 0, &zone), unknown: 0 }, "an all-day event takes its day");
        assert_eq!(ask(&own, &[Invitee { slots: &[], known: false }]), Found::None(NoTime::Unknown), "the organiser's events alone find no time to offer");
    }

    /// The earliest gap of the event's length among everyone's busy times, joined; a gap too short is passed over.
    #[test]
    fn find_a_time_is_the_first_gap_all_fit() {
        let zone = TimeZone::UTC;
        let monday = jiff::civil::date(2027, 1, 4);
        let slot = |from: (i8, i8), to: (i8, i8)| Slot { start: at(monday, from.0, from.1, &zone), end: at(monday, to.0, to.1, &zone), all_day: false };
        let anna = [slot((8, 0), (9, 30)), slot((10, 0), (11, 0))];
        let bo = [slot((9, 0), (10, 15))];
        let people = [Invitee { slots: &anna, known: true }, Invitee { slots: &bo, known: true }];
        let long_ago = at(monday, 0, 0, &zone);
        // 8:00 to 11:00 is taken by one or the other; 11:00 is the first hour free for both.
        assert_eq!(find(&people, &[monday], long_ago, 60, &zone), Found::At { start: at(monday, 11, 0, &zone), end: at(monday, 12, 0, &zone), unknown: 0 });
        // A shorter event has no earlier gap: Anna is busy from 10:00 to 11:00, joined with Bo's.
        assert_eq!(find(&people, &[monday], long_ago, 15, &zone), Found::At { start: at(monday, 11, 0, &zone), end: at(monday, 11, 15, &zone), unknown: 0 });
        // A gap between two busy times is used when the event fits in it.
        let gap = [slot((8, 0), (9, 0)), slot((9, 45), (12, 0))];
        let people = [Invitee { slots: &gap, known: true }];
        assert_eq!(find(&people, &[monday], long_ago, 45, &zone), Found::At { start: at(monday, 9, 0, &zone), end: at(monday, 9, 45, &zone), unknown: 0 });
        assert_eq!(find(&people, &[monday], long_ago, 46, &zone), Found::At { start: at(monday, 12, 0, &zone), end: at(monday, 12, 46, &zone), unknown: 0 });
    }

    /// Everyone busy the whole working day, or an all-day busy time: the day is passed; none free in the days shown says so.
    #[test]
    fn find_a_time_says_when_no_day_has_room() {
        let zone = TimeZone::UTC;
        let monday = jiff::civil::date(2027, 1, 4);
        let tuesday = monday.tomorrow().expect("a day");
        let utc = |date: Date| date.to_zoned(TimeZone::UTC).expect("a day").timestamp().as_second();
        let all_monday = [Slot { start: utc(monday), end: utc(tuesday), all_day: true }];
        let tuesday_busy = [Slot { start: at(tuesday, 7, 0, &zone), end: at(tuesday, 19, 0, &zone), all_day: false }];
        let people = [Invitee { slots: &all_monday, known: true }, Invitee { slots: &tuesday_busy, known: true }];
        let long_ago = at(monday, 0, 0, &zone);
        assert_eq!(find(&people, &[monday, tuesday], long_ago, 30, &zone), Found::None(NoTime::Busy));
        let wednesday = tuesday.tomorrow().expect("a day");
        assert_eq!(find(&people, &[monday, tuesday, wednesday], long_ago, 30, &zone), Found::At { start: at(wednesday, 8, 0, &zone), end: at(wednesday, 8, 30, &zone), unknown: 0 }, "the first day with room");
    }

    /// Someone whose times are not known is counted and never blocks; if no one's are known there is nothing to find; an
    /// event longer than the working day fits no day.
    #[test]
    fn find_a_time_counts_those_whose_times_are_unknown() {
        let zone = TimeZone::UTC;
        let monday = jiff::civil::date(2027, 1, 4);
        let long_ago = at(monday, 0, 0, &zone);
        let busy = [Slot { start: at(monday, 8, 0, &zone), end: at(monday, 9, 0, &zone), all_day: false }];
        let people = [Invitee { slots: &busy, known: true }, Invitee { slots: &[], known: false }, Invitee { slots: &[], known: false }];
        assert_eq!(find(&people, &[monday], long_ago, 60, &zone), Found::At { start: at(monday, 9, 0, &zone), end: at(monday, 10, 0, &zone), unknown: 2 });
        let nobody = [Invitee { slots: &[], known: false }];
        assert_eq!(find(&nobody, &[monday], long_ago, 60, &zone), Found::None(NoTime::Unknown));
        assert_eq!(find(&[], &[monday], long_ago, 60, &zone), Found::None(NoTime::Unknown), "no one invited");
        assert_eq!(find(&people, &[monday], long_ago, 11 * 60, &zone), Found::None(NoTime::TooLong));
    }

    /// The line says the time found with the count of those not known, or why none.
    #[test]
    fn find_a_time_is_said_in_words() {
        let zone = TimeZone::UTC;
        let monday = jiff::civil::date(2027, 1, 4);
        let clock = |minute: i64| format!("{:02}:{:02}", minute / 60, minute % 60);
        let day = |date: Date| date.strftime("%a").to_string();
        let found = Found::At { start: at(monday, 9, 0, &zone), end: at(monday, 10, 30, &zone), unknown: 0 };
        assert_eq!(find_words(&found, &zone, day, clock), "Mon 09:00 to 10:30");
        let found = Found::At { start: at(monday, 9, 0, &zone), end: at(monday, 10, 30, &zone), unknown: 1 };
        assert_eq!(find_words(&found, &zone, day, clock), "Mon 09:00 to 10:30 \u{b7} Availability unknown for 1 person");
        let found = Found::At { start: at(monday, 9, 0, &zone), end: at(monday, 10, 30, &zone), unknown: 3 };
        assert_eq!(find_words(&found, &zone, day, clock), "Mon 09:00 to 10:30 \u{b7} Availability unknown for 3 people");
        assert_eq!(find_words(&Found::None(NoTime::Busy), &zone, day, clock), "No time in the days shown is free for everyone");
        assert_eq!(find_words(&Found::None(NoTime::TooLong), &zone, day, clock), "Longer than the working day");
        assert_eq!(find_words(&Found::None(NoTime::Unknown), &zone, day, clock), "Availability unknown for everyone invited");
    }
}

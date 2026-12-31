//! The design's tables (docs/design/typed-times.md, "Examples" and "Several readings") as tests, at its moment:
//! Wednesday 30 December 2026, 15:00, in Copenhagen, on a 24-hour clock, dates day first and weeks from Monday.

use super::*;
use jiff::civil::date;
use jiff::tz::TimeZone;

fn zone() -> TimeZone {
    TimeZone::get("Europe/Copenhagen").expect("a zone")
}

fn moment(text: &str) -> Zoned {
    format!("{text}[Europe/Copenhagen]").parse().expect("a moment")
}

/// The design's moment.
fn now() -> Zoned {
    date(2026, 12, 30).at(15, 0, 0, 0).to_zoned(zone()).expect("a time")
}

/// Snooze's field: 09:00 where no hour is said, two minutes at the soonest.
fn snooze(now: &Zoned) -> How<'_> {
    How { now, twelve_hour: false, day_first: true, week_start: Weekday::Monday, field: Field::Time, hour: Time::constant(9, 0, 0, 0), soonest: 2 }
}

fn shown(read: &Read) -> Vec<String> {
    read.readings.iter().map(|reading| reading.at.strftime("%Y-%m-%d %H:%M").to_string()).collect()
}

fn read_with(text: &str, how: &How) -> Vec<String> {
    shown(&read(text, how))
}

fn at(text: &str) -> Vec<String> {
    let now = now();
    read_with(text, &snooze(&now))
}

/// Every text in `texts` reads as `expected`.
fn each(texts: &[&str], expected: &[&str]) {
    for text in texts {
        assert_eq!(at(text), expected, "{text:?}");
    }
}

/// The table "Examples", the readings of each text (Proton's rows and the plan are `cera_core::times`').
#[test]
fn the_examples_read_as_the_design_says() {
    each(&["2027-01-01 14:00", "1/1-27 14.00", "01-01-2027 kl. 14", "2027-01-01T14:00", "2027-01-01T14:00:00", "2027-01-01 14"], &["2027-01-01 14:00"]);
    each(&["9am", "kl. 9.00", "9 am", "9:00"], &["2026-12-31 09:00"]);
    each(&["9"], &["2026-12-31 09:00", "2026-12-30 21:00", "2027-01-09 09:00"]);
    each(&["14"], &["2026-12-31 14:00", "2027-01-14 09:00"]);
    each(&["5 days", "in 5 days", "5d", "5 dage", "om 5 dage"], &["2027-01-04 09:00", "2027-01-04 15:00"]);
    each(&["2 hours", "2h", "two hours", "2 timer", "om 2 timer", "2t", "to timer", "in 2 hours"], &["2026-12-30 17:00"]);
    each(&["1 week", "1w", "1 uge", "en uge", "om en uge", "a week"], &["2027-01-06 09:00", "2027-01-06 15:00"]);
    each(&["90 min", "1.5 hours", "halvanden time", "1,5 t", "1h30"], &["2026-12-30 16:30"]);
    each(&["3 months", "3 måneder", "om 3 mdr"], &["2027-03-30 09:00", "2027-03-30 15:00"]);
    each(&["friday", "fri", "fredag", "på fredag", "fre", "on friday", "this friday", "denne fredag"], &["2027-01-01 09:00"]);
    each(&["friday 9", "fredag kl. 9", "fredag 9"], &["2027-01-01 09:00", "2027-01-01 21:00"]);
    each(&["fri 14:30", "fredag 14.30", "14:30 friday", "fredag kl 14.30"], &["2027-01-01 14:30"]);
    each(&["next friday", "næste fredag"], &["2027-01-08 09:00", "2027-01-01 09:00"]);
    each(&["tuesday next week", "tirsdag i næste uge"], &["2027-01-05 09:00"]);
    each(&["3/4"], &["2027-04-03 09:00", "2027-03-04 09:00"]);
    each(&["half past 2", "halv 3", "halv tre"], &["2026-12-31 14:30", "2026-12-31 02:30"]);
    each(&["quarter past 8", "kvart over 8"], &["2026-12-31 08:15", "2026-12-30 20:15"]);
    each(&["week 2", "uge 2", "i uge 2", "wk 2"], &["2027-01-11 09:00"]);
    each(&["friday week 2", "fredag i uge 2", "fredag uge 2"], &["2027-01-15 09:00"]);
    each(&["tonight", "i aften"], &["2026-12-30 19:00"]);
    each(&["friday afternoon", "fredag eftermiddag"], &["2027-01-01 13:00"]);
    each(&["monday morning", "mandag morgen"], &["2027-01-04 09:00"]);
    each(&["next month", "næste måned"], &["2027-01-01 09:00"]);
    each(&["weekend", "i weekenden", "this weekend"], &["2027-01-02 09:00"]);
    each(&["1430", "kl 1430"], &["2026-12-31 14:30"]);
    each(&["tomorow", "i mogren"], &["2026-12-31 09:00"]);
    each(&["firday 14", "fredga 14"], &["2027-01-01 14:00"]);
    each(&["frid", "fred"], &["2027-01-01 09:00"]);
    each(&["today 8", "i dag 8"], &["2026-12-30 20:00"]);
    // Read, and cannot be done: kept, the only reading, for the row that says why.
    each(&["today 08:00", "i dag kl. 08.00"], &["2026-12-30 08:00"]);
    each(&["2026-12-01"], &["2026-12-01 09:00"]);
    each(&["yesterday", "i går"], &["2026-12-29 09:00"]);
    // By name only, in the level: no reading here.
    for text in ["tom", "w", "custom", ""] {
        assert!(at(text).is_empty(), "{text:?}");
    }
}

/// What it does not read gives no reading, and says why where it can.
#[test]
fn what_it_does_not_read_says_why() {
    let now = now();
    let why = |text: &str| read(text, &snooze(&now)).unread;
    assert_eq!(why("31/2"), Some(Unread::NotADate { day: 31, month: 2 }));
    assert_eq!(why("31. februar"), Some(Unread::NotADate { day: 31, month: 2 }));
    assert_eq!(why("thursday 1 january 2027"), Some(Unread::Mismatch { date: date(2027, 1, 1) }));
    for text in [
        "friday 25:00",
        "call friday",
        "fredag med Anna",
        "13pm",
        "12-13",
        "friday 9 for 2 hours",
        "9am EST",
        "2027-01-01T14:00Z",
        "2027-01-01T14:00+01:00",
        "påske",
        "christmas",
        "half 2",
        "1 week friday",
        "tomorrow friday",
        "friday 9 10",
        "every friday",
        "2 hours 14:00",
        "to",
        "time",
        "i",
        "om",
        "fem",
        "ti",
        "a b c d e f g h i",
        &"9".repeat(61),
    ] {
        let read = read(text, &snooze(&now));
        assert!(read.readings.is_empty(), "{text:?} gave {:?}", shown(&read));
        assert_eq!(read.unread, Some(Unread::Nothing), "{text:?}");
    }
    assert_eq!(read("", &snooze(&now)), Read::default(), "nothing typed, nothing said");
    assert_eq!(read("   ", &snooze(&now)), Read::default());
}

/// "jul" is July here ("Holidays" are not read): a month's name alone is its first day.
#[test]
fn a_month_alone_is_its_first_day_and_holidays_are_months_or_nothing() {
    assert_eq!(at("march"), ["2027-03-01 09:00"]);
    assert_eq!(at("marts"), ["2027-03-01 09:00"]);
    assert_eq!(at("mar"), ["2027-03-01 09:00"]);
    assert_eq!(at("sept"), ["2027-09-01 09:00"]);
    assert_eq!(at("may"), ["2027-05-01 09:00"]);
    assert_eq!(at("march 2028"), ["2028-03-01 09:00"]);
}

/// The table "Several readings", on a 24-hour and a 12-hour clock, day first and month first, weeks from Monday and
/// from Sunday; the order does not change with the hour.
#[test]
fn several_readings_in_their_fixed_order() {
    let now = now();
    let twelve = How { twelve_hour: true, ..snooze(&now) };
    let month_first = How { day_first: false, ..snooze(&now) };
    let sunday = How { week_start: Weekday::Sunday, ..snooze(&now) };
    // A bare hour 1 to 12: as written on a 24-hour clock; on a 12-hour clock 1 to 6 the afternoon, 7 to 11 the morning.
    assert_eq!(read_with("fredag 9", &twelve), ["2027-01-01 09:00", "2027-01-01 21:00"]);
    assert_eq!(at("fredag 3"), ["2027-01-01 03:00", "2027-01-01 15:00"]);
    assert_eq!(read_with("fredag 3", &twelve), ["2027-01-01 15:00", "2027-01-01 03:00"]);
    assert_eq!(at("kl. 3"), ["2026-12-31 03:00", "2026-12-31 15:00"], "a clock marked: no day of the month");
    assert_eq!(read_with("kl. 3", &twelve), ["2026-12-31 15:00", "2026-12-31 03:00"]);
    // A spoken clock time: 1 to 6 the afternoon, 7 to 12 the morning, on either clock.
    assert_eq!(read_with("halv 3", &twelve), ["2026-12-31 14:30", "2026-12-31 02:30"]);
    assert_eq!(at("kvart i 4"), ["2026-12-30 15:45", "2026-12-31 03:45"]);
    assert_eq!(at("tyve i 4"), ["2026-12-30 15:40", "2026-12-31 03:40"]);
    assert_eq!(at("ten past 3"), ["2026-12-30 15:10", "2026-12-31 03:10"]);
    assert_eq!(at("ti over 3"), ["2026-12-30 15:10", "2026-12-31 03:10"]);
    assert_eq!(at("twenty to 4"), ["2026-12-30 15:40", "2026-12-31 03:40"]);
    assert_eq!(at("quarter to 4"), ["2026-12-30 15:45", "2026-12-31 03:45"]);
    // A numeric date both ways round, the locale's order first.
    assert_eq!(read_with("3/4", &month_first), ["2027-03-04 09:00", "2027-04-03 09:00"]);
    assert_eq!(at("13/4"), ["2027-04-13 09:00"], "only one order is a date");
    assert_eq!(at("4/13"), ["2027-04-13 09:00"]);
    assert_eq!(at("3/3"), ["2027-03-03 09:00"], "both orders one date: one reading");
    // Two choices multiply, the first choice's readings first.
    assert_eq!(at("3/4 9"), ["2027-04-03 09:00", "2027-04-03 21:00", "2027-03-04 09:00", "2027-03-04 21:00"]);
    // "next friday" in a week from Sunday: the week after this one is 3 to 9 January, its Friday the 8th as well.
    assert_eq!(read_with("next friday", &sunday), ["2027-01-08 09:00", "2027-01-01 09:00"]);
    assert_eq!(read_with("next week", &sunday), ["2027-01-03 09:00"], "the next week's first day");
    assert_eq!(at("next week"), ["2027-01-04 09:00"]);
    // Four digits alone: the clock, then the year.
    assert_eq!(at("2027"), ["2026-12-30 20:27", "2027-01-01 09:00"]);
    assert_eq!(at("2099"), ["2099-01-01 09:00"], "no clock 20:99");
    // The order does not change with the hour: at 08:00, "9" is this morning first; at 22:00 tomorrow morning first.
    let morning = date(2026, 12, 30).at(8, 0, 0, 0).to_zoned(zone()).expect("a time");
    assert_eq!(read_with("9", &snooze(&morning)), ["2026-12-30 09:00", "2026-12-30 21:00", "2027-01-09 09:00"]);
    let late = date(2026, 12, 30).at(22, 0, 0, 0).to_zoned(zone()).expect("a time");
    assert_eq!(read_with("9", &snooze(&late)), ["2026-12-31 09:00", "2026-12-31 21:00", "2027-01-09 09:00"]);
    // Danish "middag": noon first, the evening meal second.
    assert_eq!(at("fredag middag"), ["2027-01-01 12:00", "2027-01-01 18:00"]);
    let middag = read("fredag middag", &snooze(&now));
    assert_eq!(middag.readings[1].took, [Took::Supper]);
}

/// The parts of the day in both languages, alone, with a day and with a bare hour.
#[test]
fn the_parts_of_the_day() {
    each(&["morning", "morgen"], &["2026-12-31 09:00"]);
    each(&["tomorrow morning", "i morgen morgen", "i morgen formiddag"][..2], &["2026-12-31 09:00"]);
    assert_eq!(at("i morgen formiddag"), ["2026-12-31 10:00"]);
    each(&["friday noon", "fredag frokost", "friday lunch", "fredag 12:00"], &["2027-01-01 12:00"]);
    each(&["evening", "aften", "this evening"], &["2026-12-30 19:00"]);
    each(&["i nat", "night", "nat"], &["2026-12-30 22:00"]);
    each(&["7 in the evening", "kl. 7 om aftenen", "7 om aftenen", "tonight 7"], &["2026-12-30 19:00"]);
    each(&["fredag kl. 7 om morgenen", "friday 7 in the morning"], &["2027-01-01 07:00"]);
    each(&["fredag kl. 3 om eftermiddagen", "friday 3 in the afternoon"], &["2027-01-01 15:00"]);
    each(&["midnight", "midnat"], &["2026-12-31 00:00"]);
    each(&["noon", "middag"][..1], &["2026-12-31 12:00"]);
    // A part of the day for Schedule Send: morning is its own hour.
    let now = now();
    let schedule = How { hour: Time::constant(8, 0, 0, 0), ..snooze(&now) };
    assert_eq!(read_with("friday morning", &schedule), ["2027-01-01 08:00"]);
    assert_eq!(read_with("friday", &schedule), ["2027-01-01 08:00"]);
}

/// A span and a time together, with leeway, in either order (the maintainer, 2026-12-30).
#[test]
fn a_span_and_a_time_with_leeway() {
    each(
        &["3 days at 10", "3 days, 10", "3 days 10", "10 in 3 days", "om 3 dage kl. 10", "3 dage, 10", "3 dage kl 10", "kl. 10 om 3 dage"],
        &["2027-01-02 10:00", "2027-01-02 22:00"],
    );
    each(&["in 3 days at 10am", "3 days 10:00"], &["2027-01-02 10:00"]);
    assert!(at("1 week friday").is_empty(), "a span and a weekday name two days");
    assert!(at("2 hours 10").is_empty(), "a span of hours is from now, to the minute: no time beside it");
}

/// Every span unit in both languages, exact for hours and minutes and the calendar's for the rest.
#[test]
fn spans_in_both_languages() {
    each(&["an hour", "en time", "1 hour", "1 time", "et døgn"][..4], &["2026-12-30 16:00"]);
    each(&["et døgn", "24 hours"], &["2026-12-31 15:00"]);
    each(&["half an hour", "en halv time", "30 min", "30m"], &["2026-12-30 15:30"]);
    each(&["et kvarter", "15 minutter"], &["2026-12-30 15:15"]);
    each(&["a couple of days", "et par dage", "2 days"], &["2027-01-01 09:00", "2027-01-01 15:00"]);
    each(&["1 year", "et år", "1 år"], &["2027-12-30 09:00", "2027-12-30 15:00"]);
    // A month on from the 31st is the next month's last day.
    let last = date(2027, 1, 31).at(15, 0, 0, 0).to_zoned(zone()).expect("a time");
    assert_eq!(read_with("1 month", &snooze(&last)), ["2027-02-28 09:00", "2027-02-28 15:00"]);
    // The hour it is now, to the minute.
    let odd = date(2026, 12, 30).at(15, 7, 42, 0).to_zoned(zone()).expect("a time");
    assert_eq!(read_with("2 hours", &snooze(&odd)), ["2026-12-30 17:07"]);
    assert_eq!(read_with("1 day", &snooze(&odd)), ["2026-12-31 09:00", "2026-12-31 15:07"]);
}

/// ISO 8601 in every form the design lists, one reading each.
#[test]
fn iso_8601_is_read_exactly() {
    each(&["2027-01-01", "20270101"], &["2027-01-01 09:00"]);
    each(&["2027-W02", "2027-w02"], &["2027-01-11 09:00"]);
    each(&["2027-W02-5"], &["2027-01-15 09:00"]);
    each(&["2027-01-01 9", "2027-01-01 09:00"], &["2027-01-01 09:00"]);
    each(&["2027-01-01T21:30"], &["2027-01-01 21:30"]);
    let read = read("2027-01-01 14:00", &snooze(&now()));
    assert!(read.readings[0].year, "a year typed is shown");
    assert_eq!(at("2027-02-30"), Vec::<String>::new());
    assert_eq!(super::read("2027-02-30", &snooze(&now())).unread, Some(Unread::NotADate { day: 30, month: 2 }));
}

/// The calendar: the clocks going forward and back in Copenhagen (a span of hours exact, a span of days keeping the
/// clock), a time that does not exist, the new year, 29 February, ISO week 53 and week 1, a week that has passed.
#[test]
fn the_calendar_and_the_clocks() {
    let spring = moment("2027-03-27T22:30:00+01:00");
    assert_eq!(read_with("tomorrow 9", &snooze(&spring)), ["2027-03-28 09:00", "2027-03-28 21:00"], "the clock kept");
    assert_eq!(read_with("12 hours", &snooze(&spring)), ["2027-03-28 11:30"], "twelve hours exact: an hour is lost");
    assert_eq!(read_with("1 day", &snooze(&spring)), ["2027-03-28 09:00", "2027-03-28 22:30"], "a day keeps the clock");
    assert_eq!(read_with("tomorrow 2:30", &snooze(&spring))[0], "2027-03-28 03:30", "02:30 does not exist that night: the next time that does");
    let autumn = moment("2027-10-30T22:30:00+02:00");
    assert_eq!(read_with("12 hours", &snooze(&autumn)), ["2027-10-31 09:30"], "an hour is gained");
    let twice = read("tomorrow 2:30", &snooze(&autumn));
    assert_eq!(twice.readings[0].at.offset(), jiff::tz::offset(2), "a time that comes twice is the first");
    // The new year, from its last evening.
    let eve = moment("2026-12-31T22:30:00+01:00");
    assert_eq!(read_with("friday 9", &snooze(&eve)), ["2027-01-01 09:00", "2027-01-01 21:00"]);
    assert_eq!(read_with("tomorrow 14:00", &snooze(&eve)), ["2027-01-01 14:00"]);
    // 29 February waits for the leap year.
    assert_eq!(at("29/2"), ["2028-02-29 09:00"]);
    assert_eq!(at("29 february 2027"), Vec::<String>::new());
    // ISO week 53 holds today (2026 has 53 weeks); week 1 of 2027 begins 4 January; a week passed is next year's.
    assert_eq!(at("week 53"), ["2026-12-28 09:00"], "this week's Monday has passed: read, and cannot be done");
    assert_eq!(at("friday week 53"), ["2027-01-01 09:00"]);
    assert_eq!(at("week 1"), ["2027-01-04 09:00"]);
    assert_eq!(at("week 52"), ["2027-12-27 09:00"], "2026's week 52 has passed");
    assert_eq!(at("week 53 2027"), Vec::<String>::new(), "2027 has 52 weeks");
}

/// Half-typed text reads as what it would be if the person stopped there, so the rows hold still while a word is
/// finished; every prefix of three letters or more of a weekday reads the same.
#[test]
fn half_typed_words_keep_their_reading() {
    for word in ["friday", "fredag", "torsdag", "thursday"] {
        let whole = at(word);
        for end in 3..=word.len() {
            assert_eq!(at(&word[..end]), whole, "{:?}", &word[..end]);
        }
    }
    each(&["tor", "tors", "thur"], &["2026-12-31 09:00"]);
    each(&["2 h", "2 ti", "2 tim", "2 ho", "2 hou"], &["2026-12-30 17:00"]);
    each(&["3 da", "3 d", "3 dag"], &["2027-01-02 09:00", "2027-01-02 15:00"]);
    each(&["1 w", "1 we", "1 u", "1 ug"], &["2027-01-06 09:00", "2027-01-06 15:00"]);
    each(&["2 må", "2 mon", "2 mdr"], &["2027-02-28 09:00", "2027-02-28 15:00"]);
    each(&["14:"], &["2026-12-31 14:00"]);
    each(&["14:3"], &["2026-12-31 14:30"]);
    each(&["2027-01"], &["2027-01-01 09:00"]);
    each(&["fredag 14:"], &["2027-01-01 14:00"]);
    // Typing "fri 14:30" letter by letter, the forms of a whole word: never an empty list once a reading began.
    let typed = "fri 14:30";
    let mut began = false;
    for end in 1..=typed.len() {
        let rows = at(&typed[..end]);
        began |= !rows.is_empty();
        if began && !typed[..end].ends_with(' ') {
            assert!(!rows.is_empty(), "{:?} emptied the list", &typed[..end]);
        }
    }
}

/// One slip in a word of five letters or more, from one word and no other; numbers and short words never.
#[test]
fn one_slip_is_put_right_and_said() {
    let now = now();
    let read = super::read("tomorow", &snooze(&now));
    assert!(read.readings[0].corrected);
    assert!(!super::read("tomorrow", &snooze(&now)).readings[0].corrected);
    assert_eq!(at("mandga"), ["2027-01-04 09:00"]);
    assert_eq!(at("mondya"), ["2027-01-04 09:00"]);
    assert_eq!(at("tusday"), ["2027-01-05 09:00"]);
    assert_eq!(at("wednsday"), ["2027-01-06 09:00"]);
    assert_eq!(at("3 dayss"), ["2027-01-02 09:00", "2027-01-02 15:00"]);
    assert_eq!(at("2 hourz"), ["2026-12-30 17:00"]);
    assert_eq!(at("januay 5"), ["2027-01-05 09:00"]);
    assert!(at("tomorrrrow").is_empty(), "two slips are not put right");
    assert_eq!(at("fridey 14"), ["2027-01-01 14:00"]);
    assert!(at("fredga 25").is_empty(), "numbers are never put right");
    assert!(at("mam").is_empty(), "short words are never put right");
}

/// Words that are two things, in both languages.
#[test]
fn words_that_are_two_things() {
    each(&["to timer"], &["2026-12-30 17:00"]);
    assert!(at("to").is_empty(), "English \"to\" stays what it is");
    assert!(at("time").is_empty(), "a unit alone is no span");
    assert!(at("i").is_empty() && at("om").is_empty());
    each(&["man", "mon"], &["2027-01-04 09:00"]);
    each(&["son", "sun", "søn"], &["2027-01-03 09:00"]);
    each(&["sat", "lør"], &["2027-01-02 09:00"]);
    each(&["ti over 3"], &["2026-12-30 15:10", "2026-12-31 03:10"]);
    each(&["fem dage"], &["2027-01-04 09:00", "2027-01-04 15:00"]);
    assert!(at("fem").is_empty() && at("ti").is_empty());
    each(&["may 3", "3 maj"], &["2027-05-03 09:00"]);
}

/// The first reading is the new event's sentence's start, wherever both read the text.
#[test]
fn the_first_reading_is_the_sentences() {
    use crate::quick::{Directory, Settings};
    use crate::recurrence::When;
    let now = now();
    let directory = Directory::default();
    let settings = Settings { now: &now, week_start: Weekday::Monday, twelve_hour: false, day_first: true, chosen: None, directory: &directory, dismissed: &[] };
    for text in [
        "friday 9",
        "fredag kl. 9",
        "tomorrow 14:00",
        "next friday 10:00",
        "in 2 hours",
        "om 2 timer",
        "tonight",
        "tonight at 8",
        "i aften",
        "3/4 9:00",
        "2027-01-01 14:00",
        "i morgen kl. 9",
        "friday 9pm",
        "5. marts",
        "3 march",
        "next friday",
        "friday",
        "i overmorgen",
        "in 3 days",
        "on friday 14:30",
        "den 5.",
        "1/2/27",
    ] {
        let sentence = crate::quick::read(text, &settings);
        let typed = read(text, &snooze(&now));
        let first = typed.readings.first().unwrap_or_else(|| panic!("{text:?} read by both"));
        match sentence.when {
            When::Timed { start, .. } => assert_eq!(first.at, start, "{text:?}"),
            When::AllDay { first: day, .. } => assert_eq!(first.at.date(), day, "{text:?}"),
        }
    }
}

/// An open field reads a day or a week written whole and nothing a time field does not; a bare number, a half-typed
/// or misspelt word, a time are no day there.
#[test]
fn an_open_field_reads_only_whole_days() {
    let now = now();
    let open = How { field: Field::Open, ..snooze(&now) };
    assert_eq!(read_with("5 march", &open), ["2027-03-05 09:00"]);
    assert_eq!(read_with("week 12", &open), ["2027-03-22 09:00"]);
    assert_eq!(read("week 12", &open).readings[0].week, Some(12));
    for text in ["9", "14", "frid", "tomorow", "friday 9", "2 hours", "mar", "5 days"] {
        assert!(read_with(text, &open).is_empty(), "{text:?}");
    }
}

/// A tiny generator, the same every run.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap_or(0) % below
    }
}

/// Over generated text and moments: the reader never panics and always ends; every reading is ahead by the field's
/// soonest where one is; no two readings are one moment; never more than four; an open field reads nothing a time
/// field does not.
#[test]
fn properties_over_generated_text() {
    const WORDS: &[&str] = &[
        "9", "14", "3/4", "31/2", "friday", "fre", "frid", "next", "næste", "week", "uge", "2", "hours", "timer", "days", "dage", "at", "kl.", "i", "morgen", "om", "aften",
        "tonight", "halv", "3", "kvart", "over", "past", "half", "quarter", "to", "2027-01-01", "2027-W02-5", "14:00", "9am", "pm", "noon", "midnat", "tomorow", "the",
        "3rd", "march", "marts", "den", "5.", "1430", "2027", ",", "weekend", "month", "år", "et", "døgn", "a", "couple", "of", "par", "en", "uge", "call", "ø", "T", "-",
        "12-13", "14:", "2 h", "æøå", "🙂", "99999999", "0", "00:00", "23:59", "24:00",
    ];
    let mut seeded = Seeded(2026);
    let base = now();
    for round in 0..3_000 {
        let length = 1 + seeded.next(5);
        let text: Vec<&str> = (0..length).map(|_| WORDS[seeded.next(WORDS.len())]).collect();
        let text = text.join(" ");
        let minutes = i64::try_from(seeded.next(60 * 24 * 400)).unwrap_or(0);
        let now = base.checked_add(jiff::SignedDuration::from_mins(minutes)).expect("a moment");
        let twelve_hour = round % 2 == 0;
        let how = How { twelve_hour, day_first: round % 3 != 0, week_start: if round % 5 == 0 { Weekday::Sunday } else { Weekday::Monday }, ..snooze(&now) };
        let read = read(&text, &how);
        assert!(read.readings.len() <= MOST, "{text:?}");
        let soonest = now.timestamp().checked_add(jiff::SignedDuration::from_mins(how.soonest)).expect("soonest");
        if read.readings.iter().any(|reading| reading.at.timestamp() >= soonest) {
            assert!(read.readings.iter().all(|reading| reading.at.timestamp() >= soonest), "{text:?} at {now}");
        }
        for (at, reading) in read.readings.iter().enumerate() {
            assert!(read.readings[..at].iter().all(|other| other.at.timestamp() != reading.at.timestamp()), "{text:?}: one moment twice");
            assert_eq!(reading.at.second(), 0, "{text:?}: whole minutes");
        }
        assert_eq!(read.readings.is_empty(), read.unread.is_some() || text.trim().is_empty(), "{text:?}");
        let open = super::read(&text, &How { field: Field::Open, ..how });
        if !open.readings.is_empty() {
            assert!(!read.readings.is_empty(), "{text:?}: the open field read what the time field did not");
        }
    }
}

/// A field that wants a day (the Calendar's date mode): the time field's reading, a day gone still a day, one day once,
/// a number or a year alone a date rather than a clock.
#[test]
fn a_day_wanted_reads_as_the_day_it_falls_on() {
    let now = now();
    let how = snooze(&now);
    let days = |text: &str| shown(&read_days(text, &how));
    assert_eq!(days("14"), ["2027-01-14 09:00"], "the 14th, not the hour");
    assert_eq!(days("9"), ["2027-01-09 09:00"]);
    assert_eq!(days("31"), ["2026-12-31 09:00"]);
    assert_eq!(days("2027"), ["2027-01-01 09:00"], "a year alone is its 1 January");
    assert_eq!(days("mar"), ["2027-03-01 09:00"], "a month alone, half-typed");
    assert_eq!(days("3/4"), ["2027-04-03 09:00", "2027-03-04 09:00"], "both orders, the locale's first");
    assert_eq!(days("5 days"), ["2027-01-04 09:00"], "two hours of one day are one day");
    assert_eq!(days("5 dage"), ["2027-01-04 09:00"]);
    assert_eq!(days("2026-12-01"), ["2026-12-01 09:00"], "a day gone is still a day to go to");
    assert_eq!(days("yesterday"), ["2026-12-29 09:00"]);
    assert_eq!(days("i går"), ["2026-12-29 09:00"]);
    assert_eq!(days("9am"), ["2026-12-31 09:00"], "a clock time is the day it falls on");
    assert_eq!(days("frid"), ["2027-01-01 09:00"], "half-typed");
    assert_eq!(days("tomorow"), ["2026-12-31 09:00"], "one slip");
    assert_eq!(days("next friday"), ["2027-01-08 09:00", "2027-01-01 09:00"]);
    assert_eq!(days("næste fredag"), ["2027-01-08 09:00", "2027-01-01 09:00"]);
    let week = read_days("week 2", &how);
    assert_eq!((shown(&week), week.readings[0].week), (vec!["2027-01-11 09:00".to_owned()], Some(2)));
    assert!(days("call friday").is_empty() && days("").is_empty() && days("32").is_empty());
    assert_eq!(read_days("31/2", &how).unread, Some(Unread::NotADate { day: 31, month: 2 }));
}

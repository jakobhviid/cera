//! **A time typed** (docs/design/typed-times.md; ARCHITECTURE.md, "Commands, Go To and typed times"): the one reader
//! for every field that takes a time, in English and Danish together. [`read`] takes the text, the moment it is and
//! how the person writes ([`How`]), and gives back **every reading** of the text in a fixed order, each a moment; it
//! never asks Proton, the store or the clock, so it is a pure function the tests hold to the design's tables.
//!
//! **Two kinds of field** ([`Field`]). In a *time field* (Snooze's level, the Custom… dialogs, the Calendar's date
//! mode) the whole text must be a time: every word is read, or the text is read as nothing, which lets the reader be
//! generous: `9`, `5 days`, `mar`, a half-typed word and a misspelt one are read. In an *open field* (Go To's top
//! level) only a day or a week written whole is read, by the new event's sentence ([`crate::quick::read`]) and the week
//! reader, exactly as `quick::date_alone` always read them.
//!
//! **What a time field reads**, besides what the sentence reads (its words are [`crate::quick::lexicon`]'s): a span
//! from now with no "in" (`2 hours`, `5 dage`, `2h`, `et kvarter`, `to timer`, `halvanden time`), a bare number (`9`,
//! `14`), spoken clock times (`half past 2`, `halv 3`, `kvart i 4`), the parts of the day (`morning`, `formiddag`,
//! `frokost`, `aften`, `i nat`), weeks (`week 2`, `fredag i uge 2`), the parts of the calendar (`next week`,
//! `weekenden`, `next month`, `marts`), ISO 8601 (`2027-01-01T14:00`, `20270101`, `2027-W02-5`), the start of a day's,
//! a month's or a unit's name (`frid`, `2 ti`), and one slip in a longer word (`tomorow`, `fredga`).
//!
//! **The rules where it could go either way** (each is a test, and the design's table "Several readings"):
//! - The **first reading is the sentence's**: what a new event's line would make of the same words.
//! - A **bare hour from 1 to 12** is as written on a 24-hour clock (on a 12-hour clock 1 to 6 the afternoon, 7 to 11
//!   the morning), then the other half of the day. A **spoken clock time** is the afternoon from 1 to 6 and the
//!   morning from 7 to 12 on either clock, then the other half.
//! - A **bare number alone** is the hour first, then the next such day of the month; **four digits alone** the clock
//!   time, then the year's 1 January where the year is ahead.
//! - A **numeric date** is in the locale's order, then the other; **next friday** the Friday of the week after this
//!   one, then the nearer Friday.
//! - A **span of days, weeks, months or years** is that day at the field's hour, then at the hour it is now; a span of
//!   hours or minutes is from now, to the minute. A span and a time go together in either order (`3 days at 10`,
//!   `kl. 10 om 3 dage`); a span and a day name two days and give nothing.
//! - Where a text says no hour, the hour is the field's ([`How::hour`]); morning is that hour too, formiddag 10:00,
//!   noon, lunch, frokost and middag 12:00 (middag 18:00 second), afternoon 13:00, evening and tonight 19:00, night 22:00.
//! - An **ISO** text has one reading only.
//! - A reading sooner than the field allows ([`How::soonest`]) drops out where another remains; two readings of one
//!   moment are one; four at most.
//!
//! **What it does not read:** a date that does not exist, a weekday beside another day's date (each said, [`Unread`]),
//! a clock time that is none, a range or a length, a word left over, time zones, holidays, British "half 2", text over
//! 60 characters or eight words.

use jiff::civil::{Date, ISOWeekDate, Time, Weekday};
use jiff::{ToSpan as _, Zoned};

use crate::quick::lexicon::{self, Day, WEEKDAYS, MONTHS, date_of_day, fold, int, month_word, ordinal, short_year, weekday_word};

/// Which kind of field the text is typed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// A field for a time and nothing else: the whole text must be one.
    Time,
    /// A field that takes anything (Go To's top level): only a day or a week written whole.
    Open,
}

/// What reading a text needs besides it: the moment, how the person writes, and the field.
#[derive(Clone, Copy, Debug)]
pub struct How<'a> {
    /// Now, in the person's zone.
    pub now: &'a Zoned,
    /// The clock is 12-hour: a bare 3 is the afternoon first.
    pub twelve_hour: bool,
    /// Numeric dates are day first ("3/4" is 3 April first), as the locale writes them.
    pub day_first: bool,
    /// The first day of the person's week ("next friday" is in the week after this one).
    pub week_start: Weekday,
    pub field: Field,
    /// The hour where the text says none: 09:00 for Snooze, 08:00 for Schedule Send.
    pub hour: Time,
    /// How many minutes from now a reading must be at least: one sooner drops out where another remains.
    pub soonest: i64,
}

/// One reading of a text: its moment, and what was chosen to make it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The moment, a whole minute in the person's zone.
    pub at: Zoned,
    /// The text said a day and no hour: `at` is at the field's hour.
    pub day_only: bool,
    /// A week was typed by its number.
    pub week: Option<i8>,
    /// A year was typed.
    pub year: bool,
    /// A word was read as the one it is one slip from.
    pub corrected: bool,
    /// The choices taken, where the text could be read more than one way.
    pub took: Vec<Took>,
}

/// A choice a reading took where the text has several ([`Reading::took`]), named for the tests and for what a later
/// learning may keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Took {
    /// The other half of the day from a bare or spoken hour.
    OtherHalf,
    /// A bare number read as a day of the month.
    DayOfMonth,
    /// Four digits read as a year.
    Year,
    /// A numeric date read the other way round from the locale.
    OtherOrder,
    /// "Next friday" read as the nearer Friday.
    NearerWeekday,
    /// A span of days at the hour it is now.
    HourNow,
    /// "Middag" read as the evening meal, 18:00.
    Supper,
}

/// Why a text gives no reading, where it can be said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// Read as nothing.
    Nothing,
    /// A date that does not exist ("31/2").
    NotADate { day: i8, month: i8 },
    /// A weekday beside a date that is another day: the date, whose weekday is not the one typed.
    Mismatch { date: Date },
}

/// What a text reads as: its readings in order, and where there are none, why.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Read {
    pub readings: Vec<Reading>,
    /// None where the text is empty or read.
    pub unread: Option<Unread>,
}

impl Read {
    fn unread(why: Unread) -> Self {
        Read { readings: Vec::new(), unread: Some(why) }
    }
}

/// The most readings one text gives.
pub const MOST: usize = 4;
/// The longest text read, in characters and in words.
const LONGEST: usize = 60;
const MOST_WORDS: usize = 8;

/// `text` read as a time, as `how` says: every reading in order, or why there is none.
pub fn read(text: &str, how: &How) -> Read {
    let text = text.trim();
    if text.is_empty() {
        return Read::default();
    }
    if text.chars().count() > LONGEST || text.split_whitespace().count() > MOST_WORDS {
        return Read::unread(Unread::Nothing);
    }
    match how.field {
        Field::Open => open(text, how),
        Field::Time => whole(text, how),
    }
}

/// `text` read by a field that wants **a day** (the Calendar's date mode, Ctrl+Shift+T): a time field's reading
/// ([`Field::Time`]), with nothing dropped for being past (a day gone is still a day to go to), each reading kept as
/// the day it falls on and two readings of one day one reading. A number or a year alone is read as a date, not a
/// clock: `14` is the 14th, `2027` the year's 1 January where it is ahead (in a time field they are the hour and the
/// clock time first). Everything else is as [`read`]: `mar`, `fri`, `next friday`, `3/4` both ways round, `5 days`,
/// `week 12`, half-typed and misspelt words. A reading's `at` is the day at [`How::hour`].
pub fn read_days(text: &str, how: &How) -> Read {
    let how = How { field: Field::Time, soonest: 0, ..*how };
    let mut read = read(text, &how);
    let alone = text.trim();
    if !alone.is_empty() && alone.chars().all(|c| c.is_ascii_digit()) {
        let dates: Vec<Reading> = read.readings.iter().filter(|reading| reading.took.iter().any(|took| matches!(took, Took::DayOfMonth | Took::Year))).cloned().collect();
        if !dates.is_empty() {
            read.readings = dates;
        }
    }
    let mut seen: Vec<Date> = Vec::new();
    read.readings.retain(|reading| {
        let day = reading.at.date();
        let fresh = !seen.contains(&day);
        seen.push(day);
        fresh
    });
    read
}

// ---------------------------------------------------------------------------------------------------------------
// An open field: a day or a week alone, as the sentence reads a day

fn open(text: &str, how: &How) -> Read {
    use crate::quick::{Directory, Settings, read as sentence};
    use crate::recurrence::When;
    let at = |date: Date, week: Option<i8>| -> Option<Reading> {
        let at = date.to_datetime(how.hour).to_zoned(how.now.time_zone().clone()).ok()?;
        Some(Reading { at, day_only: true, week, year: false, corrected: false, took: Vec::new() })
    };
    if let Some((monday, number)) = week_of_words(text, how.now.date()) {
        return Read { readings: at(monday, Some(number)).into_iter().collect(), unread: None };
    }
    let directory = Directory::default();
    let settings =
        Settings { now: how.now, week_start: how.week_start, twelve_hour: how.twelve_hour, day_first: how.day_first, chosen: None, directory: &directory, dismissed: &[] };
    let reading = sentence(text, &settings);
    let alone = reading.reads_when
        && reading.title.trim().is_empty()
        && reading.place.is_none()
        && reading.invitees.is_empty()
        && reading.repeat.is_none()
        && reading.reminders.is_empty()
        && !reading.meet
        && reading.notes.is_empty();
    match reading.when {
        When::AllDay { first, last } if alone && first == last => Read { readings: at(first, None).into_iter().collect(), unread: None },
        _ => Read::unread(Unread::Nothing),
    }
}

/// "week 12", "uge 12", "wk 12", "week 12 2027": an ISO week's Monday and its number, this ISO year's while it has not
/// ended, else next year's (as a date with no year is this year's, or next year's once it has passed); a year typed is
/// read as written.
fn week_of_words(text: &str, today: Date) -> Option<(Date, i8)> {
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    let (first, rest) = words.split_first()?;
    if !matches!(first.trim_end_matches('.'), "week" | "wk" | "uge") {
        return None;
    }
    let number: i8 = rest.first()?.trim_end_matches(['.', ',']).parse().ok()?;
    let year = match rest.get(1..)? {
        [] => None,
        [year] => Some(year.parse().ok().filter(|year: &i16| (1900..=2200).contains(year))?),
        _ => return None,
    };
    Some((week_monday(number, year, today)?, number))
}

/// The Monday of ISO week `number`: of `year`, else this ISO year's while it has not ended, else next year's.
fn week_monday(number: i8, year: Option<i16>, today: Date) -> Option<Date> {
    let monday = |year: i16| ISOWeekDate::new(year, number, Weekday::Monday).ok().map(|week| week.date());
    match year {
        Some(year) => monday(year),
        None => {
            let year = today.iso_week_date().year();
            let this = monday(year)?;
            let ended = this.checked_add(6.days()).ok()? < today;
            if ended { monday(year + 1) } else { Some(this) }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// A time field: the whole text

/// The text as words: folded, the commas and the quotes around them gone (a comma between a span and a time means
/// nothing).
fn tokens(text: &str) -> Vec<String> {
    fold(text)
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| matches!(c, ',' | ';' | '"' | '“' | '”' | '(' | ')')).to_owned())
        // A dash or a colon alone is tidied away, as the sentence tidies its title.
        .filter(|word| !word.is_empty() && !word.chars().all(|c| matches!(c, '-' | ':' | '.')))
        .collect()
}

/// Words that mean nothing between the parts.
fn filler(word: &str) -> bool {
    matches!(word, "at" | "on" | "the" | "until" | "till" | "by" | "kl" | "kl." | "klokken" | "pa" | "paa" | "den" | "d." | "til" | "indtil" | "om" | "in" | "for" | "i" | "@" | "of" | "from" | "fra")
}

fn whole(text: &str, how: &How) -> Read {
    let words = tokens(text);
    match pieces(&words, how) {
        Ok(pieces) => combine(pieces, how, false),
        Err(why) => {
            // One slip in a longer word: read the text with it put right, after nothing was read as written.
            let corrected: Vec<String> = words.iter().map(|word| correct(word).unwrap_or_else(|| word.clone())).collect();
            if corrected != words
                && let Ok(pieces) = pieces(&corrected, how)
            {
                let read = combine(pieces, how, true);
                if !read.readings.is_empty() {
                    return read;
                }
            }
            Read::unread(why)
        }
    }
}

/// A part of the day, as said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Morning,
    Formiddag,
    Noon,
    /// "Middag": noon first, the evening meal second.
    Middag,
    Afternoon,
    Evening,
    Night,
}

impl Part {
    /// Its hours where no clock is said, in order.
    fn hours(self, how: &How) -> Times {
        let at = |hour: i8| Time::constant(hour, 0, 0, 0);
        match self {
            Part::Morning => vec![(how.hour, None)],
            Part::Formiddag => vec![(at(10), None)],
            Part::Noon => vec![(at(12), None)],
            Part::Middag => vec![(at(12), None), (at(18), Some(Took::Supper))],
            Part::Afternoon => vec![(at(13), None)],
            Part::Evening => vec![(at(19), None)],
            Part::Night => vec![(at(22), None)],
        }
    }

    /// A bare hour said with it, its half of the day decided: "7 in the evening" is 19:00.
    fn hour_of(self, hour: i8, minute: i8) -> Time {
        let pm = match self {
            Part::Morning | Part::Formiddag => false,
            Part::Afternoon | Part::Evening => (1..=11).contains(&hour),
            Part::Night => (6..=11).contains(&hour),
            Part::Noon | Part::Middag => false,
        };
        Time::constant(if pm { hour + 12 } else { hour % 24 }, minute, 0, 0)
    }
}

fn part_word(word: &str) -> Option<Part> {
    Some(match word {
        "morning" | "morgen" | "morgenen" => Part::Morning,
        "formiddag" | "formiddagen" => Part::Formiddag,
        "lunch" | "lunchtime" | "frokost" | "frokosten" => Part::Noon,
        "middag" | "middagen" => Part::Middag,
        "afternoon" | "eftermiddag" | "eftermiddagen" => Part::Afternoon,
        "evening" | "aften" | "aftenen" => Part::Evening,
        "night" | "nat" | "natten" => Part::Night,
        _ => return None,
    })
}

/// A day as said, to be made a date once the clock beside it is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DayAlt {
    /// The sentence's own: a day from today, a weekday, a date.
    Said(Day),
    /// A date fixed by the text (ISO, a week's day).
    Fixed(Date),
    /// A weekday in the week after this one ("friday next week").
    InNextWeek(Weekday),
    NextWeek,
    Weekend,
    NextMonth,
    NextYear,
    /// A month's first day, the next one not passed.
    Month(i8),
    /// This month's day, or next month's once passed ("the 3rd", "den 3.").
    OfMonth(i8),
}

impl DayAlt {
    fn date(self, time: Option<Time>, how: &How) -> Option<Date> {
        let today = how.now.date();
        match self {
            DayAlt::Said(day) => date_of_day(&day, time, how.now, how.week_start),
            DayAlt::Fixed(date) => Some(date),
            DayAlt::InNextWeek(weekday) => date_of_day(&Day::Weekday(weekday, true), None, how.now, how.week_start),
            DayAlt::NextWeek => date_of_day(&Day::Weekday(how.week_start, true), None, how.now, how.week_start),
            DayAlt::Weekend => date_of_day(&Day::Weekday(Weekday::Saturday, false), time, how.now, how.week_start),
            DayAlt::NextMonth => today.first_of_month().checked_add(1.month()).ok(),
            DayAlt::NextYear => Date::new(today.year() + 1, 1, 1).ok(),
            DayAlt::Month(month) => date_of_day(&Day::Date { day: 1, month, year: None }, None, how.now, how.week_start),
            DayAlt::OfMonth(day) => {
                let (year, month) = if today.day() <= day {
                    (today.year(), today.month())
                } else if today.month() == 12 {
                    (today.year() + 1, 1)
                } else {
                    (today.year(), today.month() + 1)
                };
                Date::new(year, month, day).ok()
            }
        }
    }

    /// A weekday alone ("friday", "this friday"), which another day beside it may name further.
    fn weekday(self) -> Option<Weekday> {
        match self {
            DayAlt::Said(Day::Weekday(weekday, false)) => Some(weekday),
            _ => None,
        }
    }
}

/// A clock's readings in order, each with the choice it took.
type Times = Vec<(Time, Option<Took>)>;
/// A clock in the text: the word it began at, its readings, and its hour and minute where said with no half of the day.
type ClockAt = (usize, Times, Option<(i8, i8)>);

/// A span from now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Span {
    /// Exact, to the minute.
    Minutes(i64),
    Days(i64),
    Months(i64),
    Years(i64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    /// A day, its readings in order; `year`: a year typed; `iso`: written in ISO 8601.
    Day { alts: Vec<DayAlt>, year: bool, iso: bool },
    /// An ISO week by its number, and its year where typed.
    Week { number: i8, year: Option<i16> },
    /// A clock time, its readings in order; `bare`: an hour said with no half of the day, as `(hour, minute)`.
    Clock { alts: Times, bare: Option<(i8, i8)> },
    /// A number alone, read by what is beside it.
    Number(String),
    Part(Part),
    /// Today, in a part of the day ("tonight", "i nat").
    Tonight(Part),
    Span(Span),
    /// A date that does not exist.
    Impossible { day: i8, month: i8 },
    /// An ISO date and time ("2027-01-01T14:00").
    At { date: Date, time: Time },
}

/// The pieces of the whole text, each with the word it began at; an error where a word is left over.
fn pieces(words: &[String], how: &How) -> Result<Vec<(usize, What)>, Unread> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < words.len() {
        if let Some((next, what)) = piece_at(words, at, how) {
            found.push((at, what));
            at = next;
        } else if filler(&words[at]) {
            at += 1;
        } else {
            return Err(Unread::Nothing);
        }
    }
    if found.is_empty() {
        return Err(Unread::Nothing);
    }
    Ok(found)
}

fn word(words: &[String], at: usize) -> &str {
    words.get(at).map_or("", String::as_str)
}

fn piece_at(words: &[String], at: usize, how: &How) -> Option<(usize, What)> {
    let low = word(words, at);
    let next = word(words, at + 1);
    if let Some(hit) = span_at(words, at) {
        return Some(hit);
    }
    if let Some((end, time)) = spoken_at(words, at) {
        return Some((end, clock_bare(time.hour(), time.minute(), true, how)));
    }
    // The days by name.
    let relative = match (low, next) {
        ("today" | "idag", _) => Some((1, 0)),
        ("tomorrow" | "imorgen", _) => Some((1, 1)),
        ("yesterday" | "igar" | "igaar", _) => Some((1, -1)),
        ("overmorgen" | "iovermorgen", _) => Some((1, 2)),
        ("i", "dag") => Some((2, 0)),
        ("i", "morgen") => Some((2, 1)),
        ("i", "gar" | "gaar") => Some((2, -1)),
        ("i", "overmorgen") => Some((2, 2)),
        ("day", "after") if word(words, at + 2) == "tomorrow" => Some((3, 2)),
        _ => None,
    };
    if let Some((length, days)) = relative {
        return Some((at + length, day(DayAlt::Said(Day::Relative(days)))));
    }
    match (low, next) {
        ("tonight" | "tonite" | "iaften", _) => return Some((at + 1, What::Tonight(Part::Evening))),
        ("i", "aften") | ("this", "evening") => return Some((at + 2, What::Tonight(Part::Evening))),
        ("i", "nat") => return Some((at + 2, What::Tonight(Part::Night))),
        ("this", "morning") => return Some((at + 2, What::Tonight(Part::Morning))),
        ("this", "afternoon") => return Some((at + 2, What::Tonight(Part::Afternoon))),
        ("weekend" | "weekenden", _) => return Some((at + 1, day(DayAlt::Weekend))),
        ("this" | "i" | "denne", "weekend" | "weekenden") => return Some((at + 2, day(DayAlt::Weekend))),
        ("next" | "naeste", "week" | "uge" | "ugen") => return Some((at + 2, day(DayAlt::NextWeek))),
        ("next" | "naeste", "month" | "maned" | "maaned") => return Some((at + 2, day(DayAlt::NextMonth))),
        ("next" | "naeste", "year" | "ar" | "aar") => return Some((at + 2, day(DayAlt::NextYear))),
        _ => {}
    }
    // A weekday, "next" or "this" before it.
    let (weekday_at, next_week) = match low {
        "next" | "naeste" => (at + 1, true),
        "this" | "denne" | "kommende" | "coming" => (at + 1, false),
        _ => (at, false),
    };
    if let Some(weekday) = weekday_of(word(words, weekday_at)) {
        let alts = if next_week {
            vec![DayAlt::Said(Day::Weekday(weekday, true)), DayAlt::Said(Day::Weekday(weekday, false))]
        } else {
            vec![DayAlt::Said(Day::Weekday(weekday, false))]
        };
        return Some((weekday_at + 1, What::Day { alts, year: false, iso: false }));
    }
    // A week by its number.
    if matches!(low.trim_end_matches('.'), "week" | "wk" | "uge")
        && let Some(number) = int(next.trim_end_matches('.')).filter(|number| (1..=53).contains(number))
    {
        let year = lexicon::year_word(word(words, at + 2));
        #[allow(clippy::cast_possible_truncation, reason = "at most 53")]
        return Some((at + 2 + usize::from(year.is_some()), What::Week { number: number as i8, year }));
    }
    if let Some(hit) = date_at(words, at, how) {
        return Some(hit);
    }
    if let Some(month) = month_of(low) {
        // "march 2027": the month's first day in that year.
        if let Some(year) = lexicon::year_word(next) {
            return Some((at + 2, date_or_impossible(1, month, Some(year), false)));
        }
        return Some((at + 1, day(DayAlt::Month(month))));
    }
    // A clock: after "at", "kl." or "klokken", a bare hour or four digits are one too.
    if matches!(low, "at" | "kl" | "kl." | "klokken" | "@")
        && let Some((end, clock)) = clock_at(words, at + 1, true, how)
    {
        return Some((end, clock));
    }
    if let Some(hit) = clock_at(words, at, false, how) {
        return Some(hit);
    }
    if let Some(part) = part_word(low) {
        return Some((at + 1, What::Part(part)));
    }
    if (1..=2).contains(&low.len()) && low.bytes().all(|byte| byte.is_ascii_digit()) || low.len() == 4 && low.bytes().all(|byte| byte.is_ascii_digit()) {
        return Some((at + 1, What::Number(low.to_owned())));
    }
    None
}

fn day(alt: DayAlt) -> What {
    What::Day { alts: vec![alt], year: false, iso: false }
}

/// A weekday's name, its abbreviation, or (three letters or more) the start of one weekday's name and no month's.
fn weekday_of(low: &str) -> Option<Weekday> {
    if let Some((weekday, _)) = weekday_word(low) {
        return Some(weekday);
    }
    if low.len() < 3 || !low.chars().all(char::is_alphabetic) || MONTHS.iter().any(|(name, _)| name.starts_with(low)) {
        return None;
    }
    let mut found = WEEKDAYS.iter().filter(|(name, ..)| name.starts_with(low)).map(|(_, weekday, _)| *weekday);
    let first = found.next()?;
    found.all(|other| other == first).then_some(first)
}

/// A month's name, its abbreviation, or (three letters or more) the start of one month's name and no weekday's.
fn month_of(low: &str) -> Option<i8> {
    if let Some(month) = month_word(low) {
        return Some(month);
    }
    if low.len() < 3 || !low.chars().all(char::is_alphabetic) || WEEKDAYS.iter().any(|(name, ..)| name.starts_with(low)) {
        return None;
    }
    let mut found = MONTHS.iter().filter(|(name, _)| name.starts_with(low)).map(|(_, month)| *month);
    let first = found.next()?;
    found.all(|other| other == first).then_some(first)
}

/// A date, or the piece that says it does not exist.
fn date_or_impossible(day: i8, month: i8, year: Option<i16>, iso: bool) -> What {
    match lexicon::date_of(day, month, year) {
        Day::Date { day, month, year } => match year {
            Some(year) => match Date::new(year, month, day) {
                Ok(date) => What::Day { alts: vec![DayAlt::Fixed(date)], year: true, iso },
                Err(_) => What::Impossible { day, month },
            },
            None => What::Day { alts: vec![DayAlt::Said(Day::Date { day, month, year: None })], year: false, iso },
        },
        _ => What::Impossible { day, month },
    }
}

/// A numeric date both ways round: the locale's order first, then the other where it is another date; where neither
/// exists, the locale's says so.
fn both_ways(first: u32, second: u32, year: Option<i16>, how: &How) -> What {
    let small = |number: u32| i8::try_from(number.min(99)).unwrap_or(99);
    let (first, second) = (small(first), small(second));
    let (day, month) = if how.day_first { (first, second) } else { (second, first) };
    let one = date_or_impossible(day, month, year, false);
    let other = date_or_impossible(month, day, year, false);
    match (one, other) {
        (What::Day { mut alts, year: typed, .. }, What::Day { alts: others, .. }) => {
            if day != month {
                alts.extend(others);
            }
            What::Day { alts, year: typed, iso: false }
        }
        (one @ What::Day { .. }, _) => one,
        (What::Impossible { .. }, other @ What::Day { .. }) => other,
        (one, _) => one,
    }
}

/// A date at `at`: numeric in every form the design lists, ISO 8601, or with a month's name.
fn date_at(words: &[String], at: usize, how: &How) -> Option<(usize, What)> {
    let low = word(words, at);
    let iso = |year: i16, month: u32, day: u32| -> What {
        #[allow(clippy::cast_possible_truncation, reason = "two digits")]
        let (month, day) = (month.min(99) as i8, day.min(99) as i8);
        date_or_impossible(day, month, Some(year), true)
    };
    let digits = |text: &str, length: usize| text.len() == length && text.bytes().all(|byte| byte.is_ascii_digit());
    // ISO 8601: "2027-01-01", with a time after a "T" ("2027-01-01t14:00"), "2027-01" being written, the week forms.
    let (date_part, time_part) = match low.split_once('t') {
        Some((date, time)) if date.get(..4).is_some_and(|year| digits(year, 4)) && !time.is_empty() => (date, Some(time)),
        _ => (low, None),
    };
    let parts: Vec<&str> = date_part.split('-').collect();
    if let Some(year) = parts.first().filter(|year| digits(year, 4)).and_then(|year| lexicon::year_word(year)) {
        let found = match parts[1..] {
            [month, day] if digits(month, 2) && digits(day, 2) => Some(iso(year, int(month)?, int(day)?)),
            [month] if digits(month, 2) && time_part.is_none() => Some(iso(year, int(month)?, 1)),
            [week] if week.starts_with('w') && digits(&week[1..], 2) => {
                let monday = ISOWeekDate::new(year, i8::try_from(int(&week[1..])?).ok()?, Weekday::Monday).ok()?.date();
                Some(What::Day { alts: vec![DayAlt::Fixed(monday)], year: true, iso: true })
            }
            [week, weekday] if week.starts_with('w') && digits(&week[1..], 2) && digits(weekday, 1) => {
                let weekday = Weekday::from_monday_one_offset(i8::try_from(int(weekday)?).ok()?).ok()?;
                let date = ISOWeekDate::new(year, i8::try_from(int(&week[1..])?).ok()?, weekday).ok()?.date();
                Some(What::Day { alts: vec![DayAlt::Fixed(date)], year: true, iso: true })
            }
            _ => None,
        };
        if let Some(found) = found {
            let Some(time) = time_part else { return Some((at + 1, found)) };
            // The time after the "T": as written, seconds dropped; a zone or an offset is no time.
            let clock = iso_clock(time)?;
            return Some((at + 1, iso_with(found, clock)?));
        }
    }
    // "20270101".
    if time_part.is_none() && digits(low, 8) && let Some(year) = lexicon::year_word(&low[..4]) {
        return Some((at + 1, iso(year, int(&low[4..6])?, int(&low[6..])?)));
    }
    // "03-03-2027", "3/3", "3/3/27", "3/3-27", "1/1-27", in the locale's order and the other.
    if low.contains('/') || low.matches('-').count() == 2 {
        let (head, dashed_year) = match low.split_once('/') {
            Some(_) => match low.rsplit_once('-') {
                Some((head, year)) => (head, Some(year)),
                None => (low, None),
            },
            None => (low, None),
        };
        let parts: Vec<&str> = head.split(['/', '-']).collect();
        if (2..=3).contains(&parts.len()) && parts.iter().all(|part| !part.is_empty() && part.len() <= 4 && part.bytes().all(|byte| byte.is_ascii_digit())) {
            let year_text = match (parts.get(2).copied(), dashed_year) {
                (Some(_), Some(_)) => return None,
                (Some(year), None) | (None, Some(year)) => Some(year),
                (None, None) => None,
            };
            let year = match year_text {
                Some(year) => Some(short_year(year)?),
                None => None,
            };
            if parts[0].len() > 2 || parts[1].len() > 2 {
                return None;
            }
            return Some((at + 1, both_ways(int(parts[0])?, int(parts[1])?, year, how)));
        }
    }
    // "3.3.", "3.3.2027", "3.3.27": the Danish way, day first always.
    if low.contains('.') && !low.contains(':') {
        let parts: Vec<&str> = low.split('.').collect();
        let shaped = match parts.as_slice() {
            [day, month, ""] if day.len() <= 2 && month.len() <= 2 => Some((*day, *month, None)),
            [day, month, year] | [day, month, year, ""] if !year.is_empty() && (year.len() == 2 || year.len() == 4) => Some((*day, *month, Some(*year))),
            _ => None,
        };
        if let Some((day, month, year)) = shaped
            && let (Some(day), Some(month)) = (int(day), int(month))
            && (1..=12).contains(&month)
            && (1..=31).contains(&day)
        {
            let year = match year {
                Some(year) => Some(short_year(year)?),
                None => None,
            };
            #[allow(clippy::cast_possible_truncation, reason = "checked above")]
            return Some((at + 1, date_or_impossible(day as i8, month as i8, year, false)));
        }
    }
    // "3 March", "3rd of March", "3. marts", each with a year or not.
    if let Some(day) = ordinal(low) {
        let mut month_at = at + 1;
        if word(words, month_at) == "of" {
            month_at += 1;
        }
        if let Some(month) = month_of(word(words, month_at)) {
            let year = lexicon::year_word(word(words, month_at + 1));
            return Some((month_at + 1 + usize::from(year.is_some()), date_or_impossible(day, month, year, false)));
        }
        // "the 3rd", "den 3.": this month's, or next month's once passed.
        if !low.bytes().all(|byte| byte.is_ascii_digit()) {
            return Some((at + 1, day_of_month(day)));
        }
    }
    // "March 3", "March 3rd", "marts 3".
    if let Some(month) = month_of(low)
        && let Some(day) = ordinal(word(words, at + 1))
        && !word(words, at + 1).ends_with('.')
    {
        let year = lexicon::year_word(word(words, at + 2));
        return Some((at + 2 + usize::from(year.is_some()), date_or_impossible(day, month, year, false)));
    }
    None
}

fn day_of_month(day: i8) -> What {
    What::Day { alts: vec![DayAlt::OfMonth(day)], year: false, iso: false }
}

/// An ISO date with a time after its "T": one moment.
fn iso_with(date: What, time: Time) -> Option<What> {
    match date {
        What::Day { alts, .. } => match alts.as_slice() {
            [DayAlt::Fixed(date)] => Some(What::At { date: *date, time }),
            _ => None,
        },
        _ => None,
    }
}

/// "14", "14:00", "14:00:00", "14.00": an ISO time, seconds dropped; none for a zone or an offset.
fn iso_clock(text: &str) -> Option<Time> {
    let parts: Vec<&str> = text.split(':').collect();
    let number = |text: &str| -> Option<i8> { (text.len() == 2 && text.bytes().all(|byte| byte.is_ascii_digit())).then(|| text.parse().ok()).flatten() };
    let (hour, minute) = match parts.as_slice() {
        [hour] => (number(hour)?, 0),
        [hour, minute] | [hour, minute, _] => (number(hour)?, number(minute)?),
        _ => return None,
    };
    if let [_, _, seconds] = parts.as_slice() {
        number(seconds)?;
    }
    Time::new(hour, minute, 0, 0).ok()
}

/// A bare hour's readings: as written (on a 12-hour clock 1 to 6 the afternoon), then the other half; `spoken`: 1 to
/// 6 the afternoon on either clock, 7 to 12 the morning.
fn hour_alts(hour: i8, minute: i8, spoken: bool, twelve_hour: bool) -> Times {
    if !(1..=12).contains(&hour) {
        return vec![(Time::constant(hour % 24, minute, 0, 0), None)];
    }
    let first = if (spoken || twelve_hour) && (1..=6).contains(&hour) { hour + 12 } else { hour };
    let other = (first + 12) % 24;
    vec![(Time::constant(first, minute, 0, 0), None), (Time::constant(other, minute, 0, 0), Some(Took::OtherHalf))]
}

fn clock_bare(hour: i8, minute: i8, spoken: bool, how: &How) -> What {
    What::Clock { alts: hour_alts(hour, minute, spoken, how.twelve_hour), bare: Some((hour, minute)) }
}

/// A clock at `at`: written with a colon, a dot or an am or pm, "noon", "midnight", "midnat", a number and "pm", a
/// clock being written ("14:", "14:3"); `marked` (after "at" or "kl."): a bare hour or four digits too.
fn clock_at(words: &[String], at: usize, marked: bool, how: &How) -> Option<(usize, What)> {
    let low = word(words, at);
    let fixed = |time: Time| What::Clock { alts: vec![(time, None)], bare: None };
    if low == "midnat" {
        return Some((at + 1, fixed(Time::midnight())));
    }
    // "14:00:00": seconds dropped.
    let trimmed = match low.split(':').collect::<Vec<_>>().as_slice() {
        [hour, minute, seconds] if seconds.len() == 2 && seconds.bytes().all(|byte| byte.is_ascii_digit()) => format!("{hour}:{minute}"),
        _ => low.to_owned(),
    };
    if let Some(clock) = lexicon::clock_word(&trimmed) {
        // "2:30 pm": the meridiem as a word of its own.
        if clock.pm.is_none()
            && let Some(pm) = lexicon::meridiem_word(word(words, at + 1))
            && (1..=12).contains(&clock.hour)
        {
            let clock = lexicon::Clock { pm: Some(pm), ..clock };
            return Some((at + 2, fixed(clock.time(false))));
        }
        return Some((at + 1, fixed(clock.time(false))));
    }
    // A clock being written: "14:" is 14:00, "14:3" 14:30.
    if let Some((hour, minute)) = low.split_once(':')
        && (1..=2).contains(&hour.len())
        && minute.len() <= 1
        && let Some(hour) = int(hour).filter(|hour| *hour < 24)
        && let Some(minute) = if minute.is_empty() { Some(0) } else { int(minute).map(|tens| tens * 10) }
    {
        #[allow(clippy::cast_possible_truncation, reason = "checked above")]
        return Some((at + 1, fixed(Time::constant(hour as i8, minute as i8, 0, 0))));
    }
    // "2 pm".
    if (1..=2).contains(&low.len())
        && let Some(hour) = int(low).filter(|hour| (1..=12).contains(hour))
        && let Some(pm) = lexicon::meridiem_word(word(words, at + 1))
    {
        #[allow(clippy::cast_possible_truncation, reason = "at most 12")]
        let clock = lexicon::Clock { hour: hour as i8, minute: 0, pm: Some(pm), bare: false };
        return Some((at + 2, fixed(clock.time(false))));
    }
    if marked {
        if (1..=2).contains(&low.len())
            && let Some(hour) = int(low).filter(|hour| *hour < 24)
        {
            #[allow(clippy::cast_possible_truncation, reason = "under 24")]
            return Some((at + 1, clock_bare(hour as i8, 0, false, how)));
        }
        if let Some(time) = four_digit_clock(low) {
            return Some((at + 1, fixed(time)));
        }
    }
    None
}

/// "1430": a clock time in four digits.
fn four_digit_clock(low: &str) -> Option<Time> {
    if low.len() != 4 || !low.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let (hour, minute) = (int(&low[..2])?, int(&low[2..])?);
    #[allow(clippy::cast_possible_truncation, reason = "checked by Time::new")]
    Time::new(hour as i8, minute as i8, 0, 0).ok()
}

/// An hour said in words or digits, 1 to 12 ("halv tre", "half past 2").
fn spoken_hour(low: &str) -> Option<i8> {
    let hour = match low {
        "one" | "et" | "en" => 1,
        "two" | "to" => 2,
        "three" | "tre" => 3,
        "four" | "fire" => 4,
        "five" | "fem" => 5,
        "six" | "seks" => 6,
        "seven" | "syv" => 7,
        "eight" | "otte" => 8,
        "nine" | "ni" => 9,
        "ten" | "ti" => 10,
        "eleven" | "elleve" => 11,
        "twelve" | "tolv" => 12,
        _ if (1..=2).contains(&low.len()) => i8::try_from(int(low)?).ok()?,
        _ => return None,
    };
    (1..=12).contains(&hour).then_some(hour)
}

/// "half past 2", "quarter to 4", "ten past 3", "halv 3", "kvart over 3", "kvart i 4", "tyve i 4": the time, an hour
/// 1 to 12 with no half of the day.
fn spoken_at(words: &[String], at: usize) -> Option<(usize, Time)> {
    let low = word(words, at);
    let time = |hour: i8, minute: i8| {
        let hour = hour.rem_euclid(12);
        Time::constant(if hour == 0 { 12 } else { hour }, minute, 0, 0)
    };
    if low == "halv"
        && let Some(hour) = spoken_hour(word(words, at + 1))
    {
        return Some((at + 2, time(hour - 1, 30)));
    }
    let minutes = match low {
        "half" => Some(30),
        "quarter" | "kvart" => Some(15),
        "five" | "fem" => Some(5),
        "ten" | "ti" => Some(10),
        "twenty" | "tyve" => Some(20),
        "twenty-five" | "twentyfive" | "femogtyve" => Some(25),
        _ => None,
    }?;
    let (way, hour_at) = match word(words, at + 1) {
        "past" | "over" => (true, at + 2),
        "to" | "i" if minutes != 30 => (false, at + 2),
        _ => return None,
    };
    let hour = spoken_hour(word(words, hour_at))?;
    Some((hour_at + 1, if way { time(hour, minutes) } else { time(hour - 1, 60 - minutes) }))
}

/// A unit of a span: its length, and whether a count of it moves the calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnitOf {
    Minute,
    Quarter,
    Hour,
    Dogn,
    Day,
    Week,
    Month,
    Year,
}

const UNITS: &[(&str, UnitOf)] = &[
    ("m", UnitOf::Minute),
    ("min", UnitOf::Minute),
    ("mins", UnitOf::Minute),
    ("minute", UnitOf::Minute),
    ("minutes", UnitOf::Minute),
    ("minut", UnitOf::Minute),
    ("minutter", UnitOf::Minute),
    ("kvarter", UnitOf::Quarter),
    ("h", UnitOf::Hour),
    ("hr", UnitOf::Hour),
    ("hrs", UnitOf::Hour),
    ("hour", UnitOf::Hour),
    ("hours", UnitOf::Hour),
    ("t", UnitOf::Hour),
    ("time", UnitOf::Hour),
    ("timer", UnitOf::Hour),
    ("dogn", UnitOf::Dogn),
    ("doegn", UnitOf::Dogn),
    ("d", UnitOf::Day),
    ("day", UnitOf::Day),
    ("days", UnitOf::Day),
    ("dag", UnitOf::Day),
    ("dage", UnitOf::Day),
    ("w", UnitOf::Week),
    ("wk", UnitOf::Week),
    ("wks", UnitOf::Week),
    ("week", UnitOf::Week),
    ("weeks", UnitOf::Week),
    ("uge", UnitOf::Week),
    ("uger", UnitOf::Week),
    ("mo", UnitOf::Month),
    ("month", UnitOf::Month),
    ("months", UnitOf::Month),
    ("md", UnitOf::Month),
    ("mdr", UnitOf::Month),
    ("mdr.", UnitOf::Month),
    ("maned", UnitOf::Month),
    ("maneder", UnitOf::Month),
    ("maaned", UnitOf::Month),
    ("maaneder", UnitOf::Month),
    ("y", UnitOf::Year),
    ("yr", UnitOf::Year),
    ("yrs", UnitOf::Year),
    ("year", UnitOf::Year),
    ("years", UnitOf::Year),
    ("ar", UnitOf::Year),
    ("aar", UnitOf::Year),
];

/// A unit's name, or the start of one unit's name (a span being written: "2 ti", "3 da").
fn unit_named(low: &str) -> Option<UnitOf> {
    if let Some((_, unit)) = UNITS.iter().find(|(name, _)| *name == low) {
        return Some(*unit);
    }
    if low.is_empty() || !low.chars().all(char::is_alphabetic) {
        return None;
    }
    let mut found = UNITS.iter().filter(|(name, _)| name.starts_with(low)).map(|(_, unit)| *unit);
    let first = found.next()?;
    found.all(|other| other == first).then_some(first)
}

/// A count in words, only right before a unit: "two hours", "to timer", "et døgn".
fn count_word(low: &str) -> Option<f64> {
    Some(match low {
        "a" | "an" | "one" | "en" | "et" => 1.0,
        "halvanden" => 1.5,
        _ => f64::from(spoken_hour(low).filter(|_| !low.bytes().all(|byte| byte.is_ascii_digit()))?),
    })
}

/// A count in digits: "2", "1.5", "1,5".
fn count_digits(low: &str) -> Option<f64> {
    if low.is_empty() || !low.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.' || byte == b',') || low.len() > 6 {
        return None;
    }
    low.replace(',', ".").parse().ok()
}

/// A span: "2 hours", "in 2 hours", "2h", "1h30", "an hour", "half an hour", "a couple of days", "et kvarter", "et par
/// dage", "en halv time", "halvanden time".
fn span_at(words: &[String], at: usize) -> Option<(usize, What)> {
    let low = word(words, at);
    let halves: &[&[&str]] = &[&["half", "an", "hour"], &["half", "hour"], &["a", "half", "hour"], &["en", "halv", "time"], &["halv", "time"], &["half", "an", "hr"]];
    for phrase in halves {
        if phrase.iter().enumerate().all(|(offset, expected)| word(words, at + offset) == *expected) {
            return Some((at + phrase.len(), What::Span(Span::Minutes(30))));
        }
    }
    let couple: &[&[&str]] = &[&["a", "couple", "of"], &["a", "couple"], &["couple", "of"], &["et", "par"], &["par"]];
    for phrase in couple {
        if phrase.iter().enumerate().all(|(offset, expected)| word(words, at + offset) == *expected)
            && let Some(unit) = unit_named(word(words, at + phrase.len()))
        {
            return Some((at + phrase.len() + 1, What::Span(span_of(2.0, unit)?)));
        }
    }
    if let Some(count) = count_digits(low).or_else(|| count_word(low))
        && let Some(unit) = unit_named(word(words, at + 1))
    {
        return Some((at + 2, What::Span(span_of(count, unit)?)));
    }
    compact(low).map(|span| (at + 1, What::Span(span)))
}

/// "2h", "5d", "1w", "90m", "90min", "2t", "1h30", "3mdr": a span in one word.
fn compact(low: &str) -> Option<Span> {
    let split = low.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')?;
    if split == 0 {
        return None;
    }
    let (count, rest) = low.split_at(split);
    let count = count_digits(count)?;
    // "1h30"
    if let Some(cut) = rest.find(|c: char| c.is_ascii_digit()) {
        let (unit, minutes) = rest.split_at(cut);
        if !matches!(UNITS.iter().find(|(name, _)| *name == unit), Some((_, UnitOf::Hour))) || count.fract() != 0.0 {
            return None;
        }
        let minutes = int(minutes).filter(|minutes| *minutes < 60)?;
        #[allow(clippy::cast_possible_truncation, reason = "whole, bounded by span_of")]
        return match span_of(count, UnitOf::Hour)? {
            Span::Minutes(hours) => Some(Span::Minutes(hours + i64::from(minutes))),
            _ => None,
        };
    }
    let (_, unit) = UNITS.iter().find(|(name, _)| *name == rest)?;
    span_of(count, *unit)
}

/// A count of a unit as a span; none where it is no whole count of a calendar unit, or too far off.
fn span_of(count: f64, unit: UnitOf) -> Option<Span> {
    if count <= 0.0 {
        return None;
    }
    let minutes = |each: f64| -> Option<Span> {
        let total = count * each;
        #[allow(clippy::cast_possible_truncation, reason = "bounded here")]
        (1.0..=400.0 * 1_440.0).contains(&total).then(|| Span::Minutes(total.round() as i64))
    };
    let whole = |most: f64| -> Option<i64> {
        #[allow(clippy::cast_possible_truncation, reason = "whole and bounded")]
        (count.fract() == 0.0 && count <= most).then_some(count as i64)
    };
    match unit {
        UnitOf::Minute => minutes(1.0),
        UnitOf::Quarter => minutes(15.0),
        UnitOf::Hour => minutes(60.0),
        UnitOf::Dogn => minutes(1_440.0),
        UnitOf::Day => whole(3_660.0).map(Span::Days),
        UnitOf::Week => whole(520.0).map(|weeks| Span::Days(weeks * 7)),
        UnitOf::Month => whole(120.0).map(Span::Months),
        UnitOf::Year => whole(10.0).map(Span::Years),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// One slip

/// The words a slip is put right to: the days, the months, the units and the words for today and tomorrow, four
/// letters or more (a word of five typed is one letter added to one of four), each with what it means (two words meaning one thing are no choice between them).
fn known_words() -> impl Iterator<Item = (&'static str, String)> {
    let days = WEEKDAYS.iter().filter(|(_, _, short)| !short).map(|(name, weekday, _)| (*name, format!("day:{weekday:?}")));
    let months = MONTHS.iter().map(|(name, month)| (*name, format!("month:{month}")));
    let units = UNITS.iter().map(|(name, unit)| (*name, format!("unit:{unit:?}")));
    let named = [("today", "today"), ("tomorrow", "tomorrow"), ("imorgen", "tomorrow"), ("morgen", "morgen"), ("overmorgen", "overmorgen"), ("yesterday", "yesterday"), ("tonight", "tonight")]
        .into_iter()
        .map(|(name, meaning)| (name, meaning.to_owned()));
    days.chain(months).chain(units).chain(named).filter(|(name, _)| name.chars().count() >= 4)
}

/// `low` put right where it is one slip (a letter wrong, missing, added, or two swapped) from a known word of five
/// letters or more, and from no word meaning anything else; numbers and short words never.
fn correct(low: &str) -> Option<String> {
    if low.chars().count() < 5 || !low.chars().all(char::is_alphabetic) || known_words().any(|(name, _)| name == low) {
        return None;
    }
    let near: Vec<(&str, String)> = known_words().filter(|(name, _)| one_slip(low, name)).collect();
    let (first, meaning) = near.first()?;
    near.iter().all(|(_, other)| other == meaning).then(|| (*first).to_owned())
}

/// Whether `a` is one edit from `b`: one letter changed, dropped, added, or two side by side swapped.
fn one_slip(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a == b {
        return false;
    }
    let first = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    match a.len().cmp(&b.len()) {
        std::cmp::Ordering::Equal => {
            let rest_a = &a[first + 1..];
            let rest_b = &b[first + 1..];
            rest_a == rest_b || (first + 1 < a.len() && a[first] == b[first + 1] && a[first + 1] == b[first] && a[first + 2..] == b[first + 2..])
        }
        std::cmp::Ordering::Less => b.len() == a.len() + 1 && a[first..] == b[first + 1..],
        std::cmp::Ordering::Greater => a.len() == b.len() + 1 && a[first + 1..] == b[first..],
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Putting it together

/// A reading being made: a date or a moment, and what it took.
struct Made {
    at: Option<Zoned>,
    day_only: bool,
    took: Vec<Took>,
}

fn combine(pieces: Vec<(usize, What)>, how: &How, corrected: bool) -> Read {
    let mut days: Vec<(usize, Vec<DayAlt>, bool, bool)> = Vec::new();
    let mut weeks: Vec<(i8, Option<i16>)> = Vec::new();
    let mut clocks: Vec<ClockAt> = Vec::new();
    let mut numbers: Vec<(usize, String)> = Vec::new();
    let mut parts: Vec<Part> = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    for (at, what) in pieces {
        match what {
            What::Day { alts, year, iso } => days.push((at, alts, year, iso)),
            What::Week { number, year } => weeks.push((number, year)),
            What::Clock { alts, bare } => clocks.push((at, alts, bare)),
            What::Number(digits) => numbers.push((at, digits)),
            What::Part(part) => parts.push(part),
            What::Tonight(part) => {
                days.push((at, vec![DayAlt::Said(Day::Relative(0))], false, false));
                parts.push(part);
            }
            What::Span(span) => spans.push(span),
            What::Impossible { day, month } => return Read::unread(Unread::NotADate { day, month }),
            What::At { date, time } => {
                days.push((at, vec![DayAlt::Fixed(date)], true, true));
                clocks.push((at, vec![(time, None)], None));
            }
        }
    }
    // A number alone: the hour, then the day of the month; four digits the clock, then the year.
    if numbers.len() == 1 && days.is_empty() && weeks.is_empty() && clocks.is_empty() && parts.is_empty() && spans.is_empty() {
        return finish(alone(&numbers[0].1, how), how, Reading::default_flags(corrected));
    }
    // Beside anything else, a number is a clock.
    for (at, digits) in numbers {
        let clock = if digits.len() == 4 {
            match four_digit_clock(&digits) {
                Some(time) => (at, vec![(time, None)], None),
                None => return Read::unread(Unread::Nothing),
            }
        } else {
            match int(&digits).filter(|hour| *hour < 24) {
                #[allow(clippy::cast_possible_truncation, reason = "under 24")]
                Some(hour) => (at, hour_alts(hour as i8, 0, false, how.twelve_hour), Some((hour as i8, 0))),
                None => return Read::unread(Unread::Nothing),
            }
        };
        clocks.push(clock);
    }
    if clocks.len() > 1 || spans.len() > 1 || parts.len() > 1 || weeks.len() > 1 {
        return Read::unread(Unread::Nothing);
    }
    // Two days: a weekday with the day it names further ("friday next week", "fredag i uge 2", "friday 1 january").
    let mut week_typed = None;
    let day: Option<(usize, Vec<DayAlt>, bool, bool)> = match (days.len(), weeks.first()) {
        (0, None) => None,
        (0, Some(&(number, year))) => {
            let Some(monday) = week_monday(number, year, how.now.date()) else { return Read::unread(Unread::Nothing) };
            week_typed = Some(number);
            Some((usize::MAX, vec![DayAlt::Fixed(monday)], year.is_some(), false))
        }
        (1, None) => days.pop(),
        (1, Some(&(number, year))) => {
            let (at, alts, _, _) = days.pop().unwrap_or_default();
            let (Some(weekday), true) = (alts[0].weekday(), alts.len() == 1) else { return Read::unread(Unread::Nothing) };
            let Some(monday) = week_monday(number, year, how.now.date()) else { return Read::unread(Unread::Nothing) };
            let Ok(date) = monday.checked_add(i64::from(Weekday::Monday.until(weekday)).days()) else { return Read::unread(Unread::Nothing) };
            week_typed = Some(number);
            Some((at, vec![DayAlt::Fixed(date)], year.is_some(), false))
        }
        (2, None) => {
            let weekday_at = days.iter().position(|(_, alts, ..)| alts.len() == 1 && alts[0].weekday().is_some());
            let Some(weekday_at) = weekday_at else { return Read::unread(Unread::Nothing) };
            let (at, alts, _, _) = days.remove(weekday_at);
            let weekday = alts[0].weekday().unwrap_or(Weekday::Monday);
            let (other_at, others, year, iso) = days.remove(0);
            if others == [DayAlt::NextWeek] {
                Some((at.min(other_at), vec![DayAlt::InNextWeek(weekday)], false, false))
            } else {
                let dated: Vec<(DayAlt, Date)> = others.iter().filter_map(|alt| Some((*alt, alt.date(None, how)?))).collect();
                if !dated.iter().all(|(alt, _)| matches!(alt, DayAlt::Fixed(_) | DayAlt::Said(Day::Date { .. }) | DayAlt::OfMonth(_))) || dated.is_empty() {
                    return Read::unread(Unread::Nothing);
                }
                let agree: Vec<DayAlt> = dated.iter().filter(|(_, date)| date.weekday() == weekday).map(|(alt, _)| *alt).collect();
                if agree.is_empty() {
                    return Read::unread(Unread::Mismatch { date: dated[0].1 });
                }
                Some((at.min(other_at), agree, year, iso))
            }
        }
        _ => return Read::unread(Unread::Nothing),
    };
    let part = parts.first().copied();
    let clock = clocks.pop();
    let iso = day.as_ref().is_some_and(|(_, _, _, iso)| *iso);
    // The clock's readings: a part of the day decides a bare hour's half, and beside an ISO date a bare hour is as
    // written, one reading.
    let times: Option<(usize, Times)> = match (clock, part) {
        (Some((at, _, Some((hour, minute)))), _) if iso => Some((at, vec![(Time::constant(hour % 24, minute, 0, 0), None)])),
        (Some((at, _, Some((hour, minute)))), Some(part)) if hour <= 12 => Some((at, vec![(part.hour_of(hour, minute), None)])),
        (Some((at, alts, _)), _) => Some((at, alts)),
        (None, Some(part)) => Some((usize::MAX, part.hours(how))),
        (None, None) => None,
    };
    let year = day.as_ref().is_some_and(|(_, _, year, _)| *year);
    let flags = Reading { week: week_typed, year, ..Reading::default_flags(corrected) };
    // A span: from now; with a day it names two.
    if let Some(span) = spans.first().copied() {
        if day.is_some() {
            return Read::unread(Unread::Nothing);
        }
        return finish(spanned(span, times.map(|(_, alts)| alts), how), how, flags);
    }
    let mut made = Vec::new();
    let day_alts: Vec<Option<DayAlt>> = match &day {
        Some((_, alts, ..)) => alts.iter().copied().map(Some).collect(),
        None => vec![None],
    };
    let time_alts: Vec<Option<(Time, Option<Took>)>> = match &times {
        Some((_, alts)) => alts.iter().copied().map(Some).collect(),
        None => vec![None],
    };
    let day_first = match (&day, &times) {
        (Some((day_at, ..)), Some((time_at, _))) => day_at <= time_at,
        _ => true,
    };
    let mut pairs = Vec::new();
    if day_first {
        for (index, day) in day_alts.iter().enumerate() {
            for time in &time_alts {
                pairs.push((index, *day, *time));
            }
        }
    } else {
        for time in &time_alts {
            for (index, day) in day_alts.iter().enumerate() {
                pairs.push((index, *day, *time));
            }
        }
    }
    for (index, day, time) in pairs {
        let mut took: Vec<Took> = time.and_then(|(_, took)| took).into_iter().collect();
        if index > 0 {
            took.push(match day {
                Some(DayAlt::Said(Day::Weekday(..))) => Took::NearerWeekday,
                _ => Took::OtherOrder,
            });
        }
        let at = match (day, time) {
            (Some(day), Some((time, _))) => day.date(Some(time), how).and_then(|date| moment(date, time, how)),
            (Some(day), None) => day.date(Some(how.hour), how).and_then(|date| moment(date, how.hour, how)),
            (None, Some((time, _))) => time_alone(time, how),
            (None, None) => None,
        };
        made.push(Made { at, day_only: time.is_none(), took });
    }
    finish(made, how, flags)
}

impl Reading {
    /// The flags of a reading before its moment is known (a template for [`finish`]).
    fn default_flags(corrected: bool) -> Reading {
        Reading { at: Zoned::default(), day_only: false, week: None, year: false, corrected, took: Vec::new() }
    }
}

/// `date` at `time` in the person's zone: a time that does not exist (the clocks going forward) is the next that does,
/// a time that comes twice the first.
fn moment(date: Date, time: Time, how: &How) -> Option<Zoned> {
    date.to_datetime(time).to_zoned(how.now.time_zone().clone()).ok()
}

/// A time with no day: today while it is ahead, else tomorrow.
fn time_alone(time: Time, how: &How) -> Option<Zoned> {
    let today = how.now.date();
    let date = if time > how.now.time() { today } else { today.tomorrow().ok()? };
    moment(date, time, how)
}

/// Now, to the minute.
fn now_minute(how: &How) -> Option<Zoned> {
    how.now.with().second(0).subsec_nanosecond(0).build().ok()
}

/// A span from now: hours and minutes exact, to the minute; days, weeks, months and years the calendar's, at the time
/// said, else at the field's hour, then at the hour it is now.
fn spanned(span: Span, times: Option<Times>, how: &How) -> Vec<Made> {
    let today = how.now.date();
    let date = match span {
        Span::Minutes(minutes) => {
            if times.is_some() {
                return Vec::new();
            }
            let at = now_minute(how).and_then(|now| now.checked_add(minutes.minutes()).ok());
            return vec![Made { at, day_only: false, took: Vec::new() }];
        }
        Span::Days(days) => today.checked_add(days.days()),
        Span::Months(months) => today.checked_add(months.months()),
        Span::Years(years) => today.checked_add(years.years()),
    };
    let Ok(date) = date else { return Vec::new() };
    let times = times.unwrap_or_else(|| {
        let now = how.now.time();
        vec![(how.hour, None), (Time::constant(now.hour(), now.minute(), 0, 0), Some(Took::HourNow))]
    });
    times.into_iter().map(|(time, took)| Made { at: moment(date, time, how), day_only: false, took: took.into_iter().collect() }).collect()
}

/// A number alone: the hour (both halves), then the next such day of the month; four digits the clock time, then the
/// year's 1 January where the year is ahead.
fn alone(digits: &str, how: &How) -> Vec<Made> {
    let mut made = Vec::new();
    let Some(number) = int(digits) else { return made };
    if digits.len() == 4 {
        if let Some(time) = four_digit_clock(digits) {
            made.push(Made { at: time_alone(time, how), day_only: false, took: Vec::new() });
        }
        if let Ok(year) = i16::try_from(number)
            && year > how.now.year()
            && let Ok(first) = Date::new(year, 1, 1)
        {
            made.push(Made { at: moment(first, how.hour, how), day_only: true, took: vec![Took::Year] });
        }
        return made;
    }
    #[allow(clippy::cast_possible_truncation, reason = "two digits")]
    let number = number as i8;
    if number < 24 {
        for (time, took) in hour_alts(number, 0, false, how.twelve_hour) {
            made.push(Made { at: time_alone(time, how), day_only: false, took: took.into_iter().collect() });
        }
    }
    if (1..=31).contains(&number) {
        let at = DayAlt::OfMonth(number).date(None, how).and_then(|date| moment(date, how.hour, how));
        made.push(Made { at, day_only: true, took: vec![Took::DayOfMonth] });
    }
    made
}

/// The readings made, in order: those that cannot be made left out, those too soon dropped where another remains, one
/// moment once, four at most.
fn finish(made: Vec<Made>, how: &How, flags: Reading) -> Read {
    let mut readings: Vec<Reading> = Vec::new();
    for made in made {
        let Some(at) = made.at else { continue };
        if readings.iter().any(|known| known.at.timestamp() == at.timestamp()) {
            continue;
        }
        readings.push(Reading { at, day_only: made.day_only, took: made.took, ..flags.clone() });
    }
    let soonest = how.now.timestamp().checked_add(jiff::SignedDuration::from_mins(how.soonest)).unwrap_or(how.now.timestamp());
    if readings.iter().any(|reading| reading.at.timestamp() >= soonest) {
        readings.retain(|reading| reading.at.timestamp() >= soonest);
    }
    readings.truncate(MOST);
    let unread = readings.is_empty().then_some(Unread::Nothing);
    Read { readings, unread }
}

#[cfg(test)]
mod tests;

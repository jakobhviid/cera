//! The sentence a new event's title reads (DESIGN.md, "The new event's card"; ARCHITECTURE.md, "Commands, Go To and
//! typed times"): "Lunch with Anna Friday 12:30 at Café Noir" read into a title, a time, a place and the people
//! invited, in English and Danish, each part with the span of the text it came from so the card can show what was read
//! before Return, and each reading one the person can take back ([`Reading::chips`], [`Dismissed`]).
//!
//! **What it reads.** The days ("today", "tomorrow", "monday", "next friday", "i dag", "i morgen", "på fredag",
//! "næste fredag"), dates ("3 March", "March 3rd", "3. marts", "3/3" in the locale's order, "3.3.", "2027-03-03", each
//! with or without a year; "den 5." for this month's fifth, or next month's once it has passed), times ("12:30",
//! "12.30", "5pm", "noon", "kl. 12", "at 3", "friday 9", "om eftermiddagen kl. 3", "om aftenen kl. 7"), ranges ("12-13",
//! "from 12 to 13", "fra 12 til 13", "9-5"), durations ("for 2 hours", "i 2 timer", "for 90 min", "for a day"), "all
//! day", a place ("at Café Noir", "på kontoret", "i kantinen", a lower-case "i" only) and people ("with Anna", "med Anna og Peter");
//! date ranges ("3-5 March", "3.-5. marts", "March 3-5", "from 3 to 5 March", "30 December to 2 January"), "tonight"
//! ("i aften"), a start from now ("in 2 hours", "om en time"; "in 3 days" a day); repeats ("every Tuesday", "every
//! weekday", "every other week", "daily until 3 March", "weekly, 10 times", "hver tirsdag", "hver anden uge", "på
//! hverdage"), reminders ("remind me 10 min before", "alert 1 hour", "påmind mig 1 time før") and a Proton Meet link
//! ("on Meet", "via Proton Meet", "med Meet"; never a bare "meet": "Meet Anna" is a title).
//!
//! **What it never does.** It never reads what it cannot show: text it cannot read stays in the title, a date that does
//! not exist ("31 February") is left in the title and noted, a weekday that is not the date beside it ("Friday 3
//! March" in a year where it is a Tuesday) reads neither, and a name that is no contact (or is two) invites no one and
//! says so. The result says what it made of each part, and the caller shows it.
//!
//! **The rules where it could go either way** (each is a test):
//! - **"from" or "fra" before a day** ("from tomorrow", "fra fredag") belongs to the day, not to the title.
//! - A **bare weekday** is the next such day from today, today included; if a time is given that is already past, a
//!   week on. "Next friday" is the Friday of the week after this one (weeks begin on the person's first day of the
//!   week). "This friday" is "friday".
//! - A **time with no day** is today while it is still ahead, else tomorrow. An explicit "today", a date or a weekday
//!   is never moved.
//! - A **date with no year** is this year's, or next year's when this year's has passed (a 29 February waits for the
//!   leap year); a date with a year is read as written, past or not.
//! - A **day with no time** is an all-day event, unless a length is given ("for 2 hours"), when it starts at the
//!   chosen time's hour or the next whole hour. **Nothing about when** is the time chosen in the grid, else an hour from
//!   the next whole hour.
//! - A **bare hour** ("at 3", "kl. 3", "friday 9") is read as written on a 24-hour clock; on a 12-hour clock 1 to 6
//!   is the afternoon (no one meets at 3 in the night), 7 to 11 the morning and 12 noon. Without a marker ("at",
//!   "kl.", "from", "fra") or a day or date before it, a bare number is no time: "Room 3" stays in the title.
//! - A **range** whose end is not after its start: with no am or pm and an end up to 12, 12 hours on if that is after
//!   the start ("9-5"), else the next day ("22:00-01:00"). With one side's am or pm, the other has it where that gives
//!   a start before the end ("11-1pm" is 11 am to 1 pm).
//! - **At** and **på** begin a place, except before a time ("at 3", "at noon", "at 12:30"); "på" before a day or date is
//!   "on" ("på fredag"). A place runs to the next part. Words that merely look like a part do not end it ("at
//!   Friday's"), but a bare number does not start a time inside it; "at 3 Main Street" is 3 o'clock and "Main
//!   Street".
//! - A name after **with** or **med** is a contact's full name, else a first name that one contact has (several
//!   people with it say so and invite no one), else an address typed. The name stays in the title too ("Lunch with
//!   Anna").
//! - Where two parts of a kind are given, the first is read and the second stays in the title. Reminders are the
//!   exception: each is read, ten at most (Proton's `MAX_NOTIFICATIONS`).
//! - **Tonight** is today, a bare hour with it the evening's ("tonight at 8" is 20:00); with no time it is 19:00.
//! - **In 2 hours** starts two hours from now, to the minute; "in 3 days" is a day, as "tomorrow" is.
//! - A **range of dates** with no time is an all-day event over its days; with a time it runs from the first day's
//!   start to the last day's end. A last day before the first in the year is the next year's ("30 December to 2
//!   January").
//! - A **repeat** follows the event's start. One on weekdays ("every Tuesday", "every weekday") starts on the first of
//!   them from the day read or chosen, today included, so "Gym every Tuesday 18" is the next Tuesday's. "Until" and "10
//!   times" are read only where a repeat is: "until 3 March" alone is no part of the event.
//! - A **reminder** of whole days for an all-day event is at 09:00 that many days before, as Proton's own choices are
//!   (the core's `calendar::sentence`).
//! - **Taken back** ([`Settings::dismissed`]): a reading the person removed is not read again, its words stay in the
//!   title, and nothing else reads them; a person removed is not invited.

use std::collections::HashMap;
use std::ops::Range;

use jiff::civil::{Date, Time, Weekday};
use jiff::{ToSpan as _, Zoned};

use crate::custom::{Custom, Ends, Frequency, Preset};
use crate::editing::DEFAULT_LENGTH;
use crate::recurrence::When;

/// The title of an event whose line gave none.
pub const UNTITLED: &str = "New Event";

/// A person the line can invite: a contact's name and one of their addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    pub name: String,
    pub email: String,
}

/// The contacts of the account the event goes to, indexed once for the many readings a person typing makes.
#[derive(Clone, Debug, Default)]
pub struct Directory {
    contacts: Vec<Contact>,
    full: HashMap<String, usize>,
    /// A first name (folded) to each distinct name that begins with it.
    first: HashMap<String, Vec<usize>>,
}

impl Directory {
    pub fn new(contacts: Vec<Contact>) -> Self {
        let folded: Vec<String> = contacts.iter().map(|contact| fold(&contact.name)).collect();
        let mut full = HashMap::new();
        let mut first: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, name) in folded.iter().enumerate() {
            let Some(head) = name.split_whitespace().next() else { continue };
            if full.contains_key(name) {
                continue;
            }
            full.insert(name.clone(), at);
            first.entry(head.to_owned()).or_default().push(at);
        }
        Self { contacts, full, first }
    }

    pub fn is_empty(&self) -> bool {
        self.contacts.is_empty()
    }

    fn person(&self, at: usize) -> Contact {
        self.contacts[at].clone()
    }
}

/// What the person has chosen in the grid before typing: an empty time, or a day (Month's).
#[derive(Clone, Debug)]
pub enum Chosen {
    Slot { start: Zoned, end: Zoned },
    Day(Date),
}

/// What the reading needs besides the text.
#[derive(Clone, Copy)]
pub struct Settings<'a> {
    /// Now, in the person's zone.
    pub now: &'a Zoned,
    /// The first day of the person's week ("next friday" is in the week after this one).
    pub week_start: Weekday,
    /// The clock is 12-hour: a bare 3 is the afternoon.
    pub twelve_hour: bool,
    /// Numeric dates are day first ("3/4" is 3 April), as the locale writes them; else month first.
    pub day_first: bool,
    pub chosen: Option<&'a Chosen>,
    pub directory: &'a Directory,
    /// What the person took back ([`Reading::chips`]): not read again.
    pub dismissed: &'a [Dismissed],
}

/// A reading the person took back, by its chip's ×: the words it was read from (folded), or a person invited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dismissed {
    Words(String),
    Person(String),
}

/// A reading of the sentence shown as a chip with ×, to be taken back: what it reads as ("Invites Jane Doe", "Proton
/// Meet link"), and what removing it takes back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub kind: PartKind,
    pub words: String,
    pub dismiss: Vec<Dismissed>,
}

/// How an event repeats, as the sentence read it: the custom rule's frequency, interval, a weekly rule's days (none
/// for the start's own) and its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repeat {
    pub frequency: Frequency,
    pub interval: u32,
    pub days: Vec<Weekday>,
    pub ends: Ends,
}

/// Monday to Friday.
const WEEKDAYS_ONLY: [Weekday; 5] = [Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday, Weekday::Friday];

impl Repeat {
    fn every(frequency: Frequency, interval: u32) -> Self {
        Repeat { frequency, interval, days: Vec::new(), ends: Ends::Never }
    }

    /// The rule as Repeat's Custom… edits it, for an event starting on `start`.
    pub fn custom(&self, start: Date) -> Custom {
        let mut custom = Custom::new(start);
        custom.frequency = self.frequency;
        custom.interval = self.interval.clamp(1, self.frequency.interval_max());
        if !self.days.is_empty() {
            custom.days = self.days.clone();
        }
        custom.ends = self.ends;
        custom
    }

    /// The RRULE value for an event over `when`, as the web calendar writes it.
    pub fn rule(&self, when: &When) -> String {
        match when {
            When::Timed { start, .. } => self.custom(start.date()).rule(start.date(), false, start.time_zone()),
            When::AllDay { first, .. } => self.custom(*first).rule(*first, true, &jiff::tz::TimeZone::UTC),
        }
    }

    /// In words, for an event starting on `start`, as the form's Repeat says it: a preset's name ("Every Week on
    /// Tuesday", "Every Weekday (Monday to Friday)"), else the custom rule's words ("Every 2 weeks on Monday, until 3
    /// March 2027").
    pub fn words(&self, start: Date) -> String {
        let custom = self.custom(start);
        match Preset::of(&custom, start) {
            Some(preset) => preset.title(start),
            None => custom.words(start),
        }
    }
}

/// What a part of the line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartKind {
    /// What is left of the line once the other parts are read. Names read as invitees stay in it.
    Title,
    Day,
    Time,
    Duration,
    AllDay,
    Place,
    /// A name (or address) read as someone invited; it lies inside the title's text.
    Invitee,
    /// How it repeats, with its end ("until 3 March", "10 times").
    Repeat,
    Reminder,
    /// A Proton Meet link asked for.
    Meet,
}

/// A part of the line and the bytes of the text it was read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub kind: PartKind,
    pub span: Range<usize>,
}

/// Something in the line that looked like a part and was not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub span: Range<usize>,
    pub kind: NoteKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteKind {
    /// A name after "with" that no contact has: no one is invited for it.
    NoContact(String),
    /// A first name that several contacts have.
    SeveralContacts(String),
    /// A date that does not exist ("31 February").
    NotADate,
    /// A weekday and a date that are not the same day.
    Mismatch,
}

/// What a line says.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// The text left once the days, times, lengths, "all day" and place are taken out: where the line says nothing
    /// else, the whole line. Empty where nothing is left; [`UNTITLED`] is then the event's.
    pub title: String,
    /// Always made: what the line says, else the time chosen, else an hour from the next whole hour.
    pub when: When,
    /// Whether the line itself said a day, a time, a length or "all day" (else `when` is what was chosen).
    pub reads_when: bool,
    pub place: Option<String>,
    pub invitees: Vec<Contact>,
    pub repeat: Option<Repeat>,
    /// Its reminders, each in minutes before the start, as said.
    pub reminders: Vec<i64>,
    /// A Proton Meet link was asked for.
    pub meet: bool,
    pub parts: Vec<Part>,
    pub notes: Vec<Note>,
}

impl Reading {
    /// The title to make the event with.
    pub fn event_title(&self) -> &str {
        if self.title.is_empty() { UNTITLED } else { &self.title }
    }
}

/// Reads `text` as an event, as `settings` says.
pub fn read(text: &str, settings: &Settings) -> Reading {
    let words = words(text);
    let blocked = vec![false; words.len()];
    let mut scan = Scan { text, words, settings, bare_range: false, repeats: true, blocked };
    let mut found;
    let mut rounds = 0;
    loop {
        found = scan.run();
        // Bare ranges ("12-13") count as times only where a day or date was read: "Room 3-4" is a room.
        if !scan.bare_range && found.pieces.iter().any(|piece| matches!(piece.what, What::Day(_))) {
            scan.bare_range = true;
            found = scan.run();
        }
        // "Until 3 March" and "10 times" end a repeat: with none, they are read as if they were not.
        if scan.repeats
            && !found.pieces.iter().any(|piece| matches!(piece.what, What::Repeat(_)))
            && found.pieces.iter().any(|piece| matches!(piece.what, What::Until { .. } | What::Count(_)))
        {
            scan.repeats = false;
            found = scan.run();
        }
        // A reading the person took back: its words are no part, and the line is read again without it.
        let mut newly = false;
        for piece in &found.pieces {
            if scan.is_dismissed(piece) {
                for at in piece.words.clone() {
                    newly |= !std::mem::replace(&mut scan.blocked[at], true);
                }
            }
        }
        rounds += 1;
        if !newly || rounds > 4 {
            break;
        }
    }
    scan.resolve(found)
}

/// The words of `text` as a reading taken back remembers them: folded, without the spaces and punctuation around them.
fn words_key(text: &str) -> String {
    fold(text).trim_matches(|c: char| !c.is_alphanumeric()).to_owned()
}

// ---------------------------------------------------------------------------------------------------------------
// Words

/// A word of the line: its bytes with the punctuation around it, and its letters.
struct Word {
    raw: Range<usize>,
    /// Without the punctuation around it, as typed.
    core: String,
    /// `core`, folded for matching.
    low: String,
    /// A comma or semicolon followed it.
    comma: bool,
}

/// Lower case, without the accents and the Danish letters, as the days' and months' names are written below.
pub(crate) fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'æ' => out.push_str("ae"),
            'ø' | 'ö' | 'ó' | 'ò' => out.push('o'),
            'å' | 'ä' | 'á' | 'à' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'í' | 'ï' => out.push('i'),
            'ú' | 'ü' => out.push('u'),
            'ç' => out.push('c'),
            '’' | '‘' => out.push('\''),
            '\u{2013}' | '\u{2014}' => out.push('-'),
            other => out.push(other),
        }
    }
    out
}

fn words(text: &str) -> Vec<Word> {
    const OPENING: &[char] = &['(', '[', '"', '“', '‘', '«'];
    const CLOSING: &[char] = &[',', ';', '!', '?', ')', ']', '"', '”', '’', '»', ':'];
    let mut out: Vec<Word> = Vec::new();
    let mut start: Option<usize> = None;
    for (at, c) in text.char_indices().chain(std::iter::once((text.len(), ' '))) {
        match (start, c.is_whitespace()) {
            (None, false) => start = Some(at),
            (Some(first), true) => {
                start = None;
                let raw = &text[first..at];
                let core = raw.trim_start_matches(OPENING).trim_end_matches(CLOSING);
                let comma = raw.ends_with([',', ';']);
                if core.is_empty() {
                    if comma && let Some(last) = out.last_mut() {
                        last.comma = true;
                    }
                    continue;
                }
                out.push(Word { raw: first..at, core: core.to_owned(), low: fold(core), comma });
            }
            _ => {}
        }
    }
    out
}

fn int(text: &str) -> Option<u32> {
    if !text.is_empty() && text.len() <= 4 && text.bytes().all(|byte| byte.is_ascii_digit()) { text.parse().ok() } else { None }
}

// ---------------------------------------------------------------------------------------------------------------
// Clocks

/// A time of day as written: its am or pm where it has one, and whether it was a bare number.
#[derive(Clone, Copy, Debug)]
struct Clock {
    hour: i8,
    minute: i8,
    pm: Option<bool>,
    bare: bool,
}

impl Clock {
    /// The time, a bare hour read as the clock says (see the module's rules).
    fn time(self, twelve_hour: bool) -> Time {
        let hour = match self.pm {
            Some(pm) => self.hour % 12 + if pm { 12 } else { 0 },
            None if self.bare && twelve_hour && (1..=6).contains(&self.hour) => self.hour + 12,
            None => self.hour,
        };
        Time::constant(hour, self.minute, 0, 0)
    }
}

/// A Danish day part that only changes a bare hour when a time follows it.
#[derive(Clone, Copy)]
enum DayPart {
    Morning,
    Afternoon,
    Evening,
}

impl DayPart {
    fn clock(self, clock: Clock) -> Clock {
        if !clock.bare || clock.pm.is_some() {
            return clock;
        }
        match (self, clock.hour) {
            (DayPart::Afternoon, 1..=6) | (DayPart::Evening, 1..=11) => Clock { pm: Some(true), ..clock },
            (DayPart::Morning, 1..=11) => Clock { pm: Some(false), ..clock },
            _ => clock,
        }
    }
}

/// "am", "pm", "a.m.", "p.m." as a word of its own, or at the end of a word: the word without it, and which it is.
fn split_meridiem(low: &str) -> (&str, Option<bool>) {
    for (suffix, pm) in [("a.m.", false), ("p.m.", true), ("a.m", false), ("p.m", true), ("am", false), ("pm", true)] {
        if let Some(rest) = low.strip_suffix(suffix) {
            return (rest, Some(pm));
        }
    }
    (low, None)
}

fn meridiem_word(low: &str) -> Option<bool> {
    match split_meridiem(low) {
        ("", pm) => pm,
        _ => None,
    }
}

/// A clock written with a colon, a dot or an am or pm, or "noon" and "midnight": not a bare number.
fn clock_word(low: &str) -> Option<Clock> {
    match low {
        "noon" | "midday" => return Some(Clock { hour: 12, minute: 0, pm: None, bare: false }),
        "midnight" => return Some(Clock { hour: 0, minute: 0, pm: None, bare: false }),
        _ => {}
    }
    let (digits, pm) = split_meridiem(low);
    let (hour, minute) = match digits.split_once([':', '.']) {
        Some((hour, minute)) if minute.len() == 2 => (int(hour)?, int(minute)?),
        Some(_) => return None,
        None if pm.is_some() => (int(digits)?, 0),
        None => return None,
    };
    let valid = match pm {
        Some(_) => (1..=12).contains(&hour),
        None => hour < 24,
    };
    if !valid || minute >= 60 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, reason = "an hour and a minute, checked above")]
    Some(Clock { hour: hour as i8, minute: minute as i8, pm, bare: false })
}

/// "9", "09", "12": an hour with nothing else.
fn bare_clock(low: &str) -> Option<Clock> {
    if low.len() > 2 {
        return None;
    }
    let hour = int(low)?;
    #[allow(clippy::cast_possible_truncation, reason = "an hour, checked below")]
    (hour < 24).then_some(Clock { hour: hour as i8, minute: 0, pm: None, bare: true })
}

// ---------------------------------------------------------------------------------------------------------------
// Days

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Day {
    /// Days from today.
    Relative(i64),
    /// A weekday, "next" the one in the next week.
    Weekday(Weekday, bool),
    Date { day: i8, month: i8, year: Option<i16> },
    /// From one date to another, both days whole: "3-5 March".
    Span { day: i8, month: i8, year: Option<i16>, last_day: i8, last_month: i8 },
    /// Today, in the evening.
    Tonight,
    /// A date that does not exist.
    Impossible,
}

const WEEKDAYS: &[(&str, Weekday, bool)] = &[
    ("monday", Weekday::Monday, false),
    ("mon", Weekday::Monday, true),
    ("tuesday", Weekday::Tuesday, false),
    ("tue", Weekday::Tuesday, true),
    ("tues", Weekday::Tuesday, true),
    ("wednesday", Weekday::Wednesday, false),
    ("wed", Weekday::Wednesday, true),
    ("thursday", Weekday::Thursday, false),
    ("thu", Weekday::Thursday, true),
    ("thur", Weekday::Thursday, true),
    ("thurs", Weekday::Thursday, true),
    ("friday", Weekday::Friday, false),
    ("fri", Weekday::Friday, true),
    ("saturday", Weekday::Saturday, false),
    ("sat", Weekday::Saturday, true),
    ("sunday", Weekday::Sunday, false),
    ("sun", Weekday::Sunday, true),
    ("mandag", Weekday::Monday, false),
    ("tirsdag", Weekday::Tuesday, false),
    ("tirs", Weekday::Tuesday, true),
    ("onsdag", Weekday::Wednesday, false),
    ("ons", Weekday::Wednesday, true),
    ("torsdag", Weekday::Thursday, false),
    ("tors", Weekday::Thursday, true),
    ("fredag", Weekday::Friday, false),
    ("fre", Weekday::Friday, true),
    ("lordag", Weekday::Saturday, false),
    ("loerdag", Weekday::Saturday, false),
    ("lor", Weekday::Saturday, true),
    ("sondag", Weekday::Sunday, false),
    ("soendag", Weekday::Sunday, false),
    ("son", Weekday::Sunday, true),
];

const MONTHS: &[(&str, i8)] = &[
    ("january", 1),
    ("jan", 1),
    ("januar", 1),
    ("february", 2),
    ("feb", 2),
    ("februar", 2),
    ("march", 3),
    ("mar", 3),
    ("marts", 3),
    ("april", 4),
    ("apr", 4),
    ("may", 5),
    ("maj", 5),
    ("june", 6),
    ("jun", 6),
    ("juni", 6),
    ("july", 7),
    ("jul", 7),
    ("juli", 7),
    ("august", 8),
    ("aug", 8),
    ("september", 9),
    ("sep", 9),
    ("sept", 9),
    ("october", 10),
    ("oct", 10),
    ("oktober", 10),
    ("okt", 10),
    ("november", 11),
    ("nov", 11),
    ("december", 12),
    ("dec", 12),
];

fn weekday_word(low: &str) -> Option<(Weekday, bool)> {
    let low = low.strip_suffix('.').unwrap_or(low);
    WEEKDAYS.iter().find(|(name, ..)| *name == low).map(|(_, weekday, abbreviated)| (*weekday, *abbreviated))
}

fn month_word(low: &str) -> Option<i8> {
    let low = low.strip_suffix('.').unwrap_or(low);
    MONTHS.iter().find(|(name, _)| *name == low).map(|(_, month)| *month)
}

/// The days in `month`, 29 for February (a year with no 29th is checked where the year is known).
fn month_length(month: i8) -> i8 {
    match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// "3", "3.", "3rd", "1st", "22nd", "4th": a day of the month.
fn ordinal(low: &str) -> Option<i8> {
    let digits = low.strip_suffix('.').or_else(|| ["st", "nd", "rd", "th"].iter().find_map(|suffix| low.strip_suffix(suffix))).unwrap_or(low);
    let day = int(digits).filter(|_| digits.len() <= 2)?;
    #[allow(clippy::cast_possible_truncation, reason = "at most two digits")]
    (1..=31).contains(&day).then_some(day as i8)
}

/// A year in the 2000s, four digits.
fn year_word(low: &str) -> Option<i16> {
    let year = int(low).filter(|_| low.len() == 4)?;
    #[allow(clippy::cast_possible_truncation, reason = "four digits")]
    (2000..=2099).contains(&year).then_some(year as i16)
}

/// A year written with two digits or four, as the 2000s.
fn short_year(text: &str) -> Option<i16> {
    match text.len() {
        2 => int(text).map(|year| 2000 + year as i16),
        4 => year_word(text),
        _ => None,
    }
}

/// A date made of a day, a month and maybe a year; one that does not exist (31 February) is [`Day::Impossible`].
fn date_of(day: i8, month: i8, year: Option<i16>) -> Day {
    let exists = (1..=12).contains(&month)
        && day >= 1
        && day <= month_length(month)
        && year.is_none_or(|year| Date::new(year, month, day).is_ok());
    if exists { Day::Date { day, month, year } } else { Day::Impossible }
}

/// A range of dates, the last given by its day and month and found from the first; none where the last is before the
/// first in the same month ("5-3 March"), and [`Day::Impossible`] where either does not exist.
fn span_of(day: i8, month: i8, year: Option<i16>, last_day: i8, last_month: i8) -> Option<Day> {
    if matches!(date_of(day, month, year), Day::Impossible) || matches!(date_of(last_day, last_month, None), Day::Impossible) {
        return Some(Day::Impossible);
    }
    if last_month == month && last_day <= day {
        return None;
    }
    Some(Day::Span { day, month, year, last_day, last_month })
}

/// The last day of a range beginning on `first`: this year's, or the next's where it would come before `first`.
fn span_last(first: Date, last_day: i8, last_month: i8) -> Option<Date> {
    let this = Date::new(first.year(), last_month, last_day).ok();
    match this {
        Some(last) if last > first => Some(last),
        _ => Date::new(first.year() + 1, last_month, last_day).ok(),
    }
}

/// The most reminders an event may have (Proton's `MAX_NOTIFICATIONS`).
const MAX_REMINDERS: usize = 10;

/// The day `when` starts on, in its own zone.
fn first_date(when: &When) -> Date {
    match when {
        When::Timed { start, .. } => start.date(),
        When::AllDay { first, .. } => *first,
    }
}

/// `when` moved `days` later, its times of day kept.
fn shifted(when: &When, days: i64) -> When {
    match when {
        When::Timed { start, end } => match (start.checked_add(days.days()), end.checked_add(days.days())) {
            (Ok(start), Ok(end)) => When::Timed { start, end },
            _ => when.clone(),
        },
        When::AllDay { first, last } => match (first.checked_add(days.days()), last.checked_add(days.days())) {
            (Ok(first), Ok(last)) => When::AllDay { first, last },
            _ => when.clone(),
        },
    }
}

/// A weekday after "every" or "on": "tuesday", "tue" (not where `plural_only`), "tuesdays", "tirsdage".
fn weekday_plural(low: &str, plural_only: bool) -> Option<Weekday> {
    for suffix in ["s", "e"] {
        if let Some((day, false)) = low.strip_suffix(suffix).and_then(weekday_word) {
            return Some(day);
        }
    }
    if plural_only { None } else { weekday_word(low).map(|(day, _)| day) }
}

const DAY_MINUTES: i64 = 1_440;

/// The minutes in a unit a reminder or a start from now is said in.
fn unit_minutes(low: &str) -> Option<f64> {
    match low {
        "week" | "weeks" | "uge" | "uger" | "w" => Some(7.0 * 1_440.0),
        _ => match unit_of(low)? {
            Unit::Minute => Some(1.0),
            Unit::Hour => Some(60.0),
            Unit::Day => Some(1_440.0),
        },
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Pieces

#[derive(Clone, Copy, Debug, PartialEq)]
enum Length {
    Minutes(i64),
    Days(i64),
}

#[derive(Clone, Debug)]
enum What {
    Day(Day),
    Time { start: Clock, end: Option<Clock> },
    Length(Length),
    AllDay,
    Place(String),
    With { people: Vec<Contact> },
    Repeat(Repeat),
    /// A repeat's last day; `before`: the day before it ("until March" is until the end of February).
    Until { day: Day, before: bool },
    /// A repeat's number of times.
    Count(u32),
    /// Reminders, in minutes before.
    Reminders(Vec<i64>),
    Meet,
    /// A start so many minutes from now.
    FromNow(i64),
}

#[derive(Clone, Debug)]
struct Piece {
    /// The words it was read from.
    words: Range<usize>,
    what: What,
}

struct Found {
    pieces: Vec<Piece>,
    notes: Vec<Note>,
}

/// Words that make no name after "with".
const NOT_NAMES: &[&str] = &[
    "the", "a", "an", "my", "our", "his", "her", "their", "your", "them", "him", "us", "me", "everyone", "team", "den", "det", "en", "et", "min", "mit", "vores",
    "hans", "hendes", "deres", "dit", "din", "os", "mig", "ham", "hende", "alle",
];

struct Scan<'a> {
    text: &'a str,
    words: Vec<Word>,
    settings: &'a Settings<'a>,
    /// Bare ranges ("12-13") are times (a day or date was read).
    bare_range: bool,
    /// "Until" and "10 times" are read (a repeat was).
    repeats: bool,
    /// Words a reading taken back was read from: no part, and no part reads across them.
    blocked: Vec<bool>,
}

type Hit<T> = Option<(usize, T)>;
/// The names after "with" that no one is invited for, each with the words it was.
type Missed = Vec<(Range<usize>, NoteKind)>;

impl Scan<'_> {
    fn low(&self, at: usize) -> &str {
        self.words.get(at).map_or("", |word| word.low.as_str())
    }

    fn is_month_at(&self, at: usize) -> bool {
        month_word(self.low(at)).is_some()
    }

    fn run(&self) -> Found {
        let mut pieces = Vec::new();
        let mut notes = Vec::new();
        let mut day_ended = None;
        let mut at = 0;
        while at < self.words.len() {
            if self.is_blocked(at) {
                at += 1;
                continue;
            }
            if let Some((next, what)) = self.part_at(at, day_ended == Some(at)) {
                if let What::Day(Day::Impossible) = what {
                    notes.push(Note { span: self.span(at..next), kind: NoteKind::NotADate });
                    at += 1;
                    continue;
                }
                if matches!(what, What::Day(_)) {
                    day_ended = Some(next);
                }
                pieces.push(Piece { words: at..next, what });
                at = next;
                continue;
            }
            if let Some((next, place)) = self.place_at(at) {
                pieces.push(Piece { words: at..next, what: What::Place(place) });
                at = next;
                continue;
            }
            at += 1;
        }
        Found { pieces, notes }
    }

    fn span(&self, words: Range<usize>) -> Range<usize> {
        self.words[words.start].raw.start..self.words[words.end - 1].raw.end
    }

    fn is_blocked(&self, at: usize) -> bool {
        self.blocked.get(at).copied().unwrap_or(false)
    }

    /// Whether `piece` was read from words the person took back (a person invited is taken back by address).
    fn is_dismissed(&self, piece: &Piece) -> bool {
        if matches!(piece.what, What::With { .. }) || self.settings.dismissed.is_empty() {
            return false;
        }
        let key = words_key(&self.text[self.span(piece.words.clone())]);
        self.settings.dismissed.iter().any(|dismissed| matches!(dismissed, Dismissed::Words(words) if *words == key))
    }

    /// Whatever part but a place begins at `at`; `after_day`: a day or date ended just before it. None across words
    /// taken back.
    fn part_at(&self, at: usize, after_day: bool) -> Hit<What> {
        if self.is_blocked(at) {
            return None;
        }
        let (next, what) = self.part_here(at, after_day)?;
        if (at..next).any(|word| self.is_blocked(word)) {
            return None;
        }
        Some((next, what))
    }

    fn part_here(&self, at: usize, after_day: bool) -> Hit<What> {
        if let Some(next) = self.meet_at(at) {
            return Some((next, What::Meet));
        }
        if let Some((next, repeat)) = self.repeat_at(at) {
            return Some((next, What::Repeat(repeat)));
        }
        if self.repeats
            && let Some(hit) = self.ends_at(at)
        {
            return Some(hit);
        }
        if let Some((next, minutes)) = self.reminder_at(at) {
            return Some((next, What::Reminders(minutes)));
        }
        if let Some(hit) = self.ahead_at(at) {
            return Some(hit);
        }
        // "on friday", "på fredag", "on the 3rd of March".
        if matches!(self.low(at), "on" | "pa" | "paa")
            && let Some((next, day)) = self.day_at(at + 1, true)
            && day != Day::Impossible
        {
            return Some((next, What::Day(day)));
        }
        if let Some((next, day)) = self.day_at(at, false) {
            return Some((next, What::Day(day)));
        }
        if let Some((next, (start, end))) = self.time_at(at, after_day) {
            return Some((next, What::Time { start, end }));
        }
        if let Some((next, length)) = self.length_at(at) {
            return Some((next, What::Length(length)));
        }
        if let Some(next) = self.all_day_at(at) {
            return Some((next, What::AllDay));
        }
        if let Some((next, people, _)) = self.with_at(at) {
            return Some((next, What::With { people }));
        }
        None
    }

    // ---- days

    fn day_at(&self, at: usize, abbreviated_ok: bool) -> Hit<Day> {
        let low = self.low(at);
        if low.is_empty() {
            return None;
        }
        let relative = match low {
            "today" | "idag" => Some(0),
            "tomorrow" | "imorgen" => Some(1),
            "yesterday" | "igar" | "igaar" => Some(-1),
            "overmorgen" => Some(2),
            _ => None,
        };
        if let Some(days) = relative {
            return Some((at + 1, Day::Relative(days)));
        }
        match (low, self.low(at + 1)) {
            ("tonight" | "tonite" | "iaften", _) => return Some((at + 1, Day::Tonight)),
            ("this", "evening") | ("i", "aften") => return Some((at + 2, Day::Tonight)),
            // "from 3 to 5 March", "fra 3. til 5. marts".
            ("from" | "fra", _) => {
                if let Some((next, span @ Day::Span { .. })) = self.date_at(at + 1) {
                    return Some((next, span));
                }
                // "from tomorrow", "fra fredag": the word belongs to the day, not to the title. A bare number
                // is no day here ("from 12 to 13" is a time, read where it begins).
                if let Some((next, day)) = self.day_at(at + 1, false)
                    && day != Day::Impossible
                {
                    return Some((next, day));
                }
            }
            _ => {}
        }
        if low == "i" {
            let days = match self.low(at + 1) {
                "dag" => Some(0),
                "morgen" => Some(1),
                "gar" | "gaar" => Some(-1),
                "overmorgen" => Some(2),
                _ => None,
            };
            if let Some(days) = days {
                return Some((at + 2, Day::Relative(days)));
            }
        }
        if low == "day" && self.low(at + 1) == "after" && self.low(at + 2) == "tomorrow" {
            return Some((at + 3, Day::Relative(2)));
        }
        // A weekday, "next" or "this" before it.
        let (weekday_at, next, modified) = match low {
            "next" | "naeste" => (at + 1, true, true),
            "this" | "denne" | "kommende" | "coming" => (at + 1, false, true),
            _ => (at, false, false),
        };
        if let Some((weekday, abbreviated)) = weekday_word(self.low(weekday_at)) {
            let followed_by_time = self.words.get(weekday_at + 1).is_some_and(|word| word.low.starts_with(|c: char| c.is_ascii_digit()) || matches!(word.low.as_str(), "noon" | "midnight"));
            // "sat" and "sun" are words too: an abbreviation counts after "next", "on", or before a time.
            if !abbreviated || modified || abbreviated_ok || followed_by_time {
                return Some((weekday_at + 1, Day::Weekday(weekday, next)));
            }
        }
        self.date_at(at)
    }

    /// A date, or a range of dates.
    fn date_at(&self, at: usize) -> Hit<Day> {
        if let Some(span) = self.span_at(at) {
            return Some(span);
        }
        let (next, day) = self.single_date_at(at)?;
        // "30 December to 2 January", "3. marts - 5. marts".
        if let Day::Date { day: first, month, year } = day
            && matches!(self.low(next), "-" | "to" | "til")
            && let Some((end, Day::Date { day: last_day, month: last_month, year: last_year })) = self.single_date_at(next + 1)
            && let Some(span) = span_of(first, month, year.or(last_year), last_day, last_month)
        {
            return Some((end, span));
        }
        Some((next, day))
    }

    /// "3-5 March", "3.-5. marts", "3 to 5 March", "3. til 5. marts", "March 3-5".
    fn span_at(&self, at: usize) -> Hit<Day> {
        let low = self.low(at);
        let month_after = |month_at: usize| -> Option<(usize, i8, Option<i16>)> {
            let month_at = if self.low(month_at) == "of" { month_at + 1 } else { month_at };
            let month = month_word(self.low(month_at))?;
            let year = self.words.get(month_at + 1).and_then(|word| year_word(&word.low));
            Some((month_at + 1 + usize::from(year.is_some()), month, year))
        };
        let pair = |word: &str| -> Option<(i8, i8)> {
            let (first, last) = word.split_once('-')?;
            Some((ordinal(first)?, ordinal(last)?))
        };
        if let Some((first, last)) = pair(low)
            && let Some((end, month, year)) = month_after(at + 1)
        {
            return Some((end, span_of(first, month, year, last, month)?));
        }
        if let Some(first) = ordinal(low)
            && matches!(self.low(at + 1), "-" | "to" | "til")
            && let Some(last) = ordinal(self.low(at + 2))
            && let Some((end, month, year)) = month_after(at + 3)
        {
            return Some((end, span_of(first, month, year, last, month)?));
        }
        if let Some(month) = month_word(low)
            && let Some((first, last)) = pair(self.low(at + 1))
        {
            let year = self.words.get(at + 2).and_then(|word| year_word(&word.low));
            return Some((at + 2 + usize::from(year.is_some()), span_of(first, month, year, last, month)?));
        }
        None
    }

    fn single_date_at(&self, at: usize) -> Hit<Day> {
        let low = self.low(at);
        // "2027-03-03"
        if low.len() == 10
            && let [year, month, day] = low.split('-').collect::<Vec<_>>()[..]
            && let (Some(year), Some(month), Some(day)) = (year_word(year), int(month), int(day))
        {
            #[allow(clippy::cast_possible_truncation, reason = "two digits")]
            return Some((at + 1, date_of(day as i8, month as i8, Some(year))));
        }
        // "3/3", "3/3/27", "3/3/2027", in the locale's order.
        if low.contains('/') {
            let parts: Vec<&str> = low.split('/').collect();
            if (2..=3).contains(&parts.len()) && parts.iter().all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) && part.len() <= 4) {
                let (first, second) = (int(parts[0])?, int(parts[1])?);
                let (day, month) = if self.settings.day_first { (first, second) } else { (second, first) };
                let year = match parts.get(2) {
                    Some(year) => Some(short_year(year)?),
                    None => None,
                };
                #[allow(clippy::cast_possible_truncation, reason = "at most four digits, checked by date_of")]
                let (day, month) = (day.min(99) as i8, month.min(99) as i8);
                return Some((at + 1, date_of(day, month, year)));
            }
        }
        // "3.3.", "3.3.2027", "3.3.27": the Danish way, day first always.
        if low.contains('.') && !low.contains(':') {
            let parts: Vec<&str> = low.split('.').collect();
            let shaped = match parts.as_slice() {
                [day, month, ""] | [day, month] if day.len() <= 2 && month.len() <= 2 && parts.len() == 3 => Some((day, month, None)),
                [day, month, year] | [day, month, year, ""] if year.len() == 2 || year.len() == 4 => Some((day, month, Some(year))),
                _ => None,
            };
            if let Some((day, month, year)) = shaped
                && let (Some(day), Some(month)) = (int(day), int(month))
                && (1..=12).contains(&month)
                && (1..=31).contains(&day)
            {
                let year = year.and_then(|year| short_year(year));
                #[allow(clippy::cast_possible_truncation, reason = "checked above")]
                return Some((at + 1, date_of(day as i8, month as i8, year)));
            }
        }
        // "the 3rd of March", "den 3. marts", "d. 3. marts"
        let (start, _) = if matches!(low, "the" | "den" | "d.") && ordinal(self.low(at + 1)).is_some() { (at + 1, true) } else { (at, false) };
        // "3 March", "3rd of March", "3. marts"
        if let Some(day) = ordinal(self.low(start)) {
            let mut month_at = start + 1;
            if self.low(month_at) == "of" {
                month_at += 1;
            }
            if let Some(month) = month_word(self.low(month_at)) {
                let year = self.words.get(month_at + 1).and_then(|word| year_word(&word.low));
                return Some((month_at + 1 + usize::from(year.is_some()), date_of(day, month, year)));
            }
        }
        // "March 3", "March 3rd", "marts 3"
        if let Some(month) = month_word(low)
            && let Some(day) = ordinal(self.low(at + 1))
            && !self.low(at + 1).ends_with('.')
        {
            let year = self.words.get(at + 2).and_then(|word| year_word(&word.low));
            return Some((at + 2 + usize::from(year.is_some()), date_of(day, month, year)));
        }
        // Danish only: "den 5." and "d. 5." mean the fifth of this month, or of next month once it has passed.
        if matches!(low, "den" | "d.")
            && let Some(day) = ordinal(self.low(at + 1))
        {
            let today = self.settings.now.date();
            let (month, year) = if today.day() <= day {
                (today.month(), today.year())
            } else if today.month() == 12 {
                (1, today.year() + 1)
            } else {
                (today.month() + 1, today.year())
            };
            return Some((at + 2, date_of(day, month, Some(year))));
        }
        None
    }

    // ---- times

    /// Whether `at` is "am" or "pm" and ends the clock before it: the clock with it, and the word after.
    fn with_meridiem(&self, at: usize, clock: Clock) -> (usize, Option<Clock>) {
        if clock.pm.is_none()
            && !clock.bare
            && let Some(pm) = meridiem_word(self.low(at))
            && (1..=12).contains(&clock.hour)
        {
            return (at + 1, Some(Clock { pm: Some(pm), ..clock }));
        }
        (at, None)
    }

    /// A clock at `at`: written with a colon, a dot or an am or pm (a number then "pm" too), or, where `bare` allows
    /// it, a bare hour.
    fn clock_at(&self, at: usize, bare: bool) -> Hit<Clock> {
        let low = self.low(at);
        if let Some(clock) = clock_word(low) {
            return match self.with_meridiem(at + 1, clock) {
                (next, Some(clock)) => Some((next, clock)),
                _ => Some((at + 1, clock)),
            };
        }
        if let Some(clock) = bare_clock(low) {
            if let Some(pm) = meridiem_word(self.low(at + 1))
                && (1..=12).contains(&clock.hour)
            {
                return Some((at + 2, Clock { pm: Some(pm), bare: false, ..clock }));
            }
            if bare && !self.is_month_at(at + 1) {
                return Some((at + 1, clock));
            }
        }
        None
    }

    /// "12-13", "12:30-13:30", "9-5", "5-6pm" as one word.
    fn range_word(&self, at: usize, bare: bool) -> Hit<(Clock, Clock)> {
        let low = self.low(at);
        let cut = low.find('-')?;
        let (first, second) = (&low[..cut], &low[cut + 1..]);
        let parse = |text: &str| clock_word(text).or_else(|| bare_clock(text));
        let (first, second) = (parse(first)?, parse(second)?);
        if !bare && first.bare && second.bare {
            return None;
        }
        let (next, second) = match self.with_meridiem(at + 1, second) {
            (next, Some(second)) => (next, second),
            _ => (at + 1, second),
        };
        Some((next, (first, second)))
    }

    /// A start and maybe an end at `at`: `bare_start` lets the start be a bare hour, `bare_range` a bare range.
    fn time_run(&self, at: usize, bare_start: bool, bare_range: bool) -> Hit<(Clock, Option<Clock>)> {
        if let Some((next, (start, end))) = self.range_word(at, bare_range || bare_start) {
            return Some((next, (start, Some(end))));
        }
        let (next, start) = self.clock_at(at, bare_start)?;
        // "12 to 13", "12 - 13", "12 til 13".
        if matches!(self.low(next), "-" | "to" | "til" | "until" | "till" | "indtil")
            && let Some((end_next, end)) = self.clock_at(next + 1, true)
        {
            return Some((end_next, (start, Some(end))));
        }
        Some((next, (start, None)))
    }

    fn day_part_at(&self, at: usize) -> Option<(usize, DayPart)> {
        match (self.low(at), self.low(at + 1)) {
            ("om", "eftermiddagen") | ("i", "eftermiddag") => Some((at + 2, DayPart::Afternoon)),
            ("om", "aftenen") | ("i", "aften") => Some((at + 2, DayPart::Evening)),
            ("om", "morgenen") => Some((at + 2, DayPart::Morning)),
            _ => None,
        }
    }

    fn time_at(&self, at: usize, after_day: bool) -> Hit<(Clock, Option<Clock>)> {
        if let Some((next, part)) = self.day_part_at(at) {
            let mut start_at = next;
            if matches!(self.low(start_at), "at" | "kl" | "kl." | "klokken" | "from" | "fra") {
                start_at += 1;
            }
            let (next, (start, end)) = self.time_run(start_at, true, true)?;
            return Some((
                next,
                (part.clock(start), end.map(|clock| part.clock(clock))),
            ));
        }
        if matches!(self.low(at), "at" | "kl" | "kl." | "klokken" | "@" | "from" | "fra") {
            let (next, (start, end)) = self.time_run(at + 1, true, true)?;
            return Some((next, (start, end)));
        }
        if let Some((next, (start, end))) = self.time_run(at, false, self.bare_range) {
            return Some((next, (start, end)));
        }
        if after_day {
            let (next, (start, end)) = self.time_run(at, true, true)?;
            return Some((next, (start, end)));
        }
        None
    }

    // ---- lengths

    fn length_at(&self, at: usize) -> Hit<Length> {
        if !matches!(self.low(at), "for" | "i") {
            return None;
        }
        let first = self.low(at + 1);
        // "for an hour", "for a day", "i en time".
        if matches!(first, "an" | "a" | "en" | "et")
            && let Some(unit) = unit_of(self.low(at + 2))
        {
            return Some((at + 3, unit.times(1.0)?));
        }
        // "for half an hour", "i en halv time".
        let halves: &[&[&str]] = &[&["half", "an", "hour"], &["half", "hour"], &["a", "half", "hour"], &["halv", "time"], &["en", "halv", "time"], &["half", "an", "hr"]];
        for words in halves {
            if words.iter().enumerate().all(|(offset, word)| self.low(at + 1 + offset) == *word) {
                return Some((at + 1 + words.len(), Length::Minutes(30)));
            }
        }
        // "for 2 hours", "for 1.5 hours", "i 2 timer", "for 90 min".
        let amount = first.replace(',', ".");
        if let Ok(count) = amount.parse::<f64>()
            && !first.is_empty()
            && first.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.' || byte == b',')
            && let Some(unit) = unit_of(self.low(at + 2))
        {
            return Some((at + 3, unit.times(count)?));
        }
        // "for 2h", "for 90m", "for 1h30".
        compact_length(first).map(|length| (at + 2, length))
    }

    fn all_day_at(&self, at: usize) -> Option<usize> {
        match (self.low(at), self.low(at + 1)) {
            ("all", "day") | ("hele", "dagen") => Some(at + 2),
            ("all-day" | "allday" | "heldags", _) => Some(at + 1),
            _ => None,
        }
    }

    // ---- places and people

    /// A place beginning with "at", "på", "i" or "@": its words up to the next part.
    fn place_at(&self, at: usize) -> Hit<String> {
        if !matches!(self.low(at), "at" | "pa" | "paa" | "i" | "@") {
            return None;
        }
        // Danish "i" as written, in lower case: "I" is English's "I" and Danish's "you", never a place's start.
        if self.low(at) == "i" && self.words.get(at).is_some_and(|word| word.core != "i") {
            return None;
        }
        let first = at + 1;
        if self.low(at) == "i" {
            let first_word = self.low(first);
            let numeric = !first_word.is_empty()
                && first_word.bytes().all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b','));
            if numeric
                || self.day_at(at, false).is_some()
                || self.length_at(at).is_some()
                || self.day_part_at(at).is_some()
            {
                return None;
            }
        }
        if first >= self.words.len() || self.is_blocked(first) || self.part_at(first, false).is_some() {
            return None;
        }
        let mut end = first + 1;
        while end < self.words.len() && !self.is_blocked(end) && self.part_at(end, false).is_none() {
            end += 1;
        }
        let span = self.span(first..end);
        let place = self.text[span].trim_end_matches([',', ';']).trim();
        (!place.is_empty()).then(|| (end, place.to_owned()))
    }

    /// The people after "with" or "med": each a contact's name (the longest of up to four words), else a first name
    /// one contact has, else an address; separated by "and", "og", "&" or commas. Names that are no contact, or are
    /// several, come back as what was missed (and invite no one).
    fn with_at(&self, at: usize) -> Option<(usize, Vec<Contact>, Missed)> {
        if !matches!(self.low(at), "with" | "med") {
            return None;
        }
        let mut people: Vec<Contact> = Vec::new();
        let mut missed = Vec::new();
        let mut next = at + 1;
        let mut consumed = at + 1;
        while let Some(word) = self.words.get(next).filter(|_| !self.is_blocked(next)) {
            match self.person_at(next) {
                Ok((end, person)) => {
                    if !people.iter().any(|known| known.email.eq_ignore_ascii_case(&person.email)) {
                        people.push(person);
                    }
                    next = end;
                }
                Err(Miss::Several) => {
                    missed.push((self.span(next..next + 1), NoteKind::SeveralContacts(word.core.clone())));
                    next += 1;
                }
                Err(Miss::NoContact) => {
                    // Right after "with" any word that could be a name is one; after "and" only one written as a name.
                    let named = word.core.starts_with(char::is_uppercase) || (next == at + 1 && self.looks_like_a_name(next));
                    if !named {
                        break;
                    }
                    missed.push((self.span(next..next + 1), NoteKind::NoContact(word.core.clone())));
                    next += 1;
                }
                Err(Miss::NotAName) => break,
            }
            consumed = next;
            // "and Peter", ", Peter".
            if matches!(self.low(next), "and" | "og" | "&") {
                next += 1;
            } else if !self.words[next - 1].comma {
                break;
            }
        }
        (consumed > at + 1).then_some((consumed, people, missed))
    }

    fn names_missed(&self, at: usize) -> Missed {
        self.with_at(at).map(|(_, _, missed)| missed).unwrap_or_default()
    }

    /// A lower case word that may be a name: letters, not one of the words people use after "with".
    fn looks_like_a_name(&self, at: usize) -> bool {
        let low = self.low(at);
        low.len() >= 2 && low.chars().all(char::is_alphabetic) && !NOT_NAMES.contains(&low) && self.part_at(at, false).is_none()
    }

    fn person_at(&self, at: usize) -> Result<(usize, Contact), Miss> {
        let word = &self.words[at];
        if word.core.contains('@') {
            let address = word.core.trim_matches(|c: char| c == '<' || c == '>' || c == '.');
            let valid = address.split_once('@').is_some_and(|(name, host)| !name.is_empty() && host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && !host.contains('@'));
            return if valid { Ok((at + 1, Contact { name: String::new(), email: address.to_owned() })) } else { Err(Miss::NotAName) };
        }
        let directory = self.settings.directory;
        // The longest full name first.
        for length in (1..=4.min(self.words.len() - at)).rev() {
            let name = self.words[at..at + length].iter().map(|word| word.low.as_str()).collect::<Vec<_>>().join(" ");
            if let Some(&found) = directory.full.get(&name) {
                return Ok((at + length, directory.person(found)));
            }
        }
        match directory.first.get(&word.low).map(Vec::as_slice) {
            Some([only]) => Ok((at + 1, directory.person(*only))),
            Some(several) if several.len() > 1 => Err(Miss::Several),
            _ => {
                if NOT_NAMES.contains(&word.low.as_str()) || !word.low.chars().any(char::is_alphabetic) {
                    Err(Miss::NotAName)
                } else {
                    Err(Miss::NoContact)
                }
            }
        }
    }

    // ---- Meet, repeats, reminders, from now

    /// "on Meet", "on Proton Meet", "via Meet", "med Meet", "på Meet", "with Proton Meet": a Proton Meet link. Never a
    /// bare "meet", and "with Meet" only with "Proton" (a name may follow "with").
    fn meet_at(&self, at: usize) -> Option<usize> {
        let marker = self.low(at);
        if !matches!(marker, "on" | "via" | "med" | "pa" | "paa" | "over" | "using" | "with") {
            return None;
        }
        let (proton, word) = if self.low(at + 1) == "proton" { (true, at + 2) } else { (false, at + 1) };
        let meet = self.low(word);
        if meet.strip_suffix('.').unwrap_or(meet) != "meet" || (marker == "with" && !proton) {
            return None;
        }
        Some(word + 1)
    }

    /// "daily", "every week", "every other Tuesday", "every 2 months", "every weekday", "on Tuesdays", "hver dag",
    /// "hver anden uge", "hver tirsdag og torsdag", "på hverdage", "hvert år".
    fn repeat_at(&self, at: usize) -> Hit<Repeat> {
        let low = self.low(at);
        let single = match low {
            "daily" | "dagligt" | "daglig" => Some(Frequency::Daily),
            "weekly" | "ugentligt" | "ugentlig" => Some(Frequency::Weekly),
            "monthly" | "manedligt" | "maanedligt" | "manedlig" => Some(Frequency::Monthly),
            "yearly" | "annually" | "arligt" | "aarligt" | "arlig" => Some(Frequency::Yearly),
            _ => None,
        };
        if let Some(frequency) = single {
            return Some((at + 1, Repeat::every(frequency, 1)));
        }
        let weekdays = |interval: u32| Repeat { frequency: Frequency::Weekly, interval, days: WEEKDAYS_ONLY.to_vec(), ends: Ends::Never };
        if matches!(low, "on" | "pa" | "paa") {
            if matches!(self.low(at + 1), "weekdays" | "hverdage") {
                return Some((at + 2, weekdays(1)));
            }
            let (next, days) = self.weekday_list(at + 1, true)?;
            return Some((next, Repeat { frequency: Frequency::Weekly, interval: 1, days, ends: Ends::Never }));
        }
        if !matches!(low, "every" | "each" | "hver" | "hvert") {
            return None;
        }
        let mut next = at + 1;
        let interval = match self.low(next) {
            "other" | "anden" | "andet" | "second" => Some(2),
            "third" | "tredje" => Some(3),
            "fourth" | "fjerde" => Some(4),
            word => ordinal(word).map(|count| u32::try_from(count).unwrap_or(1)),
        };
        if interval.is_some() {
            next += 1;
        }
        let interval = interval.unwrap_or(1);
        let frequency = match self.low(next) {
            "day" | "days" | "dag" | "dage" | "dogn" => Some(Frequency::Daily),
            "week" | "weeks" | "uge" | "uger" => Some(Frequency::Weekly),
            "month" | "months" | "maned" | "maneder" | "maaned" | "maaneder" => Some(Frequency::Monthly),
            "year" | "years" | "ar" | "aar" => Some(Frequency::Yearly),
            _ => None,
        };
        if let Some(frequency) = frequency {
            return Some((next + 1, Repeat::every(frequency, interval)));
        }
        if matches!(self.low(next), "weekday" | "weekdays" | "hverdag" | "hverdage") {
            return Some((next + 1, weekdays(interval)));
        }
        let (end, days) = self.weekday_list(next, false)?;
        Some((end, Repeat { frequency: Frequency::Weekly, interval, days, ends: Ends::Never }))
    }

    /// Weekdays from `at`, joined by "and", "og", "&" or commas; `plural_only`: written in the plural ("Tuesdays",
    /// "tirsdage"), as after "on".
    fn weekday_list(&self, at: usize, plural_only: bool) -> Hit<Vec<Weekday>> {
        let mut days = Vec::new();
        let mut next = at;
        let mut end = at;
        while let Some(day) = weekday_plural(self.low(next), plural_only) {
            if !days.contains(&day) {
                days.push(day);
            }
            next += 1;
            end = next;
            if matches!(self.low(next), "and" | "og" | "&") && weekday_plural(self.low(next + 1), plural_only).is_some() {
                next += 1;
            } else if !self.words[next - 1].comma {
                break;
            }
        }
        (!days.is_empty()).then_some((end, days))
    }

    /// A repeat's end: "until 3 March", "until Friday", "until March" (its 1st not included), "indtil 3. marts", "10
    /// times", "for 10 times", "10 gange".
    fn ends_at(&self, at: usize) -> Hit<What> {
        let low = self.low(at);
        if matches!(low, "until" | "till" | "indtil") {
            if let Some((next, day)) = self.day_at(at + 1, true)
                && matches!(day, Day::Date { .. } | Day::Weekday(..) | Day::Relative(_))
            {
                return Some((next, What::Until { day, before: false }));
            }
            let month = month_word(self.low(at + 1))?;
            return Some((at + 2, What::Until { day: Day::Date { day: 1, month, year: None }, before: true }));
        }
        let start = if low == "for" { at + 1 } else { at };
        let count = int(self.low(start)).filter(|count| *count >= 1)?;
        matches!(self.low(start + 1), "times" | "gange" | "x").then_some((start + 2, What::Count(count)))
    }

    /// "remind me 10 min before", "reminder 1 hour before", "alert 30 minutes", "remind me 1 day and 10 min before",
    /// "remind me the day before", "påmind mig 1 time før", "påmindelse dagen før": each in minutes.
    fn reminder_at(&self, at: usize) -> Hit<Vec<i64>> {
        let mut next = match self.low(at) {
            "remind" | "pamind" | "paamind" => at + 1 + usize::from(matches!(self.low(at + 1), "me" | "mig" | "us" | "os")),
            "reminder" | "reminders" | "alert" | "alerts" | "alarm" | "pamindelse" | "pamindelser" | "paamindelse" => at + 1,
            _ => return None,
        };
        let mut minutes = Vec::new();
        let mut end = None;
        while let Some((after, amount)) = self.amount_at(next, true) {
            minutes.push(amount);
            next = after;
            // "før" is folded to "for".
            if matches!(self.low(next), "before" | "earlier" | "ahead" | "prior" | "for" | "inden") {
                next += 1;
            }
            end = Some(next);
            if matches!(self.low(next), "and" | "og" | "&") && self.amount_at(next + 1, true).is_some() {
                next += 1;
            } else if !(self.words[next - 1].comma && self.amount_at(next, true).is_some()) {
                break;
            }
        }
        Some((end?, minutes))
    }

    /// An amount of time at `at`, in minutes: "10 min", "an hour", "1.5 hours", "half an hour", "2 days", "a week",
    /// "10m"; `the_day`: also "the day" and "dagen" (a reminder's "the day before").
    fn amount_at(&self, at: usize, the_day: bool) -> Hit<i64> {
        let first = self.low(at);
        if the_day {
            match (first, self.low(at + 1)) {
                ("the", "day") | ("dagen", _) => return Some((at + 1 + usize::from(first == "the"), DAY_MINUTES)),
                ("the", "week") | ("ugen", _) => return Some((at + 1 + usize::from(first == "the"), 7 * DAY_MINUTES)),
                _ => {}
            }
        }
        let halves: &[&[&str]] = &[&["half", "an", "hour"], &["half", "hour"], &["a", "half", "hour"], &["halv", "time"], &["en", "halv", "time"]];
        for words in halves {
            if words.iter().enumerate().all(|(offset, word)| self.low(at + offset) == *word) {
                return Some((at + words.len(), 30));
            }
        }
        let count = match first {
            "a" | "an" | "en" | "et" | "one" => Some(1.0),
            _ if !first.is_empty() && first.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.' || byte == b',') => first.replace(',', ".").parse::<f64>().ok(),
            _ => None,
        };
        let minutes = match count {
            Some(count) => count * unit_minutes(self.low(at + 1))?,
            None => match compact_length(first)? {
                Length::Minutes(minutes) => minutes as f64,
                Length::Days(days) => (days * DAY_MINUTES) as f64,
            },
        };
        let next = if count.is_some() { at + 2 } else { at + 1 };
        #[allow(clippy::cast_possible_truncation, reason = "bounded below")]
        (0.0..=f64::from(52 * 7 * 1_440)).contains(&minutes).then(|| (next, minutes.round() as i64))
    }

    /// "in 2 hours", "in half an hour", "om en time": a start from now; "in 3 days", "om en uge": a day.
    fn ahead_at(&self, at: usize) -> Hit<What> {
        if !matches!(self.low(at), "in" | "om") {
            return None;
        }
        let (next, minutes) = self.amount_at(at + 1, false)?;
        if minutes == 0 {
            return None;
        }
        if minutes % DAY_MINUTES == 0 {
            return Some((next, What::Day(Day::Relative(minutes / DAY_MINUTES))));
        }
        Some((next, What::FromNow(minutes)))
    }

    // ---- putting it together

    fn resolve(&self, found: Found) -> Reading {
        let Found { pieces, mut notes } = found;
        let mut dropped = vec![false; pieces.len()];

        // The days: a weekday beside a date must be that date's weekday; otherwise the first is read.
        let day_pieces: Vec<usize> = (0..pieces.len()).filter(|&at| matches!(pieces[at].what, What::Day(_))).collect();
        let mut day: Option<Day> = None;
        if !day_pieces.is_empty() {
            let kind = |at: usize| match pieces[at].what {
                What::Day(day) => day,
                _ => unreachable!("a day piece"),
            };
            let weekday = day_pieces.iter().copied().find(|&at| matches!(kind(at), Day::Weekday(..)));
            let date = day_pieces.iter().copied().find(|&at| matches!(kind(at), Day::Date { .. }));
            match (weekday, date) {
                (Some(weekday_at), Some(date_at)) => {
                    let (Day::Weekday(wanted, _), date_kind) = (kind(weekday_at), kind(date_at)) else { unreachable!("a weekday and a date") };
                    let agrees = self.date_of_day(&date_kind, None).is_some_and(|date| date.weekday() == wanted);
                    for &at in &day_pieces {
                        dropped[at] = at != date_at && at != weekday_at || !agrees;
                    }
                    if agrees {
                        day = Some(date_kind);
                    } else {
                        let (first, last) = (weekday_at.min(date_at), weekday_at.max(date_at));
                        notes.push(Note { span: self.span(pieces[first].words.start..pieces[last].words.end), kind: NoteKind::Mismatch });
                    }
                }
                _ => {
                    day = Some(kind(day_pieces[0]));
                    for &at in &day_pieces[1..] {
                        dropped[at] = true;
                    }
                }
            }
        }
        // The rest: the first of each kind.
        let first_of = |matches: &dyn Fn(&What) -> bool, dropped: &mut Vec<bool>| -> Option<usize> {
            let mut kept = None;
            for (at, piece) in pieces.iter().enumerate() {
                if matches(&piece.what) {
                    if kept.is_none() {
                        kept = Some(at);
                    } else {
                        dropped[at] = true;
                    }
                }
            }
            kept
        };
        let time_at = first_of(&|what| matches!(what, What::Time { .. }), &mut dropped);
        let mut length_at = first_of(&|what| matches!(what, What::Length(_)), &mut dropped);
        let mut all_day_at = first_of(&|what| matches!(what, What::AllDay), &mut dropped);
        let place_at = first_of(&|what| matches!(what, What::Place(_)), &mut dropped);
        let with_at = first_of(&|what| matches!(what, What::With { .. }), &mut dropped);
        let repeat_at = first_of(&|what| matches!(what, What::Repeat(_)), &mut dropped);
        let until_at = first_of(&|what| matches!(what, What::Until { .. } | What::Count(_)), &mut dropped);
        let meet_at = first_of(&|what| matches!(what, What::Meet), &mut dropped);
        let mut from_now_at = first_of(&|what| matches!(what, What::FromNow(_)), &mut dropped);
        // A time said beside "in 2 hours" wins; "in 2 hours" beside a day says the day.
        if let Some(at) = from_now_at
            && time_at.is_some()
        {
            dropped[at] = true;
            from_now_at = None;
        }
        if from_now_at.is_some() {
            for &at in &day_pieces {
                dropped[at] = true;
            }
            day = None;
        }
        let from_now = from_now_at.and_then(|at| match pieces[at].what {
            What::FromNow(minutes) => Some(minutes),
            _ => None,
        });
        let (mut start_clock, mut end_clock) = match time_at.map(|at| &pieces[at].what) {
            Some(What::Time { start, end }) => (Some(*start), *end),
            _ => (None, None),
        };
        // Tonight: a bare hour is the evening's, and no time 19:00.
        if day == Some(Day::Tonight) {
            match start_clock {
                Some(start) => {
                    start_clock = Some(DayPart::Evening.clock(start));
                    end_clock = end_clock.map(|end| DayPart::Evening.clock(end));
                }
                None => start_clock = Some(Clock { hour: 19, minute: 0, pm: None, bare: false }),
            }
        }
        // The repeat, its end, the reminders (each, ten at most) and the meeting.
        let mut repeat = repeat_at.and_then(|at| match &pieces[at].what {
            What::Repeat(repeat) => Some(repeat.clone()),
            _ => None,
        });
        match (&mut repeat, until_at) {
            (Some(repeat), Some(at)) => {
                repeat.ends = match pieces[at].what {
                    What::Count(count) => Ends::After(count.min(crate::rules::COUNT_MAX)),
                    What::Until { day, before } => match self.date_of_day(&day, None) {
                        Some(last) if before => last.yesterday().map_or(Ends::Never, Ends::On),
                        Some(last) => Ends::On(last),
                        None => Ends::Never,
                    },
                    _ => Ends::Never,
                };
            }
            (None, Some(at)) => dropped[at] = true,
            _ => {}
        }
        let mut reminders: Vec<i64> = Vec::new();
        for (at, piece) in pieces.iter().enumerate() {
            if let What::Reminders(minutes) = &piece.what {
                if reminders.len() >= MAX_REMINDERS {
                    dropped[at] = true;
                    continue;
                }
                for minutes in minutes {
                    if !reminders.contains(minutes) && reminders.len() < MAX_REMINDERS {
                        reminders.push(*minutes);
                    }
                }
            }
        }
        let meet = meet_at.is_some();
        // "All day" says nothing beside a time, and a length beside a range or in days beside a time says nothing.
        if time_at.is_some()
            && let Some(at) = all_day_at.take()
        {
            dropped[at] = true;
        }
        if let Some(at) = length_at
            && (end_clock.is_some() || (time_at.is_some() && matches!(pieces[at].what, What::Length(Length::Days(_)))))
        {
            dropped[at] = true;
            length_at = None;
        }
        let length = length_at.and_then(|at| match pieces[at].what {
            What::Length(length) => Some(length),
            _ => None,
        });
        let invitees: Vec<Contact> = with_at
            .map_or_else(Vec::new, |at| match &pieces[at].what {
                What::With { people, .. } => people.clone(),
                _ => Vec::new(),
            })
            .into_iter()
            .filter(|person| !self.settings.dismissed.iter().any(|dismissed| matches!(dismissed, Dismissed::Person(email) if email.eq_ignore_ascii_case(&person.email))))
            .collect();
        let place = place_at.and_then(|at| match &pieces[at].what {
            What::Place(place) => Some(place.clone()),
            _ => None,
        });
        // A name that is no contact: noted wherever "with" was, even where another part was read in its place.
        if let Some(at) = with_at {
            for (span, kind) in self.names_missed(pieces[at].words.start) {
                notes.push(Note { span, kind });
            }
        }
        notes.sort_by_key(|note| note.span.start);
        notes.dedup();

        let mut when = self.when_of(day, start_clock, end_clock, length, all_day_at.is_some(), from_now);
        // A repeat on weekdays starts on the first of them.
        let weekly_days = repeat.as_ref().filter(|repeat| repeat.frequency == Frequency::Weekly).map(|repeat| repeat.days.clone()).unwrap_or_default();
        if let Some(ahead) = weekly_days.iter().map(|wanted| i64::from(first_date(&when).weekday().until(*wanted))).min()
            && ahead > 0
        {
            when = shifted(&when, ahead);
        }
        let reads_when = day.is_some() || start_clock.is_some() || length.is_some() || all_day_at.is_some() || from_now.is_some() || !weekly_days.is_empty();

        // The parts, and the title from the words no part but a name took.
        let mut parts = Vec::new();
        let mut taken = vec![false; self.words.len()];
        for (at, piece) in pieces.iter().enumerate() {
            if dropped[at] {
                continue;
            }
            let kind = match &piece.what {
                What::Day(_) => PartKind::Day,
                What::Time { .. } | What::FromNow(_) => PartKind::Time,
                What::Length(_) => PartKind::Duration,
                What::AllDay => PartKind::AllDay,
                What::Place(_) => PartKind::Place,
                What::With { .. } => PartKind::Invitee,
                What::Repeat(_) | What::Until { .. } | What::Count(_) => PartKind::Repeat,
                What::Reminders(_) => PartKind::Reminder,
                What::Meet => PartKind::Meet,
            };
            if kind == PartKind::Invitee {
                if let What::With { .. } = &piece.what {
                    if invitees.is_empty() {
                        continue;
                    }
                    // The names' own words (not "with"), where each was read.
                    parts.push(Part { kind, span: self.span(piece.words.start + 1..piece.words.end) });
                }
                continue;
            }
            for word in &mut taken[piece.words.clone()] {
                *word = true;
            }
            parts.push(Part { kind, span: self.span(piece.words.clone()) });
        }
        let mut title_words = Vec::new();
        let mut run: Option<(usize, usize)> = None;
        let mut runs = Vec::new();
        for (at, word) in self.words.iter().enumerate() {
            if taken[at] {
                if let Some(done) = run.take() {
                    runs.push(done);
                }
            } else {
                title_words.push(&self.text[word.raw.clone()]);
                run = Some(run.map_or((at, at + 1), |(first, _)| (first, at + 1)));
            }
        }
        runs.extend(run);
        const TIDY: &[char] = &[' ', ',', ';', ':', '-', '\u{2013}', '\u{2014}'];
        let title = title_words.join(" ").trim_matches(TIDY).to_owned();
        for (first, end) in runs {
            let span = self.span(first..end);
            let words = self.text[span.clone()].trim_matches(TIDY);
            if !words.is_empty() {
                parts.push(Part { kind: PartKind::Title, span });
            }
        }
        parts.sort_by_key(|part| (part.span.start, part.span.end));
        Reading { title, when, reads_when, place, invitees, repeat, reminders, meet, parts, notes }
    }

    /// `day` as a date, today's and the clock's helping a bare weekday or a date with no year to the next one that has
    /// not passed.
    fn date_of_day(&self, day: &Day, start: Option<Time>) -> Option<Date> {
        let now = self.settings.now;
        let today = now.date();
        match *day {
            Day::Relative(days) => today.checked_add(days.days()).ok(),
            Day::Weekday(weekday, next) => {
                let from = if next {
                    let since = i64::from(today.weekday().since(self.settings.week_start));
                    today.checked_add((7 - since).days()).ok()?
                } else {
                    today
                };
                let ahead = i64::from(from.weekday().until(weekday));
                let date = from.checked_add(ahead.days()).ok()?;
                // A time that has passed today means the same day next week.
                let passed = !next && date == today && start.is_some_and(|start| start <= now.time());
                if passed { date.checked_add(7.days()).ok() } else { Some(date) }
            }
            Day::Date { day, month, year: Some(year) } => Date::new(year, month, day).ok(),
            Day::Date { day, month, year: None } => (0..=8).find_map(|ahead| {
                let date = Date::new(today.year().checked_add(ahead)?, month, day).ok()?;
                (date >= today).then_some(date)
            }),
            Day::Span { day, month, year, .. } => self.date_of_day(&Day::Date { day, month, year }, None),
            Day::Tonight => Some(today),
            Day::Impossible => None,
        }
    }

    /// The time of the event: what the line says, else what was chosen, else an hour from the next whole hour.
    fn when_of(&self, day: Option<Day>, start: Option<Clock>, end: Option<Clock>, length: Option<Length>, all_day: bool, from_now: Option<i64>) -> When {
        let made = self.when_of_day(day, start, end, length, all_day, from_now);
        // A range of dates runs to its last day.
        let (Some(Day::Span { last_day, last_month, .. }), None) = (day, from_now) else { return made };
        let Some(last) = span_last(first_date(&made), last_day, last_month) else { return made };
        match made {
            When::AllDay { first, .. } => When::AllDay { first, last },
            When::Timed { start, end } => {
                let end = last.to_datetime(end.datetime().time()).to_zoned(end.time_zone().clone()).unwrap_or(end);
                When::Timed { start, end }
            }
        }
    }

    fn when_of_day(&self, day: Option<Day>, start: Option<Clock>, end: Option<Clock>, length: Option<Length>, all_day: bool, from_now: Option<i64>) -> When {
        let settings = self.settings;
        let now = settings.now;
        let zone = now.time_zone().clone();
        let twelve = settings.twelve_hour;
        // "In 2 hours": from now, to the minute.
        if let Some(minutes) = from_now
            && let Ok(start) = now.checked_add(minutes.minutes()).and_then(|start| start.with().second(0).subsec_nanosecond(0).build())
        {
            let length = match length {
                Some(Length::Minutes(minutes)) => minutes,
                _ => DEFAULT_LENGTH,
            };
            if let Ok(end) = start.checked_add(length.minutes()) {
                return When::Timed { start, end };
            }
        }
        // What the grid chose, or the next whole hour.
        let next_hour = now
            .date()
            .at(now.hour(), 0, 0, 0)
            .to_zoned(zone.clone())
            .ok()
            .and_then(|hour| hour.checked_add(1.hour()).ok())
            .unwrap_or_else(|| now.clone());
        let (default_start, default_end, chosen_day) = match settings.chosen {
            Some(Chosen::Slot { start, end }) => (start.clone(), end.clone(), Some(start.date())),
            Some(Chosen::Day(day)) => (next_hour.clone(), next_hour.clone(), Some(*day)),
            None => (next_hour.clone(), next_hour.checked_add(DEFAULT_LENGTH.minutes()).unwrap_or_else(|_| next_hour.clone()), None),
        };
        let all_day_of = |first: Date, days: i64| When::AllDay { first, last: first.checked_add((days - 1).max(0).days()).unwrap_or(first) };
        let days_long = match length {
            Some(Length::Days(days)) => days,
            _ => 1,
        };
        let fallback = || match settings.chosen {
            Some(Chosen::Day(day)) => all_day_of(*day, 1),
            _ => When::Timed { start: default_start.clone(), end: default_end.clone() },
        };

        // The start's time of day and the end's, the end past midnight where it comes before the start.
        let clocks = start.map(|start| {
            let mut first = start;
            // "11-1pm": a start with no am or pm takes the end's where that puts it before the end.
            if let Some(end) = end
                && first.pm.is_none()
                && let Some(pm) = end.pm
                && (1..=12).contains(&first.hour)
            {
                let same = Clock { pm: Some(pm), bare: false, ..first };
                first = if same.time(twelve) < end.time(twelve) { same } else { Clock { pm: Some(!pm), bare: false, ..first } };
            }
            let start_time = first.time(twelve);
            let finish = end.and_then(|end| {
                let time = end.time(twelve);
                let half_a_day_on = (time.hour() < 12).then(|| Time::constant(time.hour() + 12, time.minute(), 0, 0));
                if time > start_time {
                    Some((time, false))
                } else if time == start_time {
                    None
                } else if end.pm.is_none()
                    && let Some(later) = half_a_day_on.filter(|later| *later > start_time)
                {
                    // "9-5": the end is the afternoon's.
                    Some((later, false))
                } else {
                    Some((time, true))
                }
            });
            (start_time, finish)
        });

        let date = match (day, &clocks) {
            (Some(day), clocks) => self.date_of_day(&day, clocks.as_ref().map(|(start, _)| *start)),
            (None, Some((start, _))) => Some(match chosen_day {
                Some(chosen) => chosen,
                None => {
                    if *start > now.time() { now.date() } else { now.date().checked_add(1.day()).unwrap_or(now.date()) }
                }
            }),
            (None, None) => chosen_day.or(Some(now.date())),
        };
        let Some(date) = date else { return fallback() };

        let timed = |start: Time, end: Option<(Time, bool)>, length: Option<Length>| -> Option<When> {
            let start = date.to_datetime(start).to_zoned(zone.clone()).ok()?;
            let end = match (end, length) {
                (Some((time, next_day)), _) => {
                    let end_date = if next_day { date.checked_add(1.day()).ok()? } else { date };
                    end_date.to_datetime(time).to_zoned(zone.clone()).ok()?
                }
                (None, Some(Length::Minutes(minutes))) => start.checked_add(minutes.minutes()).ok()?,
                (None, _) => start.checked_add(DEFAULT_LENGTH.minutes()).ok()?,
            };
            Some(When::Timed { start, end })
        };
        let made = match clocks {
            Some((start, end)) => timed(start, end, length),
            None if day.is_some() || all_day => match length {
                // A day and a length with no time: the chosen time of day, or the next whole hour's.
                Some(Length::Minutes(_)) => {
                    let of_day = match settings.chosen {
                        Some(Chosen::Slot { start, .. }) => start.time(),
                        _ => next_hour.time(),
                    };
                    timed(of_day, None, length)
                }
                _ => Some(all_day_of(date, days_long)),
            },
            // A length alone: from the time chosen (or the next whole hour), on the day chosen.
            None => match length {
                Some(Length::Minutes(minutes)) => match settings.chosen {
                    Some(Chosen::Day(day)) => timed(next_hour.time(), None, length).map(|_| all_day_of(*day, 1)),
                    _ => default_start.checked_add(minutes.minutes()).ok().map(|end| When::Timed { start: default_start.clone(), end }),
                },
                Some(Length::Days(days)) => Some(all_day_of(date, days)),
                None => Some(fallback()),
            },
        };
        made.unwrap_or_else(fallback)
    }
}

enum Miss {
    NotAName,
    NoContact,
    Several,
}

/// A unit of length: minutes, hours or days.
#[derive(Clone, Copy)]
enum Unit {
    Minute,
    Hour,
    Day,
}

impl Unit {
    fn times(self, count: f64) -> Option<Length> {
        let minutes = match self {
            Unit::Minute => count,
            Unit::Hour => count * 60.0,
            Unit::Day => return (count >= 1.0 && count.fract() == 0.0 && count <= 366.0).then_some(Length::Days(count as i64)),
        };
        #[allow(clippy::cast_possible_truncation, reason = "bounded below")]
        (1.0..=14.0 * 1_440.0).contains(&minutes).then(|| Length::Minutes(minutes.round() as i64))
    }
}

fn unit_of(low: &str) -> Option<Unit> {
    match low {
        "min" | "mins" | "minute" | "minutes" | "minut" | "minutter" | "m" => Some(Unit::Minute),
        "h" | "hr" | "hrs" | "hour" | "hours" | "time" | "timer" | "t" => Some(Unit::Hour),
        "day" | "days" | "dag" | "dage" => Some(Unit::Day),
        _ => None,
    }
}

/// "2h", "90m", "90min", "1h30": a length in one word.
fn compact_length(low: &str) -> Option<Length> {
    let split = low.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')?;
    let (count, rest) = low.split_at(split);
    let count: f64 = count.replace(',', ".").parse().ok()?;
    // "1h30"
    if let Some((unit, minutes)) = rest.split_once(|c: char| c.is_ascii_digit()).map(|(unit, _)| (unit, &rest[unit.len()..]))
        && matches!(unit_of(unit), Some(Unit::Hour))
        && let Some(minutes) = int(minutes)
        && minutes < 60
    {
        return Unit::Hour.times(count).and_then(|length| match length {
            Length::Minutes(hours) => Some(Length::Minutes(hours + i64::from(minutes))),
            Length::Days(_) => None,
        });
    }
    unit_of(rest)?.times(count)
}

// ---------------------------------------------------------------------------------------------------------------
// Saying it

/// What a reading says in words: each part of the line shown under the field, and what was not read.
pub struct Said {
    /// The title, when, place and people invited, each with what it is, in the order the line shows them.
    pub parts: Vec<(PartKind, String)>,
    /// Names no one is invited for, dates that do not exist: each in a sentence.
    pub notes: Vec<String>,
}

/// "Friday 1 January, 12:30 to 13:30", "Friday 1 January, all day", "Friday 1 January to Sunday 3 January, all day",
/// "Friday 1 January, 22:00 to Saturday 2 January, 01:00", with the clock as the desktop writes it.
pub fn when_words(when: &When, clock: &dyn Fn(Time) -> String) -> String {
    let day = |date: Date| date.strftime("%A %-d %B").to_string();
    match when {
        When::AllDay { first, last } if first == last => format!("{}, all day", day(*first)),
        When::AllDay { first, last } => format!("{} to {}, all day", day(*first), day(*last)),
        When::Timed { start, end } => {
            let (start, end) = (start.datetime(), end.with_time_zone(start_zone(when)).datetime());
            if start.date() == end.date() {
                format!("{}, {} to {}", day(start.date()), clock(start.time()), clock(end.time()))
            } else {
                format!("{}, {} to {}, {}", day(start.date()), clock(start.time()), day(end.date()), clock(end.time()))
            }
        }
    }
}

/// The plain text of an event dragged out of the Calendar window, in `zone`, with `clock` as the desktop writes times.
pub fn drag_text(title: &str, when: &When, place: Option<&str>, zone: &jiff::tz::TimeZone, clock: &dyn Fn(Time) -> String) -> String {
    let shown = match when {
        When::AllDay { .. } => None,
        When::Timed { start, end } => Some(When::Timed { start: start.with_time_zone(zone.clone()), end: end.with_time_zone(zone.clone()) }),
    };
    let when = shown.as_ref().unwrap_or(when);
    let mut words = format!("{title}, {}", when_words(when, clock));
    if let Some(place) = place.filter(|place| !place.trim().is_empty()) {
        words = format!("{words}, {place}");
    }
    words
}

fn start_zone(when: &When) -> jiff::tz::TimeZone {
    match when {
        When::Timed { start, .. } => start.time_zone().clone(),
        When::AllDay { .. } => jiff::tz::TimeZone::UTC,
    }
}

impl Reading {
    /// What the line shows under the field: the title, when, place and who is invited, as it will be made.
    pub fn said(&self, clock: &dyn Fn(Time) -> String) -> Said {
        let mut parts = vec![(PartKind::Title, self.event_title().to_owned()), (PartKind::Day, when_words(&self.when, clock))];
        if let Some(place) = &self.place {
            parts.push((PartKind::Place, place.clone()));
        }
        if !self.invitees.is_empty() {
            let names: Vec<&str> = self.invitees.iter().map(|person| if person.name.is_empty() { person.email.as_str() } else { person.name.as_str() }).collect();
            parts.push((PartKind::Invitee, format!("Invites {}", join_names(&names))));
        }
        if let Some(repeat) = &self.repeat {
            parts.push((PartKind::Repeat, repeat.words(first_date(&self.when))));
        }
        if !self.reminders.is_empty() {
            parts.push((PartKind::Reminder, reminders_words(&self.reminders)));
        }
        if self.meet {
            parts.push((PartKind::Meet, MEET_WORDS.to_owned()));
        }
        let notes = self
            .notes
            .iter()
            .map(|note| match &note.kind {
                NoteKind::NoContact(name) => format!("{name} is not among your contacts, so no one is invited for it"),
                NoteKind::SeveralContacts(name) => format!("Several contacts are called {name}: use the full name or an address"),
                NoteKind::NotADate => "That date does not exist, so it stays in the title".to_owned(),
                NoteKind::Mismatch => "The weekday is not the date's, so neither is read".to_owned(),
            })
            .collect();
        Said { parts, notes }
    }
}

/// What a Proton Meet link read says.
pub const MEET_WORDS: &str = "Proton Meet link";

/// A reminder in words, as the form says it, with a small first letter: "10 minutes before", "1 day before", "2 weeks
/// before", "at the start".
pub fn reminder_words(minutes: i64) -> String {
    let words = crate::editing::reminder_words(minutes, false, |time: Time| time.strftime("%H:%M").to_string());
    let mut letters = words.chars();
    letters.next().map(|first| first.to_lowercase().chain(letters).collect()).unwrap_or_default()
}

/// "Reminder 10 minutes before", "Reminders 1 day and 10 minutes before".
fn reminders_words(minutes: &[i64]) -> String {
    let words: Vec<String> = minutes.iter().map(|minutes| reminder_words(*minutes)).collect();
    if let [one] = words.as_slice() {
        return format!("Reminder {one}");
    }
    // "1 day and 10 minutes before": "before" said once.
    let all_before = words.iter().all(|words| words.ends_with(" before"));
    let words: Vec<String> = if all_before { words.iter().map(|words| words.trim_end_matches(" before").to_owned()).collect() } else { words };
    let names: Vec<&str> = words.iter().map(String::as_str).collect();
    format!("Reminders {}{}", join_names(&names), if all_before { " before" } else { "" })
}

/// When, in the chip's short words: "Thu 31 Dec, 10:00 to 11:00", "Thu 31 Dec, all day", "Tue 3 Mar to Thu 5 Mar,
/// all day".
fn short_when(when: &When, clock: &dyn Fn(Time) -> String) -> String {
    let day = |date: Date| date.strftime("%a %-d %b").to_string();
    match when {
        When::AllDay { first, last } if first == last => format!("{}, all day", day(*first)),
        When::AllDay { first, last } => format!("{} to {}, all day", day(*first), day(*last)),
        When::Timed { start, end } => {
            let end = end.with_time_zone(start.time_zone().clone());
            if start.date() == end.date() {
                format!("{}, {} to {}", day(start.date()), clock(start.time()), clock(end.time()))
            } else {
                format!("{}, {} to {}, {}", day(start.date()), clock(start.time()), day(end.date()), clock(end.time()))
            }
        }
    }
}

impl Reading {
    /// Each thing read from `text` (the line this reading is of) as a chip to take back, in the order the line says
    /// them: when, the place, each person invited, the repeat, the reminders, the meeting. Removing one keeps its words
    /// in the title and drops what was read from them.
    pub fn chips(&self, text: &str, clock: &dyn Fn(Time) -> String) -> Vec<Chip> {
        let of = |kinds: &[PartKind]| -> Vec<&Part> { self.parts.iter().filter(|part| kinds.contains(&part.kind)).collect() };
        let keys = |parts: &[&Part]| -> Vec<Dismissed> { parts.iter().filter_map(|part| text.get(part.span.clone())).map(|words| Dismissed::Words(words_key(words))).collect() };
        let mut chips: Vec<(usize, Chip)> = Vec::new();
        let mut add = |parts: Vec<&Part>, kind: PartKind, words: String| {
            if let Some(first) = parts.iter().map(|part| part.span.start).min() {
                chips.push((first, Chip { kind, words, dismiss: keys(&parts) }));
            }
        };
        if self.reads_when {
            add(of(&[PartKind::Day, PartKind::Time, PartKind::Duration, PartKind::AllDay]), PartKind::Day, short_when(&self.when, clock));
        }
        if let Some(place) = &self.place {
            add(of(&[PartKind::Place]), PartKind::Place, format!("At {place}"));
        }
        if let Some(repeat) = &self.repeat {
            add(of(&[PartKind::Repeat]), PartKind::Repeat, repeat.words(first_date(&self.when)));
        }
        if !self.reminders.is_empty() {
            add(of(&[PartKind::Reminder]), PartKind::Reminder, reminders_words(&self.reminders));
        }
        if self.meet {
            add(of(&[PartKind::Meet]), PartKind::Meet, MEET_WORDS.to_owned());
        }
        let people_at = self.parts.iter().find(|part| part.kind == PartKind::Invitee).map_or(0, |part| part.span.start);
        for (offset, person) in self.invitees.iter().enumerate() {
            let name = if person.name.is_empty() { person.email.clone() } else { person.name.clone() };
            chips.push((people_at + offset, Chip { kind: PartKind::Invitee, words: format!("Invites {name}"), dismiss: vec![Dismissed::Person(person.email.to_lowercase())] }));
        }
        chips.sort_by_key(|(at, _)| *at);
        chips.into_iter().map(|(_, chip)| chip).collect()
    }
}

/// An event of the person's, in one of their accounts, as `overlaps` counts them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub account: String,
    pub title: String,
    pub when: When,
    /// Other people are on it (it was sent to some, or sent to the person).
    pub with_people: bool,
}

/// `held` with each event the person keeps in two of their accounts counted once: organised in one and invited to in
/// the other, it is the same title at the same time in two accounts with people on it, and a new event overlapping it
/// overlaps one event, not "it and 1 more".
pub fn without_own_copies(held: Vec<Held>) -> Vec<Held> {
    let mut kept: Vec<Held> = Vec::with_capacity(held.len());
    for event in held {
        let copy = kept.iter().any(|first| first.account != event.account && first.title == event.title && first.when == event.when && (first.with_people || event.with_people));
        if !copy {
            kept.push(event);
        }
    }
    kept
}

/// What a new event over `when` overlaps among `others` (each a title and its times), in the card's words:
/// "Overlaps “Standup” 09:30 to 10:15", "… and 2 more"; none where nothing does, or `when` is all day. Others all day
/// are no overlap. The times are said in `zone`, with `clock` as the desktop writes them.
pub fn overlaps(when: &When, others: &[(&str, &When)], zone: &jiff::tz::TimeZone, clock: &dyn Fn(Time) -> String) -> Option<String> {
    let When::Timed { start, end } = when else { return None };
    let mut hits: Vec<(&str, &Zoned, &Zoned)> = others
        .iter()
        .filter_map(|(title, other)| match other {
            When::Timed { start: other_start, end: other_end } if other_start.timestamp() < end.timestamp() && start.timestamp() < other_end.timestamp() => Some((*title, other_start, other_end)),
            _ => None,
        })
        .collect();
    hits.sort_by_key(|(_, start, _)| start.timestamp());
    let (title, first_start, first_end) = hits.first()?;
    let (first_start, first_end) = (first_start.with_time_zone(zone.clone()), first_end.with_time_zone(zone.clone()));
    let more = match hits.len() - 1 {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    Some(format!("Overlaps “{title}” {} to {}{more}", clock(first_start.time()), clock(first_end.time())))
}

/// What Return does on a new event's card, in the words its foot says (DESIGN.md, "The new event's card"; Go To's
/// test): `changed`, whether there is anything to add; `invitees`, the names of those it invites; `meet`, whether a
/// Proton Meet link is made with it.
pub fn return_words(changed: bool, invitees: &[String], meet: bool) -> String {
    if !changed {
        return "Return: nothing to add yet".to_owned();
    }
    let adds = if meet { "adds it with a Proton Meet link" } else { "adds it" };
    match invitees {
        [] => format!("Return: {adds}"),
        [one] => format!("Return: asks to send {one} the invitation, then {adds}"),
        [one, two] => format!("Return: asks to send {one} and {two} the invitation, then {adds}"),
        [one, rest @ ..] => format!("Return: asks to send {one} and {} others the invitation, then {adds}", rest.len()),
    }
}

fn join_names(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

mod dates;
pub use dates::{Typed, date_alone};

#[cfg(test)]
mod tests;

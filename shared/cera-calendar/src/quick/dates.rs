//! **A date alone**, for going to it (the calendar review's finding 10: Go To's date row and Ctrl+Shift+T's date
//! mode): text that is a day and nothing else ("5 march", "next friday", "i morgen", "2027-03-05") or a week ("week
//! 12", "uge 12", "week 12 2027"). It is read by the sentence's own reader ([`super::read`]), so a day typed here is
//! the day a new event typed the same way would be on; text with anything else in it (a title, a time, a place) is no
//! date, and gives none: Go To then shows no row for it (rule 8, nothing acts on a guess the person cannot see).

use jiff::civil::{Date, ISOWeekDate, Weekday};

use super::{Settings, When, read};

/// What text typed alone reads as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    Day(Date),
    /// An ISO week, by its Monday and its number (as Cera's week numbers are, `editing::week_number`).
    Week { monday: Date, number: i8 },
}

/// `text` read as a date alone, or a week; none where it says anything more or reads as nothing.
pub fn date_alone(text: &str, settings: &Settings) -> Option<Typed> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(week) = week(text, settings.now.date()) {
        return Some(week);
    }
    let reading = read(text, settings);
    let alone = reading.reads_when
        && reading.title.trim().is_empty()
        && reading.place.is_none()
        && reading.invitees.is_empty()
        && reading.repeat.is_none()
        && reading.reminders.is_empty()
        && !reading.meet
        && reading.notes.is_empty();
    match reading.when {
        When::AllDay { first, last } if alone && first == last => Some(Typed::Day(first)),
        _ => None,
    }
}

/// "week 12", "uge 12", "wk 12", "week 12 2027": an ISO week, this ISO year's while it has not ended, else next
/// year's (as a date with no year is this year's, or next year's once it has passed); a year typed is read as written.
fn week(text: &str, today: Date) -> Option<Typed> {
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    let (first, rest) = words.split_first()?;
    if !matches!(first.trim_end_matches('.'), "week" | "wk" | "uge") {
        return None;
    }
    let number: i8 = rest.first()?.trim_end_matches(['.', ',']).parse().ok()?;
    let monday = |year: i16| ISOWeekDate::new(year, number, Weekday::Monday).ok().map(|week| week.date());
    let date = match rest.get(1..)? {
        [] => {
            let year = today.iso_week_date().year();
            let this = monday(year)?;
            let ended = this.checked_add(jiff::Span::new().days(6)).ok()? < today;
            if ended { monday(year + 1)? } else { this }
        }
        [year] => monday(year.parse().ok().filter(|year: &i16| (1900..=2200).contains(year))?)?,
        _ => return None,
    };
    Some(Typed::Week { monday: date, number })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quick::Directory;

    fn at(text: &str) -> Option<Typed> {
        let now = jiff::civil::date(2026, 12, 30).at(15, 0, 0, 0).to_zoned(jiff::tz::TimeZone::UTC).expect("a time");
        let directory = Directory::default();
        let settings = Settings { now: &now, week_start: Weekday::Monday, twelve_hour: false, day_first: true, chosen: None, directory: &directory, dismissed: &[] };
        date_alone(text, &settings)
    }

    fn day(year: i16, month: i8, day: i8) -> Option<Typed> {
        Some(Typed::Day(jiff::civil::date(year, month, day)))
    }

    /// A day alone, in either language and the forms the sentence reads, is that day; a date with no year this
    /// year's or the next once passed.
    #[test]
    fn a_day_alone_is_a_date() {
        assert_eq!(at("5 march"), day(2027, 3, 5));
        assert_eq!(at("March 5"), day(2027, 3, 5));
        assert_eq!(at("5. marts"), day(2027, 3, 5));
        assert_eq!(at("31 december"), day(2026, 12, 31));
        assert_eq!(at("1 december"), day(2027, 12, 1), "this year's has passed");
        assert_eq!(at("2026-12-01"), day(2026, 12, 1), "a year typed is read as written");
        assert_eq!(at("tomorrow"), day(2026, 12, 31));
        assert_eq!(at("i morgen"), day(2026, 12, 31));
        assert_eq!(at("next friday"), day(2027, 1, 8));
        assert_eq!(at("friday"), day(2027, 1, 1));
    }

    /// Anything more than a day is no date: a title, a time, a place, a range of days; nor is text that reads as
    /// nothing, or a date that does not exist.
    #[test]
    fn anything_more_is_no_date() {
        for text in ["lunch friday", "friday 9", "5 march at the office", "3-5 march", "march", "5", "", "  ", "31 february", "standup"] {
            assert_eq!(at(text), None, "{text:?}");
        }
    }

    /// A week by its number: this ISO year's while it lasts, else next year's; with a year as written; one that does
    /// not exist is none.
    #[test]
    fn a_week_by_its_number() {
        let week = |year: i16, month: i8, day: i8, number: i8| Some(Typed::Week { monday: jiff::civil::date(year, month, day), number });
        // 30 December 2026 is in ISO week 53 of 2026.
        assert_eq!(at("week 53"), week(2026, 12, 28, 53), "the week holding today");
        assert_eq!(at("week 12"), week(2027, 3, 22, 12), "2026's week 12 has passed");
        assert_eq!(at("uge 12"), week(2027, 3, 22, 12));
        assert_eq!(at("Week 1 2026"), week(2025, 12, 29, 1));
        assert_eq!(at("week 54"), None);
        assert_eq!(at("week 53 2027"), None, "2027 has 52 weeks");
        assert_eq!(at("week twelve"), None);
        assert_eq!(at("weekly"), None);
    }
}

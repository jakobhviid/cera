use super::*;
use jiff::civil::date;
use jiff::tz::TimeZone;

fn zone() -> TimeZone {
    TimeZone::get("Europe/Copenhagen").expect("a zone")
}

/// Wednesday 30 December 2026, 10:00: the week runs Monday 28 December to Sunday 3 January, so Friday is the 1st and
/// next Friday the 8th.
fn now() -> Zoned {
    date(2026, 12, 30).at(10, 0, 0, 0).to_zoned(zone()).expect("a time")
}

fn directory() -> Directory {
    let person = |name: &str, email: &str| Contact { name: name.to_owned(), email: email.to_owned() };
    Directory::new(vec![
        person("Anna Berg", "anna@example.com"),
        person("Anna Berg", "anna.work@example.com"),
        person("Peter Holm", "peter@example.com"),
        person("Sofie Nielsen", "sofie@example.com"),
        person("Mette", "mette@example.com"),
        person("Søren Ærø", "soren@example.com"),
    ])
}

struct Setup {
    now: Zoned,
    twelve_hour: bool,
    day_first: bool,
    week_start: Weekday,
    chosen: Option<Chosen>,
    directory: Directory,
    dismissed: Vec<Dismissed>,
}

impl Default for Setup {
    fn default() -> Self {
        Setup { now: now(), twelve_hour: false, day_first: true, week_start: Weekday::Monday, chosen: None, directory: directory(), dismissed: Vec::new() }
    }
}

impl Setup {
    fn read(&self, text: &str) -> Reading {
        read(
            text,
            &Settings {
                now: &self.now,
                week_start: self.week_start,
                twelve_hour: self.twelve_hour,
                day_first: self.day_first,
                chosen: self.chosen.as_ref(),
                directory: &self.directory,
                dismissed: &self.dismissed,
            },
        )
    }
}

fn reading(text: &str) -> Reading {
    Setup::default().read(text)
}

/// The time as "2027-01-01 12:30 to 13:30", "2027-01-01 all day" or "2027-01-01 to 2027-01-03 all day".
fn when(reading: &Reading) -> String {
    match &reading.when {
        When::AllDay { first, last } if first == last => format!("{first} all day"),
        When::AllDay { first, last } => format!("{first} to {last} all day"),
        When::Timed { start, end } => {
            let (start, end) = (start.datetime(), end.datetime());
            if start.date() == end.date() {
                format!("{} {} to {}", start.date(), start.time().strftime("%H:%M"), end.time().strftime("%H:%M"))
            } else {
                format!("{} {} to {} {}", start.date(), start.time().strftime("%H:%M"), end.date(), end.time().strftime("%H:%M"))
            }
        }
    }
}

fn said(text: &str) -> String {
    when(&reading(text))
}

fn in_twelve(text: &str) -> String {
    when(&Setup { twelve_hour: true, ..Setup::default() }.read(text))
}

/// The contacts with a second Anna, so that "Anna" alone is two people.
fn with_two_annas() -> Directory {
    let person = |name: &str, email: &str| Contact { name: name.to_owned(), email: email.to_owned() };
    Directory::new(vec![person("Anna Berg", "anna@example.com"), person("Anna Holm", "annah@example.com"), person("Peter Holm", "peter@example.com")])
}

fn emails(reading: &Reading) -> Vec<&str> {
    reading.invitees.iter().map(|person| person.email.as_str()).collect()
}

/// What each part of `text` was read from.
fn parts<'a>(text: &'a str, reading: &Reading, kind: PartKind) -> Vec<&'a str> {
    reading.parts.iter().filter(|part| part.kind == kind).map(|part| &text[part.span.clone()]).collect()
}

// ---- the example, and what a reading says of each part

#[test]
fn the_example_line_is_read_into_its_parts() {
    let text = "Lunch with Anna Friday 12:30 at Café Noir";
    let r = reading(text);
    assert_eq!(r.title, "Lunch with Anna", "the name stays in the title");
    assert_eq!(when(&r), "2027-01-01 12:30 to 13:30");
    assert_eq!(r.place.as_deref(), Some("Café Noir"));
    assert_eq!(emails(&r), ["anna@example.com"]);
    assert!(r.reads_when);
    assert_eq!(parts(text, &r, PartKind::Title), ["Lunch with Anna"]);
    assert_eq!(parts(text, &r, PartKind::Invitee), ["Anna"]);
    assert_eq!(parts(text, &r, PartKind::Day), ["Friday"]);
    assert_eq!(parts(text, &r, PartKind::Time), ["12:30"]);
    assert_eq!(parts(text, &r, PartKind::Place), ["at Café Noir"]);
    assert!(r.notes.is_empty());
}

#[test]
fn the_danish_example_reads_the_same() {
    let text = "Frokost med Anna fredag kl. 12.30 på Café Noir";
    let r = reading(text);
    assert_eq!(r.title, "Frokost med Anna");
    assert_eq!(when(&r), "2027-01-01 12:30 to 13:30");
    assert_eq!(r.place.as_deref(), Some("Café Noir"));
    assert_eq!(emails(&r), ["anna@example.com"]);
    assert_eq!(parts(text, &r, PartKind::Time), ["kl. 12.30"]);
    assert_eq!(parts(text, &r, PartKind::Place), ["på Café Noir"]);
}

#[test]
fn parts_come_in_the_order_of_the_text_and_cover_what_was_read() {
    let text = "Lunch Friday 12:30 at Café Noir";
    let r = reading(text);
    let spans: Vec<(PartKind, &str)> = r.parts.iter().map(|part| (part.kind, &text[part.span.clone()])).collect();
    assert_eq!(
        spans,
        [(PartKind::Title, "Lunch"), (PartKind::Day, "Friday"), (PartKind::Time, "12:30"), (PartKind::Place, "at Café Noir")]
    );
}

#[test]
fn the_line_says_what_will_be_made() {
    let r = reading("Lunch with Anna Friday 12:30 at Café Noir");
    let clock = |time: Time| time.strftime("%H:%M").to_string();
    let said = r.said(&clock);
    let words: Vec<String> = said.parts.iter().map(|(_, words)| words.clone()).collect();
    assert_eq!(words, ["Lunch with Anna", "Friday 1 January, 12:30 to 13:30", "Café Noir", "Invites Anna Berg"]);
    assert!(said.notes.is_empty());
    let kinds: Vec<PartKind> = said.parts.iter().map(|(kind, _)| *kind).collect();
    assert_eq!(kinds, [PartKind::Title, PartKind::Day, PartKind::Place, PartKind::Invitee]);
}

// ---- nothing read

#[test]
fn a_title_alone_is_the_time_chosen_or_the_next_hour() {
    let r = reading("Call the dentist");
    assert_eq!(r.title, "Call the dentist");
    assert!(!r.reads_when);
    assert_eq!(when(&r), "2026-12-30 11:00 to 12:00", "an hour from the next whole hour");
    assert_eq!(r.place, None);
    assert!(r.invitees.is_empty());
    assert_eq!(r.parts.len(), 1);
    let slot = Chosen::Slot { start: date(2027, 1, 6).at(14, 15, 0, 0).to_zoned(zone()).expect("a time"), end: date(2027, 1, 6).at(15, 0, 0, 0).to_zoned(zone()).expect("a time") };
    let chosen = Setup { chosen: Some(slot), ..Setup::default() }.read("Call the dentist");
    assert_eq!(when(&chosen), "2027-01-06 14:15 to 15:00", "what the grid chose");
    let month = Setup { chosen: Some(Chosen::Day(date(2027, 1, 6))), ..Setup::default() }.read("Call the dentist");
    assert_eq!(when(&month), "2027-01-06 all day");
}

#[test]
fn nothing_typed_is_untitled_at_the_default_time() {
    let r = reading("");
    assert_eq!(r.title, "");
    assert_eq!(r.event_title(), "New Event");
    assert_eq!(when(&r), "2026-12-30 11:00 to 12:00");
    assert!(r.parts.is_empty());
    assert_eq!(reading("  Friday 12:30 ").event_title(), "New Event", "a time alone has no title");
}

#[test]
fn the_next_hour_at_the_end_of_the_day_is_after_midnight() {
    let late = Setup { now: date(2026, 12, 30).at(23, 20, 0, 0).to_zoned(zone()).expect("a time"), ..Setup::default() };
    assert_eq!(when(&late.read("Night shift")), "2026-12-31 00:00 to 01:00");
}

// ---- days

#[test]
fn relative_days_in_both_languages() {
    assert_eq!(said("Dentist today"), "2026-12-30 all day");
    assert_eq!(said("Dentist tomorrow"), "2026-12-31 all day");
    assert_eq!(said("Dentist i dag"), "2026-12-30 all day");
    assert_eq!(said("Dentist i morgen"), "2026-12-31 all day");
    assert_eq!(said("Dentist imorgen"), "2026-12-31 all day");
    assert_eq!(said("Dentist overmorgen"), "2027-01-01 all day");
    assert_eq!(said("Dentist i overmorgen"), "2027-01-01 all day");
    assert_eq!(said("Dentist the day after tomorrow"), "2027-01-01 all day");
    assert_eq!(said("Dentist yesterday"), "2026-12-29 all day", "an explicit day is never moved");
    assert_eq!(reading("Dentist i morgen").title, "Dentist");
}

#[test]
fn a_bare_weekday_is_the_next_one_from_today() {
    assert_eq!(said("Dentist friday"), "2027-01-01 all day");
    assert_eq!(said("Dentist fredag"), "2027-01-01 all day");
    assert_eq!(said("Dentist monday"), "2027-01-04 all day");
    assert_eq!(said("Dentist on friday"), "2027-01-01 all day");
    assert_eq!(said("Dentist på fredag"), "2027-01-01 all day");
    assert_eq!(said("Dentist lørdag"), "2027-01-02 all day");
    assert_eq!(said("Dentist lordag"), "2027-01-02 all day");
    assert_eq!(said("Dentist søndag"), "2027-01-03 all day");
    assert_eq!(said("Dentist tirsdag"), "2027-01-05 all day");
    assert_eq!(said("Dentist onsdag"), "2026-12-30 all day", "today, with no time to have passed");
    assert_eq!(said("Dentist Thursday"), "2026-12-31 all day");
    assert_eq!(reading("Dentist på fredag").title, "Dentist", "on and på go with the day");
    assert_eq!(reading("Dentist on friday").title, "Dentist");
}

#[test]
fn a_weekday_that_is_today_waits_a_week_only_when_its_time_has_passed() {
    assert_eq!(said("Dentist wednesday 12:30"), "2026-12-30 12:30 to 13:30", "still ahead");
    assert_eq!(said("Dentist wednesday 9:00"), "2027-01-06 09:00 to 10:00", "already past: next week");
    assert_eq!(said("Dentist wednesday 10:00"), "2027-01-06 10:00 to 11:00", "now is past");
    assert_eq!(said("Dentist today 9:00"), "2026-12-30 09:00 to 10:00", "an explicit today stays");
}

#[test]
fn next_friday_is_the_friday_of_next_week() {
    assert_eq!(said("Dentist next friday"), "2027-01-08 all day");
    assert_eq!(said("Dentist næste fredag"), "2027-01-08 all day");
    assert_eq!(said("Dentist this friday"), "2027-01-01 all day");
    assert_eq!(said("Dentist denne fredag"), "2027-01-01 all day");
    assert_eq!(said("Dentist kommende fredag"), "2027-01-01 all day");
    assert_eq!(said("Dentist next monday"), "2027-01-04 all day", "Monday is already next week's");
    assert_eq!(said("Dentist next wednesday"), "2027-01-06 all day");
    assert_eq!(reading("Dentist next friday").title, "Dentist");
}

#[test]
fn the_weeks_first_day_decides_what_next_means() {
    // Sunday starts the week: today, Wednesday 30 December, is in the week of 27 December to 2 January.
    let sunday = Setup { week_start: Weekday::Sunday, ..Setup::default() };
    assert_eq!(when(&sunday.read("Dentist next sunday")), "2027-01-03 all day");
    assert_eq!(when(&sunday.read("Dentist next friday")), "2027-01-08 all day");
    assert_eq!(when(&sunday.read("Dentist next saturday")), "2027-01-09 all day");
    assert_eq!(said("Dentist next sunday"), "2027-01-10 all day", "a Monday week ends on Sunday 3 January: next week's Sunday is the 10th");
    assert_eq!(said("Dentist next saturday"), "2027-01-09 all day");
}

#[test]
fn abbreviated_weekdays_count_beside_a_time_or_a_modifier() {
    assert_eq!(said("Meet fri 12:30"), "2027-01-01 12:30 to 13:30");
    assert_eq!(said("Meet fre 12:30"), "2027-01-01 12:30 to 13:30");
    assert_eq!(said("Meet on fri"), "2027-01-01 all day");
    assert_eq!(said("Meet next fri"), "2027-01-08 all day");
    assert_eq!(said("Meet sat 10:00"), "2027-01-02 10:00 to 11:00");
    let r = reading("Sun cream sat with the kids");
    assert_eq!(r.title, "Sun cream sat with the kids", "words that are also days stay in a title");
    assert!(!r.reads_when);
    assert_eq!(reading("Mon ami").title, "Mon ami");
}

#[test]
fn a_places_name_that_is_a_day_is_a_place() {
    let text = "Dinner at Friday's";
    let r = reading(text);
    assert_eq!(r.place.as_deref(), Some("Friday's"));
    assert_eq!(r.title, "Dinner");
    assert!(!r.reads_when, "Friday's is no day");
    let r = reading("Dinner at Friday's Friday 19:00");
    assert_eq!(r.place.as_deref(), Some("Friday's"));
    assert_eq!(when(&r), "2027-01-01 19:00 to 20:00");
    let r = reading("Middag på Fredagsbaren fredag 19.00");
    assert_eq!(r.place.as_deref(), Some("Fredagsbaren"));
    assert_eq!(when(&r), "2027-01-01 19:00 to 20:00");
    assert_eq!(reading("Fredagsmøde").title, "Fredagsmøde", "a word that begins with a day is no day");
}

// ---- dates

#[test]
fn dates_with_month_names_in_both_languages() {
    assert_eq!(said("Birthday 3 March"), "2027-03-03 all day");
    assert_eq!(said("Birthday 3rd March"), "2027-03-03 all day");
    assert_eq!(said("Birthday March 3"), "2027-03-03 all day");
    assert_eq!(said("Birthday March 3rd"), "2027-03-03 all day");
    assert_eq!(said("Birthday the 3rd of March"), "2027-03-03 all day");
    assert_eq!(said("Birthday 3. marts"), "2027-03-03 all day");
    assert_eq!(said("Birthday den 3. marts"), "2027-03-03 all day");
    assert_eq!(said("Birthday d. 3. marts"), "2027-03-03 all day");
    assert_eq!(said("Birthday 3 mar"), "2027-03-03 all day");
    assert_eq!(said("Birthday on 3 March"), "2027-03-03 all day");
    assert_eq!(said("Birthday 24 december"), "2027-12-24 all day");
    assert_eq!(said("Fødselsdag 5. maj"), "2027-05-05 all day");
    assert_eq!(said("Birthday 5 may"), "2027-05-05 all day");
    assert_eq!(reading("Birthday 3. marts").title, "Birthday");
    assert_eq!(reading("Birthday the 3rd of March").title, "Birthday");
}

#[test]
fn a_date_with_no_year_is_the_next_one_that_has_not_passed() {
    assert_eq!(said("Party 30 December"), "2026-12-30 all day", "today is not passed");
    assert_eq!(said("Party 29 December"), "2027-12-29 all day");
    assert_eq!(said("Party 1 January"), "2027-01-01 all day");
    assert_eq!(said("Party 29 February"), "2028-02-29 all day", "waits for the leap year");
    assert_eq!(said("Party 29 February 2028"), "2028-02-29 all day");
    assert_eq!(said("Party 3 March 2026"), "2026-03-03 all day", "a year written is read as written, past or not");
    assert_eq!(said("Party 3 March 2030"), "2030-03-03 all day");
    assert_eq!(said("Party March 3 2027"), "2027-03-03 all day");
    assert_eq!(said("Party 2027-03-03"), "2027-03-03 all day");
    assert_eq!(reading("Party 3 March 2030").title, "Party");
}

#[test]
fn numeric_dates_follow_the_locales_order() {
    assert_eq!(said("Party 3/4"), "2027-04-03 all day", "day first");
    assert_eq!(said("Party 3/4/2028"), "2028-04-03 all day");
    assert_eq!(said("Party 3/4/28"), "2028-04-03 all day");
    let american = Setup { day_first: false, ..Setup::default() };
    assert_eq!(when(&american.read("Party 3/4")), "2027-03-04 all day", "month first");
    assert_eq!(when(&american.read("Party 3/4/2028")), "2028-03-04 all day");
    assert_eq!(when(&american.read("Party 12/31")), "2026-12-31 all day");
    assert_eq!(said("Party 31/12"), "2026-12-31 all day");
    // A day that is no month in the order given is not swapped: nothing is guessed.
    let r = american.read("Party 31/12");
    assert!(!r.reads_when);
    assert_eq!(r.title, "Party 31/12");
    assert_eq!(r.notes.iter().map(|note| &note.kind).collect::<Vec<_>>(), [&NoteKind::NotADate]);
    // Danish dots, day first always.
    assert_eq!(said("Fest 3.4."), "2027-04-03 all day");
    assert_eq!(said("Fest 3.4.2028"), "2028-04-03 all day");
    assert_eq!(when(&american.read("Fest 3.4.")), "2027-04-03 all day");
    assert_eq!(reading("Fest 3.4.").title, "Fest");
}

#[test]
fn a_date_that_does_not_exist_stays_in_the_title_and_is_said() {
    for text in ["Party 31 February", "Party 30/2", "Party 31 April", "Party 29 February 2027", "Party 2027-02-30"] {
        let r = reading(text);
        assert!(!r.reads_when, "{text}");
        assert_eq!(r.title, text, "{text}");
        assert!(r.notes.iter().any(|note| note.kind == NoteKind::NotADate), "{text}");
        assert!(r.said(&|time| time.strftime("%H:%M").to_string()).notes[0].contains("does not exist"));
    }
}

#[test]
fn a_weekday_beside_its_date_reads_both_and_a_wrong_one_neither() {
    // 3 March 2027 is a Wednesday.
    let r = reading("Party Wednesday 3 March");
    assert_eq!(when(&r), "2027-03-03 all day");
    assert_eq!(r.title, "Party");
    let r = reading("Party onsdag den 3. marts");
    assert_eq!(when(&r), "2027-03-03 all day");
    assert_eq!(r.title, "Party");
    let r = reading("Party Friday 3 March");
    assert!(!r.reads_when, "Friday is not the 3rd");
    assert_eq!(r.title, "Party Friday 3 March");
    assert_eq!(r.notes.iter().map(|note| &note.kind).collect::<Vec<_>>(), [&NoteKind::Mismatch]);
    assert!(r.said(&|time| time.strftime("%H:%M").to_string()).notes[0].contains("neither is read"));
}

#[test]
fn where_two_days_are_given_the_first_is_read() {
    let r = reading("Party tomorrow friday");
    assert_eq!(when(&r), "2026-12-31 all day");
    assert_eq!(r.title, "Party friday");
}

// ---- times

#[test]
fn times_in_both_languages() {
    assert_eq!(said("Lunch friday 12:30"), "2027-01-01 12:30 to 13:30");
    assert_eq!(said("Lunch fredag 12.30"), "2027-01-01 12:30 to 13:30");
    assert_eq!(said("Lunch friday 5pm"), "2027-01-01 17:00 to 18:00");
    assert_eq!(said("Lunch friday 5 pm"), "2027-01-01 17:00 to 18:00");
    assert_eq!(said("Lunch friday 5:30pm"), "2027-01-01 17:30 to 18:30");
    assert_eq!(said("Lunch friday 5:30 PM"), "2027-01-01 17:30 to 18:30");
    assert_eq!(said("Lunch friday 5 p.m."), "2027-01-01 17:00 to 18:00");
    assert_eq!(said("Lunch friday 12am"), "2027-01-01 00:00 to 01:00");
    assert_eq!(said("Lunch friday 12pm"), "2027-01-01 12:00 to 13:00");
    assert_eq!(said("Lunch friday noon"), "2027-01-01 12:00 to 13:00");
    assert_eq!(said("Lunch friday midnight"), "2027-01-01 00:00 to 01:00");
    assert_eq!(said("Lunch friday kl. 12"), "2027-01-01 12:00 to 13:00");
    assert_eq!(said("Lunch friday kl 12"), "2027-01-01 12:00 to 13:00");
    assert_eq!(said("Lunch friday klokken 12"), "2027-01-01 12:00 to 13:00");
    assert_eq!(said("Lunch friday at 12"), "2027-01-01 12:00 to 13:00");
    assert_eq!(said("Lunch friday at 12:30"), "2027-01-01 12:30 to 13:30");
    assert_eq!(said("Lunch friday at noon"), "2027-01-01 12:00 to 13:00");
    assert_eq!(said("Lunch friday 9"), "2027-01-01 09:00 to 10:00", "a bare hour after a day");
    assert_eq!(said("Lunch fredag 9"), "2027-01-01 09:00 to 10:00");
    assert_eq!(said("Lunch tomorrow 9"), "2026-12-31 09:00 to 10:00");
    assert_eq!(said("Lunch 3 March 9"), "2027-03-03 09:00 to 10:00", "and after a date");
    assert_eq!(reading("Lunch friday kl. 12.30").title, "Lunch");
    assert_eq!(reading("Lunch friday at noon").title, "Lunch");
}

#[test]
fn at_with_a_number_is_a_time_and_not_a_place() {
    let r = reading("Meeting at 3");
    assert_eq!(r.place, None);
    assert_eq!(r.title, "Meeting");
    assert_eq!(when(&r), "2026-12-31 03:00 to 04:00", "03:00 has passed on a 24-hour clock's day: tomorrow's");
    let r = Setup { twelve_hour: true, ..Setup::default() }.read("Meeting at 3");
    assert_eq!(when(&r), "2026-12-30 15:00 to 16:00");
    let r = reading("Meeting at 15");
    assert_eq!(when(&r), "2026-12-30 15:00 to 16:00");
    let r = reading("Lunch at Café Noir at 12");
    assert_eq!(r.place.as_deref(), Some("Café Noir"));
    assert_eq!(when(&r), "2026-12-30 12:00 to 13:00");
    let r = reading("Lunch at 12 at Café Noir");
    assert_eq!(r.place.as_deref(), Some("Café Noir"));
    assert_eq!(when(&r), "2026-12-30 12:00 to 13:00");
    let r = reading("Lunch at 3 Main Street");
    assert_eq!(r.place, None, "a number after at is a time: put the number last");
    assert_eq!(r.title, "Lunch Main Street");
    let r = reading("Lunch at Main Street 3");
    assert_eq!(r.place.as_deref(), Some("Main Street 3"), "a bare number inside a place is not a time");
    assert!(!r.reads_when);
}

#[test]
fn a_bare_number_is_no_time_without_a_marker_or_a_day() {
    for text in ["Room 3", "Chapter 12", "Pay 5 bills", "Ticket 12345", "Version 3"] {
        let r = reading(text);
        assert!(!r.reads_when, "{text}");
        assert_eq!(r.title, text, "{text}");
    }
    assert_eq!(said("Meeting kl. 9"), "2026-12-31 09:00 to 10:00", "a marker makes it one");
    assert_eq!(said("Meeting from 12"), "2026-12-30 12:00 to 13:00");
}

#[test]
fn invalid_times_stay_in_the_title() {
    for text in ["Call 25:00", "Call 10:75", "Call 13pm", "Call 0pm", "Call 1:234", "Call 12:3"] {
        let r = reading(text);
        assert!(!r.reads_when, "{text}");
        assert_eq!(r.title, text, "{text}");
    }
    let r = reading("Call at 25");
    assert!(!r.reads_when, "25 is no hour");
    assert_eq!(r.place.as_deref(), Some("25"), "so it is what the place is");
}

#[test]
fn a_bare_hour_on_a_twelve_hour_clock_is_the_afternoon_from_one_to_six() {
    for (text, expected) in [
        ("Lunch friday 12", "2027-01-01 12:00 to 13:00"),
        ("Lunch friday 1", "2027-01-01 13:00 to 14:00"),
        ("Lunch friday 6", "2027-01-01 18:00 to 19:00"),
        ("Lunch friday 7", "2027-01-01 07:00 to 08:00"),
        ("Lunch friday 11", "2027-01-01 11:00 to 12:00"),
        ("Lunch friday 15", "2027-01-01 15:00 to 16:00"),
        ("Lunch friday 3am", "2027-01-01 03:00 to 04:00"),
        ("Lunch friday 3:00", "2027-01-01 03:00 to 04:00"),
    ] {
        assert_eq!(in_twelve(text), expected, "{text}");
    }
    assert_eq!(said("Lunch friday 3"), "2027-01-01 03:00 to 04:00", "as written on a 24-hour clock");
}

#[test]
fn a_time_with_no_day_is_today_while_ahead_else_tomorrow() {
    assert_eq!(said("Lunch 12:30"), "2026-12-30 12:30 to 13:30");
    assert_eq!(said("Lunch 8:00"), "2026-12-31 08:00 to 09:00");
    assert_eq!(said("Lunch 10:00"), "2026-12-31 10:00 to 11:00", "now is not ahead");
    assert_eq!(said("Lunch 10:01"), "2026-12-30 10:01 to 11:01");
    assert_eq!(said("Frokost kl. 12"), "2026-12-30 12:00 to 13:00");
    assert_eq!(said("Frokost kl. 9"), "2026-12-31 09:00 to 10:00");
    let slot = Chosen::Slot { start: date(2027, 1, 6).at(14, 15, 0, 0).to_zoned(zone()).expect("a time"), end: date(2027, 1, 6).at(15, 0, 0, 0).to_zoned(zone()).expect("a time") };
    let chosen = Setup { chosen: Some(slot), ..Setup::default() };
    assert_eq!(when(&chosen.read("Lunch 12:30")), "2027-01-06 12:30 to 13:30", "the day chosen in the grid, not the forward rule");
    assert_eq!(when(&chosen.read("Lunch friday 12:30")), "2027-01-01 12:30 to 13:30");
    let month = Setup { chosen: Some(Chosen::Day(date(2027, 1, 6))), ..Setup::default() };
    assert_eq!(when(&month.read("Lunch 12:30")), "2027-01-06 12:30 to 13:30");
}

#[test]
fn a_day_with_no_time_is_all_day_unless_a_length_is_given() {
    assert_eq!(said("Conference friday"), "2027-01-01 all day");
    assert_eq!(said("Conference friday all day"), "2027-01-01 all day");
    assert_eq!(said("Conference friday for 2 hours"), "2027-01-01 11:00 to 13:00", "from the next whole hour's time of day");
    assert_eq!(said("Conference all day"), "2026-12-30 all day");
    assert_eq!(said("Konference hele dagen"), "2026-12-30 all day");
    assert_eq!(said("Conference friday all-day"), "2027-01-01 all day");
    assert_eq!(reading("Conference friday all day").title, "Conference");
    assert_eq!(reading("Konference fredag hele dagen").title, "Konference");
}

// ---- ranges and lengths

#[test]
fn ranges_in_both_languages() {
    assert_eq!(said("Lunch friday 12-13"), "2027-01-01 12:00 to 13:00");
    assert_eq!(said("Lunch friday 12:00-13:30"), "2027-01-01 12:00 to 13:30");
    assert_eq!(said("Lunch friday 12.00-13.30"), "2027-01-01 12:00 to 13:30");
    assert_eq!(said("Lunch friday 12:00 - 13:30"), "2027-01-01 12:00 to 13:30");
    assert_eq!(said("Lunch friday 12:00 to 13:30"), "2027-01-01 12:00 to 13:30");
    assert_eq!(said("Lunch friday 12:00 til 13:30"), "2027-01-01 12:00 to 13:30");
    assert_eq!(said("Lunch friday from 12 to 13"), "2027-01-01 12:00 to 13:00");
    assert_eq!(said("Frokost fredag fra 12 til 13"), "2027-01-01 12:00 to 13:00");
    assert_eq!(said("Frokost fredag fra 12 til 13.30"), "2027-01-01 12:00 to 13:30");
    assert_eq!(said("Frokost fredag kl. 12-13"), "2027-01-01 12:00 to 13:00");
    assert_eq!(said("Lunch friday at 12 until 14"), "2027-01-01 12:00 to 14:00");
    assert_eq!(said("Lunch friday 12–13"), "2027-01-01 12:00 to 13:00", "an en dash");
    assert_eq!(reading("Frokost fredag fra 12 til 13").title, "Frokost");
}

#[test]
fn a_range_whose_end_is_not_after_its_start() {
    assert_eq!(said("Work friday 9-5"), "2027-01-01 09:00 to 17:00", "5 is the afternoon's");
    assert_eq!(said("Work friday 11-1"), "2027-01-01 11:00 to 13:00");
    assert_eq!(said("Work friday 9am-5pm"), "2027-01-01 09:00 to 17:00");
    assert_eq!(said("Work friday 5-6pm"), "2027-01-01 17:00 to 18:00", "the start takes the end's pm");
    assert_eq!(said("Work friday 11-1pm"), "2027-01-01 11:00 to 13:00", "but not where that puts it after the end");
    assert_eq!(said("Work friday 11am-1pm"), "2027-01-01 11:00 to 13:00");
    assert_eq!(said("Work friday 11pm-1am"), "2027-01-01 23:00 to 2027-01-02 01:00", "over midnight");
    assert_eq!(said("Work friday 22:00-01:00"), "2027-01-01 22:00 to 2027-01-02 01:00");
    assert_eq!(said("Work friday 22:00-02:00"), "2027-01-01 22:00 to 2027-01-02 02:00");
    assert_eq!(said("Work friday 12:00-12:00"), "2027-01-01 12:00 to 13:00", "no end where it is the start: an hour");
    assert_eq!(in_twelve("Work friday 3-4"), "2027-01-01 15:00 to 16:00");
}

#[test]
fn a_bare_range_needs_a_day_a_date_or_a_marker() {
    let r = reading("Room 3-4");
    assert!(!r.reads_when);
    assert_eq!(r.title, "Room 3-4");
    let r = reading("Paris 2-3 days");
    assert!(!r.reads_when);
    assert_eq!(said("Lunch 12:30-13:30"), "2026-12-30 12:30 to 13:30", "a colon makes it a time");
    assert_eq!(said("Lunch 12-13 tomorrow"), "2026-12-31 12:00 to 13:00", "a day anywhere in the line");
    assert_eq!(said("Lunch from 12 to 13"), "2026-12-30 12:00 to 13:00", "a marker");
    assert_eq!(said("Lunch at 12-13"), "2026-12-30 12:00 to 13:00");
}

#[test]
fn lengths_in_both_languages() {
    assert_eq!(said("Lunch friday 12:30 for 2 hours"), "2027-01-01 12:30 to 14:30");
    assert_eq!(said("Lunch friday 12:30 for 1 hour"), "2027-01-01 12:30 to 13:30");
    assert_eq!(said("Lunch friday 12:30 for an hour"), "2027-01-01 12:30 to 13:30");
    assert_eq!(said("Lunch friday 12:30 for 90 minutes"), "2027-01-01 12:30 to 14:00");
    assert_eq!(said("Lunch friday 12:30 for 90 min"), "2027-01-01 12:30 to 14:00");
    assert_eq!(said("Lunch friday 12:30 for 1.5 hours"), "2027-01-01 12:30 to 14:00");
    assert_eq!(said("Lunch friday 12:30 for 1,5 hours"), "2027-01-01 12:30 to 14:00");
    assert_eq!(said("Lunch friday 12:30 for half an hour"), "2027-01-01 12:30 to 13:00");
    assert_eq!(said("Lunch friday 12:30 for 2h"), "2027-01-01 12:30 to 14:30");
    assert_eq!(said("Lunch friday 12:30 for 45m"), "2027-01-01 12:30 to 13:15");
    assert_eq!(said("Lunch friday 12:30 for 1h30"), "2027-01-01 12:30 to 14:00");
    assert_eq!(said("Frokost fredag 12:30 i 2 timer"), "2027-01-01 12:30 to 14:30");
    assert_eq!(said("Frokost fredag 12:30 i en time"), "2027-01-01 12:30 to 13:30");
    assert_eq!(said("Frokost fredag 12:30 i en halv time"), "2027-01-01 12:30 to 13:00");
    assert_eq!(said("Frokost fredag 12:30 i 45 minutter"), "2027-01-01 12:30 to 13:15");
    assert_eq!(said("Lunch friday 12:30 for 3 hours"), "2027-01-01 12:30 to 15:30");
    assert_eq!(reading("Lunch friday 12:30 for 2 hours").title, "Lunch");
    assert_eq!(reading("Frokost fredag 12:30 i 2 timer").title, "Frokost");
}

#[test]
fn a_length_alone_starts_at_the_default_time() {
    let r = reading("Focus for 2 hours");
    assert!(r.reads_when);
    assert_eq!(when(&r), "2026-12-30 11:00 to 13:00");
    assert_eq!(r.title, "Focus");
    assert_eq!(said("Focus i 90 minutter"), "2026-12-30 11:00 to 12:30");
}

#[test]
fn lengths_in_days_make_all_day_events() {
    assert_eq!(said("Trip friday for 3 days"), "2027-01-01 to 2027-01-03 all day");
    assert_eq!(said("Trip friday i 2 dage"), "2027-01-01 to 2027-01-02 all day");
    assert_eq!(said("Trip friday for a day"), "2027-01-01 all day");
    let r = reading("Trip friday 12:30 for 2 days");
    assert_eq!(when(&r), "2027-01-01 12:30 to 13:30", "days beside a time say nothing");
    assert_eq!(r.title, "Trip for 2 days");
}

#[test]
fn a_length_beside_a_range_stays_in_the_title() {
    let r = reading("Lunch friday 12-13 for 2 hours");
    assert_eq!(when(&r), "2027-01-01 12:00 to 13:00");
    assert_eq!(r.title, "Lunch for 2 hours");
}

#[test]
fn all_day_beside_a_time_stays_in_the_title() {
    let r = reading("Lunch friday 12:30 all day");
    assert_eq!(when(&r), "2027-01-01 12:30 to 13:30");
    assert_eq!(r.title, "Lunch all day");
}

#[test]
fn where_two_times_are_given_the_first_is_read() {
    let r = reading("Lunch friday 12:30 or 13:00");
    assert_eq!(when(&r), "2027-01-01 12:30 to 13:30");
    assert_eq!(r.title, "Lunch or 13:00");
}

// ---- places

#[test]
fn a_place_runs_to_the_next_part() {
    let r = reading("Lunch at Café Noir Friday 12:30");
    assert_eq!(r.place.as_deref(), Some("Café Noir"));
    assert_eq!(r.title, "Lunch");
    let r = reading("Lunch at Café Noir with Anna");
    assert_eq!(r.place.as_deref(), Some("Café Noir"));
    assert_eq!(emails(&r), ["anna@example.com"]);
    assert_eq!(r.title, "Lunch with Anna");
    let r = reading("Lunch with Anna at the office on friday");
    assert_eq!(r.place.as_deref(), Some("the office"));
    assert_eq!(when(&r), "2027-01-01 all day");
    let r = reading("Møde på kontoret på fredag kl. 10");
    assert_eq!(r.place.as_deref(), Some("kontoret"));
    assert_eq!(when(&r), "2027-01-01 10:00 to 11:00");
    assert_eq!(r.title, "Møde");
    let r = reading("Møde på Café Noir, Nørrebrogade 5 fredag");
    assert_eq!(r.place.as_deref(), Some("Café Noir, Nørrebrogade 5"), "a comma inside a place stays");
    let r = reading("Lunch at Café Noir, Friday 12:30");
    assert_eq!(r.place.as_deref(), Some("Café Noir"), "a comma before the next part goes");
    let r = reading("Lunch @ Café Noir friday");
    assert_eq!(r.place.as_deref(), Some("Café Noir"));
    assert_eq!(r.title, "Lunch");
    let r = reading("Lunch at the station for 2 hours");
    assert_eq!(r.place.as_deref(), Some("the station"));
}

#[test]
fn a_place_needs_a_word_after_at() {
    let r = reading("Look at");
    assert_eq!(r.place, None);
    assert_eq!(r.title, "Look at");
    let r = reading("Meet at friday");
    assert_eq!(r.place, None, "at before a day names nothing");
    assert_eq!(r.title, "Meet at");
    assert_eq!(when(&r), "2027-01-01 all day");
}

#[test]
fn where_two_places_are_given_the_first_is_read() {
    let r = reading("Meet at the station at the corner");
    assert_eq!(r.place.as_deref(), Some("the station at the corner"), "a second at that is no time continues the place");
    let r = reading("Meet at the station at 5pm");
    assert_eq!(r.place.as_deref(), Some("the station"));
    assert_eq!(when(&r), "2026-12-30 17:00 to 18:00");
}

// ---- people

#[test]
fn people_are_looked_up_among_contacts() {
    assert_eq!(emails(&reading("Lunch with Anna Berg")), ["anna@example.com"]);
    assert_eq!(emails(&reading("Lunch with anna berg")), ["anna@example.com"], "case does not matter");
    assert_eq!(emails(&reading("Lunch with Peter")), ["peter@example.com"], "a first name only one contact has");
    assert_eq!(emails(&reading("Frokost med Mette")), ["mette@example.com"]);
    assert_eq!(emails(&reading("Lunch with Peter and Sofie")), ["peter@example.com", "sofie@example.com"]);
    assert_eq!(emails(&reading("Frokost med Peter og Sofie")), ["peter@example.com", "sofie@example.com"]);
    assert_eq!(emails(&reading("Lunch with Peter, Sofie and Mette")), ["peter@example.com", "sofie@example.com", "mette@example.com"]);
    assert_eq!(emails(&reading("Lunch with Peter & Sofie")), ["peter@example.com", "sofie@example.com"]);
    assert_eq!(emails(&reading("Frokost med soren")), ["soren@example.com"], "Danish letters typed plainly");
    assert_eq!(emails(&reading("Lunch with Peter Holm friday")), ["peter@example.com"]);
    assert_eq!(emails(&reading("Lunch with Peter Holm and Peter")), ["peter@example.com"], "each once");
}

#[test]
fn the_longest_name_wins_and_a_name_two_contacts_share_invites_no_one() {
    // "Anna Berg" is a full name; "Anna" alone is two contacts' first name.
    let two = Setup { directory: with_two_annas(), ..Setup::default() };
    assert_eq!(emails(&two.read("Lunch with Anna Holm")), ["annah@example.com"]);
    assert_eq!(emails(&two.read("Lunch with Anna Berg and Anna Holm")), ["anna@example.com", "annah@example.com"]);
    let r = two.read("Lunch with Anna friday");
    assert!(r.invitees.is_empty());
    assert_eq!(r.title, "Lunch with Anna");
    assert_eq!(r.notes.iter().map(|note| note.kind.clone()).collect::<Vec<_>>(), [NoteKind::SeveralContacts("Anna".to_owned())]);
    assert_eq!(when(&r), "2027-01-01 all day");
    let said = r.said(&|time| time.strftime("%H:%M").to_string());
    assert_eq!(said.notes, ["Several contacts are called Anna: use the full name or an address"]);
}

#[test]
fn a_name_with_no_contact_stays_in_the_title_and_is_said() {
    let text = "Lunch with Zoe friday 12:30";
    let r = reading(text);
    assert!(r.invitees.is_empty());
    assert_eq!(r.title, "Lunch with Zoe");
    assert_eq!(r.notes, vec![Note { span: 11..14, kind: NoteKind::NoContact("Zoe".to_owned()) }]);
    assert_eq!(&text[11..14], "Zoe");
    assert!(parts(text, &r, PartKind::Invitee).is_empty());
    let said = r.said(&|time| time.strftime("%H:%M").to_string());
    assert_eq!(said.notes, ["Zoe is not among your contacts, so no one is invited for it"]);
    assert!(said.parts.iter().all(|(kind, _)| *kind != PartKind::Invitee));
    // A lower case name is a name too, right after with.
    let r = reading("Lunch with zoe");
    assert!(matches!(&r.notes[..], [Note { kind: NoteKind::NoContact(name), .. }] if name == "zoe"));
    // One of two that are not contacts: the other is invited, the first said.
    let r = reading("Lunch with Peter and Zoe");
    assert_eq!(emails(&r), ["peter@example.com"]);
    assert_eq!(r.notes.iter().map(|note| note.kind.clone()).collect::<Vec<_>>(), [NoteKind::NoContact("Zoe".to_owned())]);
}

#[test]
fn with_before_words_that_are_no_names_says_nothing() {
    for text in ["Lunch with the team", "Lunch with everyone friday", "Møde med den nye chef", "Meeting with my boss"] {
        let r = reading(text);
        assert!(r.invitees.is_empty(), "{text}");
        assert!(r.notes.is_empty(), "{text}: {:?}", r.notes);
    }
    let r = reading("Meeting with Peter and discuss budget");
    assert_eq!(emails(&r), ["peter@example.com"]);
    assert!(r.notes.is_empty(), "a lower case word after and is no name");
    assert_eq!(r.title, "Meeting with Peter and discuss budget");
}

#[test]
fn addresses_typed_are_invited_without_a_contact() {
    let r = reading("Call with zoe@example.org friday 10:00");
    assert_eq!(emails(&r), ["zoe@example.org"]);
    assert_eq!(r.invitees[0].name, "");
    assert_eq!(when(&r), "2027-01-01 10:00 to 11:00");
    let r = reading("Call with zoe@example.org and Peter");
    assert_eq!(emails(&r), ["zoe@example.org", "peter@example.com"]);
    let r = reading("Call with zoe@ friday");
    assert!(r.invitees.is_empty());
    let said = reading("Call with zoe@example.org").said(&|time| time.strftime("%H:%M").to_string());
    assert_eq!(said.parts.last().expect("a part").1, "Invites zoe@example.org");
}

#[test]
fn nobody_is_known_where_there_are_no_contacts() {
    let none = Setup { directory: Directory::default(), ..Setup::default() };
    let r = none.read("Lunch with Anna");
    assert!(r.invitees.is_empty());
    assert_eq!(r.notes.len(), 1);
    assert!(none.directory.is_empty());
}

#[test]
fn where_two_withs_are_given_the_first_is_read() {
    let r = reading("Lunch with Peter and with Sofie");
    assert_eq!(emails(&r), ["peter@example.com"]);
}

#[test]
fn a_name_that_looks_like_a_part_is_a_name() {
    let may = Directory::new(vec![Contact { name: "May Hansen".to_owned(), email: "may@example.com".to_owned() }, Contact { name: "Fri".to_owned(), email: "fri@example.com".to_owned() }]);
    let setup = Setup { directory: may, ..Setup::default() };
    let r = setup.read("Lunch with May 5 friday");
    assert_eq!(r.invitees.len(), 1, "May is the person");
    let r = setup.read("Lunch with Fri sat");
    assert_eq!(r.invitees.len(), 1);
}

// ---- the whole line, tricky ones

#[test]
fn punctuation_around_the_parts_is_tidied_away() {
    let r = reading("Lunch, friday 12:30");
    assert_eq!(r.title, "Lunch");
    let r = reading("Lunch - friday 12:30");
    assert_eq!(r.title, "Lunch");
    let r = reading("Lunch: friday, 12:30, at Café Noir");
    assert_eq!(r.title, "Lunch");
    assert_eq!(r.place.as_deref(), Some("Café Noir"));
    let r = reading("(Lunch) friday 12:30!");
    assert_eq!(r.title, "(Lunch)");
    assert_eq!(when(&r), "2027-01-01 12:30 to 13:30");
}

#[test]
fn the_parts_in_any_order() {
    let a = reading("friday 12:30 Lunch at Café Noir with Anna Berg");
    let b = reading("Lunch with Anna Berg at Café Noir friday 12:30");
    let c = reading("at Café Noir friday 12:30 with Anna Berg Lunch");
    assert_eq!(when(&a), when(&b));
    assert_eq!(when(&b), when(&c));
    assert_eq!(a.place, b.place);
    assert_eq!(emails(&a), emails(&b));
    assert_eq!(a.title, "Lunch with Anna Berg", "{:?}", a.title);
    assert_eq!(b.title, "Lunch with Anna Berg");
}

#[test]
fn text_it_cannot_read_stays_in_the_title() {
    let r = reading("Pick up kids from school");
    assert_eq!(r.title, "Pick up kids from school");
    assert!(!r.reads_when);
    assert_eq!(r.parts.len(), 1);
    let r = reading("Time to say hello in two hours");
    assert_eq!(r.title, "Time to say hello in two hours");
    assert!(!r.reads_when);
    let r = reading("Next week planning");
    assert_eq!(r.title, "Next week planning", "next week names no day");
    assert!(!r.reads_when);
    let r = reading("Remember the milk tomorrowish");
    assert!(!r.reads_when, "a word that begins with a day is no day");
}

#[test]
fn punctuation_inside_words_and_quotes() {
    let r = reading("\"Lunch\" with Anna Berg, friday 12:30");
    assert_eq!(emails(&r), ["anna@example.com"]);
    assert_eq!(when(&r), "2027-01-01 12:30 to 13:30");
}

#[test]
fn the_spans_are_bytes_of_the_text_with_other_scripts() {
    let text = "Møde ✓ på Café Ærø fredag kl. 10";
    let r = reading(text);
    assert_eq!(r.place.as_deref(), Some("Café Ærø"));
    for part in &r.parts {
        assert!(text.is_char_boundary(part.span.start) && text.is_char_boundary(part.span.end), "{part:?}");
    }
    assert_eq!(parts(text, &r, PartKind::Place), ["på Café Ærø"]);
    assert_eq!(parts(text, &r, PartKind::Day), ["fredag"]);
    assert_eq!(parts(text, &r, PartKind::Time), ["kl. 10"]);
    assert_eq!(r.title, "Møde ✓");
}

#[test]
fn a_time_across_the_change_to_summer_time_is_read_on_the_clock() {
    let spring = Setup { now: date(2027, 3, 20).at(10, 0, 0, 0).to_zoned(zone()).expect("a time"), ..Setup::default() };
    // The night of 27 to 28 March 2027 skips 02:00 to 03:00 in Copenhagen.
    let r = spring.read("Wake 28 March 02:30");
    let When::Timed { start, .. } = &r.when else { panic!("timed") };
    assert_eq!(start.datetime().date(), date(2027, 3, 28));
    let r = spring.read("Flight 27 March 23:00-04:00");
    let When::Timed { start, end } = &r.when else { panic!("timed") };
    assert_eq!(end.timestamp().duration_since(start.timestamp()), jiff::SignedDuration::from_hours(4), "an hour is lost in between");
}

#[test]
fn a_year_end_date_with_a_weekday_in_the_next_year() {
    let r = Setup { now: date(2026, 12, 30).at(10, 0, 0, 0).to_zoned(zone()).expect("a time"), ..Setup::default() }.read("Party 2 January");
    assert_eq!(when(&r), "2027-01-02 all day");
}

#[test]
fn words_for_the_line() {
    let clock = |time: Time| time.strftime("%H:%M").to_string();
    let words = |text: &str| when_words(&reading(text).when, &clock);
    assert_eq!(words("x friday 12:30"), "Friday 1 January, 12:30 to 13:30");
    assert_eq!(words("x friday"), "Friday 1 January, all day");
    assert_eq!(words("x friday for 3 days"), "Friday 1 January to Sunday 3 January, all day");
    assert_eq!(words("x friday 22:00-01:00"), "Friday 1 January, 22:00 to Saturday 2 January, 01:00");
}

#[test]
fn drag_text_matches_the_design() {
    let clock = |time: Time| time.strftime("%H:%M").to_string();
    let zone = zone();
    let at = |day: Date, hour: i8, minute: i8| day.at(hour, minute, 0, 0).to_zoned(zone.clone()).expect("a time");
    let friday = date(2026, 1, 2);
    let saturday = date(2026, 1, 3);
    let same_day = When::Timed { start: at(friday, 14, 0), end: at(friday, 15, 0) };

    assert_eq!(
        drag_text("Design review", &same_day, None, &zone, &clock),
        "Design review, Friday 2 January, 14:00 to 15:00"
    );
    let all_day = When::AllDay { first: friday, last: friday };
    assert_eq!(drag_text("Design review", &all_day, None, &zone, &clock), "Design review, Friday 2 January, all day");
    let across_days = When::Timed { start: at(friday, 22, 0), end: at(saturday, 1, 0) };
    assert_eq!(
        drag_text("Design review", &across_days, None, &zone, &clock),
        "Design review, Friday 2 January, 22:00 to Saturday 3 January, 01:00"
    );
    assert_eq!(
        drag_text("Design review", &same_day, Some("Room 4"), &zone, &clock),
        "Design review, Friday 2 January, 14:00 to 15:00, Room 4"
    );
}

#[test]
fn the_sample_lines_of_the_design_read() {
    // The lines DESIGN.md and the typed-times notes give.
    let r = reading("Lunch Friday 12:30 at Café Noir");
    assert_eq!((r.title.as_str(), r.place.as_deref(), when(&r).as_str()), ("Lunch", Some("Café Noir"), "2027-01-01 12:30 to 13:30"));
    assert_eq!(said("friday 9"), "2027-01-01 09:00 to 10:00");
    assert_eq!(said("fredag 9"), "2027-01-01 09:00 to 10:00");
}

#[test]
fn lines_people_type() {
    let r = reading("Dinner at 7pm tomorrow with Anna");
    assert_eq!((r.title.as_str(), when(&r).as_str(), emails(&r)), ("Dinner with Anna", "2026-12-31 19:00 to 20:00", vec!["anna@example.com"]));
    let r = reading("i morgen kl. 12 frokost med Peter på Café Noir");
    assert_eq!((r.title.as_str(), when(&r).as_str(), r.place.as_deref()), ("frokost med Peter", "2026-12-31 12:00 to 13:00", Some("Café Noir")));
    assert_eq!(emails(&r), ["peter@example.com"]);
    let r = reading("Standup mon 9:30 for 15 min");
    assert_eq!((r.title.as_str(), when(&r).as_str()), ("Standup", "2027-01-04 09:30 to 09:45"));
    let r = reading("Flight to Paris 6:45am Jan 5");
    assert_eq!((r.title.as_str(), when(&r).as_str()), ("Flight to Paris", "2027-01-05 06:45 to 07:45"));
    let r = reading("Doctor 12/3 at 14.30");
    assert_eq!((r.title.as_str(), when(&r).as_str()), ("Doctor", "2027-03-12 14:30 to 15:30"));
    let r = reading("Birthday party Saturday 8pm at Sofie's place");
    assert_eq!((r.title.as_str(), r.place.as_deref(), when(&r).as_str()), ("Birthday party", Some("Sofie's place"), "2027-01-02 20:00 to 21:00"));
    // "Tonight" is this evening, at 19:00 where no time is said.
    let r = reading("Call mom tonight");
    assert_eq!((r.title.as_str(), when(&r).as_str()), ("Call mom", "2026-12-30 19:00 to 20:00"));
    // What is not read stays where it was typed.
    let r = reading("Pay rent 1st");
    assert!(!r.reads_when);
}

#[test]
fn danish_ordinal_dates_cover_the_fifth_of_december() {
    let text = "Møde 5. december";
    let r = reading(text);
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2027-12-05 all day");
    assert_eq!(parts(text, &r, PartKind::Day), ["5. december"]);

    let text = "Møde d. 5. december";
    let r = reading(text);
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2027-12-05 all day");
    assert_eq!(parts(text, &r, PartKind::Day), ["d. 5. december"]);
}

#[test]
fn danish_numeric_date_is_day_first() {
    let text = "Møde 5/12";
    let r = reading(text);
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2027-12-05 all day");
    assert_eq!(parts(text, &r, PartKind::Day), ["5/12"]);
}

#[test]
fn danish_day_only_date_is_read() {
    let setup = Setup {
        now: date(2026, 12, 1)
            .at(10, 0, 0, 0)
            .to_zoned(zone())
            .expect("a time"),
        ..Setup::default()
    };
    let r = setup.read("Møde den 5.");
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2026-12-05 all day");
}

#[test]
fn danish_clock_markers_and_dot_times() {
    for (text, expected) in [
        ("Møde kl. 14", "2026-12-30 14:00 to 15:00"),
        ("Møde kl 14.30", "2026-12-30 14:30 to 15:30"),
        ("Møde 14.30", "2026-12-30 14:30 to 15:30"),
    ] {
        let r = reading(text);
        assert_eq!(r.title, "Møde", "{text}");
        assert_eq!(when(&r), expected, "{text}");
    }
    let text = "Møde kl 14.30";
    let r = reading(text);
    assert_eq!(parts(text, &r, PartKind::Time), ["kl 14.30"]);
}

#[test]
fn danish_afternoon_qualifier_is_read() {
    let r = reading("Møde om eftermiddagen kl. 14");
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2026-12-30 14:00 to 15:00");
}

#[test]
fn danish_morning_qualifier_is_read() {
    let r = reading("Møde om morgenen kl. 9");
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2026-12-31 09:00 to 10:00");
}

#[test]
fn danish_weekday_markers_keep_the_title_clean() {
    let text = "Møde på fredag";
    let r = reading(text);
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2027-01-01 all day");
    assert_eq!(parts(text, &r, PartKind::Day), ["på fredag"]);

    let text = "Møde næste fredag";
    let r = reading(text);
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2027-01-08 all day");
    assert_eq!(parts(text, &r, PartKind::Day), ["næste fredag"]);
}

#[test]
fn danish_lengths_and_all_day_are_read() {
    let text = "Fokus fredag 12.30 i 2 timer";
    let r = reading(text);
    assert_eq!(r.title, "Fokus");
    assert_eq!(when(&r), "2027-01-01 12:30 to 14:30");
    assert_eq!(parts(text, &r, PartKind::Duration), ["i 2 timer"]);

    let text = "Fokus fredag 12.30 i en halv time";
    let r = reading(text);
    assert_eq!(r.title, "Fokus");
    assert_eq!(when(&r), "2027-01-01 12:30 to 13:00");
    assert_eq!(parts(text, &r, PartKind::Duration), ["i en halv time"]);

    let text = "Konference fredag hele dagen";
    let r = reading(text);
    assert_eq!(r.title, "Konference");
    assert_eq!(when(&r), "2027-01-01 all day");
    assert_eq!(parts(text, &r, PartKind::AllDay), ["hele dagen"]);
}

#[test]
fn danish_pa_place_stops_before_a_time() {
    let text = "Møde fredag kl. 14 på kontoret";
    let r = reading(text);
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2027-01-01 14:00 to 15:00");
    assert_eq!(r.place.as_deref(), Some("kontoret"));
    assert_eq!(parts(text, &r, PartKind::Place), ["på kontoret"]);

    let text = "Møde på kontoret fredag kl. 14";
    let r = reading(text);
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2027-01-01 14:00 to 15:00");
    assert_eq!(r.place.as_deref(), Some("kontoret"));
}

#[test]
fn danish_i_place_is_read() {
    let text = "Møde i kontoret fredag kl. 14";
    let r = reading(text);
    assert_eq!(r.title, "Møde");
    assert_eq!(r.place.as_deref(), Some("kontoret"));
    assert_eq!(when(&r), "2027-01-01 14:00 to 15:00");
    assert_eq!(parts(text, &r, PartKind::Place), ["i kontoret"]);
}

#[test]
fn danish_med_reads_full_names() {
    let text = "Møde med Anna Berg fredag";
    let r = reading(text);
    assert_eq!(r.title, "Møde med Anna Berg");
    assert_eq!(emails(&r), ["anna@example.com"]);
    assert_eq!(parts(text, &r, PartKind::Invitee), ["Anna Berg"]);
    assert_eq!(when(&r), "2027-01-01 all day");

    let text = "Møde med Peter Holm og Sofie Nielsen";
    let r = reading(text);
    assert_eq!(r.title, "Møde med Peter Holm og Sofie Nielsen");
    assert_eq!(emails(&r), ["peter@example.com", "sofie@example.com"]);
}

#[test]
fn danish_day_only_date_uses_next_month_after_the_fifth() {
    let setup = Setup {
        now: date(2026, 12, 6)
            .at(10, 0, 0, 0)
            .to_zoned(zone())
            .expect("a time"),
        ..Setup::default()
    };
    let r = setup.read("Møde den 5.");
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2027-01-05 all day");
    assert_eq!(reading("Pay rent 1st").title, "Pay rent 1st");
}

#[test]
fn danish_day_parts_change_only_bare_hours() {
    let r = reading("Møde om eftermiddagen kl. 2");
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2026-12-30 14:00 to 15:00");

    let r = reading("Møde om eftermiddagen kl. 14.30");
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2026-12-30 14:30 to 15:30");

    let r = reading("Møde om aftenen kl. 2");
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2026-12-30 14:00 to 15:00");

    let r = reading("Møde i eftermiddag kl. 2");
    assert_eq!(r.title, "Møde");
    assert_eq!(when(&r), "2026-12-30 14:00 to 15:00");

    let morning = Setup { twelve_hour: true, ..Setup::default() }.read("Møde om morgenen kl. 2");
    assert_eq!(morning.title, "Møde");
    assert_eq!(when(&morning), "2026-12-31 02:00 to 03:00");

    let r = reading("Møde om eftermiddagen");
    assert!(!r.reads_when);
    assert_eq!(r.title, "Møde om eftermiddagen");

    let r = reading("Møde i eftermiddag");
    assert!(!r.reads_when);
    assert_eq!(r.title, "Møde i eftermiddag");
}

#[test]
fn danish_i_place_preserves_lengths_and_tomorrow() {
    let r = reading("Møde i morgen kl. 10");
    assert_eq!(r.title, "Møde");
    assert_eq!(r.place, None);
    assert_eq!(when(&r), "2026-12-31 10:00 to 11:00");

    let text = "Frokost i kantinen i morgen";
    let r = reading(text);
    assert_eq!(r.title, "Frokost");
    assert_eq!(r.place.as_deref(), Some("kantinen"));
    assert_eq!(when(&r), "2026-12-31 all day");
    assert_eq!(parts(text, &r, PartKind::Place), ["i kantinen"]);

    for (text, duration) in [("Frokost i 2 timer", "i 2 timer"), ("Frokost i en halv time", "i en halv time")] {
        let r = reading(text);
        assert_eq!(r.title, "Frokost");
        assert_eq!(r.place, None);
        assert_eq!(parts(text, &r, PartKind::Duration), [duration]);
    }
}

#[test]
fn a_capital_i_is_never_a_place() {
    let r = reading("Call mom when I land");
    assert_eq!(r.title, "Call mom when I land");
    assert!(r.place.is_none());
    let r = reading("Frokost i kantinen");
    assert_eq!(r.place.as_deref(), Some("kantinen"));
}

#[test]
fn an_evening_hour_is_after_noon() {
    let r = reading("Middag om aftenen kl. 7");
    assert_eq!(r.title, "Middag");
    assert!(when(&r).ends_with("19:00 to 20:00"), "{}", when(&r));
}

fn rule(r: &Reading) -> String {
    r.repeat.as_ref().map(|repeat| repeat.rule(&r.when)).unwrap_or_default()
}

#[test]
fn from_before_a_day_is_no_part_of_the_title() {
    // Review A's defect 1: "from" stayed in the title when a day followed it.
    let r = reading("Cera test: flow standup every weekday 9:00 to 9:15 from tomorrow 5 times");
    assert_eq!(r.title, "Cera test: flow standup");
    assert_eq!(when(&r), "2026-12-31 09:00 to 09:15");
    assert_eq!(rule(&r), "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR;COUNT=5");
    assert_eq!(reading("Review from tomorrow 14:00").title, "Review");
    assert_eq!(reading("Planlaegning fra fredag kl. 10").title, "Planlaegning");
    assert_eq!(reading("Review from friday 14:00").title, "Review");
    // A time after "from" stays a time, and a title that merely has the word keeps it.
    assert_eq!(reading("Conference from 12 to 13").title, "Conference");
    assert_eq!(reading("Notes from Anna").title, "Notes from Anna");
}

#[test]
fn repeats_in_both_languages() {
    // 09:30 has passed at 10:00: tomorrow, a weekday.
    let r = reading("Standup every weekday at 9:30");
    assert_eq!((r.title.as_str(), when(&r).as_str()), ("Standup", "2026-12-31 09:30 to 10:30"));
    assert_eq!(rule(&r), "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR");
    assert_eq!(r.repeat.as_ref().map(|repeat| repeat.words(date(2026, 12, 30))).as_deref(), Some("Every Weekday (Monday to Friday)"));
    assert!(r.reads_when);
    // A repeat on a weekday starts on the first of them.
    let r = reading("Gym every Tuesday at 18");
    assert_eq!((r.title.as_str(), when(&r).as_str(), rule(&r).as_str()), ("Gym", "2027-01-05 18:00 to 19:00", "FREQ=WEEKLY"));
    let r = reading("Yoga hver tirsdag og torsdag kl. 17");
    assert_eq!((r.title.as_str(), when(&r).as_str(), rule(&r).as_str()), ("Yoga", "2026-12-31 17:00 to 18:00", "FREQ=WEEKLY;BYDAY=TU,TH"));
    let r = reading("Team lunch every other week");
    assert_eq!((r.title.as_str(), rule(&r).as_str()), ("Team lunch", "FREQ=WEEKLY;INTERVAL=2"));
    assert!(!r.reads_when, "the time stays the chosen one");
    let r = reading("Planlægning hver anden uge");
    assert_eq!((r.title.as_str(), rule(&r).as_str()), ("Planlægning", "FREQ=WEEKLY;INTERVAL=2"));
    let r = reading("Rengøring på hverdage");
    assert_eq!((r.title.as_str(), rule(&r).as_str()), ("Rengøring", "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"));
    let r = reading("Climbing on Thursdays at 19");
    assert_eq!((r.title.as_str(), when(&r).as_str(), rule(&r).as_str()), ("Climbing", "2026-12-31 19:00 to 20:00", "FREQ=WEEKLY"));
    let r = reading("Rent every month");
    assert_eq!((r.title.as_str(), rule(&r).as_str()), ("Rent", "FREQ=MONTHLY"));
    let r = reading("Fødselsdag 3. marts hvert år");
    assert_eq!((r.title.as_str(), when(&r).as_str(), rule(&r).as_str()), ("Fødselsdag", "2027-03-03 all day", "FREQ=YEARLY"));
    let r = reading("Sprint planning every 3 weeks");
    assert_eq!(rule(&r), "FREQ=WEEKLY;INTERVAL=3");
    let r = reading("Vand planter dagligt");
    assert_eq!((r.title.as_str(), rule(&r).as_str()), ("Vand planter", "FREQ=DAILY"));
}

#[test]
fn a_repeat_ends_on_a_day_or_after_so_many_times() {
    let r = reading("Backup daily until 3 March");
    assert_eq!(r.title, "Backup");
    assert_eq!(r.repeat.as_ref().map(|repeat| repeat.ends), Some(Ends::On(date(2027, 3, 3))));
    assert_eq!(rule(&r), "FREQ=DAILY;UNTIL=20270303T225959Z", "the end of that day in the start's zone, in UTC");
    let r = reading("Course every Tuesday until March");
    assert_eq!(r.repeat.as_ref().map(|repeat| repeat.ends), Some(Ends::On(date(2027, 2, 28))), "until March: the end of February");
    let r = reading("Review monthly, 10 times");
    assert_eq!((r.title.as_str(), rule(&r).as_str()), ("Review", "FREQ=MONTHLY;COUNT=10"));
    let r = reading("Kursus hver mandag indtil 1. februar");
    assert_eq!(r.repeat.as_ref().map(|repeat| repeat.ends), Some(Ends::On(date(2027, 2, 1))));
    let r = reading("Træning ugentligt 8 gange");
    assert_eq!((r.title.as_str(), rule(&r).as_str()), ("Træning", "FREQ=WEEKLY;COUNT=8"));
    // With no repeat, "until" and "times" are no part: the date is the event's day.
    let r = reading("Lunch until 3 March");
    assert!(r.repeat.is_none());
    assert_eq!((r.title.as_str(), when(&r).as_str()), ("Lunch until", "2027-03-03 all day"));
    let r = reading("Read it 3 times");
    assert_eq!(r.title, "Read it 3 times");
}

#[test]
fn reminders_in_both_languages() {
    let r = reading("Dentist tomorrow 14 remind me 1 day and 10 min before");
    assert_eq!((r.title.as_str(), when(&r).as_str()), ("Dentist", "2026-12-31 14:00 to 15:00"));
    assert_eq!(r.reminders, [1_440, 10]);
    let r = reading("Call Peter alert 30 minutes");
    assert_eq!((r.title.as_str(), r.reminders.as_slice()), ("Call Peter", [30].as_slice()));
    let r = reading("Tandlæge i morgen kl. 9 påmind mig 1 time før");
    assert_eq!((r.title.as_str(), r.reminders.as_slice()), ("Tandlæge", [60].as_slice()));
    let r = reading("Party Saturday remind me the day before");
    assert_eq!(r.reminders, [1_440]);
    let r = reading("Flight reminder 2 hours before, 1 week before");
    assert_eq!(r.reminders, [120, 10_080]);
    // A reminder with no amount is no reminder.
    let r = reading("Pay rent remind me");
    assert!(r.reminders.is_empty());
    assert_eq!(r.title, "Pay rent remind me");
    assert_eq!(super::reminder_words(10_080), "1 week before");
    assert_eq!(super::reminder_words(90), "90 minutes before");
}

#[test]
fn ranges_of_dates() {
    for text in ["Conference 3-5 March", "Conference 3.-5. marts", "Conference March 3-5", "Conference from 3 to 5 March", "Conference fra 3. til 5. marts", "Conference 3 March to 5 March"] {
        let r = reading(text);
        assert_eq!((r.title.as_str(), when(&r).as_str()), ("Conference", "2027-03-03 to 2027-03-05 all day"), "{text}");
    }
    let r = reading("Skiing 30 December to 2 January");
    assert_eq!(when(&r), "2026-12-30 to 2027-01-02 all day", "the last day in the next year");
    let r = reading("Course 3-5 March 9-16");
    assert_eq!(when(&r), "2027-03-03 09:00 to 2027-03-05 16:00");
    // The last before the first is no range.
    let r = reading("Room 5-3 March");
    assert_ne!(when(&r), "2027-03-05 to 2027-03-03 all day");
}

#[test]
fn tonight_and_from_now() {
    let r = reading("Drinks tonight at 8");
    assert_eq!((r.title.as_str(), when(&r).as_str()), ("Drinks", "2026-12-30 20:00 to 21:00"));
    let r = reading("Middag i aften kl. 7");
    assert_eq!((r.title.as_str(), when(&r).as_str()), ("Middag", "2026-12-30 19:00 to 20:00"));
    let r = reading("Call Peter in 2 hours");
    assert_eq!((r.title.as_str(), when(&r).as_str()), ("Call Peter", "2026-12-30 12:00 to 13:00"));
    let r = reading("Ring om en time");
    assert_eq!((r.title.as_str(), when(&r).as_str()), ("Ring", "2026-12-30 11:00 to 12:00"));
    let r = reading("Break in half an hour for 15 min");
    assert_eq!(when(&r), "2026-12-30 10:30 to 10:45");
    let r = reading("Check in 3 days");
    assert_eq!((r.title.as_str(), when(&r).as_str()), ("Check", "2027-01-02 all day"));
    let r = reading("Lunch in Copenhagen");
    assert_eq!(r.title, "Lunch in Copenhagen");
    assert!(!r.reads_when);
}

#[test]
fn a_proton_meet_link_only_from_its_own_words() {
    let r = reading("Design review with Peter on Meet");
    assert!(r.meet);
    assert_eq!((r.title.as_str(), emails(&r)), ("Design review with Peter", vec!["peter@example.com"]));
    for text in ["Sync via Proton Meet", "Sync on Proton Meet", "Sync med Meet", "Sync på Meet", "Sync with Proton Meet"] {
        let r = reading(text);
        assert!(r.meet, "{text}");
        assert_eq!(r.title, "Sync", "{text}");
    }
    for text in ["Meet Anna", "Lunch with Meet", "Meet the team"] {
        assert!(!reading(text).meet, "{text}");
    }
}

#[test]
fn each_reading_is_a_chip_and_taken_back_its_words_stay_in_the_title() {
    let clock = |time: Time| time.strftime("%H:%M").to_string();
    let text = "Lunch with Peter at Café Noir tomorrow 12 on Meet";
    let setup = Setup::default();
    let r = setup.read(text);
    let chips = r.chips(text, &clock);
    let words: Vec<&str> = chips.iter().map(|chip| chip.words.as_str()).collect();
    assert_eq!(words, ["Invites Peter Holm", "At Café Noir", "Thu 31 Dec, 12:00 to 13:00", "Proton Meet link"], "in the line's order");
    let chip = |kind: PartKind| chips.iter().find(|chip| chip.kind == kind).expect("the chip").dismiss.clone();

    let without = |dismissed: Vec<Dismissed>| Setup { dismissed, ..Setup::default() }.read(text);
    let r = without(chip(PartKind::Place));
    assert_eq!((r.title.as_str(), r.place.as_deref()), ("Lunch with Peter at Café Noir", None));
    assert_eq!(when(&r), "2026-12-31 12:00 to 13:00", "the rest still read");
    let r = without(chip(PartKind::Invitee));
    assert!(r.invitees.is_empty());
    assert_eq!(r.title, "Lunch with Peter", "the name stays in the title as it did");
    let r = without(chip(PartKind::Day));
    assert!(!r.reads_when);
    assert_eq!((r.title.as_str(), r.place.as_deref()), ("Lunch with Peter tomorrow 12", Some("Café Noir")), "the place stops at the words taken back");
    let r = without(chip(PartKind::Meet));
    assert!(!r.meet);
    assert_eq!(r.title, "Lunch with Peter on Meet");

    let r = reading("Gym every Tuesday at 18 remind me 10 min before");
    let words: Vec<String> = r.chips("Gym every Tuesday at 18 remind me 10 min before", &clock).into_iter().map(|chip| chip.words).collect();
    assert_eq!(words, ["Every Week on Tuesday", "Tue 5 Jan, 18:00 to 19:00", "Reminder 10 minutes before"]);
}

#[test]
fn the_foot_says_what_return_does() {
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    assert_eq!(return_words(false, &[], false), "Return: nothing to add yet");
    assert_eq!(return_words(true, &[], false), "Return: adds it");
    assert_eq!(return_words(true, &[], true), "Return: adds it with a Proton Meet link");
    assert_eq!(return_words(true, &names(&["Jane Doe"]), false), "Return: asks to send Jane Doe the invitation, then adds it");
    assert_eq!(return_words(true, &names(&["Jane Doe", "John Smith"]), true), "Return: asks to send Jane Doe and John Smith the invitation, then adds it with a Proton Meet link");
    assert_eq!(return_words(true, &names(&["Jane Doe", "John Smith", "Anna"]), false), "Return: asks to send Jane Doe and 2 others the invitation, then adds it");
}

#[test]
fn a_new_event_says_what_of_the_persons_own_it_overlaps() {
    let clock = |time: Time| time.strftime("%H:%M").to_string();
    let at = |hour: i8, minute: i8| date(2026, 12, 30).at(hour, minute, 0, 0).to_zoned(zone()).expect("a time");
    let timed = |from: (i8, i8), to: (i8, i8)| When::Timed { start: at(from.0, from.1), end: at(to.0, to.1) };
    let new = timed((10, 0), (11, 0));
    let standup = timed((9, 30), (10, 15));
    let lunch = timed((10, 45), (12, 0));
    let before = timed((9, 0), (10, 0));
    let day = When::AllDay { first: date(2026, 12, 30), last: date(2026, 12, 30) };
    assert_eq!(overlaps(&new, &[("Standup", &standup)], &zone(), &clock).as_deref(), Some("Overlaps “Standup” 09:30 to 10:15"));
    assert_eq!(overlaps(&new, &[("Lunch", &lunch), ("Standup", &standup), ("Before", &before), ("Holiday", &day)], &zone(), &clock).as_deref(), Some("Overlaps “Standup” 09:30 to 10:15 and 1 more"), "the first by its start; one ending as it starts and one all day are none");
    assert_eq!(overlaps(&day, &[("Standup", &standup)], &zone(), &clock), None, "an all-day event overlaps nothing");
}

#[test]
fn an_event_held_in_two_accounts_overlaps_once() {
    let at = |hour: i8| When::Timed {
        start: date(2026, 12, 31).at(hour, 0, 0, 0).to_zoned(zone()).expect("a time"),
        end: date(2026, 12, 31).at(hour + 1, 0, 0, 0).to_zoned(zone()).expect("a time"),
    };
    let held = |account: &str, title: &str, hour: i8, with_people: bool| Held { account: account.to_owned(), title: title.to_owned(), when: at(hour), with_people };
    // Organised in one account, invited to in the other: one event.
    let both = without_own_copies(vec![held("a", "Planning", 9, true), held("b", "Planning", 9, true), held("a", "Lunch", 12, false)]);
    assert_eq!(both.iter().map(|event| event.title.as_str()).collect::<Vec<_>>(), ["Planning", "Lunch"]);
    // The same title and time, two accounts, no one else on either: two events the person made.
    assert_eq!(without_own_copies(vec![held("a", "Gym", 9, false), held("b", "Gym", 9, false)]).len(), 2);
    // Two of the same account, or other times: kept.
    assert_eq!(without_own_copies(vec![held("a", "Gym", 9, true), held("a", "Gym", 9, true), held("b", "Gym", 10, true)]).len(), 3);
    // What the card says of a new event over it.
    let others: Vec<Held> = both;
    let pairs: Vec<(&str, &When)> = others.iter().map(|event| (event.title.as_str(), &event.when)).collect();
    let said = overlaps(&at(9), &pairs, &zone(), &|time: Time| time.strftime("%H:%M").to_string());
    assert_eq!(said.as_deref(), Some("Overlaps “Planning” 09:00 to 10:00"));
}

//! **The time zone picker's rows** (DESIGN.md, "Time zones", on Go To's engine and under its rules: "What Go To is for,
//! and its rules"): one row per zone Proton keeps ([`cera_calendar::zones::offered`]), each saying what Enter does by
//! being the zone ("New York", kind Time Zone) and, on its second line, the time there now, its offset from UTC and its
//! country (or its region where the tz database has no country for it). Both apps read this; the windows only draw it
//! and rank it with `quickpick` ([`crate::goto::order::Order`]). Local data only: no request to Proton.
//!
//! **What typed text finds.** Any word of the city ("york" for New York, "buenos" for Buenos Aires), of the zone's
//! whole name ("america", "indiana"), of its country ("denmark", "united states", "usa"), its abbreviation as it is
//! worn in winter or summer ("cet", "pst"), and its offset in the forms people type ("utc+2", "+2", "gmt-5", "+5:30");
//! case, accents and `_` do not matter, as everywhere on the engine. The city is the row's title, so a city typed whole
//! comes first; the rest are its other names, a tier lower.
//!
//! **What shows before anything is typed:** this computer's zone first (rows about the thing in view come first,
//! [`crate::one_list::IN_VIEW_FIRST`]), then the zones chosen most lately (what the picker learned), then every other
//! by its offset from UTC, west to east, so a time difference is read off the list. A zone Proton keeps under another
//! name is shown as that name (`Etc/UTC` is "UTC"), never as the first row of the list.
//!
//! The rows hold still while the picker is open (rule 7): the time on each is the clock when it opened.

use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

use crate::goto::{Note, Row, RowKind};

/// How the picker's clocks are written: the platform's own format for a time of day ("14:05", "2:05 PM").
pub type Clock<'a> = &'a dyn Fn(&Zoned) -> String;

/// The picker's field while nothing is typed.
pub const PLACEHOLDER: &str = "City, country or UTC offset";

/// The row IDs' start: `zone:` and the zone's name as Proton keeps it.
const PREFIX: &str = "zone:";

/// The zone a row of the picker stands for.
pub fn zone_of_row(id: &str) -> Option<&str> {
    id.strip_prefix(PREFIX)
}

/// What the picker is opened for: the zone the field holds now and the one this computer is in, as Proton keeps
/// them ([`cera_calendar::zones::proton_zone`]), and when it is.
#[derive(Clone, Copy)]
pub struct Opened<'a> {
    pub now: Timestamp,
    /// The zone the person's day is told in: a time on another date than today's there says its weekday.
    pub here: &'a TimeZone,
    /// This computer's zone, first on the list: None where it has no name.
    pub system: Option<&'a str>,
    /// The zone the field holds, marked "Current".
    pub current: Option<&'a str>,
}

/// The offset in the words a person types and reads: "UTC+01:00", "UTC-05:00", "UTC+05:30".
pub fn offset_words(seconds: i32) -> String {
    let minutes = seconds.abs() / 60;
    format!("UTC{}{:02}:{:02}", if seconds < 0 { '-' } else { '+' }, minutes / 60, minutes % 60)
}

/// The other ways an offset is typed: "UTC+1", "GMT+1", "+1", "+01:00", "UTC+5:30".
fn offset_terms(seconds: i32) -> Vec<String> {
    let minutes = seconds.abs() / 60;
    let (hours, rest) = (minutes / 60, minutes % 60);
    let sign = if seconds < 0 { '-' } else { '+' };
    let short = if rest == 0 { format!("{sign}{hours}") } else { format!("{sign}{hours}:{rest:02}") };
    let long = format!("{sign}{hours:02}:{rest:02}");
    let mut terms = vec![offset_words(seconds)];
    for zero in ["UTC", "GMT"] {
        terms.push(format!("{zero}{short}"));
        terms.push(format!("{zero}{long}"));
    }
    terms.push(short);
    terms.push(long);
    if seconds == 0 {
        terms.extend(["UTC".to_owned(), "GMT".to_owned()]);
    }
    terms
}

/// The abbreviations a zone wears over a year ("CET" and "CEST"), where it has letters ("+03" is not a word).
fn abbreviations(zone: &TimeZone, now: Timestamp) -> Vec<String> {
    let year = now.to_zoned(TimeZone::UTC).year();
    let at = |month: i8| jiff::civil::date(year, month, 1).at(12, 0, 0, 0).to_zoned(TimeZone::UTC).map(|zoned| zoned.timestamp());
    let mut found: Vec<String> = Vec::new();
    for when in [Some(now), at(1).ok(), at(7).ok()].into_iter().flatten() {
        let abbreviation = zone.to_offset_info(when).abbreviation().to_owned();
        if abbreviation.len() >= 2 && abbreviation.chars().all(|letter| letter.is_ascii_alphabetic()) && !found.contains(&abbreviation) {
            found.push(abbreviation);
        }
    }
    found
}

/// The time there, as the picker shows it: "09:30", and with its weekday where it is not the date it is here
/// ("Thu 02:30").
fn time_there(zone: &TimeZone, opened: &Opened<'_>, clock: Clock<'_>) -> String {
    let there = opened.now.to_zoned(zone.clone());
    let here = opened.now.to_zoned(opened.here.clone());
    let time = clock(&there);
    if there.date() == here.date() { time } else { format!("{} {time}", there.strftime("%a")) }
}

/// The row for `name`, a zone Proton keeps; None where the system has no such zone.
fn row_for(name: &str, opened: &Opened<'_>, clock: Clock<'_>) -> Option<(i32, Row)> {
    let zone = TimeZone::get(name).ok()?;
    let seconds = zone.to_offset(opened.now).seconds();
    let city = cera_calendar::zones::place_name(name);
    let place = if name == "UTC" {
        "Coordinated Universal Time".to_owned()
    } else {
        match cera_calendar::zones::country_of(name) {
            Some(country) => country.to_owned(),
            None => cera_calendar::zones::region_of(name).unwrap_or_default().to_owned(),
        }
    };
    let detail = [time_there(&zone, opened, clock), offset_words(seconds), place].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
    // Its other names (an old one the tz database links to it, "Calcutta"), so one place is one row, found by either.
    let mut aliases = cera_calendar::zones::other_names(name);
    aliases.extend(offset_terms(seconds));
    aliases.extend(abbreviations(&zone, opened.now));
    if let Some(country) = cera_calendar::zones::country_of(name) {
        aliases.push(country.to_owned());
        aliases.extend(cera_calendar::zones::country_aliases(country).iter().map(|alias| (*alias).to_owned()));
    }
    let mut row = Row::new(format!("{PREFIX}{name}"), RowKind::Zone, city).detail(Some(detail)).name(name).aliases(aliases);
    let kept = |zone: Option<&str>| zone.is_some_and(|zone| cera_calendar::zones::proton_zone(zone) == name);
    let (system, current) = (kept(opened.system), kept(opened.current));
    let words = match (current, system) {
        (true, true) => Some("Current, this computer"),
        (true, false) => Some("Current"),
        (false, true) => Some("This computer"),
        (false, false) => None,
    };
    if let Some(words) = words {
        row = row.note(Some(Note { words: words.to_owned(), accounts: Vec::new(), held: false }));
    }
    if system {
        row = row.in_view();
    }
    Some((seconds, row))
}

/// The picker's rows: every zone Proton keeps, west to east by their offset now and by name within one, this
/// computer's marked as the thing in view. A zone the field holds that Proton does not offer (a name the system
/// gives that is not in the list) is added under the name Proton keeps for it.
pub fn rows(opened: &Opened<'_>, clock: Clock<'_>) -> Vec<Row> {
    let mut names = cera_calendar::zones::offered();
    // The zones the field and this computer hold, under the name Proton keeps (`Asia/Calcutta` is `Asia/Kolkata`'s row,
    // never a second row for one place).
    for extra in [opened.system, opened.current].into_iter().flatten().map(cera_calendar::zones::proton_zone) {
        if !names.iter().any(|name| name == extra) {
            names.push(extra.to_owned());
        }
    }
    let mut found: Vec<(i32, Row)> = names.iter().filter_map(|name| row_for(name, opened, clock)).collect();
    found.sort_by(|(left, a), (right, b)| left.cmp(right).then_with(|| a.id.cmp(&b.id)));
    found.into_iter().map(|(_, row)| row).collect()
}

/// A zone as a field shows it: "New York · UTC-05:00", and "UTC" for UTC. The zone is shown as Proton keeps it.
pub fn label(zone: &str, now: Timestamp) -> String {
    let kept = cera_calendar::zones::proton_zone(zone);
    if kept == "UTC" {
        return "UTC".to_owned();
    }
    match TimeZone::get(kept) {
        Ok(tz) => format!("{} · {}", cera_calendar::zones::city_of(kept), offset_words(tz.to_offset(now).seconds())),
        Err(_) => cera_calendar::zones::city_of(kept),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goto::learned::Learned;
    use crate::goto::order::{Before, Of, Order};

    /// Friday 15 January 2027, noon UTC: winter in the north, summer in the south.
    fn winter() -> Timestamp {
        "2027-01-15T12:00:00Z".parse().expect("a time")
    }

    fn clock(at: &Zoned) -> String {
        at.strftime("%H:%M").to_string()
    }

    fn opened<'a>(here: &'a TimeZone, system: Option<&'a str>, current: Option<&'a str>) -> Opened<'a> {
        Opened { now: winter(), here, system, current }
    }

    /// The ids typed `text` finds, in order, over the rows `opened` gives.
    fn found(opened: &Opened<'_>, text: &str) -> Vec<String> {
        let rows = rows(opened, &clock);
        let learned = Learned::none();
        let order = Order::new(&rows);
        let of = Of { rows: &rows, before: Before::All, create: None, reads: None, reads_first: false, search: None, suggest: false, learned: &learned };
        order.rows(of, text).into_iter().map(|shown| shown.row.id).collect()
    }

    fn first(text: &str) -> String {
        let here = TimeZone::get("Europe/Copenhagen").expect("a zone");
        found(&opened(&here, Some("Europe/Copenhagen"), None), text).into_iter().next().unwrap_or_default()
    }

    fn finds(text: &str, zone: &str) -> bool {
        let here = TimeZone::get("Europe/Copenhagen").expect("a zone");
        found(&opened(&here, Some("Europe/Copenhagen"), None), text).contains(&format!("zone:{zone}"))
    }

    /// D5: any word of a city finds it, as does the whole name, however many words it has and whatever the case.
    #[test]
    fn any_word_of_a_city_finds_it() {
        assert_eq!(first("new york"), "zone:America/New_York");
        assert_eq!(first("york"), "zone:America/New_York");
        assert_eq!(first("New York"), "zone:America/New_York");
        assert_eq!(first("copenh"), "zone:Europe/Copenhagen");
        assert_eq!(first("buenos aires"), "zone:America/Argentina/Buenos_Aires");
        assert_eq!(first("aires"), "zone:America/Argentina/Buenos_Aires");
        assert_eq!(first("los angeles"), "zone:America/Los_Angeles");
        assert_eq!(first("ho chi"), "zone:Asia/Ho_Chi_Minh");
        // The whole name, with its region, still works as it did.
        assert_eq!(first("europe/cop"), "zone:Europe/Copenhagen");
        assert!(finds("indiana", "America/Indiana/Knox"), "a word of the name's middle");
    }

    /// One place is one row, under the name Proton keeps, found by its old name too: a field or a computer holding
    /// `Asia/Calcutta` shows Kolkata's row, marked, and "calcutta" finds it; Kyiv is shown by its current name.
    #[test]
    fn one_place_is_one_row_found_by_either_name() {
        let here = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let opened = opened(&here, Some("Asia/Calcutta"), Some("Asia/Calcutta"));
        let rows = rows(&opened, &clock);
        let india: Vec<&Row> = rows.iter().filter(|row| row.id == "zone:Asia/Kolkata" || row.id == "zone:Asia/Calcutta").collect();
        assert_eq!(india.len(), 1, "one row for India");
        assert_eq!(india[0].id, "zone:Asia/Kolkata");
        assert_eq!(india[0].note.as_ref().map(|note| note.words.as_str()), Some("Current, this computer"));
        assert_eq!(found(&opened, "calcutta").first().map(String::as_str), Some("zone:Asia/Kolkata"));
        let kyiv = rows.iter().find(|row| row.id == "zone:Europe/Kiev").expect("Kyiv's row");
        assert_eq!(kyiv.title, "Kyiv");
        assert_eq!(found(&opened, "kiev").first().map(String::as_str), Some("zone:Europe/Kiev"));
        let mut ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        let all = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), all, "no zone twice");
    }

    /// The country where the tz database has one, by its name or the words people use for it.
    #[test]
    fn a_country_finds_its_zones() {
        assert!(finds("denmark", "Europe/Copenhagen"));
        assert!(finds("united states", "America/New_York"));
        assert!(finds("usa", "America/Los_Angeles"));
        assert!(finds("south korea", "Asia/Seoul"));
        assert!(finds("czechia", "Europe/Prague"));
        assert!(!finds("denmark", "Europe/Oslo"));
    }

    /// The offset as it is typed, and the abbreviation the zone wears in either season.
    #[test]
    fn an_offset_or_an_abbreviation_finds_its_zones() {
        assert!(finds("utc+2", "Europe/Athens"), "an offset in January");
        assert!(finds("+2", "Europe/Athens"));
        assert!(finds("gmt+2", "Europe/Athens"));
        assert!(finds("utc+02:00", "Europe/Athens"));
        assert!(!finds("utc+2", "Europe/Copenhagen"), "which is +1 in winter");
        assert!(finds("utc-5", "America/New_York"));
        assert!(finds("-5", "America/New_York"));
        assert!(finds("utc+5:30", "Asia/Kolkata"));
        assert!(finds("+05:30", "Asia/Kolkata"));
        assert!(finds("cet", "Europe/Copenhagen"));
        assert!(finds("cest", "Europe/Copenhagen"), "the summer name in winter");
        assert!(finds("pst", "America/Los_Angeles"));
        // An exact offset comes before a longer one it starts: UTC+1 before UTC+10.
        let here = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let ids = found(&opened(&here, None, None), "utc+1");
        let offset_of = |id: &String| TimeZone::get(zone_of_row(id).expect("a zone row")).expect("a zone").to_offset(winter()).seconds();
        assert_eq!(offset_of(&ids[0]), 3600, "UTC+1 first");
    }

    /// D6: UTC is offered, shown as UTC, and found by name; the computer's zone, as Proton keeps it, is the first row.
    #[test]
    fn utc_is_offered_and_shown_as_utc() {
        assert_eq!(first("utc"), "zone:UTC");
        assert!(finds("gmt", "Europe/London"), "GMT, in winter");
        let here = TimeZone::UTC;
        let on_utc = opened(&here, Some(cera_calendar::zones::proton_zone("Etc/UTC")), Some("UTC"));
        assert_eq!(found(&on_utc, "")[0], "zone:UTC", "this computer's zone first: not Africa/Abidjan");
        let row = rows(&on_utc, &clock).into_iter().find(|row| row.id == "zone:UTC").expect("UTC is offered");
        assert_eq!(row.title, "UTC");
        assert_eq!(row.note.as_ref().map(|note| note.words.as_str()), Some("Current, this computer"));
        assert_eq!(label("UTC", winter()), "UTC");
        assert_eq!(label("Etc/UTC", winter()), "UTC", "a name Proton refuses is shown as the one it keeps");
        assert_eq!(label("Europe/Copenhagen", winter()), "Copenhagen · UTC+01:00");
        assert_eq!(label("America/Argentina/Buenos_Aires", winter()), "Buenos Aires · UTC-03:00");
    }

    /// Before anything is typed: this computer's zone, then every zone west to east.
    #[test]
    fn the_empty_field_lists_the_computers_zone_then_by_offset() {
        let here = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let ids = found(&opened(&here, Some("Europe/Copenhagen"), Some("Asia/Tokyo")), "");
        assert_eq!(ids[0], "zone:Europe/Copenhagen");
        let at = |zone: &str| ids.iter().position(|id| id == &format!("zone:{zone}")).expect("listed");
        assert!(at("Pacific/Honolulu") < at("America/Los_Angeles"));
        assert!(at("America/Los_Angeles") < at("America/New_York"));
        assert!(at("America/New_York") < at("Europe/London"));
        assert!(at("Europe/London") < at("Europe/Berlin"));
        assert!(at("Europe/Berlin") < at("Asia/Tokyo"));
        assert!(at("Asia/Tokyo") < at("Pacific/Auckland"));
        assert_eq!(ids.iter().filter(|id| id.as_str() == "zone:Europe/Copenhagen").count(), 1, "once");
    }

    /// Each row says the time there, with the weekday where the date differs from here, its offset and its country.
    #[test]
    fn a_row_says_the_time_there_its_offset_and_its_country() {
        let here = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let rows = rows(&opened(&here, None, Some("Asia/Tokyo")), &clock);
        let detail = |zone: &str| rows.iter().find(|row| row.id == format!("zone:{zone}")).and_then(|row| row.detail.clone()).expect("a row");
        assert_eq!(detail("America/New_York"), "07:00 · UTC-05:00 · United States");
        assert_eq!(detail("Europe/Copenhagen"), "13:00 · UTC+01:00 · Denmark");
        assert_eq!(detail("Asia/Tokyo"), "21:00 · UTC+09:00 · Japan");
        assert_eq!(detail("Pacific/Auckland"), "Sat 01:00 · UTC+13:00 · New Zealand");
        assert_eq!(detail("UTC"), "12:00 · UTC+00:00 · Coordinated Universal Time");
        let tokyo = rows.iter().find(|row| row.id == "zone:Asia/Tokyo").expect("a row");
        assert_eq!(tokyo.note.as_ref().map(|note| note.words.as_str()), Some("Current"));
        assert!(rows.iter().all(|row| row.kind == RowKind::Zone && !row.opens && !row.is_held() && !row.verb && !row.destructive));
    }

    /// The same zone is never on the list twice, and no two rows read alike (a person could not tell them apart).
    #[test]
    fn every_zone_once_and_no_two_rows_alike() {
        let here = TimeZone::UTC;
        let rows = rows(&opened(&here, None, None), &clock);
        let mut ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before);
        assert!(rows.len() > 300, "{}", rows.len());
        let mut alike: Vec<String> = rows.iter().map(|row| format!("{}|{}", row.title, row.detail.as_deref().unwrap_or_default().split(" · ").nth(2).unwrap_or_default())).collect();
        alike.sort_unstable();
        let total = alike.len();
        alike.dedup();
        assert_eq!(alike.len(), total, "two rows with the same city and country");
    }

    /// A zone the system gives that Proton keeps under another name is the one the list shows; never a first row of
    /// someone else's.
    #[test]
    fn a_zone_proton_refuses_is_asked_for_by_the_name_it_keeps() {
        for (system, kept) in [("Etc/UTC", "UTC"), ("Etc/GMT-9", "Asia/Tokyo"), ("Europe/Kyiv", "Europe/Kiev")] {
            assert_eq!(cera_calendar::zones::proton_zone(system), kept);
        }
        assert!(cera_calendar::zones::offered().contains(&"UTC".to_owned()));
        assert!(!cera_calendar::zones::offered().iter().any(|zone| zone.starts_with("Etc/")));
    }
}

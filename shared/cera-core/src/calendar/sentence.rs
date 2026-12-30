//! What a new event's sentence makes (DESIGN.md, "The new event's card"): the reading of `cera_calendar::quick` turned
//! into the fields an event is made with, the same on every platform and in Go To's New Event row. The title, the
//! place and when as read; the repeat as the rule the web calendar writes; each reminder as Proton keeps one, a whole
//! number of days before an all-day event at 09:00 (Proton's own choices for one, `notificationOptions.ts`); the people
//! invited, required. A Proton Meet link is not in the fields: it is made as the event is (the window's `Meet::Add`),
//! one more step at Proton, the same the web calendar takes.

use cera_calendar::quick::Reading;
use cera_calendar::recurrence::When as Times;

use super::edit::{EventFields, Invitee, Reminder};

/// Minutes in a day.
const DAY: i64 = 1_440;
/// 09:00 the day before an all-day event: its start (midnight) less 15 hours.
const NINE_THE_DAY_BEFORE: i64 = DAY - 9 * 60;

/// A reminder `minutes` before an event over `when`: for an all-day event, a whole number of days before is that
/// many days before at 09:00.
pub fn reminder_of(minutes: i64, when: &Times) -> Reminder {
    let minutes_before = match when {
        Times::AllDay { .. } if minutes > 0 && minutes % DAY == 0 => minutes - DAY + NINE_THE_DAY_BEFORE,
        _ => minutes,
    };
    Reminder { minutes_before, by_email: false }
}

/// Adds to `fields` what `reading` says beyond a title, a place and a time: its repeat, its reminders (none read keeps
/// the calendar's own) and the people it invites.
pub fn add_reading(fields: &mut EventFields, reading: &Reading) {
    let when: Times = fields.when.clone().into();
    fields.repeat = reading.repeat.as_ref().map(|repeat| repeat.rule(&when));
    fields.reminders = (!reading.reminders.is_empty()).then(|| reading.reminders.iter().map(|minutes| reminder_of(*minutes, &when)).collect());
    fields.attendees = reading.invitees.iter().map(|person| Invitee::new(person.email.clone())).collect();
}

/// Gives `fields` the people the new event's card invites (`cera_calendar::new_card::Added::people`): the sentence's
/// and the card's, each optional or required as the card says.
pub fn set_people(fields: &mut EventFields, people: &[cera_calendar::new_card::Person]) {
    fields.attendees = people.iter().map(|person| Invitee { optional: person.optional, ..Invitee::new(person.email.clone()) }).collect();
}

/// The event `reading` makes: its title ("New Event" where none is left), place, time, repeat, reminders and people.
pub fn fields_of_reading(reading: &Reading) -> EventFields {
    let mut fields = EventFields {
        title: reading.event_title().to_owned(),
        location: reading.place.clone().unwrap_or_default(),
        description: String::new(),
        when: reading.when.clone().into(),
        repeat: None,
        reminders: None,
        attendees: Vec::new(),
        conference: None,
    };
    add_reading(&mut fields, reading);
    fields
}

#[cfg(test)]
mod tests {
    use cera_calendar::quick::{self, Directory, Settings};
    use jiff::civil::date;

    use super::*;

    fn read(text: &str) -> Reading {
        let zone = jiff::tz::TimeZone::get("Europe/Copenhagen").expect("a zone");
        let now = date(2026, 12, 30).at(10, 0, 0, 0).to_zoned(zone).expect("a time");
        let directory = Directory::new(vec![quick::Contact { name: "Jane Doe".into(), email: "jane@example.com".into() }]);
        quick::read(text, &Settings { now: &now, week_start: jiff::civil::Weekday::Monday, twelve_hour: false, day_first: true, chosen: None, directory: &directory, dismissed: &[] })
    }

    #[test]
    fn a_sentence_makes_the_event_it_says() {
        let fields = fields_of_reading(&read("Design review with Jane at Room 4 every Tuesday at 10 remind me 10 min before on Meet"));
        assert_eq!((fields.title.as_str(), fields.location.as_str()), ("Design review with Jane", "Room 4"));
        assert_eq!(fields.repeat.as_deref(), Some("FREQ=WEEKLY"));
        assert_eq!(fields.reminders, Some(vec![Reminder { minutes_before: 10, by_email: false }]));
        assert_eq!(fields.attendees, vec![Invitee::new("jane@example.com")]);
        assert!(fields.conference.is_none(), "the meeting is made as the event is");
        let Times::Timed { start, .. } = Times::from(fields.when) else { panic!("timed") };
        assert_eq!(start.datetime(), date(2027, 1, 5).at(10, 0, 0, 0), "the next Tuesday");
    }

    #[test]
    fn the_cards_people_are_invited_each_optional_or_required() {
        let reading = read("Sync with Jane tomorrow 10");
        let mut added = cera_calendar::new_card::Added::default();
        added.add(&reading, quick::Contact { name: "Ann".into(), email: "ann@example.org".into() });
        added.set_optional("ann@example.org", true);
        let mut fields = fields_of_reading(&reading);
        set_people(&mut fields, &added.people(&reading));
        assert_eq!(fields.attendees, vec![Invitee::new("jane@example.com"), Invitee { optional: true, ..Invitee::new("ann@example.org") }]);
    }

    #[test]
    fn nothing_read_keeps_the_calendars_reminders_and_a_day_before_an_all_day_event_is_at_nine() {
        let fields = fields_of_reading(&read("Lunch tomorrow"));
        assert!(fields.reminders.is_none() && fields.repeat.is_none() && fields.attendees.is_empty());
        let fields = fields_of_reading(&read("Birthday 3 March remind me 1 day before"));
        assert_eq!(fields.reminders, Some(vec![Reminder { minutes_before: 15 * 60, by_email: false }]), "09:00 the day before");
        let fields = fields_of_reading(&read("Birthday 3 March remind me 2 hours before"));
        assert_eq!(fields.reminders, Some(vec![Reminder { minutes_before: 120, by_email: false }]));
    }
}

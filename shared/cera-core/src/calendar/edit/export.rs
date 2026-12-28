//! An event as an iCalendar file, for dragging it out of the Calendar window (`docs/design/drag-and-drop.md`, 7:
//! "An event: its `.ics`"): what it says as Proton keeps it, decrypted, a repeating one with its rule and the dates it
//! leaves out. Read from the store where the event is kept, so a drag asks Proton nothing for an event on screen, and
//! never sends what waits: one made offline is read as the store shows it.

use mail_calendar_api_v1::CalendarEvent;

use super::{Keys, ics, is_pending, store};
use crate::calendar::changes::Target;
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

impl OpenAccount {
    /// The event `target` names as the text of an `.ics` file.
    pub async fn event_ics(&self, target: &Target) -> Result<String, MailError> {
        let mut event_id = target.event_id.clone();
        if is_pending(&event_id)
            && let Some(id) = store::pending(&mut self.context().user_stash().connection(), &event_id).await?
        {
            event_id = id;
        }
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let bootstrap = self.bootstrap(&target.calendar_id).await?;
        let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
        let raw = self.stored_event(&target.calendar_id, &event_id).await?;
        let event: CalendarEvent = serde_json::from_value(raw).map_err(sdk)?;
        let vevent = keys.decrypt(self, &pgp, &bootstrap, &event).await?;
        Ok(ics(vevent))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{EventFields, When, folded, ics, when, written};
    use cera_calendar::conference::Conference;
    use jiff::civil::date;
    use mail_ical as ical;
    use mail_ical::utils::{d, dt, email};

    fn event_fields(when: When) -> EventFields {
        EventFields {
            title: "Design review".to_owned(),
            location: "Room 4".to_owned(),
            description: String::new(),
            when,
            repeat: None,
            reminders: None,
            attendees: Vec::new(),
            conference: None,
        }
    }

    fn timed(start: jiff::Zoned, end: jiff::Zoned) -> When {
        When::Timed { start, end }
    }

    fn make(fields: &EventFields) -> ical::VEvent {
        let mut event = ical::VEvent::new("event@example.com", dt("20261228T120000Z"));
        written(&mut event, fields).expect("the event written");
        event
    }

    fn exported(fields: &EventFields) -> String {
        ics(make(fields))
    }

    fn read(text: &str) -> ical::VEvent {
        ical::VCalendar::from_bytes(text.as_bytes()).expect("a calendar").cal.events.remove(0)
    }

    fn unfold(text: &str) -> String {
        text.replace("\r\n ", "").replace("\r\n\t", "")
    }

    fn assert_lines_within_75_octets(text: &str) {
        for line in text.split("\r\n").filter(|line| !line.is_empty()) {
            assert!(line.len() <= 75, "a line longer than 75 octets: {line:?}");
            assert!(std::str::from_utf8(line.as_bytes()).is_ok(), "a split UTF-8 sequence");
        }
    }

    #[test]
    fn a_timed_event_is_exported_and_read_back() {
        let start = date(2027, 1, 2).at(14, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the start");
        let end = date(2027, 1, 2).at(15, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the end");
        let fields = event_fields(timed(start, end));
        let event = make(&fields);
        let text = ics(event.clone());
        let unfolded = unfold(&text);

        assert!(unfolded.contains("DTSTART;TZID=Europe/Copenhagen:20270102T140000\r\n"), "{unfolded}");
        assert!(unfolded.contains("DTEND;TZID=Europe/Copenhagen:20270102T150000\r\n"), "{unfolded}");
        assert_eq!(read(&text), event);
        assert_eq!(when(&read(&text)).expect("the time"), fields.when);

        let overnight_start = date(2027, 1, 2).at(23, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the overnight start");
        let overnight_end = date(2027, 1, 3).at(1, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the overnight end");
        let overnight = event_fields(timed(overnight_start, overnight_end));
        let text = exported(&overnight);
        assert!(text.contains("DTSTART;TZID=Europe/Copenhagen:20270102T230000\r\n"), "{text}");
        assert!(text.contains("DTEND;TZID=Europe/Copenhagen:20270103T010000\r\n"), "{text}");
        assert_eq!(when(&read(&text)).expect("the time"), overnight.when);
    }

    #[test]
    fn all_day_events_use_dates_and_spanning_days_keep_the_last_day() {
        let first = date(2027, 1, 2);
        let one_day = event_fields(When::AllDay { first, last: first });
        let text = exported(&one_day);
        assert!(text.contains("DTSTART;VALUE=DATE:20270102\r\n"), "{text}");
        assert!(!text.contains("DTEND"), "one day needs no end: {text}");
        assert_eq!(when(&read(&text)).expect("the time"), one_day.when);

        let spanning = event_fields(When::AllDay { first, last: date(2027, 1, 3) });
        let text = exported(&spanning);
        assert!(text.contains("DTSTART;VALUE=DATE:20270102\r\n"), "{text}");
        assert!(text.contains("DTEND;VALUE=DATE:20270104\r\n"), "DTEND is exclusive: {text}");
        assert_eq!(when(&read(&text)).expect("the time"), spanning.when);
    }

    #[test]
    fn each_end_keeps_its_zone_and_a_dst_zone_is_not_lost() {
        let start = date(2027, 3, 28).at(1, 30, 0, 0).in_tz("Europe/Copenhagen").expect("the start");
        let end = date(2027, 3, 28).at(3, 30, 0, 0).in_tz("America/New_York").expect("the end");
        let fields = event_fields(timed(start, end));
        let text = exported(&fields);
        let unfolded = unfold(&text);
        assert!(unfolded.contains("DTSTART;TZID=Europe/Copenhagen:20270328T013000\r\n"), "{unfolded}");
        assert!(unfolded.contains("DTEND;TZID=America/New_York:20270328T033000\r\n"), "{unfolded}");
        assert_eq!(when(&read(&text)).expect("the time"), fields.when);

        let dst_start = date(2027, 7, 1).at(10, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the summer start");
        let dst_end = date(2027, 7, 1).at(11, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the summer end");
        let dst = event_fields(timed(dst_start, dst_end));
        let text = exported(&dst);
        assert!(text.contains("DTSTART;TZID=Europe/Copenhagen:20270701T100000\r\n"), "{text}");
        assert_eq!(when(&read(&text)).expect("the time"), dst.when);
    }

    #[test]
    fn a_repeating_event_keeps_its_rule_and_exceptions() {
        let start = date(2027, 1, 4).at(10, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the start");
        let end = date(2027, 1, 4).at(11, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the end");
        let mut fields = event_fields(timed(start, end));
        fields.repeat = Some("FREQ=WEEKLY;BYDAY=MO".to_owned());
        let mut event = make(&fields);
        event.exdates.push(ical::ExDate::Dates(vec![d("20270111")]));
        let text = ics(event.clone());
        let unfolded = unfold(&text);

        assert!(unfolded.contains("RRULE:FREQ=WEEKLY;BYDAY=MO\r\n"), "{unfolded}");
        assert!(unfolded.contains("EXDATE;VALUE=DATE:20270111\r\n"), "{unfolded}");
        let read = read(&text);
        assert_eq!(read.rrule, event.rrule);
        assert_eq!(read.exdates, event.exdates);
    }

    #[test]
    fn a_proton_meet_link_is_kept_without_a_separate_password() {
        let start = date(2027, 1, 2).at(14, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the start");
        let end = date(2027, 1, 2).at(15, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the end");
        let mut fields = event_fields(timed(start, end));
        fields.description = "Agenda".to_owned();
        fields.conference = Some(Conference::proton_meet("ABCDEFGHIJ", "aB3dE5gH9jK1", "jane@example.com"));
        let conference = fields.conference.as_ref().expect("the conference");
        let text = exported(&fields);
        let unfolded = unfold(&text);
        let password = conference.meet_password().expect("the password in the link");

        assert!(unfolded.contains(&format!("Join Proton Meet: {}", conference.url)), "{unfolded}");
        assert_eq!(unfolded.matches(&conference.url).count(), 1, "the link occurs once");
        assert_eq!(unfolded.matches(password).count(), 1, "the password occurs only in the link");
        assert!(!unfolded.contains("X-PM-PASSWORD"), "Proton Meet has no separate password property");
    }

    #[test]
    fn attendees_and_the_organizer_are_written_and_read_back() {
        let start = date(2027, 1, 2).at(14, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the start");
        let end = date(2027, 1, 2).at(15, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the end");
        let mut event = make(&event_fields(timed(start, end)));
        event.organizer = Some(ical::Organizer::from(email("jane@example.com")).with_cn("Jane"));
        event.attendees = vec![
            ical::Attendee::from(email("anna@example.com"))
                .with_cn("Anna")
                .with_role(ical::Role::ReqParticipant)
                .with_partstat(ical::PartStat::NeedsAction)
                .with_rsvp(true),
            ical::Attendee::from(email("bo@example.com")).with_cn("Bo").with_role(ical::Role::OptParticipant),
        ];
        let text = ics(event.clone());
        let unfolded = unfold(&text);

        assert!(unfolded.contains("ORGANIZER;CN=Jane:mailto:jane@example.com\r\n"), "{unfolded}");
        assert!(unfolded.contains("ATTENDEE;CN=Anna;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:anna@example.com\r\n"), "{unfolded}");
        assert!(unfolded.contains("ATTENDEE;CN=Bo;ROLE=OPT-PARTICIPANT:mailto:bo@example.com\r\n"), "{unfolded}");
        let read = read(&text);
        assert_eq!(read.organizer, event.organizer);
        assert_eq!(read.attendees, event.attendees);
    }

    #[test]
    fn text_escaping_and_long_unicode_lines_survive_a_round_trip() {
        let start = date(2027, 1, 2).at(14, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the start");
        let end = date(2027, 1, 2).at(15, 0, 0, 0).in_tz("Europe/Copenhagen").expect("the end");
        let mut fields = event_fields(timed(start, end));
        fields.description = format!("Comma, semicolon; backslash \\ and first line\n{}", "æøå😀".repeat(40));
        let text = exported(&fields);
        let unfolded = unfold(&text);

        assert!(unfolded.contains("Comma\\, semicolon\\; backslash \\\\ and first line\\n"), "{unfolded}");
        assert!(text.contains("\r\n "), "the long description is folded");
        assert_lines_within_75_octets(&text);
        assert_eq!(read(&text).description.expect("the description").value.as_str(), fields.description);

        let prefix = "DESCRIPTION:";
        let line = format!("{prefix}{}😀", "x".repeat(75 - prefix.len()));
        let folded_emoji = folded(&line);
        assert!(folded_emoji.contains("\r\n 😀\r\n"), "the emoji starts the continuation: {folded_emoji:?}");
        assert_eq!(unfold(&folded_emoji), format!("{line}\r\n"));
        assert_lines_within_75_octets(&folded_emoji);

        let line = format!("{prefix}{}æ", "x".repeat(74 - prefix.len()));
        let folded_danish = folded(&line);
        assert!(folded_danish.contains("\r\n æ\r\n"), "the Danish letter starts the continuation: {folded_danish:?}");
        assert_eq!(unfold(&folded_danish), format!("{line}\r\n"));
        assert_lines_within_75_octets(&folded_danish);
    }
}

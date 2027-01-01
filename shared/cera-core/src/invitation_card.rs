//! The words of an invitation's calendar card above a message's body (DESIGN.md, "Moving between the windows", 2):
//! when, where, the organiser, the strip of the person's own day and what overlaps, the answers, why there are none,
//! Remove from Calendar for a cancelled copy and Show in Calendar. GNOME's card (`linux/cera/src/invitation_card.rs`)
//! and the Mac's (`remote::conversation`, over `cera_wire::invitation`) say the same, so the words live here once and
//! neither window words anything itself. Making a card asks nothing: the invitation as it was read through the SDK
//! (`OpenAccount::in_message`) and the store's own day.

use cera_calendar::recurrence::When as Times;
use cera_wire::calendar::{NoteField, PaneAct};
use cera_wire::invitation::{DayStrip, InvitationCard, MeetLine, StripBlock};
use cera_wire::messages::Route;
use jiff::civil::Time;
use jiff::tz::TimeZone;
use jiff::{Span, Zoned};

use crate::calendar::{EventOccurrence, ReplyState};
use crate::invitations::{Answer, Invitation, InvitationState, Person, Progress, Unanswerable, When};

/// What a card says of an event that has no title.
pub const NO_TITLE: &str = "(No Title)";
/// What a screen reader calls the three answers.
pub const YOUR_ANSWER: &str = "Your answer";
/// The button that opens the event in the Calendar window.
pub const SHOW_IN_CALENDAR: &str = "Show in Calendar";
/// The button that takes a cancelled copy out of the person's calendar.
pub const REMOVE_FROM_CALENDAR: &str = "Remove from Calendar";
/// What a screen reader is told Remove from Calendar does.
pub const REMOVE_TIP: &str = "Takes the cancelled event out of your calendar; no one is told";
/// Said in the place of Remove from Calendar once it is done.
pub const REMOVED_LINE: &str = "Removed from your calendar";
/// Under the strip where nothing overlaps.
pub const NOTHING_ELSE: &str = "Nothing else in your calendar then";
/// Undo beside an answer held, and Try Again beside one Proton refused.
pub const UNDO: &str = "Undo";
pub const TRY_AGAIN: &str = crate::calendar_edits::TRY_AGAIN;
/// Said where an answer is asked of a message that has nothing to answer.
pub const NOTHING_TO_ANSWER: &str = "There is nothing to answer";
/// Said where Remove from Calendar is asked of a card that has nothing to remove.
pub const NOTHING_TO_REMOVE: &str = "There is nothing to remove";
/// The card's acts (`cera_wire::calendar::PaneAct::act`).
pub const ACT_REMOVE: &str = "remove";
pub const ACT_SHOW: &str = "show-in-calendar";

/// How far either side of the event the day's strip reaches, in hours.
pub const STRIP_AROUND: i64 = 2;

/// The person's answer in a few words, as a card or a token says it.
pub fn answer_words(answer: Option<Answer>) -> &'static str {
    match answer {
        Some(Answer::Yes) => "Going",
        Some(Answer::Maybe) => "Maybe going",
        Some(Answer::No) => "Not going",
        None => "Not answered yet",
    }
}

/// The card's title: the event's own, or "(No Title)".
pub fn title_of(invitation: &Invitation) -> String {
    invitation.title.clone().filter(|title| !title.trim().is_empty()).unwrap_or_else(|| NO_TITLE.to_owned())
}

/// When, in the person's zone, as a card says it: "Thursday 7 January 2027, 14:00 to 15:00".
pub fn when_words(when: &When, zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> String {
    match when {
        When::Days { first, last } if first == last => format!("{}, all day", first.strftime("%A %-d %B %Y")),
        When::Days { first, last } => format!("{} to {}, all day", first.strftime("%A %-d %B"), last.strftime("%A %-d %B %Y")),
        When::Timed { start, end } => {
            let (start, end) = (start.with_time_zone(zone.clone()), end.with_time_zone(zone.clone()));
            if start.date() == end.date() {
                format!("{}, {} to {}", start.strftime("%A %-d %B %Y"), clock(start.time()), clock(end.time()))
            } else {
                format!("{} {} to {} {}", start.strftime("%A %-d %B"), clock(start.time()), end.strftime("%A %-d %B %Y"), clock(end.time()))
            }
        }
    }
}

/// When, with how it repeats on a line of its own.
pub fn when_with_repeats(invitation: &Invitation, zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> String {
    let when = when_words(&invitation.when, zone, clock);
    match &invitation.repeats {
        Some(repeats) => format!("{when}\n{repeats}"),
        None => when,
    }
}

/// "15:00 to 16:00 in New York" where the event's zone is not the person's (`here`); none where it is, or for all day.
pub fn organiser_time(when: &When, here: &TimeZone, clock: &dyn Fn(Time) -> String) -> Option<String> {
    let When::Timed { start, end } = when else { return None };
    let (zone, ours) = (start.time_zone().iana_name()?, here.iana_name());
    if ours == Some(zone) || start.with_time_zone(here.clone()).offset() == start.offset() && end.with_time_zone(here.clone()).offset() == end.offset() {
        return None;
    }
    let place = zone.rsplit('/').next().unwrap_or(zone).replace('_', " ");
    let end = end.with_time_zone(start.time_zone().clone());
    Some(if start.date() == end.date() {
        format!("{} to {} in {place}", clock(start.time()), clock(end.time()))
    } else {
        format!("{} {} to {} {} in {place}", start.strftime("%A"), clock(start.time()), end.strftime("%A"), clock(end.time()))
    })
}

/// Why the card offers no answers, in its words; none when it does.
pub fn state_words(state: InvitationState) -> Option<&'static str> {
    match state {
        InvitationState::Answerable { progress: Progress::Over } => Some("This event is over"),
        InvitationState::Answerable { .. } => None,
        InvitationState::Unanswerable(why) => Some(match why {
            Unanswerable::Organizer => "You organise this event",
            Unanswerable::NotInvited => "You were not among those invited: the invitation was passed on to you",
            Unanswerable::Outdated => "A later message changed this event",
            Unanswerable::NotInCalendar => "The event is not in your calendar: Proton adds an invitation by itself when your settings let it",
            Unanswerable::AddressCannotSend => "The address it came to cannot send the answer",
            Unanswerable::Offline => "Proton could not be reached: the answers come once it can",
        }),
        InvitationState::Cancelled { .. } => Some("The organiser cancelled this event"),
        InvitationState::Reminder { .. } => Some("A reminder of the event"),
        InvitationState::ReminderCancelled => Some("A reminder of an event that was cancelled"),
    }
}

/// Whether the card offers the answers: an invitation still to answer, not over.
pub fn answerable(invitation: &Invitation) -> bool {
    matches!(invitation.state, InvitationState::Answerable { progress } if progress != Progress::Over) && invitation.you.is_some()
}

/// "Organised by Jane Doe · 3 attendees".
pub fn organised_line(organiser: &str, attendees: usize) -> String {
    let invited = if attendees == 1 { "1 attendee".to_owned() } else { format!("{attendees} attendees") };
    format!("Organised by {organiser} · {invited}")
}

/// "In Work", the calendar the event is in.
pub fn in_calendar(name: &str) -> String {
    format!("In {name}")
}

/// What a screen reader says of the whole card.
pub fn card_spoken(title: &str, when: &str) -> String {
    format!("Invitation: {title}, {when}")
}

/// The organiser by their card's name where the address is on one, else the name the invitation gives, else the
/// address.
pub fn organiser_named(names: &crate::card_names::CardNames, user_id: &str, organiser: &Person) -> String {
    let named = names.name(Some(user_id), organiser.name.as_deref().unwrap_or_default(), &organiser.email);
    if named.is_empty() { organiser.email.clone() } else { named }
}

/// What an attendee's answer put into the person's event says, "Anna accepted “Lunch”"; none where the answer was not
/// put into the event and says nothing of it (a cancelled or unknown event, one the person does not organise).
pub fn reply_line(reply: &crate::calendar::Reply) -> Option<String> {
    let who = reply.from.name.clone().unwrap_or_else(|| reply.from.email.clone());
    let what = match reply.answer {
        Some(Answer::Yes) => "accepted",
        Some(Answer::Maybe) => "answered maybe to",
        Some(Answer::No) => "declined",
        None => "took back their answer to",
    };
    let state = match reply.state {
        ReplyState::Applied | ReplyState::Known | ReplyState::ByProton => String::new(),
        ReplyState::Outdated => " (to an earlier version of the event)".to_owned(),
        ReplyState::Ahead | ReplyState::ForOneOccurrence | ReplyState::NotInvited => " (not put in the event)".to_owned(),
        ReplyState::Cancelled | ReplyState::NotFound | ReplyState::NotOrganizer => return None,
    };
    let title = if reply.title.trim().is_empty() { "the event".to_owned() } else { format!("“{}”", reply.title.trim()) };
    Some(format!("{who} {what} {title}{state}"))
}

/// Said when Remove from Calendar was not done.
pub fn not_removed(problem: &dyn std::fmt::Display) -> String {
    format!("The event was not removed: {problem}")
}

// The strip of the person's own day -----------------------------------------------------------------------------------

/// The strip's time: whole hours from two before the start to two after the end, within the start's day.
pub fn strip_span(start: &Zoned, end: &Zoned) -> Option<(Zoned, Zoned)> {
    let day_start = start.start_of_day().ok()?;
    let day_end = day_start.tomorrow().ok()?.start_of_day().ok()?;
    let hour = |at: &Zoned| at.with().minute(0).second(0).subsec_nanosecond(0).build().ok();
    let from = hour(start)?.checked_sub(Span::new().hours(STRIP_AROUND)).ok()?;
    let to = hour(end)?.checked_add(Span::new().hours(STRIP_AROUND + i64::from(end.minute() > 0))).ok()?;
    let (from, to) = (from.max(day_start), to.min(day_end));
    (from < to).then_some((from, to))
}

/// An event of the person's on the day the strip shows: its calendar's colour (`#rrggbb`), its title and its seconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Other {
    pub colour: String,
    pub title: String,
    pub from: i64,
    pub to: i64,
}

impl Other {
    /// Whether it overlaps `span` (seconds): touching is no overlap.
    pub fn overlaps(&self, span: (i64, i64)) -> bool {
        self.from < span.1 && self.to > span.0
    }
}

/// The events of `day` (`OpenAccount::kept_day`) the strip draws: timed ones that are not `own` (the invitation's own
/// event), not cancelled and not declined.
pub fn others_of(day: Vec<(String, EventOccurrence)>, own: Option<&str>) -> Vec<Other> {
    day.into_iter().filter(|(_, occurrence)| own != Some(occurrence.event_id.as_str())).filter_map(|(colour, occurrence)| other_of(colour, &occurrence)).collect()
}

/// One event as the strip draws it: timed, not cancelled and not declined.
fn other_of(colour: String, occurrence: &EventOccurrence) -> Option<Other> {
    if occurrence.cancelled || occurrence.invited.as_ref().is_some_and(|invited| invited.answer == Some(Answer::No)) {
        return None;
    }
    match &occurrence.occurrence.when {
        Times::Timed { start, end } => Some(Other { colour, title: occurrence.summary.clone(), from: start.timestamp().as_second(), to: end.timestamp().as_second() }),
        Times::AllDay { .. } => None,
    }
}

/// The events of several accounts' days (`OpenAccount::kept_day`, one account after another) that an invitation
/// overlaps, each meeting once: as [`others_of`], but none that is the invitation's own meeting (its own event, or the
/// copy of the same UID another account keeps), and the same meeting kept in two accounts (one UID, the same time)
/// counted once, from the first account that has it (DESIGN.md, "Invitations", D-0063).
pub fn others_across(days: Vec<Vec<(String, EventOccurrence)>>, own: &EventOccurrence) -> Vec<Other> {
    let mut seen: std::collections::HashSet<(String, i64, i64)> = std::collections::HashSet::new();
    let mut others = Vec::new();
    for (colour, found) in days.into_iter().flatten() {
        let itself = found.calendar_id == own.calendar_id && found.event_id == own.event_id;
        if itself || (own.uid.is_some() && found.uid == own.uid) {
            continue;
        }
        let Some(other) = other_of(colour, &found) else { continue };
        if let Some(uid) = &found.uid
            && !seen.insert((uid.clone(), other.from, other.to))
        {
            continue;
        }
        others.push(other);
    }
    others
}

/// The titles of the events that overlap `span`.
pub fn overlapping(span: (i64, i64), others: &[Other]) -> Vec<String> {
    others.iter().filter(|other| other.overlaps(span)).map(|other| other.title.clone()).collect()
}

/// "Overlaps “Design review”", "Overlaps “A” and “B”", "Overlaps “A”, “B” and 2 more".
pub fn overlap_words(titles: &[String]) -> Option<String> {
    let named: Vec<String> = titles.iter().map(|title| if title.trim().is_empty() { "an event".to_owned() } else { format!("“{}”", title.trim()) }).collect();
    Some(match named.as_slice() {
        [] => return None,
        [one] => format!("Overlaps {one}"),
        [one, two] => format!("Overlaps {one} and {two}"),
        [one, two, rest @ ..] => format!("Overlaps {one}, {two} and {} more", rest.len()),
    })
}

/// What the strip says under it, and whether it warns.
pub fn strip_words(clashes: &[String]) -> (String, bool) {
    match overlap_words(clashes) {
        Some(words) => (words, true),
        None => (NOTHING_ELSE.to_owned(), false),
    }
}

/// What a screen reader says of the strip.
pub fn strip_spoken(from: &str, to: &str, words: &str) -> String {
    format!("Your day from {from} to {to}: {words}")
}

/// The strip as the apps draw it: `shown` its seconds, `span` the invitation's, `others` the person's other events
/// there, `ends` its two ends (the person's zone) said by `clock`. Places are thousandths of the strip.
pub fn strip(shown: (i64, i64), span: (i64, i64), others: &[Other], ends: (&Zoned, &Zoned), clock: &dyn Fn(Time) -> String) -> DayStrip {
    let length = (shown.1 - shown.0).max(1);
    let at = |second: i64| u32::try_from(((second - shown.0).clamp(0, length) * 1000) / length).unwrap_or(0);
    let mut hours = Vec::new();
    let mut hour = shown.0;
    while hour < shown.1 {
        hours.push(at(hour));
        hour += 3600;
    }
    let blocks = others.iter().map(|other| StripBlock { colour: other.colour.clone(), start: at(other.from), end: at(other.to), clash: other.overlaps(span) }).collect();
    let (words, clash) = strip_words(&overlapping(span, others));
    let (from, to) = (clock(ends.0.time()), clock(ends.1.time()));
    DayStrip { spoken: strip_spoken(&from, &to, &words), from, to, hours, blocks, own_start: at(span.0), own_end: at(span.1), words, clash }
}

// The card ----------------------------------------------------------------------------------------------------------

/// What a card is made in: the person's zone and clock, the names of the days and months as the platform writes them
/// (for what an update changed), and the time now (for the meeting's "starts in 5 min").
pub struct In<'a> {
    pub zone: &'a TimeZone,
    pub clock: &'a dyn Fn(Time) -> String,
    pub names: &'a cera_calendar::view::DateNames,
    pub now: &'a Zoned,
    /// The person's own copy of the event as the store holds it, where it has one (`OpenAccount::invitation_own_copy`).
    pub own: Option<&'a crate::calendar::OwnCopy>,
}

/// What an update changed, in the card's line ("Changed: Moved to 13:00 (was 10:00)"), from the person's own copy as the
/// store holds it (`OpenAccount::invitation_own_copy`); none where nothing they would see changed.
pub fn changed_line(own: &crate::calendar::OwnCopy, here: &In) -> Option<String> {
    let (was, now) = own.changed.as_ref()?;
    let today = here.now.with_time_zone(here.zone.clone()).date();
    let words = cera_calendar::invitee::changed_words(was, now, here.zone, today, here.clock, here.names)?;
    Some(crate::calendar_invitations::changed_line(&words))
}

/// Reply with a Note's field under the answers: its words, and the note Proton holds for the person (`own`'s, by their
/// address). None where the card offers no answers or the event is not in a calendar (the note goes with the answer
/// written into the event).
pub fn note_field(invitation: &Invitation, own: Option<&crate::calendar::OwnCopy>) -> Option<NoteField> {
    if !answerable(invitation) || invitation.calendar_event().is_none() {
        return None;
    }
    let you = invitation.you.and_then(|you| invitation.attendees.get(you))?;
    let given = own.and_then(|own| own.notes.get(&you.person.email.to_lowercase())).cloned().unwrap_or_default();
    Some(NoteField {
        title: cera_calendar::invitee::REPLY_WITH_NOTE.into(),
        placeholder: cera_calendar::invitee::NOTE_PLACEHOLDER.into(),
        limit: u32::try_from(cera_calendar::invitee::NOTE_LONGEST).unwrap_or(128),
        send: cera_calendar::invitee::SEND_NOTE.into(),
        given,
    })
}

/// The note's field as typed: its count ("12/128") and whether Send may go with the answer `chosen` (none yet), against
/// the answer and the note the person's copy holds, as the web calendar's Send is enabled.
pub fn note_state(invitation: &Invitation, own: Option<&crate::calendar::OwnCopy>, note: &str, chosen: Option<crate::invitations::Answer>) -> (String, bool) {
    use cera_calendar::pane::Answer as Said;
    let said = |answer: crate::invitations::Answer| match answer {
        crate::invitations::Answer::Yes => Said::Going,
        crate::invitations::Answer::Maybe => Said::Maybe,
        crate::invitations::Answer::No => Said::NotGoing,
    };
    let given_note = invitation
        .you
        .and_then(|you| invitation.attendees.get(you))
        .and_then(|you| own.and_then(|own| own.notes.get(&you.person.email.to_lowercase())))
        .map(String::as_str);
    let ready = cera_calendar::invitee::can_send_note(note, chosen.map(said), invitation.your_answer().map(said), given_note);
    (cera_calendar::invitee::note_count(note), ready)
}

/// What stands apart from the invitation on a card as it is drawn now.
#[derive(Clone, Copy, Debug, Default)]
pub struct Drawn {
    /// An answer is on its way: the card stays where it is while the reply joins the thread.
    pub answering: bool,
    /// Remove from Calendar was done.
    pub removed: bool,
}

/// The three answers as the card's toggle group offers them, `given` chosen.
pub fn answers(given: Option<Answer>) -> Vec<PaneAct> {
    crate::calendar_pane::ANSWERS
        .iter()
        .map(|(answer, act, words)| PaneAct { act: (*act).into(), title: (*words).into(), on: given == Some(*answer), served: true, ..PaneAct::default() })
        .collect()
}

/// The meeting's line (`cera_calendar::links::meeting_line`), none where the event has no meeting link.
pub fn meet_line(invitation: &Invitation, now: &Zoned) -> Option<MeetLine> {
    let link = cera_calendar::links::meeting_link(None, invitation.location.as_deref(), invitation.description.as_deref())?;
    let times = match &invitation.when {
        When::Timed { start, end } => Some((start, end)),
        When::Days { .. } => None,
    };
    let said = cera_calendar::links::meeting_line(&link, times, now);
    Some(MeetLine { service: said.service, join: said.join, mark: said.mark.to_owned(), prominent: said.prominent, soon: said.when, href: link })
}

/// Where Show in Calendar goes, for an event in the person's calendar.
fn show_route(user_id: &str, invitation: &Invitation, zone: &TimeZone) -> Option<Route> {
    let (calendar, event) = invitation.calendar_event()?;
    let (start, all_day) = match &invitation.when {
        When::Timed { start, .. } => (start.timestamp().as_second(), false),
        When::Days { first, .. } => (first.to_zoned(zone.clone()).ok()?.timestamp().as_second(), true),
    };
    Some(Route::Event { account: user_id.to_owned(), calendar, event, start, all_day })
}

/// The card for `invitation` of the account `user_id`, its organiser named `organiser` as the lines name them, `strip`
/// the person's day around it where the store has it.
pub fn card(message: u64, user_id: &str, invitation: &Invitation, organiser: &str, strip: Option<DayStrip>, here: &In, drawn: Drawn) -> InvitationCard {
    let title = title_of(invitation);
    let when = when_with_repeats(invitation, here.zone, here.clock);
    let answered = answerable(invitation);
    let given = invitation.your_answer();
    let route = show_route(user_id, invitation, here.zone);
    let cancelled_in_calendar = matches!(invitation.state, InvitationState::Cancelled { outdated: false }) && invitation.calendar_event().is_some();
    InvitationCard {
        message,
        spoken: card_spoken(&title, &when),
        title,
        when,
        there: organiser_time(&invitation.when, here.zone, here.clock),
        strip,
        meet: meet_line(invitation, here.now),
        place: invitation.location.as_deref().and_then(|place| {
            let link = cera_calendar::links::meeting_link(None, invitation.location.as_deref(), invitation.description.as_deref());
            cera_calendar::links::place_shown(place, link.as_deref()).map(str::to_owned)
        }),
        organiser: organised_line(organiser, invitation.attendees.len()),
        calendar: invitation.calendar.as_ref().map(|calendar| in_calendar(&calendar.name)),
        calendar_colour: invitation.calendar.as_ref().map(|calendar| calendar.colour.clone()),
        state: state_words(invitation.state).map(str::to_owned),
        changed: here.own.and_then(|own| changed_line(own, here)).filter(|_| answered || matches!(invitation.state, InvitationState::Unanswerable(_))),
        given: answered.then(|| answer_words(given).to_owned()),
        answers_label: if answered { YOUR_ANSWER.to_owned() } else { String::new() },
        answers: if answered { answers(given) } else { Vec::new() },
        note: note_field(invitation, here.own),
        remove: (cancelled_in_calendar && !drawn.removed).then(|| PaneAct { act: ACT_REMOVE.into(), title: REMOVE_FROM_CALENDAR.into(), served: true, ..PaneAct::default() }),
        remove_tip: (cancelled_in_calendar && !drawn.removed).then(|| REMOVE_TIP.to_owned()),
        removed: drawn.removed.then(|| REMOVED_LINE.to_owned()),
        show: (route.is_some() && !drawn.removed).then(|| PaneAct { act: ACT_SHOW.into(), title: SHOW_IN_CALENDAR.into(), served: true, ..PaneAct::default() }),
        show_route: route.filter(|_| !drawn.removed),
        undo: UNDO.to_owned(),
        try_again: TRY_AGAIN.to_owned(),
        answering: drawn.answering,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(zone: &TimeZone, hour: i8, minute: i8) -> Zoned {
        jiff::civil::date(2027, 2, 1).at(hour, minute, 0, 0).to_zoned(zone.clone()).expect("a time")
    }

    fn clock(time: Time) -> String {
        format!("{:02}:{:02}", time.hour(), time.minute())
    }

    #[test]
    fn the_strip_reaches_two_hours_either_side_within_the_day() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let (from, to) = strip_span(&at(&zone, 14, 30), &at(&zone, 15, 15)).expect("a span");
        assert_eq!((from.time(), to.time()), (jiff::civil::time(12, 0, 0, 0), jiff::civil::time(18, 0, 0, 0)));
        let (from, to) = strip_span(&at(&zone, 0, 30), &at(&zone, 23, 0)).expect("a span");
        assert_eq!((from, to.time()), (at(&zone, 0, 0), jiff::civil::time(0, 0, 0, 0)), "within the start's day");
    }

    fn other(colour: &str, title: &str, from: i64, to: i64) -> Other {
        Other { colour: colour.to_owned(), title: title.to_owned(), from, to }
    }

    fn event(calendar: &str, id: &str, uid: Option<&str>, title: &str, (from, to): (i64, i64)) -> (String, EventOccurrence) {
        use cera_calendar::recurrence::{Moment, Occurrence};
        let at = |seconds: i64| jiff::Timestamp::from_second(seconds).expect("a moment").to_zoned(TimeZone::UTC);
        let occurrence = EventOccurrence {
            calendar_id: calendar.into(),
            uid: uid.map(Into::into),
            event_id: id.into(),
            summary: title.into(),
            location: None,
            description: None,
            recurring: false,
            changed_occurrence: false,
            cancelled: false,
            occurrence: Occurrence { moment: Moment::At(at(from).timestamp()), when: Times::Timed { start: at(from), end: at(to) } },
            organizer: None,
            attendees: Vec::new(),
            invited: None,
            link: None,
            conference: false,
            waiting: false,
            sending: false,
            created: 0,
            refused: None,
            booked: None,
        };
        ("#000000".into(), occurrence)
    }

    #[test]
    fn an_invitations_overlaps_read_across_accounts_count_a_meeting_once() {
        let own = event("work", "inv", Some("uid-inv"), "Invitation", (100, 200)).1;
        // The work account holds the invitation and a standup; the personal account the same standup (one UID), a
        // dentist's visit of its own, and a copy of the invitation itself (the same UID).
        let work = vec![event("work", "inv", Some("uid-inv"), "Invitation", (100, 200)), event("work", "s1", Some("uid-standup"), "Standup", (150, 180))];
        let home = vec![
            event("home", "s2", Some("uid-standup"), "Standup", (150, 180)),
            event("home", "d1", Some("uid-dentist"), "Dentist", (120, 140)),
            event("home", "i2", Some("uid-inv"), "Invitation", (100, 200)),
        ];
        let others = others_across(vec![work, home], &own);
        let titles = overlapping((100, 200), &others);
        assert_eq!(titles, ["Standup", "Dentist"], "each meeting once, the invitation's own copies none");
        // A series' other moments are other meetings, each counted.
        let series = vec![event("home", "r1", Some("uid-series"), "Weekly", (110, 130)), event("home", "r1", Some("uid-series"), "Weekly", (150, 170))];
        assert_eq!(overlapping((100, 200), &others_across(vec![series], &own)), ["Weekly", "Weekly"]);
        // Two events with no UID are never taken for one meeting.
        let bare = vec![event("home", "a", None, "Lunch", (110, 130)), event("work", "b", None, "Lunch", (110, 130))];
        assert_eq!(overlapping((100, 200), &others_across(vec![bare], &own)).len(), 2);
    }

    #[test]
    fn what_overlaps_is_said() {
        let others = vec![other("#ff0000", "Standup", 0, 10), other("#00ff00", "Design review", 15, 30), other("#00ff00", "", 25, 26)];
        assert_eq!(overlapping((10, 20), &others), ["Design review"], "touching is no overlap");
        assert_eq!(overlap_words(&overlapping((10, 28), &others)).as_deref(), Some("Overlaps “Design review” and an event"));
        assert_eq!(overlap_words(&[]), None);
        let many: Vec<String> = ["A", "B", "C", "D"].iter().map(|title| (*title).to_owned()).collect();
        assert_eq!(overlap_words(&many).as_deref(), Some("Overlaps “A”, “B” and 2 more"));
        assert_eq!(strip_words(&[]), (NOTHING_ELSE.to_owned(), false));
        assert_eq!(strip_words(&["A".to_owned()]), ("Overlaps “A”".to_owned(), true));
    }

    #[test]
    fn the_strip_is_laid_out_in_thousandths_with_the_clashes_marked() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let (start, end) = (at(&zone, 14, 0), at(&zone, 15, 0));
        let (from, to) = strip_span(&start, &end).expect("a span");
        let shown = (from.timestamp().as_second(), to.timestamp().as_second());
        let span = (start.timestamp().as_second(), end.timestamp().as_second());
        let others = vec![
            other("#ff0000", "Standup", at(&zone, 12, 0).timestamp().as_second(), at(&zone, 13, 0).timestamp().as_second()),
            other("#00ff00", "Design review", at(&zone, 14, 30).timestamp().as_second(), at(&zone, 16, 0).timestamp().as_second()),
        ];
        let laid = strip(shown, span, &others, (&from, &to), &clock);
        assert_eq!((laid.from.as_str(), laid.to.as_str()), ("12:00", "17:00"));
        assert_eq!(laid.hours, [0, 200, 400, 600, 800]);
        assert_eq!((laid.own_start, laid.own_end), (400, 600));
        assert_eq!(laid.blocks.iter().map(|block| (block.start, block.end, block.clash)).collect::<Vec<_>>(), [(0, 200, false), (500, 800, true)]);
        assert_eq!((laid.words.as_str(), laid.clash), ("Overlaps “Design review”", true));
        assert_eq!(laid.spoken, "Your day from 12:00 to 17:00: Overlaps “Design review”");
    }

    #[test]
    fn the_organisers_time_shows_only_where_it_differs() {
        let here = TimeZone::system();
        let when = |zone: &TimeZone, hour: i8| When::Timed { start: at(zone, hour, 0), end: at(zone, hour + 1, 0) };
        assert_eq!(organiser_time(&when(&here, 10), &here, &clock), None);
        let far = if here.iana_name() == Some("Asia/Tokyo") { "America/New_York" } else { "Asia/Tokyo" };
        let far_zone = TimeZone::get(far).expect("a zone");
        let words = organiser_time(&when(&far_zone, 10), &here, &clock).expect("its time");
        assert!(words.starts_with("10:00 to 11:00 in "), "{words}");
        assert_eq!(organiser_time(&When::Days { first: jiff::civil::date(2027, 2, 1), last: jiff::civil::date(2027, 2, 1) }, &here, &clock), None);
    }

    #[test]
    fn when_is_said_in_the_persons_zone() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let day = jiff::civil::date(2027, 2, 1);
        assert_eq!(when_words(&When::Days { first: day, last: day }, &zone, &clock), "Monday 1 February 2027, all day");
        assert_eq!(
            when_words(&When::Days { first: day, last: jiff::civil::date(2027, 2, 3) }, &zone, &clock),
            "Monday 1 February to Wednesday 3 February 2027, all day"
        );
        let utc = TimeZone::UTC;
        let when = When::Timed { start: at(&utc, 13, 0), end: at(&utc, 14, 30) };
        assert_eq!(when_words(&when, &zone, &clock), "Monday 1 February 2027, 14:00 to 15:30");
        let overnight = When::Timed { start: at(&utc, 22, 30), end: at(&utc, 22, 30).checked_add(Span::new().hours(3)).expect("later") };
        assert_eq!(when_words(&overnight, &zone, &clock), "Monday 1 February 23:30 to Tuesday 2 February 2027 02:30");
    }

    #[test]
    fn a_card_says_why_it_has_no_answers() {
        assert_eq!(state_words(InvitationState::Answerable { progress: Progress::Coming }), None);
        assert_eq!(state_words(InvitationState::Answerable { progress: Progress::Over }), Some("This event is over"));
        assert_eq!(state_words(InvitationState::Cancelled { outdated: false }), Some("The organiser cancelled this event"));
        assert_eq!(state_words(InvitationState::Unanswerable(Unanswerable::Organizer)), Some("You organise this event"));
        assert_eq!(state_words(InvitationState::Reminder { progress: Progress::Coming }), Some("A reminder of the event"));
    }

    #[test]
    fn the_lines_name_the_organiser_and_the_calendar() {
        assert_eq!(organised_line("Jane Doe", 1), "Organised by Jane Doe · 1 attendee");
        assert_eq!(organised_line("Jane Doe", 3), "Organised by Jane Doe · 3 attendees");
        assert_eq!(in_calendar("Work"), "In Work");
        assert_eq!(answer_words(None), "Not answered yet");
        assert_eq!(answer_words(Some(Answer::Maybe)), "Maybe going");
        assert_eq!(card_spoken("Design sync", "Monday"), "Invitation: Design sync, Monday");
        let acts: Vec<(String, bool)> = answers(Some(Answer::Maybe)).into_iter().map(|act| (act.title, act.on)).collect();
        assert_eq!(acts, [("Accept".to_owned(), false), ("Maybe".to_owned(), true), ("Decline".to_owned(), false)]);
    }

    #[test]
    fn an_attendees_answer_is_said_as_the_card_says_it() {
        use crate::calendar::Reply;
        let reply = |answer, state| Reply {
            title: "Lunch".to_owned(),
            from: Person { name: Some("Anna".to_owned()), email: "anna@example.org".to_owned() },
            answer,
            state,
        };
        assert_eq!(reply_line(&reply(Some(Answer::Yes), ReplyState::Applied)).as_deref(), Some("Anna accepted “Lunch”"));
        assert_eq!(reply_line(&reply(None, ReplyState::Known)).as_deref(), Some("Anna took back their answer to “Lunch”"));
        assert_eq!(reply_line(&reply(Some(Answer::No), ReplyState::Outdated)).as_deref(), Some("Anna declined “Lunch” (to an earlier version of the event)"));
        assert_eq!(reply_line(&reply(Some(Answer::No), ReplyState::NotFound)), None);
    }
}

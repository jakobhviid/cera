//! A new event before anything is changed (DESIGN.md, "Making and changing events"): a drag across empty time, a double
//! click or Return on a chosen hour makes a [`Draft`], which lives only on this computer, shown in the grid as a
//! placeholder. **No change means no event** (maintainer, 2026-12-27): it becomes a real event at Proton
//! ([`OpenAccount::make_draft`], one request, with Undo as any event made) once the person changes anything about it,
//! a title, a note, a place, its calendar or its times after they were first chosen; one left as it was is dropped,
//! and Proton never hears of it. A Proton Meet link and invitees are added in the full form, which makes the event
//! itself when it is saved.

use super::changes::Done;
use super::edit::{EventFields, When};
use crate::core::OpenAccount;
use crate::mail::MailError;

/// What a placeholder says while it has no title.
pub const UNNAMED: &str = "New Event";

/// What a draft says: the parts the person can change, each as typed (trimmed, so spaces alone are no change).
#[derive(Clone, Debug, PartialEq)]
struct Says {
    calendar_id: String,
    when: When,
    title: String,
    location: String,
    description: String,
}

/// A new event on this computer only: what it said when it was made, and what it says now.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    first: Says,
    now: Says,
}

impl Draft {
    /// A draft over `when` in `calendar_id`, with nothing written.
    pub fn new(calendar_id: impl Into<String>, when: When) -> Self {
        let first = Says { calendar_id: calendar_id.into(), when, title: String::new(), location: String::new(), description: String::new() };
        Draft { now: first.clone(), first }
    }

    pub fn calendar_id(&self) -> &str {
        &self.now.calendar_id
    }

    pub fn when(&self) -> &When {
        &self.now.when
    }

    pub fn title(&self) -> &str {
        &self.now.title
    }

    pub fn location(&self) -> &str {
        &self.now.location
    }

    pub fn description(&self) -> &str {
        &self.now.description
    }

    /// Changes its calendar (of the same account); nothing is sent.
    pub fn set_calendar(&mut self, calendar_id: &str) {
        self.now.calendar_id = calendar_id.to_owned();
    }

    /// Changes its times (typed, or moved with the keys); nothing is sent.
    pub fn set_when(&mut self, when: When) {
        self.now.when = when;
    }

    /// The title as typed so far.
    pub fn set_title(&mut self, title: &str) {
        self.now.title = title.trim().to_owned();
    }

    pub fn set_location(&mut self, location: &str) {
        self.now.location = location.trim().to_owned();
    }

    pub fn set_description(&mut self, description: &str) {
        self.now.description = description.trim().to_owned();
    }

    /// Whether the person has changed anything: what it says now differs from what it said when it was made. A change
    /// put back (a title typed and deleted, a time moved and moved back) is no change.
    pub fn is_changed(&self) -> bool {
        self.now != self.first
    }

    /// The words the placeholder shows: the title typed, else "New Event".
    pub fn shown_title(&self) -> &str {
        if self.now.title.is_empty() { UNNAMED } else { &self.now.title }
    }

    /// What making it says, once something is changed; none before, so an event nobody changed cannot be made. One
    /// with no title is made as "New Event", as the placeholder showed it.
    pub fn fields(&self) -> Option<EventFields> {
        self.is_changed().then(|| EventFields {
            title: self.shown_title().to_owned(),
            location: self.now.location.clone(),
            description: self.now.description.clone(),
            when: self.now.when.clone(),
            repeat: None,
            reminders: None,
            attendees: Vec::new(),
            conference: None,
        })
    }

    /// What the full form starts from (Add Details…): everything it says now, changed or not, as the form makes the event
    /// itself when it is saved.
    pub fn form_fields(&self) -> EventFields {
        EventFields {
            title: self.now.title.clone(),
            location: self.now.location.clone(),
            description: self.now.description.clone(),
            when: self.now.when.clone(),
            repeat: None,
            reminders: None,
            attendees: Vec::new(),
            // A Proton Meet link is the form's to add: by hand, or as Proton's setting asks when it is saved with
            // invitees.
            conference: None,
        }
    }
}

impl OpenAccount {
    /// Makes the event `draft` says at Proton: one request, undone by deleting it. A draft nothing was changed in is
    /// not made: the answer is none and nothing is sent.
    pub async fn make_draft(&self, draft: &Draft) -> Result<Option<Done>, MailError> {
        match draft.fields() {
            Some(fields) => self.make(draft.calendar_id(), &fields).await.map(Some),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Change = (&'static str, fn(&mut Draft));

    fn day(n: i8) -> When {
        let day = jiff::civil::date(2027, 2, n);
        When::AllDay { first: day, last: day }
    }

    #[test]
    fn a_draft_nothing_was_changed_in_cannot_be_made() {
        let mut draft = Draft::new("cal", day(1));
        assert!(!draft.is_changed() && draft.fields().is_none(), "as it was made");
        assert_eq!(draft.shown_title(), UNNAMED);
        draft.set_title("   ");
        draft.set_location(" ");
        draft.set_description("\n");
        assert!(draft.fields().is_none(), "spaces are no change");
        draft.set_title("Lunch");
        assert!(draft.is_changed());
        draft.set_title("");
        assert!(draft.fields().is_none(), "a title typed and taken out again");
        draft.set_when(day(2));
        assert!(draft.fields().is_some(), "a time changed");
        draft.set_when(day(1));
        assert!(draft.fields().is_none(), "and moved back");
    }

    #[test]
    fn each_change_makes_it_and_a_title_is_trimmed_or_new_event() {
        let changes: [Change; 5] = [
            ("a title", |draft| draft.set_title("  Lunch ")),
            ("a note", |draft| draft.set_description("Bring the plans")),
            ("a place", |draft| draft.set_location("Café Noir")),
            ("a time", |draft| draft.set_when(When::AllDay { first: jiff::civil::date(2027, 2, 1), last: jiff::civil::date(2027, 2, 3) })),
            ("a calendar", |draft| draft.set_calendar("other")),
        ];
        for (what, change) in changes {
            let mut draft = Draft::new("cal", day(1));
            change(&mut draft);
            let fields = draft.fields().unwrap_or_else(|| panic!("{what} makes it"));
            let titled = what == "a title";
            assert_eq!(fields.title, if titled { "Lunch" } else { UNNAMED }, "{what}");
            assert!(fields.attendees.is_empty() && fields.repeat.is_none() && fields.reminders.is_none());
        }
        let mut draft = Draft::new("cal", day(1));
        draft.set_calendar("other");
        assert_eq!(draft.calendar_id(), "other");
    }
}

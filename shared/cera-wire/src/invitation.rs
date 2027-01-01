//! A message's calendar card over the wire (DESIGN.md, "Moving between the windows", 2; `cera_core::invitation_card`,
//! `cera_core::remote::conversation`, 10G3): an invitation, as GNOME's card above a message's body says it, every
//! word and mark the core's. The app draws what it is given, asks the core for each answer (the answer waits the
//! account's Undo Send delay, then goes through the core's own telling path) and puts the card the core gives back.

use serde::{Deserialize, Serialize};

use crate::calendar::PaneAct;

/// The card above an invitation's body.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvitationCard {
    /// The message it is in, by the store's ID.
    pub message: u64,
    pub title: String,
    /// What a screen reader says of the whole card: "Invitation: Design sync, Thursday 7 January 2027, 14:00 to 15:00".
    pub spoken: String,
    /// When, in the person's zone, with how it repeats on a line of its own.
    pub when: String,
    /// The same time in the organiser's zone, where that is not the person's ("15:00 to 16:00 in New York").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub there: Option<String>,
    /// The person's own day around a timed event, from the store: none where the store has not that day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strip: Option<DayStrip>,
    /// The meeting by its service, with Join; never its link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meet: Option<MeetLine>,
    /// Where it is, but for a place that is only the meeting's link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// "Organised by Jane Doe · 3 attendees".
    pub organiser: String,
    /// "In Work", the calendar it is in; with its colour as `#rrggbb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_colour: Option<String>,
    /// Why there are no answers ("The organiser cancelled this event"), or what the message is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// What an update from the organiser changed since the person last had the event, until they answer it
    /// ("Changed: Moved to 13:00 (was 10:00)"); read from the store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<String>,
    /// The person's answer in words, over the answers ("Not answered yet"); none where none is offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given: Option<String>,
    /// What a screen reader calls the three answers.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub answers_label: String,
    /// Accept, Maybe and Decline, the one given `on`; none where the card offers no answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<PaneAct>,
    /// Reply with a Note's field under the answers, where the card offers them and the event is in the calendar (the
    /// note goes with an answer, `ReadingRequest::InvitationAnswer`'s `note`); `given` the note Proton holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<crate::calendar::NoteField>,
    /// Remove from Calendar, for a cancellation still in the calendar, with what it says to a screen reader.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remove: Option<PaneAct>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remove_tip: Option<String>,
    /// Said in place of Remove once it is done ("Removed from your calendar").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<String>,
    /// Show in Calendar, for an event that is in the calendar; the key of its occurrence names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<PaneAct>,
    /// Where Show in Calendar goes: the Calendar window at the event, its card open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_route: Option<crate::messages::Route>,
    /// The words of Undo and Try Again beside an answer held and one refused.
    pub undo: String,
    pub try_again: String,
    /// An answer is on its way (waiting for Undo, or being sent), so the card stays where it is while the reply joins
    /// the thread.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub answering: bool,
}

/// The meeting's line: its service by name, Join, and when it starts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetLine {
    pub service: String,
    /// "Join Zoom Meeting".
    pub join: String,
    /// The service's small mark, as an icon name of the apps' own (`cera_calendar::links::MARKS`), drawn beside its
    /// name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mark: String,
    /// The one prominent button, from ten minutes before until the end.
    pub prominent: bool,
    /// "starts in 5 min".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soon: Option<String>,
    /// The link Join opens, by the core's one route (`ToCore::Link`).
    pub href: String,
}

/// The strip of the person's day around the event: whole hours, the events there in their calendars' colours, the
/// invitation outlined over them and those overlapping it outlined and named. Places are thousandths of the strip.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayStrip {
    /// The clock at each end ("12:00", "18:00").
    pub from: String,
    pub to: String,
    /// Where each whole hour's line falls.
    pub hours: Vec<u32>,
    pub blocks: Vec<StripBlock>,
    /// Where the invitation itself is.
    pub own_start: u32,
    pub own_end: u32,
    /// "Overlaps “Design review”", else "Nothing else in your calendar then".
    pub words: String,
    /// Some event overlaps it: the words are a warning.
    pub clash: bool,
    /// What a screen reader says of the strip.
    pub spoken: String,
}

/// An event of the person's on the strip.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StripBlock {
    /// Its calendar's colour as `#rrggbb`.
    pub colour: String,
    pub start: u32,
    pub end: u32,
    /// It overlaps the invitation.
    pub clash: bool,
}

/// How the answer given on a card ended, once its wait was over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Settled {
    /// Proton has it; the card is as it now stands.
    Sent,
    /// Taken back with Undo: nothing was sent.
    Undone,
    /// A later answer took its place.
    Replaced,
    /// Proton did not take it, or could not be reached; `said` says why.
    Refused,
}

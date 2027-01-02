//! A Proton Meet meeting over the wire (ARCHITECTURE.md, "Proton Meet natively"; `cera_core::meeting`): its rows, every
//! word the core's, and what an app asks of it. The app draws the rows and asks; the core joins, keeps the meeting's
//! state and drives the call. The call's media (the camera's and microphone's frames, the others' tiles) are not
//! here: they stay in the process that runs the call.

use serde::{Deserialize, Serialize};

use crate::views::Keyed;

/// What an app asks of a meeting: one [`MeetingAnswer`] answers each.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum MeetingRequest {
    /// Opens the meeting a Meet link names, for `account` (none: the first open account), at its lobby: the fork of
    /// the account's session, its link's password proved. Answered [`MeetingAnswer::Opened`] with the meeting's key,
    /// which [`crate::views::View::Meeting`] opens; the same link while its meeting is open gives the same key.
    Open { account: Option<String>, href: String },
    /// The lobby's Join: as `name`, the microphone and camera as chosen.
    Join { meeting: String, name: String, microphone: bool, camera: bool },
    /// Lets in, or turns away, someone asking in the waiting room (the host's), by the request's key.
    Admit { meeting: String, request: String },
    Deny { meeting: String, request: String },
    /// Sends a chat message.
    Say { meeting: String, text: String },
    /// Turns this person's microphone or camera off or on.
    Mute { meeting: String, device: Device, muted: bool },
    /// The app tells what the computer has of `kind` now (the microphones, cameras or speakers it found), each with the
    /// ID the app knows it by and its name; told again whenever one comes or goes. The core orders and words them.
    Devices { meeting: String, kind: DeviceKind, found: Vec<Found> },
    /// The person's pick of one device of `kind`, or the system's default (no ID); kept for them.
    Choose { meeting: String, kind: DeviceKind, id: Option<String> },
    /// What the app met using a device of `kind`: a trouble (it was refused, it is missing, it failed), or none once it
    /// works.
    Trouble { meeting: String, kind: DeviceKind, trouble: Option<Trouble> },
    /// The person starts sharing their screen, or stops.
    Share { meeting: String, sharing: bool },
    /// What came of the screen share the app was asked to make.
    Shared { meeting: String, report: ShareReport },
    /// Leaves the meeting (or the lobby, or the waiting room): its session ends.
    Leave { meeting: String },
}

/// A device of this person's in a meeting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Device {
    Microphone,
    Camera,
}

/// A kind of device a meeting uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeviceKind {
    Microphone,
    Camera,
    Speakers,
}

/// A device an app found: the ID it knows it by (opaque to the core) and the name the system gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    pub id: String,
    pub name: String,
}

/// Why a device or the screen could not be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Trouble {
    /// The system did not allow Cera to use it.
    Refused,
    /// There is none.
    Missing,
    /// It did not start, or stopped.
    Failed,
}

/// What came of a screen share the app was asked to make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShareReport {
    /// Frames of the screen are going out.
    Started,
    /// The share ended from outside (the system's own stop, the shared window closing).
    Ended,
    /// The person closed the system's picker without choosing.
    Cancelled,
    /// The system did not allow it.
    Refused,
    /// It could not be made.
    Failed,
}

/// The core's answer to a [`MeetingRequest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
pub enum MeetingAnswer {
    /// The meeting's key, for its view.
    Opened { meeting: String },
    /// Taken: what follows shows in the meeting's rows.
    Done,
    /// Not done, in words to show: no meeting by that key, Meet not in this build, a link that is not Meet's.
    Refused { words: String },
}

/// A row of a meeting's view, in order: the head, then the lobby, the waiting room or the note of its end, then the
/// people asking to come in, the people in it, and the chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "row", rename_all = "kebab-case")]
pub enum MeetingRow {
    Head(MeetingHead),
    Lobby(Lobby),
    Waiting(Waiting),
    Note(MeetingNote),
    /// A choice of microphone, camera or speakers, in the lobby and in the meeting.
    Device(DevicePicker),
    /// Something that keeps a device or the screen from working, in words.
    Problem(Problem),
    Asking(Asking),
    /// A screen being shared, the person's own or someone's.
    Screen(MeetingScreen),
    Person(MeetingPerson),
    Line(ChatLine),
}

impl Keyed for MeetingRow {
    fn key(&self) -> &str {
        match self {
            Self::Head(_) => "head",
            Self::Lobby(_) => "lobby",
            Self::Waiting(_) => "waiting",
            Self::Note(_) => "note",
            Self::Device(row) => &row.key,
            Self::Problem(row) => &row.key,
            Self::Screen(row) => &row.key,
            Self::Asking(row) => &row.key,
            Self::Person(row) => &row.key,
            Self::Line(row) => &row.key,
        }
    }
}

/// The window's head: its title, the Beta mark, and where the meeting stands.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingHead {
    /// The meeting's name, once its link's password opened it; "Proton Meet" before.
    pub title: String,
    /// "Beta", the mark Meet carries wherever it shows.
    pub beta: String,
    /// "Opening the meeting…", "Joining…", "3 people", "Meeting ended".
    pub status: String,
    /// In the meeting (the grid, chat and controls show).
    pub joined: bool,
    /// Leave, while there is something to leave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leave: Option<String>,
    /// The chat's title and its field's placeholder, while in the meeting.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub chat: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub chat_placeholder: String,
    /// The microphone's and camera's buttons as they stand ("Mute Microphone", "Turn Camera On").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub microphone: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub camera: String,
    pub microphone_on: bool,
    pub camera_on: bool,
    /// The screen share's button as it stands ("Share Screen", "Stop Sharing"), while in the meeting.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub share: String,
    /// The screen is being shared by this person.
    #[serde(default)]
    pub share_on: bool,
    /// The share's picker is open or its stream is starting: the button waits.
    #[serde(default)]
    pub share_busy: bool,
}

/// The lobby, before joining.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lobby {
    /// "3 people are in this meeting", "No one is in this meeting yet".
    pub who: String,
    /// "This meeting has a waiting room: the host lets you in", where it has one and this person does not hold it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting_room: Option<String>,
    /// "This meeting is locked", where it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<String>,
    /// The name field's label and the name it starts with (the account's).
    pub name_label: String,
    pub name: String,
    /// "Microphone", "Camera": the two switches.
    pub microphone: String,
    pub camera: String,
    /// "Join Meeting", or "Ask to Join" where a waiting room holds the person.
    pub join: String,
    /// "Your meeting is end-to-end encrypted."
    pub encrypted: String,
}

/// A choice of device: the label ("Microphone"), the one in use, and the choices in the order to show them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicePicker {
    /// `device/<kind>`.
    pub key: String,
    pub kind: DeviceKind,
    /// "Microphone", "Camera", "Speakers".
    pub label: String,
    /// The name of the device in use ("System Default", or its own).
    pub current: String,
    /// What a screen reader says of the picker: "Microphone, Built-in Audio".
    pub spoken: String,
    /// The system's default first, then the devices by name.
    pub choices: Vec<DeviceChoice>,
}

impl Default for DeviceKind {
    fn default() -> Self {
        Self::Microphone
    }
}

/// One choice in a [`DevicePicker`]: what it is called, and whether it is the one in use.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceChoice {
    /// The ID the app gave it; none for the system's default.
    pub id: Option<String>,
    pub name: String,
    pub current: bool,
    /// "Use Built-in Audio", or "Built-in Audio, in use" for the one in use.
    pub spoken: String,
}

/// Why a device or the screen cannot be used, in words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// `problem/<what>`.
    pub key: String,
    pub words: String,
}

/// A screen being shared, shown as a tile of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingScreen {
    /// `screen/<participant>`: also the key of the picture the call sends for it.
    pub key: String,
    /// The participant's ID.
    pub id: String,
    /// "Your Screen", "Anna Berg's Screen".
    pub name: String,
    pub me: bool,
    /// "Stop Sharing" on the person's own, none on another's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<String>,
    pub spoken: String,
}

/// Waiting for the host to let this person in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    /// "Waiting for the host to let you in…"
    pub words: String,
    /// "Cancel".
    pub cancel: String,
}

/// Why there is no meeting to show: it could not be joined, the host did not let the person in, it ended.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingNote {
    pub title: String,
    pub words: String,
    /// "Close".
    pub close: String,
}

/// Someone asking to come in from the waiting room (shown to the host).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asking {
    /// `asking/<request>`.
    pub key: String,
    /// The request, for [`MeetingRequest::Admit`] and [`MeetingRequest::Deny`].
    pub request: String,
    /// "Anna Berg wants to join", or "Someone wants to join" while the name is not known.
    pub words: String,
    /// "Admit", "Deny", and what each says to a screen reader ("Admit Anna Berg").
    pub admit: String,
    pub deny: String,
    pub admit_spoken: String,
    pub deny_spoken: String,
}

/// Someone in the meeting, this person first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingPerson {
    /// `person/<id>`, the participant's ID in the meeting.
    pub key: String,
    /// The participant's ID, as the call's tiles name it.
    pub id: String,
    /// The name, opened from the meeting's key; "Loading…" until it is.
    pub name: String,
    /// "You", "Host", or both ("You, Host").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tag: String,
    pub me: bool,
    pub microphone_on: bool,
    pub camera_on: bool,
    pub speaking: bool,
    /// What a screen reader says: "Anna Berg, Host, microphone off".
    pub spoken: String,
}

/// A chat message.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatLine {
    /// `line/<id>`.
    pub key: String,
    /// Who sent it ("You" for this person's own), and when ("14:05").
    pub from: String,
    pub time: String,
    pub text: String,
    pub mine: bool,
    /// This person's own, not yet taken by the call ("Sending…"), or refused ("Not sent").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_and_a_row_cross_as_json() {
        let request = MeetingRequest::Mute { meeting: "m1".to_owned(), device: Device::Camera, muted: true };
        let json = serde_json::to_string(&request).expect("json");
        assert_eq!(json, r#"{"do":"mute","meeting":"m1","device":"camera","muted":true}"#);
        assert_eq!(serde_json::from_str::<MeetingRequest>(&json).expect("back"), request);
        let row = MeetingRow::Line(ChatLine { key: "line/1".to_owned(), text: "Hi".to_owned(), ..ChatLine::default() });
        let json = serde_json::to_string(&row).expect("json");
        assert_eq!(serde_json::from_str::<MeetingRow>(&json).expect("back"), row);
        assert_eq!(row.key(), "line/1");
    }
}

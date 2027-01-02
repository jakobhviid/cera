//! A Proton Meet meeting in Cera (ROADMAP.md, "Proton Meet inside Cera", MN2; ARCHITECTURE.md, "Proton Meet
//! natively"): where it stands, who is in it and asking to come in, its chat, and every word a window shows of it, the
//! same on GNOME and the Mac. Nothing here asks Proton or links Proton's Meet core: `cera-meet` joins and drives the
//! meeting (behind its feature `meet`) and keeps a [`State`] here through its [`Publisher`]; the windows read it as
//! rows ([`rows`]), GNOME's in the process and the Mac's over the wire (`remote::meeting`, `View::Meeting`).
//!
//! **One meeting at a time** ([`Meetings`]): Meet's core holds one active meeting, and a person is in one call. The
//! same link opened again while its meeting is open is that meeting; another is refused until the first is left.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use cera_wire::meeting::{
    Asking as AskingRow, ChatLine, Device, DeviceChoice, DeviceKind, DevicePicker, Found, Lobby, MeetingHead, MeetingNote, MeetingPerson, MeetingRow, MeetingScreen,
    Problem, ShareReport, Trouble, Waiting,
};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::meet::Link;

/// The words of a meeting, the same on every platform.
pub mod words {
    pub const TITLE: &str = "Proton Meet";
    pub const OPENING: &str = "Opening the meeting…";
    pub const JOINING: &str = "Joining…";
    pub const WAITING: &str = "Waiting for the host to let you in…";
    pub const ENDED: &str = "Meeting ended";
    pub const LEAVE: &str = "Leave";
    pub const CANCEL: &str = "Cancel";
    pub const CLOSE: &str = "Close";
    pub const NAME: &str = "Your Name";
    pub const MICROPHONE: &str = "Microphone";
    pub const CAMERA: &str = "Camera";
    pub const JOIN: &str = "Join Meeting";
    pub const ASK_TO_JOIN: &str = "Ask to Join";
    pub const ENCRYPTED: &str = "Your meeting is end-to-end encrypted.";
    pub const WAITING_ROOM: &str = "This meeting has a waiting room: the host lets you in.";
    pub const LOCKED: &str = "This meeting is locked.";
    pub const NO_ONE: &str = "No one is in this meeting yet";
    pub const ADMIT: &str = "Admit";
    pub const DENY: &str = "Deny";
    pub const SOMEONE: &str = "Someone";
    pub const LOADING: &str = "Loading…";
    pub const YOU: &str = "You";
    pub const HOST: &str = "Host";
    pub const CHAT: &str = "Chat";
    pub const CHAT_PLACEHOLDER: &str = "Message everyone";
    pub const SENDING: &str = "Sending…";
    pub const NOT_SENT: &str = "Not sent";
    pub const MUTE: &str = "Mute Microphone";
    pub const UNMUTE: &str = "Unmute Microphone";
    pub const CAMERA_OFF: &str = "Turn Camera Off";
    pub const CAMERA_ON: &str = "Turn Camera On";
    /// The pickers' labels, told from the lobby's two switches of the same kinds.
    pub const MICROPHONE_DEVICE: &str = "Microphone Device";
    pub const CAMERA_DEVICE: &str = "Camera Device";
    pub const SPEAKERS: &str = "Speakers";
    /// The first choice of each device picker: whatever the system uses.
    pub const SYSTEM_DEFAULT: &str = "System Default";
    pub const SHARE: &str = "Share Screen";
    pub const STOP_SHARING: &str = "Stop Sharing";
    pub const YOUR_SCREEN: &str = "Your Screen";
    /// What a device that cannot be used says, by what is wrong.
    pub const MICROPHONE_REFUSED: &str = "Cera is not allowed to use the microphone. Allow it in the system's privacy settings.";
    pub const MICROPHONE_MISSING: &str = "No microphone was found.";
    pub const MICROPHONE_FAILED: &str = "The microphone did not start.";
    pub const CAMERA_REFUSED: &str = "Cera is not allowed to use the camera. Allow it in the system's privacy settings.";
    pub const CAMERA_MISSING: &str = "No camera was found.";
    pub const CAMERA_FAILED: &str = "The camera did not start.";
    pub const SPEAKERS_REFUSED: &str = "Cera is not allowed to play sound.";
    pub const SPEAKERS_MISSING: &str = "No speakers were found.";
    pub const SPEAKERS_FAILED: &str = "The speakers did not start.";
    pub const SHARE_REFUSED: &str = "Cera is not allowed to share the screen. Allow it in the system's privacy settings.";
    pub const SHARE_FAILED: &str = "Cera could not share the screen.";
    /// The note's titles and words, by how the meeting ended.
    pub const LEFT: &str = "You left the meeting";
    pub const NOT_JOINED: &str = "Cera could not join this meeting";
    pub const NOT_ADMITTED: &str = "The host did not let you in";
    pub const NOT_ADMITTED_WORDS: &str = "If you think this was a mistake, try joining again.";
    pub const REMOVED: &str = "You were removed from the meeting";
    pub const HOST_ENDED: &str = "The host ended the meeting";
    pub const LOST: &str = "The connection to the meeting was lost";
    pub const LOST_WORDS: &str = "Join again from the meeting's link.";
    pub const STOPPED: &str = "Cera stopped asking Proton";
    pub const STOPPED_WORDS: &str = "The meeting asked Proton more than a meeting should, so Cera left it.";
    pub const NOT_IN_BUILD: &str = "Proton Meet is not in this build of Cera";
    pub const NOT_A_MEETING: &str = "This is not a Proton Meet link";
    pub const ANOTHER: &str = "Leave the meeting you are in first";
    pub const GONE: &str = "This meeting is no longer open";
    pub const NO_ACCOUNT: &str = "Sign in to Proton to join meetings in Cera";
}

/// Where a meeting stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The session forked and the link's password proved: the lobby waits for its name.
    Opening,
    /// The lobby: the meeting's name and who is in it are known.
    Lobby,
    /// Joining the meeting's encryption group and its call.
    Joining,
    /// Asked to come in, waiting for the host (a waiting room).
    Waiting,
    /// In the meeting.
    In,
    /// Over, and why.
    Ended(Ending),
}

/// How a meeting ended for this person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    /// Left by the person.
    Left,
    /// It could not be opened or joined: why, in words.
    Failed(String),
    /// The host turned the request away, or it lapsed.
    NotAdmitted,
    /// The host removed this person.
    Removed,
    /// The host ended it for everyone.
    HostEnded,
    /// The call's connection was lost.
    Lost,
    /// Meet's requests passed their limits and Cera left (`cera_meet::Requests`).
    Stopped,
}

/// Someone in the meeting.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Person {
    /// The participant's ID in the meeting (LiveKit's identity, Meet's participant UUID).
    pub id: String,
    /// The name, once opened from the meeting's key.
    pub name: Option<String>,
    pub me: bool,
    pub host: bool,
    pub microphone: bool,
    pub camera: bool,
    pub speaking: bool,
    /// Sharing their screen.
    pub screen: bool,
}

/// Someone asking to come in from the waiting room.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asking {
    pub request: String,
    pub participant: String,
    pub name: Option<String>,
}

/// How a chat message of this person's stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    Sending,
    Sent,
    Failed,
}

/// A chat message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    /// The sender's participant ID.
    pub from: String,
    pub text: String,
    /// Milliseconds since the epoch.
    pub at_ms: u64,
    /// This person's own, and how it stands; none for another's.
    pub mine: Option<Sent>,
}

/// A meeting as the core keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    /// The account it is joined with (Proton's user ID).
    pub account: String,
    pub phase: Phase,
    /// The meeting's name, once its password opened it.
    pub title: Option<String>,
    /// How many were in it when the lobby was read.
    pub count: Option<u32>,
    pub locked: bool,
    pub waiting_room: bool,
    /// This person holds the meeting's waiting room (its host).
    pub host: bool,
    /// The name this person joins as.
    pub name: String,
    pub microphone: bool,
    pub camera: bool,
    pub people: Vec<Person>,
    pub asking: Vec<Asking>,
    pub chat: Vec<Line>,
    /// The microphones, cameras and speakers the computer has, and which this person uses.
    pub devices: Devices,
    /// This person's screen share.
    pub share: Share,
    /// Why the last screen share did not start or went, none once one starts again.
    pub share_trouble: Option<Trouble>,
}

/// One kind of device: what the app found, what the person chose, and what went wrong with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gear {
    /// What the app found; none until it has told, so a window that never tells shows no picker.
    pub found: Option<Vec<Found>>,
    /// The ID of the device the person chose; none is the system's default.
    pub chosen: Option<String>,
    /// What the app met using one.
    pub trouble: Option<Trouble>,
}

impl Gear {
    /// The device in use: the one chosen while it is still there, else none (the system's default).
    pub fn using(&self) -> Option<&Found> {
        let chosen = self.chosen.as_deref()?;
        self.found.as_ref()?.iter().find(|found| found.id == chosen)
    }
}

/// The three kinds of device a meeting uses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Devices {
    pub microphone: Gear,
    pub camera: Gear,
    pub speakers: Gear,
}

impl Devices {
    pub fn of(&self, kind: DeviceKind) -> &Gear {
        match kind {
            DeviceKind::Microphone => &self.microphone,
            DeviceKind::Camera => &self.camera,
            DeviceKind::Speakers => &self.speakers,
        }
    }

    pub fn of_mut(&mut self, kind: DeviceKind) -> &mut Gear {
        match kind {
            DeviceKind::Microphone => &mut self.microphone,
            DeviceKind::Camera => &mut self.camera,
            DeviceKind::Speakers => &mut self.speakers,
        }
    }

    /// What the person chose, for keeping.
    pub fn choices(&self) -> Choices {
        Choices { microphone: self.microphone.chosen.clone(), camera: self.camera.chosen.clone(), speakers: self.speakers.chosen.clone() }
    }
}

/// What a person chose of each kind of device, kept for them (`Remember`): the ID the app gave each.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choices {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub microphone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speakers: Option<String>,
}

/// Where the person's screen share stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Share {
    #[default]
    Off,
    /// Asked for: the system's picker is open, or the stream is starting.
    Choosing,
    /// Frames of the screen are going out.
    On,
}

impl State {
    /// A meeting being opened for `account`, to join as `name`.
    pub fn opening(account: &str, name: &str) -> Self {
        Self {
            account: account.to_owned(),
            phase: Phase::Opening,
            title: None,
            count: None,
            locked: false,
            waiting_room: false,
            host: false,
            name: name.to_owned(),
            microphone: true,
            camera: true,
            people: Vec::new(),
            asking: Vec::new(),
            chat: Vec::new(),
            devices: Devices::default(),
            share: Share::Off,
            share_trouble: None,
        }
    }

    /// The name of the participant `id`, as far as it is known.
    pub fn name_of(&self, id: &str) -> Option<&str> {
        self.people.iter().find(|person| person.id == id).and_then(|person| person.name.as_deref())
    }

    /// Whether it is over.
    pub fn ended(&self) -> bool {
        matches!(self.phase, Phase::Ended(_))
    }
}

/// "3 people are in this meeting", "1 person is in this meeting".
pub fn who(count: u32) -> String {
    match count {
        0 => words::NO_ONE.to_owned(),
        1 => "1 person is in this meeting".to_owned(),
        n => format!("{n} people are in this meeting"),
    }
}

/// "3 people", the head's count while in the meeting.
fn people(count: usize) -> String {
    if count == 1 { "1 person".to_owned() } else { format!("{count} people") }
}

/// The note's title and words for how a meeting ended.
fn note(ending: &Ending) -> (String, String) {
    match ending {
        Ending::Left => (words::LEFT.to_owned(), String::new()),
        Ending::Failed(why) => (words::NOT_JOINED.to_owned(), why.clone()),
        Ending::NotAdmitted => (words::NOT_ADMITTED.to_owned(), words::NOT_ADMITTED_WORDS.to_owned()),
        Ending::Removed => (words::REMOVED.to_owned(), String::new()),
        Ending::HostEnded => (words::HOST_ENDED.to_owned(), String::new()),
        Ending::Lost => (words::LOST.to_owned(), words::LOST_WORDS.to_owned()),
        Ending::Stopped => (words::STOPPED.to_owned(), words::STOPPED_WORDS.to_owned()),
    }
}

/// A meeting's rows, in the order a window draws them, every word the core's; `time` writes a chat message's time
/// (milliseconds since the epoch) as the platform's clock does.
pub fn rows(state: &State, time: &dyn Fn(u64) -> String) -> Vec<MeetingRow> {
    let joined = state.phase == Phase::In;
    let status = match &state.phase {
        Phase::Opening => words::OPENING.to_owned(),
        Phase::Lobby => state.count.map(who).unwrap_or_default(),
        Phase::Joining => words::JOINING.to_owned(),
        Phase::Waiting => words::WAITING.to_owned(),
        Phase::In => people(state.people.len().max(1)),
        Phase::Ended(_) => words::ENDED.to_owned(),
    };
    let mut rows = vec![MeetingRow::Head(MeetingHead {
        title: state.title.clone().unwrap_or_else(|| words::TITLE.to_owned()),
        beta: crate::meet::words::BETA.to_owned(),
        status,
        joined,
        leave: (!state.ended()).then(|| words::LEAVE.to_owned()),
        chat: if joined { words::CHAT.to_owned() } else { String::new() },
        chat_placeholder: if joined { words::CHAT_PLACEHOLDER.to_owned() } else { String::new() },
        microphone: if joined { (if state.microphone { words::MUTE } else { words::UNMUTE }).to_owned() } else { String::new() },
        camera: if joined { (if state.camera { words::CAMERA_OFF } else { words::CAMERA_ON }).to_owned() } else { String::new() },
        microphone_on: state.microphone,
        camera_on: state.camera,
        share: if joined { (if state.share == Share::On { words::STOP_SHARING } else { words::SHARE }).to_owned() } else { String::new() },
        share_on: state.share == Share::On,
        share_busy: state.share == Share::Choosing,
    })];
    match &state.phase {
        Phase::Lobby => rows.push(MeetingRow::Lobby(Lobby {
            who: state.count.map(who).unwrap_or_default(),
            waiting_room: (state.waiting_room && !state.host).then(|| words::WAITING_ROOM.to_owned()),
            locked: state.locked.then(|| words::LOCKED.to_owned()),
            name_label: words::NAME.to_owned(),
            name: state.name.clone(),
            microphone: words::MICROPHONE.to_owned(),
            camera: words::CAMERA.to_owned(),
            join: (if state.waiting_room && !state.host { words::ASK_TO_JOIN } else { words::JOIN }).to_owned(),
            encrypted: words::ENCRYPTED.to_owned(),
        })),
        Phase::Waiting => rows.push(MeetingRow::Waiting(Waiting { words: words::WAITING.to_owned(), cancel: words::CANCEL.to_owned() })),
        Phase::Ended(ending) => {
            let (title, words) = note(ending);
            rows.push(MeetingRow::Note(MeetingNote { title, words, close: words::CLOSE.to_owned() }));
        }
        Phase::Opening | Phase::Joining | Phase::In => {}
    }
    if matches!(state.phase, Phase::Lobby | Phase::In) {
        device_rows(state, &mut rows);
    }
    if !joined {
        return rows;
    }
    for asking in &state.asking {
        let name = asking.name.clone().unwrap_or_else(|| words::SOMEONE.to_owned());
        rows.push(MeetingRow::Asking(AskingRow {
            key: format!("asking/{}", asking.request),
            request: asking.request.clone(),
            words: format!("{name} wants to join"),
            admit: words::ADMIT.to_owned(),
            deny: words::DENY.to_owned(),
            admit_spoken: format!("{} {name}", words::ADMIT),
            deny_spoken: format!("{} {name}", words::DENY),
        }));
    }
    if state.share == Share::On {
        let me = state.people.iter().find(|person| person.me).map_or("me", |person| person.id.as_str());
        rows.push(screen_row(&state.name, me, true));
    }
    for person in state.people.iter().filter(|person| person.screen && !person.me) {
        rows.push(screen_row(&person.name.clone().unwrap_or_else(|| words::LOADING.to_owned()), &person.id, false));
    }
    let mut people: Vec<&Person> = state.people.iter().collect();
    people.sort_by_key(|person| !person.me);
    for person in people {
        // The person's own devices are what they chose and switched here: LiveKit tells of their tracks only as they
        // join, before Cera has published any, and never again.
        let (microphone, camera) = if person.me { (state.microphone, state.camera) } else { (person.microphone, person.camera) };
        let name = person.name.clone().unwrap_or_else(|| if person.me { state.name.clone() } else { words::LOADING.to_owned() });
        let tag = [person.me.then_some(words::YOU), person.host.then_some(words::HOST)].into_iter().flatten().collect::<Vec<_>>().join(", ");
        let mut spoken = vec![name.clone()];
        if !tag.is_empty() {
            spoken.push(tag.clone());
        }
        if !microphone {
            spoken.push("microphone off".to_owned());
        }
        if !camera {
            spoken.push("camera off".to_owned());
        }
        if person.speaking {
            spoken.push("speaking".to_owned());
        }
        rows.push(MeetingRow::Person(MeetingPerson {
            key: format!("person/{}", person.id),
            id: person.id.clone(),
            name,
            tag,
            me: person.me,
            microphone_on: microphone,
            camera_on: camera,
            speaking: person.speaking,
            spoken: spoken.join(", "),
        }));
    }
    for line in &state.chat {
        let from = match line.mine {
            Some(_) => words::YOU.to_owned(),
            None => state.name_of(&line.from).map_or_else(|| words::SOMEONE.to_owned(), str::to_owned),
        };
        rows.push(MeetingRow::Line(ChatLine {
            key: format!("line/{}", line.id),
            from,
            time: time(line.at_ms),
            text: line.text.clone(),
            mine: line.mine.is_some(),
            state: match line.mine {
                Some(Sent::Sending) => Some(words::SENDING.to_owned()),
                Some(Sent::Failed) => Some(words::NOT_SENT.to_owned()),
                Some(Sent::Sent) | None => None,
            },
        }));
    }
    rows
}

/// The tile of a screen being shared: the person's own ("Your Screen", with its stop) or another's ("Anna Berg's
/// Screen").
fn screen_row(name: &str, id: &str, me: bool) -> MeetingRow {
    let title = if me { words::YOUR_SCREEN.to_owned() } else { format!("{name}\u{2019}s Screen") };
    MeetingRow::Screen(MeetingScreen {
        key: format!("screen/{id}"),
        id: id.to_owned(),
        name: title.clone(),
        me,
        stop: me.then(|| words::STOP_SHARING.to_owned()),
        spoken: title,
    })
}

/// The name a kind of device goes by in a picker's label.
fn label(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Microphone => words::MICROPHONE_DEVICE,
        DeviceKind::Camera => words::CAMERA_DEVICE,
        DeviceKind::Speakers => words::SPEAKERS,
    }
}

fn kind_key(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Microphone => "microphone",
        DeviceKind::Camera => "camera",
        DeviceKind::Speakers => "speakers",
    }
}

/// What is wrong with a kind of device, in words.
fn trouble_words(kind: DeviceKind, trouble: Trouble) -> &'static str {
    match (kind, trouble) {
        (DeviceKind::Microphone, Trouble::Refused) => words::MICROPHONE_REFUSED,
        (DeviceKind::Microphone, Trouble::Missing) => words::MICROPHONE_MISSING,
        (DeviceKind::Microphone, Trouble::Failed) => words::MICROPHONE_FAILED,
        (DeviceKind::Camera, Trouble::Refused) => words::CAMERA_REFUSED,
        (DeviceKind::Camera, Trouble::Missing) => words::CAMERA_MISSING,
        (DeviceKind::Camera, Trouble::Failed) => words::CAMERA_FAILED,
        (DeviceKind::Speakers, Trouble::Refused) => words::SPEAKERS_REFUSED,
        (DeviceKind::Speakers, Trouble::Missing) => words::SPEAKERS_MISSING,
        (DeviceKind::Speakers, Trouble::Failed) => words::SPEAKERS_FAILED,
    }
}

/// A picker for each kind of device the app has told of (the system's default first, then the devices by name, two of
/// one name told apart by a number), then what is wrong with any, and with the screen share. A kind the app never told
/// of has no picker, and none of the problems it did not report.
fn device_rows(state: &State, rows: &mut Vec<MeetingRow>) {
    let kinds = [DeviceKind::Microphone, DeviceKind::Camera, DeviceKind::Speakers];
    for kind in kinds {
        let gear = state.devices.of(kind);
        let Some(found) = &gear.found else { continue };
        let using = gear.using();
        let mut named: Vec<(String, &Found)> = Vec::new();
        let mut sorted: Vec<&Found> = found.iter().collect();
        sorted.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for device in sorted {
            let count = seen.entry(device.name.as_str()).or_insert(0);
            *count += 1;
            let shown = if *count == 1 { device.name.clone() } else { format!("{} ({})", device.name, count) };
            named.push((shown, device));
        }
        let choice = |id: Option<&str>, name: &str| {
            let current = id == using.map(|found| found.id.as_str());
            DeviceChoice {
                id: id.map(str::to_owned),
                name: name.to_owned(),
                current,
                spoken: if current { format!("{name}, in use") } else { format!("Use {name}") },
            }
        };
        let mut choices = vec![choice(None, words::SYSTEM_DEFAULT)];
        choices.extend(named.iter().map(|(shown, device)| choice(Some(&device.id), shown)));
        let current = choices.iter().find(|choice| choice.current).map_or_else(|| words::SYSTEM_DEFAULT.to_owned(), |choice| choice.name.clone());
        rows.push(MeetingRow::Device(DevicePicker {
            key: format!("device/{}", kind_key(kind)),
            kind,
            label: label(kind).to_owned(),
            spoken: format!("{}, {current}", label(kind)),
            current,
            choices,
        }));
    }
    for kind in kinds {
        let gear = state.devices.of(kind);
        let trouble = gear.trouble.or_else(|| gear.found.as_ref().filter(|found| found.is_empty()).map(|_| Trouble::Missing));
        if let Some(trouble) = trouble {
            rows.push(MeetingRow::Problem(Problem { key: format!("problem/{}", kind_key(kind)), words: trouble_words(kind, trouble).to_owned() }));
        }
    }
    if let Some(trouble) = state.share_trouble {
        let words = if trouble == Trouble::Refused { words::SHARE_REFUSED } else { words::SHARE_FAILED };
        rows.push(MeetingRow::Problem(Problem { key: "problem/screen".to_owned(), words: words.to_owned() }));
    }
}

/// What a window asks of a meeting (the wire's `MeetingRequest` but `Open`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Join { name: String, microphone: bool, camera: bool },
    Admit(String),
    Deny(String),
    Say(String),
    Mute { device: Device, muted: bool },
    Leave,
    /// What the app found of `kind` now. Taken by the core alone: it is never handed to the meeting's runner.
    Devices { kind: DeviceKind, found: Vec<Found> },
    /// The person's pick of a device of `kind` (none: the system's default); kept for them.
    Choose { kind: DeviceKind, id: Option<String> },
    /// What the app met using a device of `kind`, or none once it works.
    Trouble { kind: DeviceKind, trouble: Option<Trouble> },
    /// The person starts or stops sharing their screen.
    Share(bool),
    /// What came of the share the app was asked for.
    Shared(ShareReport),
}

impl Act {
    /// Whether the core takes this act itself, by changing the meeting's state ([`State::apply`]), which the windows
    /// follow; the rest go to what runs the meeting.
    fn of_state(&self) -> bool {
        matches!(self, Self::Devices { .. } | Self::Choose { .. } | Self::Trouble { .. } | Self::Share(_) | Self::Shared(_))
    }
}

impl State {
    /// Takes an act that changes this state alone (devices found, chosen, in trouble; the screen share's start, stop and
    /// outcome): whether the state changed. An act that is the runner's changes nothing here.
    pub fn apply(&mut self, act: &Act) -> bool {
        let before = self.clone();
        match act {
            Act::Devices { kind, found } => self.devices.of_mut(*kind).found = Some(found.clone()),
            Act::Choose { kind, id } => self.devices.of_mut(*kind).chosen = id.clone().filter(|id| !id.is_empty()),
            Act::Trouble { kind, trouble } => self.devices.of_mut(*kind).trouble = *trouble,
            Act::Share(true) => {
                if self.phase == Phase::In && self.share == Share::Off {
                    self.share = Share::Choosing;
                    self.share_trouble = None;
                }
            }
            Act::Share(false) => self.share = Share::Off,
            Act::Shared(report) => {
                if self.share == Share::Off && !matches!(report, ShareReport::Started) {
                    return false;
                }
                match report {
                    ShareReport::Started => {
                        if self.share == Share::Choosing {
                            self.share = Share::On;
                        }
                    }
                    ShareReport::Ended | ShareReport::Cancelled => self.share = Share::Off,
                    ShareReport::Refused => {
                        self.share = Share::Off;
                        self.share_trouble = Some(Trouble::Refused);
                    }
                    ShareReport::Failed => {
                        self.share = Share::Off;
                        self.share_trouble = Some(Trouble::Failed);
                    }
                }
            }
            _ => {}
        }
        *self != before
    }
}

/// Where a person's choices of devices are kept: by the platform, for each account (the settings file on GNOME). Read
/// as a meeting opens, written as the person chooses.
pub trait Remember: Send + Sync {
    /// What `account` chose last.
    fn chosen(&self, account: &str) -> Choices;
    /// Keeps what `account` chose.
    fn keep(&self, account: &str, choices: &Choices);
}

/// What runs a meeting (`cera_meet`'s): it takes the person's acts.
pub trait Control: Send + Sync {
    /// Takes `act`; what comes of it shows in the meeting's state. Never blocks.
    fn act(&self, act: Act);
}

/// What opens meetings (`cera_meet`'s, once a build links Meet's core): the fork of `account`'s session, its link's
/// password proved, a meeting at its lobby, registered in `meetings`.
pub trait Host: Send + Sync {
    /// Opens the meeting `link` names for `account`, registering it with `meetings` ([`Meetings::add`]), and gives
    /// its key at once: what follows (the lobby, or why it failed) shows in its state.
    fn open(&self, meetings: &Meetings, account: &str, link: Link) -> String;
}

struct Entry {
    link: Link,
    state: watch::Sender<Arc<State>>,
    control: Arc<dyn Control>,
}

/// Follows a state, for a change made to it from outside its publisher.
fn change(sender: &watch::Sender<Arc<State>>, change: impl FnOnce(&mut State) -> bool) -> bool {
    let mut changed = false;
    sender.send_if_modified(|state| {
        let mut next = State::clone(state);
        if change(&mut next) {
            *state = Arc::new(next);
            changed = true;
        }
        changed
    });
    changed
}

#[derive(Default)]
struct Inner {
    next: u64,
    entries: HashMap<String, Entry>,
}

/// The meetings open in this process, each by its key: the one place the windows and the wire find them.
#[derive(Clone, Default)]
pub struct Meetings {
    inner: Arc<Mutex<Inner>>,
    host: Option<Arc<dyn Host>>,
    pictures: Pictures,
    /// Where the person's device choices are kept, if anywhere.
    remember: Option<Arc<dyn Remember>>,
}

/// Why a meeting was not opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// No build of Meet's core here.
    NotInBuild,
    /// Another meeting is open.
    Another,
}

impl Refused {
    pub fn words(&self) -> &'static str {
        match self {
            Self::NotInBuild => words::NOT_IN_BUILD,
            Self::Another => words::ANOTHER,
        }
    }
}

impl Meetings {
    /// Meetings opened by `host`; none where this build has no Meet core (every open is refused).
    pub fn new(host: Option<Arc<dyn Host>>) -> Self {
        Self { inner: Arc::default(), host, pictures: Pictures::default(), remember: None }
    }

    /// Whether this build opens meetings (a host is given): where Cera's Meet window may be offered.
    pub fn built(&self) -> bool {
        self.host.is_some()
    }

    /// The call's pictures, for a window in another process (the Mac's, over the wire): the media put each tile's
    /// latest here, and [`Pictures::follow`] hands them on.
    pub fn pictures(&self) -> &Pictures {
        &self.pictures
    }

    /// The same, keeping each person's choices of devices with `remember`: a meeting starts with what its account chose
    /// last, and a choice made in it is kept.
    #[must_use]
    pub fn remembering(mut self, remember: Arc<dyn Remember>) -> Self {
        self.remember = Some(remember);
        self
    }

    fn inner(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens the meeting `link` names for `account`: the same link's meeting while it is open, else a new one, unless
    /// another is open (one at a time). Asks Proton nothing itself; the host's opening is the person's act.
    pub fn open(&self, account: &str, link: Link) -> Result<String, Refused> {
        let host = self.host.clone().ok_or(Refused::NotInBuild)?;
        {
            let mut inner = self.inner();
            inner.entries.retain(|_, entry| !entry.state.borrow().ended());
            if let Some((key, _)) = inner.entries.iter().find(|(_, entry)| entry.link == link && entry.state.borrow().account == account) {
                return Ok(key.clone());
            }
            if !inner.entries.is_empty() {
                return Err(Refused::Another);
            }
        }
        Ok(host.open(self, account, link))
    }

    /// Registers a meeting `control` runs for `link`, as `state` stands: its key, and the publisher its state is kept
    /// through.
    pub fn add(&self, link: Link, mut state: State, control: Arc<dyn Control>) -> (String, Publisher) {
        if let Some(remember) = &self.remember {
            let kept = remember.chosen(&state.account);
            state.devices.microphone.chosen = kept.microphone;
            state.devices.camera.chosen = kept.camera;
            state.devices.speakers.chosen = kept.speakers;
        }
        let (sender, _) = watch::channel(Arc::new(state));
        let mut inner = self.inner();
        inner.next += 1;
        let key = format!("meeting-{}", inner.next);
        inner.entries.insert(key.clone(), Entry { link, state: sender.clone(), control });
        (key, Publisher { state: sender })
    }

    /// The meeting `key`'s state, followed; none for no such meeting.
    pub fn watch(&self, key: &str) -> Option<watch::Receiver<Arc<State>>> {
        self.inner().entries.get(key).map(|entry| entry.state.subscribe())
    }

    /// Hands `act` to the meeting `key`; false where there is no such meeting.
    pub fn act(&self, key: &str, act: Act) -> bool {
        let (control, state) = match self.inner().entries.get(key) {
            Some(entry) => (entry.control.clone(), entry.state.clone()),
            None => return false,
        };
        if act.of_state() {
            let choosing = matches!(act, Act::Choose { .. });
            change(&state, |state| state.apply(&act));
            // A choice is kept for the person, as it stands after it is taken.
            if choosing && let Some(remember) = &self.remember {
                let now = state.borrow().clone();
                remember.keep(&now.account, &now.devices.choices());
            }
        } else {
            control.act(act);
        }
        true
    }

    /// The keys of the meetings open (not ended).
    pub fn open_keys(&self) -> Vec<String> {
        self.inner().entries.iter().filter(|(_, entry)| !entry.state.borrow().ended()).map(|(key, _)| key.clone()).collect()
    }
}

/// One picture of a tile: NV12 (the luma plane, then the chroma's two bytes to each two by two pixels), `width` by
/// `height`, both even.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub nv12: Arc<Vec<u8>>,
}

/// The tile of this person's own camera in [`Pictures`]; the others' are their IDs in the meeting ([`Person::id`]).
pub const OWN_TILE: &str = "me";

#[derive(Default)]
struct Kept {
    /// Each tile's latest picture (none: it has none now), and the count it was put at.
    tiles: HashMap<String, (u64, Option<Picture>)>,
    count: u64,
}

/// The call's pictures as the media put them, each tile's latest only, for windows that draw them in another process.
/// A follower is handed what changed since it last looked, never a backlog: a picture not yet taken is replaced by
/// the next (the wire's rule 3, "a feed that falls behind is replaced by a fresh snapshot").
#[derive(Clone)]
pub struct Pictures {
    kept: Arc<Mutex<Kept>>,
    changed: watch::Sender<u64>,
}

impl Default for Pictures {
    fn default() -> Self {
        Self { kept: Arc::default(), changed: watch::Sender::new(0) }
    }
}

/// What a follower of [`Pictures`] is handed: a tile's picture, or none where it has none now.
pub type Handed = Vec<(String, Option<Picture>)>;

impl Pictures {
    fn kept(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `tile`'s picture now; none: it has none (the camera stopped, the person left).
    pub fn put(&self, tile: &str, picture: Option<Picture>) {
        let count = {
            let mut kept = self.kept();
            if picture.is_none() && kept.tiles.get(tile).is_none_or(|(_, held)| held.is_none()) {
                return;
            }
            kept.count += 1;
            let count = kept.count;
            kept.tiles.insert(tile.to_owned(), (count, picture));
            count
        };
        self.changed.send_replace(count);
    }

    /// Every tile's picture forgotten (the meeting ended).
    pub fn clear(&self) {
        let tiles: Vec<String> = self.kept().tiles.iter().filter(|(_, (_, held))| held.is_some()).map(|(tile, _)| tile.clone()).collect();
        for tile in tiles {
            self.put(&tile, None);
        }
    }

    /// Follows the pictures from now: each call of [`Following::next`] waits for a change and hands every tile changed
    /// since the last, at its latest.
    pub fn follow(&self) -> Following {
        Following { pictures: self.clone(), changed: self.changed.subscribe(), seen: 0 }
    }
}

/// A follower of [`Pictures`].
pub struct Following {
    pictures: Pictures,
    changed: watch::Receiver<u64>,
    seen: u64,
}

impl Following {
    /// What changed since the last call (the first: every tile with a picture), waiting for a change where nothing
    /// has. Never ends while the pictures are kept.
    pub async fn next(&mut self) -> Handed {
        loop {
            // Marked seen before reading, so a picture put meanwhile wakes the next wait.
            self.changed.borrow_and_update();
            let handed: Handed = {
                let kept = self.pictures.kept();
                let first = self.seen == 0;
                let mut handed: Vec<(u64, String, Option<Picture>)> = kept
                    .tiles
                    .iter()
                    .filter(|(_, (count, held))| *count > self.seen && (!first || held.is_some()))
                    .map(|(tile, (count, held))| (*count, tile.clone(), held.clone()))
                    .collect();
                handed.sort_by_key(|(count, _, _)| *count);
                self.seen = kept.count;
                handed.into_iter().map(|(_, tile, held)| (tile, held)).collect()
            };
            if !handed.is_empty() {
                return handed;
            }
            if self.changed.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }
}

/// How a meeting's runner keeps its state: each change is seen by every window that follows it.
#[derive(Clone)]
pub struct Publisher {
    state: watch::Sender<Arc<State>>,
}

impl Publisher {
    /// Changes the state by `change`; windows see it only where something changed.
    pub fn update(&self, change: impl FnOnce(&mut State)) {
        self.state.send_if_modified(|state| {
            let mut next = State::clone(state);
            change(&mut next);
            let changed = next != **state;
            if changed {
                *state = Arc::new(next);
            }
            changed
        });
    }

    /// The state as it stands.
    pub fn get(&self) -> Arc<State> {
        self.state.borrow().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_follower_is_handed_each_tiles_latest_picture_never_a_backlog() {
        let pictures = Pictures::default();
        let picture = |byte: u8| Picture { width: 2, height: 2, nv12: Arc::new(vec![byte; 6]) };
        // Nothing yet, and a tile's end with no picture before it, is nothing to hand.
        pictures.put("p1", None);
        let mut following = pictures.follow();
        pictures.put("me", Some(picture(1)));
        pictures.put("me", Some(picture(2)));
        pictures.put("p1", Some(picture(3)));
        let handed = following.next().await;
        assert_eq!(handed, vec![("me".to_owned(), Some(picture(2))), ("p1".to_owned(), Some(picture(3)))], "the latest of each, in order");
        pictures.clear();
        let handed = following.next().await;
        assert_eq!(handed.len(), 2, "both tiles' ends");
        assert!(handed.iter().all(|(_, held)| held.is_none()));
        // A follower from now is handed only what has a picture.
        pictures.put("p2", Some(picture(4)));
        let mut late = pictures.follow();
        assert_eq!(late.next().await, vec![("p2".to_owned(), Some(picture(4)))]);
        assert!(tokio::time::timeout(std::time::Duration::from_millis(50), late.next()).await.is_err(), "then it waits");
    }

    fn link(name: &str) -> Link {
        Link::read(&format!("https://meet.proton.me/join/id-{name}#pwd-secret")).expect("a link")
    }

    fn time(ms: u64) -> String {
        format!("t{}", ms / 1000)
    }

    struct Quiet;
    impl Control for Quiet {
        fn act(&self, _act: Act) {}
    }

    struct Opens;
    impl Host for Opens {
        fn open(&self, meetings: &Meetings, account: &str, link: Link) -> String {
            meetings.add(link, State::opening(account, "Jane Doe"), Arc::new(Quiet)).0
        }
    }

    #[test]
    fn the_lobby_says_who_is_in_and_how_to_join() {
        let mut state = State::opening("user", "Jane Doe");
        state.phase = Phase::Lobby;
        state.title = Some("Design sync".to_owned());
        state.count = Some(3);
        state.waiting_room = true;
        let rows = rows(&state, &time);
        let MeetingRow::Head(head) = &rows[0] else { panic!("a head first") };
        assert_eq!(head.title, "Design sync");
        assert_eq!(head.beta, "Beta");
        assert_eq!(head.status, "3 people are in this meeting");
        assert!(!head.joined);
        let MeetingRow::Lobby(lobby) = &rows[1] else { panic!("the lobby") };
        assert_eq!(lobby.join, "Ask to Join");
        assert_eq!(lobby.name, "Jane Doe");
        assert!(lobby.waiting_room.is_some());
        assert_eq!(rows.len(), 2, "no people or chat before joining");
        state.host = true;
        let rows = super::rows(&state, &time);
        let MeetingRow::Lobby(lobby) = &rows[1] else { panic!("the lobby") };
        assert_eq!(lobby.join, "Join Meeting", "the host is never held");
        assert_eq!(who(1), "1 person is in this meeting");
        assert_eq!(who(0), "No one is in this meeting yet");
    }

    #[test]
    fn in_the_meeting_the_rows_are_who_asks_who_is_in_and_the_chat() {
        let mut state = State::opening("user", "Jane Doe");
        state.phase = Phase::In;
        state.microphone = false;
        state.people = vec![
            Person { id: "p2".to_owned(), name: Some("Anna Berg".to_owned()), host: true, microphone: true, camera: false, ..Person::default() },
            Person { id: "p1".to_owned(), name: None, me: true, microphone: false, camera: true, ..Person::default() },
            Person { id: "p3".to_owned(), name: None, microphone: true, camera: true, speaking: true, ..Person::default() },
        ];
        state.asking = vec![Asking { request: "r1".to_owned(), participant: "p9".to_owned(), name: None }];
        state.chat = vec![
            Line { id: "a".to_owned(), from: "p2".to_owned(), text: "Hello".to_owned(), at_ms: 61_000, mine: None },
            Line { id: "b".to_owned(), from: "p1".to_owned(), text: "Hi".to_owned(), at_ms: 62_000, mine: Some(Sent::Sending) },
        ];
        let rows = rows(&state, &time);
        let keys: Vec<&str> = rows.iter().map(cera_wire::views::Keyed::key).collect();
        assert_eq!(keys, ["head", "asking/r1", "person/p1", "person/p2", "person/p3", "line/a", "line/b"]);
        let MeetingRow::Head(head) = &rows[0] else { panic!() };
        assert_eq!((head.status.as_str(), head.microphone.as_str(), head.camera.as_str()), ("3 people", "Unmute Microphone", "Turn Camera Off"));
        let MeetingRow::Asking(asking) = &rows[1] else { panic!() };
        assert_eq!((asking.words.as_str(), asking.admit_spoken.as_str()), ("Someone wants to join", "Admit Someone"));
        let MeetingRow::Person(me) = &rows[2] else { panic!() };
        assert_eq!((me.name.as_str(), me.tag.as_str(), me.spoken.as_str()), ("Jane Doe", "You", "Jane Doe, You, microphone off"));
        let MeetingRow::Person(host) = &rows[3] else { panic!() };
        assert_eq!(host.spoken, "Anna Berg, Host, camera off");
        let MeetingRow::Person(loading) = &rows[4] else { panic!() };
        assert_eq!(loading.spoken, "Loading…, speaking");
        let MeetingRow::Line(theirs) = &rows[5] else { panic!() };
        assert_eq!((theirs.from.as_str(), theirs.time.as_str(), theirs.state.as_deref()), ("Anna Berg", "t61", None));
        let MeetingRow::Line(mine) = &rows[6] else { panic!() };
        assert_eq!((mine.from.as_str(), mine.state.as_deref()), ("You", Some("Sending…")));
    }

    #[test]
    fn the_persons_own_tile_shows_the_devices_they_chose_not_what_livekit_said_at_join() {
        let mut state = State::opening("user", "Jane Doe");
        state.phase = Phase::In;
        (state.microphone, state.camera) = (true, true);
        state.people = vec![Person { id: "p1".to_owned(), me: true, microphone: false, camera: false, ..Person::default() }];
        let MeetingRow::Person(me) = &rows(&state, &time)[1] else { panic!() };
        assert!(me.microphone_on && me.camera_on);
        assert_eq!(me.spoken, "Jane Doe, You");
        state.microphone = false;
        let MeetingRow::Person(me) = &rows(&state, &time)[1] else { panic!() };
        assert!(!me.microphone_on && me.camera_on);
    }

    #[test]
    fn an_ended_meeting_is_a_note_and_offers_no_leave() {
        let mut state = State::opening("user", "Jane Doe");
        state.phase = Phase::Ended(Ending::NotAdmitted);
        let rows = rows(&state, &time);
        let MeetingRow::Head(head) = &rows[0] else { panic!() };
        assert_eq!((head.status.as_str(), head.leave.clone()), ("Meeting ended", None));
        let MeetingRow::Note(note) = &rows[1] else { panic!() };
        assert_eq!(note.title, "The host did not let you in");
    }

    #[test]
    fn one_meeting_at_a_time_and_the_same_link_is_the_same_meeting() {
        assert_eq!(Meetings::default().open("user", link("abc")), Err(Refused::NotInBuild));
        let meetings = Meetings::new(Some(Arc::new(Opens)));
        let first = meetings.open("user", link("abc")).expect("opened");
        assert_eq!(meetings.open("user", link("abc")), Ok(first.clone()), "the same link, the same meeting");
        assert_eq!(meetings.open("user", link("other")), Err(Refused::Another));
        assert!(meetings.act(&first, Act::Leave));
        assert!(!meetings.act("meeting-404", Act::Leave));
        let state = meetings.watch(&first).expect("followed");
        assert_eq!(state.borrow().phase, Phase::Opening);
    }

    #[test]
    fn a_publisher_tells_only_what_changed() {
        let meetings = Meetings::new(Some(Arc::new(Opens)));
        let (key, publisher) = meetings.add(link("abc"), State::opening("user", "Jane"), Arc::new(Quiet));
        let mut watching = meetings.watch(&key).expect("followed");
        watching.borrow_and_update();
        publisher.update(|state| state.name = "Jane".to_owned());
        assert!(!watching.has_changed().expect("open"), "nothing changed");
        publisher.update(|state| state.phase = Phase::Ended(Ending::Left));
        assert!(watching.has_changed().expect("open"));
        assert!(meetings.open_keys().is_empty(), "an ended meeting is not open");
        assert!(meetings.open("user", link("other")).is_ok(), "and another may open");
    }
    fn found(id: &str, name: &str) -> Found {
        Found { id: id.to_owned(), name: name.to_owned() }
    }

    fn pickers(rows: &[MeetingRow]) -> Vec<&DevicePicker> {
        rows.iter().filter_map(|row| if let MeetingRow::Device(picker) = row { Some(picker) } else { None }).collect()
    }

    #[test]
    fn a_picker_offers_the_system_default_then_the_devices_by_name_and_says_which_is_in_use() {
        let mut state = State::opening("user", "Jane Doe");
        state.phase = Phase::Lobby;
        assert!(pickers(&rows(&state, &time)).is_empty(), "no picker before the app has told what it found");
        state.apply(&Act::Devices {
            kind: DeviceKind::Microphone,
            found: vec![found("m2", "USB Headset"), found("m1", "built-in audio"), found("m3", "USB Headset")],
        });
        let rows_now = rows(&state, &time);
        let [picker] = pickers(&rows_now)[..] else { panic!("one picker") };
        assert_eq!((picker.label.as_str(), picker.current.as_str(), picker.spoken.as_str()), ("Microphone Device", "System Default", "Microphone Device, System Default"));
        let names: Vec<&str> = picker.choices.iter().map(|choice| choice.name.as_str()).collect();
        assert_eq!(names, ["System Default", "built-in audio", "USB Headset", "USB Headset (2)"], "by name, two of one name told apart");
        assert_eq!(picker.choices.iter().filter(|choice| choice.current).count(), 1);
        assert_eq!(picker.choices[0].spoken, "System Default, in use");
        assert_eq!(picker.choices[2].spoken, "Use USB Headset");
        assert!(state.apply(&Act::Choose { kind: DeviceKind::Microphone, id: Some("m2".to_owned()) }));
        assert!(!state.apply(&Act::Choose { kind: DeviceKind::Microphone, id: Some("m2".to_owned()) }), "the same choice changes nothing");
        let rows_now = rows(&state, &time);
        let [picker] = pickers(&rows_now)[..] else { panic!("one picker") };
        assert_eq!(picker.current, "USB Headset");
        assert_eq!(state.devices.microphone.using().map(|found| found.id.as_str()), Some("m2"));
        // The chosen device goes away: the system's default is in use, the choice waits for it to come back.
        state.apply(&Act::Devices { kind: DeviceKind::Microphone, found: vec![found("m1", "built-in audio")] });
        assert!(state.devices.microphone.using().is_none());
        assert_eq!(state.devices.microphone.chosen.as_deref(), Some("m2"));
        let rows_now = rows(&state, &time);
        let [picker] = pickers(&rows_now)[..] else { panic!("one picker") };
        assert_eq!(picker.current, "System Default");
        state.apply(&Act::Devices { kind: DeviceKind::Microphone, found: vec![found("m1", "built-in audio"), found("m2", "USB Headset")] });
        assert_eq!(state.devices.microphone.using().map(|found| found.id.as_str()), Some("m2"));
    }

    #[test]
    fn a_kind_with_no_device_or_a_refusal_says_so_in_words() {
        let mut state = State::opening("user", "Jane Doe");
        state.phase = Phase::Lobby;
        state.apply(&Act::Devices { kind: DeviceKind::Camera, found: Vec::new() });
        state.apply(&Act::Devices { kind: DeviceKind::Microphone, found: vec![found("m1", "Mic")] });
        state.apply(&Act::Trouble { kind: DeviceKind::Microphone, trouble: Some(Trouble::Refused) });
        let rows_now = rows(&state, &time);
        let problems: Vec<(&str, &str)> = rows_now.iter().filter_map(|row| if let MeetingRow::Problem(p) = row { Some((p.key.as_str(), p.words.as_str())) } else { None }).collect();
        assert_eq!(
            problems,
            [
                ("problem/microphone", "Cera is not allowed to use the microphone. Allow it in the system's privacy settings."),
                ("problem/camera", "No camera was found."),
            ]
        );
        state.apply(&Act::Trouble { kind: DeviceKind::Microphone, trouble: None });
        assert_eq!(rows(&state, &time).iter().filter(|row| matches!(row, MeetingRow::Problem(_))).count(), 1);
    }

    #[test]
    fn a_screen_share_is_asked_for_started_seen_and_stopped_and_a_refusal_is_said() {
        let mut state = State::opening("user", "Jane Doe");
        state.phase = Phase::Lobby;
        assert!(!state.apply(&Act::Share(true)), "only in the meeting");
        state.phase = Phase::In;
        state.people = vec![
            Person { id: "p1".to_owned(), me: true, ..Person::default() },
            Person { id: "p2".to_owned(), name: Some("Anna Berg".to_owned()), screen: true, ..Person::default() },
        ];
        let MeetingRow::Head(head) = &rows(&state, &time)[0] else { panic!() };
        assert_eq!((head.share.as_str(), head.share_on, head.share_busy), ("Share Screen", false, false));
        assert!(state.apply(&Act::Share(true)));
        assert_eq!(state.share, Share::Choosing);
        let MeetingRow::Head(head) = &rows(&state, &time)[0] else { panic!() };
        assert!(head.share_busy && !head.share_on);
        assert!(state.apply(&Act::Shared(ShareReport::Started)));
        assert_eq!(state.share, Share::On);
        let rows_now = rows(&state, &time);
        let MeetingRow::Head(head) = &rows_now[0] else { panic!() };
        assert_eq!((head.share.as_str(), head.share_on), ("Stop Sharing", true));
        let screens: Vec<(&str, &str, bool, Option<&str>)> = rows_now
            .iter()
            .filter_map(|row| if let MeetingRow::Screen(s) = row { Some((s.key.as_str(), s.name.as_str(), s.me, s.stop.as_deref())) } else { None })
            .collect();
        assert_eq!(screens, [("screen/p1", "Your Screen", true, Some("Stop Sharing")), ("screen/p2", "Anna Berg\u{2019}s Screen", false, None)]);
        assert!(state.apply(&Act::Share(false)));
        assert_eq!(state.share, Share::Off);
        assert!(!state.apply(&Act::Shared(ShareReport::Started)), "a start that comes after the stop is ignored");
        // The picker closed: nothing said. Refused or failed: said, until the next try.
        state.apply(&Act::Share(true));
        assert!(state.apply(&Act::Shared(ShareReport::Cancelled)));
        assert_eq!(state.share_trouble, None);
        state.apply(&Act::Share(true));
        state.apply(&Act::Shared(ShareReport::Refused));
        let rows_now = rows(&state, &time);
        assert!(rows_now.iter().any(|row| matches!(row, MeetingRow::Problem(p) if p.key == "problem/screen" && p.words.starts_with("Cera is not allowed to share the screen"))));
        state.apply(&Act::Share(true));
        assert_eq!(state.share_trouble, None, "the next try clears it");
    }

    #[derive(Default)]
    struct Kept(Mutex<HashMap<String, Choices>>);
    impl Remember for Kept {
        fn chosen(&self, account: &str) -> Choices {
            self.0.lock().unwrap().get(account).cloned().unwrap_or_default()
        }
        fn keep(&self, account: &str, choices: &Choices) {
            self.0.lock().unwrap().insert(account.to_owned(), choices.clone());
        }
    }

    #[test]
    fn a_persons_choices_are_kept_and_start_their_next_meeting_and_acts_of_state_never_reach_the_runner() {
        struct Counts(Mutex<u32>);
        impl Control for Counts {
            fn act(&self, _act: Act) {
                *self.0.lock().unwrap() += 1;
            }
        }
        let kept = Arc::new(Kept::default());
        let meetings = Meetings::new(None).remembering(Arc::clone(&kept) as Arc<dyn Remember>);
        let control = Arc::new(Counts(Mutex::new(0)));
        let (key, _publisher) = meetings.add(link("abc"), State::opening("user", "Jane"), Arc::clone(&control) as Arc<dyn Control>);
        assert!(meetings.act(&key, Act::Devices { kind: DeviceKind::Camera, found: vec![found("c1", "Camera")] }));
        assert!(meetings.act(&key, Act::Choose { kind: DeviceKind::Camera, id: Some("c1".to_owned()) }));
        assert!(meetings.act(&key, Act::Choose { kind: DeviceKind::Speakers, id: Some("s1".to_owned()) }));
        assert!(meetings.act(&key, Act::Share(true)));
        assert_eq!(*control.0.lock().unwrap(), 0, "devices and the share are the core's own");
        assert!(meetings.act(&key, Act::Mute { device: Device::Camera, muted: true }));
        assert_eq!(*control.0.lock().unwrap(), 1, "a mute is the runner's");
        assert_eq!(kept.chosen("user"), Choices { camera: Some("c1".to_owned()), speakers: Some("s1".to_owned()), microphone: None });
        assert_eq!(kept.chosen("other"), Choices::default(), "kept for each account apart");
        let (other, _) = meetings.add(link("xyz"), State::opening("user", "Jane"), Arc::new(Quiet));
        let state = meetings.watch(&other).expect("followed");
        assert_eq!(state.borrow().devices.camera.chosen.as_deref(), Some("c1"), "the next meeting starts with them");
        assert_eq!(state.borrow().devices.speakers.chosen.as_deref(), Some("s1"));
    }
}

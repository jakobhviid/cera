//! The apps' model of their connection to the core process, for Swift through UniFFI (docs/design/mac-process-model.md,
//! 3 and 5; the Swift is `mac/Shared/Client/`). It holds the rules, so Swift decides none of them:
//! - **The start:** a tree outside `/Applications` connects to nothing and says Move to Applications
//!   (`cera_wire::tree`). Else the app connects to `core.sock`; where nothing answers it asks the platform once to
//!   open the core from its own tree, and tries again every 200 ms for ten seconds, then says the core did not start.
//! - **Hello:** the core's code is held to the platform's check before hello; a core of another build makes the app
//!   restart once as the bundle on disk now is, a second time it says so and waits; a core of another tree is named
//!   and nothing restarts; a core that closes before it answers is not asked again until Try Again.
//! - **Reconnecting:** a connection that ends after its welcome says "Reconnecting…" over what was drawn, and is made
//!   again, each view opened again on it; no command is sent again (rule 7), and a connection that keeps ending at
//!   once stops being made again until Try Again.
//! - **Views:** each opened with a listener, which is given the rows whole each time they change; a view stays open
//!   across reconnections until it is closed.
//!
//! Every callback comes on the model's own runtime's threads; Swift takes it to the main actor.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cera_wire::calendar::{FindTime, BusyBlock, BusyOffer, BusyPerson, PersonPageWords, TileFont, CalendarAct, CalendarJob, CalendarRow, CalendarSheet, CalendarView, ChosenTime, DayCell, EventGhost, EventPane, HeldBar, InvitationRow, Invitations, LabelAsk, MonthRoom, NewCard, NewSeed, NoteField, SeedPerson, NoteState, PaneAct, PaneGroup, PaneMark, PanePerson, PeriodJoin, PeriodRow, RepeatChosen, RepeatDay, RepeatPage, ReminderChoice, ReminderPane, ShareRow, ShareSection, ShareSheet, SheetChoice, SheetField, SheetReminder, SheetTime, SheetTimes, Tint, VividFill};
use cera_wire::composer::{
    ComposerAnswer, LinkFound, ComposerFile, ComposerOffer, ComposerOpening, ComposerRequest, ComposerState, FieldTokens, Flight, FreeCell, FreeDay, FreeWeek, FlightOffer, MentionRow, RecipientField, RecipientRow,
    RecipientToken, SenderRow, TextLine, TextRun, TimePicking, Written,
};
use cera_wire::hello::{App, Refusal};
use cera_wire::invitation::{DayStrip, InvitationCard, MeetLine, Settled, StripBlock};
use cera_wire::meeting::{
    Asking, ChatLine, Device, DeviceChoice, DeviceKind, DevicePicker, Found, Lobby, MeetingAnswer, MeetingHead, MeetingNote, MeetingPerson, MeetingRequest, MeetingRow, MeetingScreen,
    Problem, ShareReport, Trouble, Waiting,
};
use cera_wire::drag::{DragAnswer, DragKind, DragModifier, DragRequest, DropOnto, DropThen, FilesOnto};
use cera_wire::kept::KeptRequest;
use cera_wire::places::{ColourMenu, NamePrompt, Naming, ParentChoice, PlaceAct, PlaceAnswer, PlaceItem, PlaceRequest, PlaceThen, Swatch};
use cera_wire::messages::{BodyOffer, BodyShowing, BodyShown, FileCard, LinkOpening, NoticeShown, ReadingAnswer, ReadingRequest, Change, Command, ContactsAccount, ContactsFormWords, ContactsWords, CalendarFacts, CalendarAnswer, CalendarRequest, ReminderAct, ReminderEdit, ShareEdit, ContactsAnswer, ContactsFacts, ContactsRequest, EventEdit, SheetEdit, Drawn, DuplicateSet, EncryptionAsk, GroupChoice, GroupColour, GoTo, GoToAnswer, GoToRow, GoToThen, ImportFile, KeyedPicture, SenderPictureRow, Look, Note, Offer, Outcome, Page, Question, Route, Needs, Selection, SeveralSelected, SignInEnd, Value, Window, Windows, Find, FindAnswer, ScopeBar, SearchChip, SearchListing, Suggestions};
use cera_wire::reading::{BadgeShown, LockShown, ShieldGroup, ShieldRow, ShieldShown};
use cera_wire::tree::Placement;
use cera_wire::views::{AccountBox, MenuAct, BackgroundChoice, Backgrounds, MessageCard, Person, ReadingRow, AccountRow, Chip, MailRow, MessageLine, NoteLine, RowAct, AddressForm, ShapeChoice, ListMetrics, ContactForm, OrganizationForm, CardRow, Choice, Control, ChoicePicture, ContactRow, ListOrder, MenuItem, MenuRow, NameStyle, NoticeRow, PageRow, FrameRow, PlaceRow, Rows, SettingsFound, SettingsRow, SidebarRow, Slot, Standing, View, SearchQuery, SearchToken};
use tokio::sync::Notify;

use crate::{Client, ComposerHeard, ConnectError, Event, Lost, SignInHeard, words};

/// How often an unanswered socket is tried again, and for how long once the core was opened.
pub const TRY_EVERY: Duration = Duration::from_millis(200);
pub const START_PATIENCE: Duration = Duration::from_secs(10);

/// A connection that ends with [`SHORT_LIVES`] welcomes within [`SHORT_LIVES`] times [`SHORT_LIVED`] (five in 25 s) is not
/// made again until Try Again: a core that takes each app in and drops it must not be met by a loop.
pub const SHORT_LIVED: Duration = Duration::from_secs(5);
pub const SHORT_LIVES: usize = 5;
/// How long a drag begun waits for the core's answer on the caller's thread ([`AppClient::drag_now`]).
pub const DRAG_WAIT: Duration = Duration::from_millis(1500);

// The wire's records as Swift has them (UniFFI's remote types: the same fields as cera-wire's).

#[uniffi::remote(Enum)]
pub enum CalendarView {
    Day,
    Week,
    Month,
    Year,
}

#[uniffi::remote(Record)]
pub struct CalendarRow {
    pub key: String,
    pub kind: String,
    pub name: String,
    pub account: Option<String>,
    pub calendar: Option<String>,
    pub colour: Option<String>,
    pub mark: Option<String>,
    pub shown: bool,
    pub spoken: String,
    pub menu: Vec<CalendarAct>,
    pub count: u32,
}

#[uniffi::remote(Record)]
pub struct CalendarAct {
    pub title: String,
    pub act: String,
    pub served: bool,
}

#[uniffi::remote(Record)]
pub struct PeriodRow {
    pub key: String,
    pub kind: String,
    pub title: String,
    pub detail: Option<String>,
    pub spoken: String,
    pub steps: Vec<String>,
    pub date: Option<String>,
    pub colour: Option<String>,
    pub states: Vec<String>,
    pub area: String,
    pub day: u32,
    pub days: u32,
    pub row: u32,
    pub line: u32,
    pub start: i32,
    pub end: i32,
    pub left: u32,
    pub width: u32,
    pub depth: u32,
    pub covered_from: Option<i32>,
    pub start_words: Option<String>,
    pub count: u32,
    pub labels: Vec<String>,
    pub secondary: Vec<String>,
    pub cells: Vec<DayCell>,
    pub lines: Vec<String>,
    pub top: u32,
    pub height: u32,
    pub soft: Vec<Tint>,
    pub vivid: Vec<VividFill>,
    pub place: Option<String>,
    pub parts: Vec<String>,
    pub join: Option<PeriodJoin>,
}

#[uniffi::remote(Record)]
pub struct PeriodJoin {
    pub title: String,
    pub link: String,
    pub prominent: bool,
}

#[uniffi::remote(Record)]
pub struct VividFill {
    pub fill: String,
    pub hover: String,
    pub edge: String,
    pub text: String,
}

#[uniffi::remote(Record)]
pub struct EventPane {
    pub key: String,
    pub title: String,
    pub colour: Option<String>,
    pub can_change: bool,
    pub why_not: Option<String>,
    pub groups: Vec<PaneGroup>,
    pub delete: Option<PaneAct>,
    pub menu: Vec<Vec<PaneAct>>,
    pub scope: Vec<PaneAct>,
    pub scope_said: String,
    pub held: Option<HeldBar>,
    pub spoken: String,
    pub mark: Option<PaneMark>,
    pub booked: Option<String>,
    pub time_lines: Vec<String>,
}

#[uniffi::remote(Record)]
pub struct PaneMark {
    pub kind: String,
    pub words: String,
    pub dismiss: String,
    pub dismiss_spoken: String,
}

#[uniffi::remote(Record)]
pub struct PaneGroup {
    pub group: String,
    pub heading: String,
    pub text: String,
    pub under: Option<String>,
    pub edit: String,
    pub value: String,
    pub all_day: bool,
    pub start: String,
    pub end: String,
    pub card: bool,
    pub choices: Vec<PaneAct>,
    pub people: Vec<PanePerson>,
    pub busy: Option<BusyOffer>,
    pub page: Option<PersonPageWords>,
    pub link: Option<String>,
    pub join: String,
    pub mark: String,
    pub prominent: bool,
    pub spoken: String,
    pub note: Option<NoteField>,
    pub reminders: Vec<SheetReminder>,
    pub kinds: Vec<SheetChoice>,
    pub add: String,
    pub remove: String,
    pub reset: String,
}

#[uniffi::remote(Record)]
pub struct NoteField {
    pub title: String,
    pub placeholder: String,
    pub limit: u32,
    pub send: String,
    pub given: String,
}

#[uniffi::remote(Record)]
pub struct NoteState {
    pub count: String,
    pub ready: bool,
}

#[uniffi::remote(Record)]
pub struct RepeatPage {
    pub title: String,
    pub chosen: RepeatChosen,
    pub every: String,
    pub interval_max: u32,
    pub frequencies: Vec<SheetChoice>,
    pub days: Vec<RepeatDay>,
    pub days_said: String,
    pub monthly_title: String,
    pub monthly: Vec<SheetChoice>,
    pub ends_title: String,
    pub ends: Vec<SheetChoice>,
    pub times_title: String,
    pub count_max: u32,
    pub until_title: String,
    pub words: String,
    pub done: String,
    pub cancel: String,
}

#[uniffi::remote(Record)]
pub struct RepeatChosen {
    pub frequency: String,
    pub interval: u32,
    pub days: Vec<String>,
    pub monthly: String,
    pub ends: String,
    pub count: u32,
    pub until: String,
}

#[uniffi::remote(Record)]
pub struct RepeatDay {
    pub value: String,
    pub short: String,
    pub name: String,
    pub on: bool,
    pub locked: bool,
    pub said: String,
}

#[uniffi::remote(Record)]
pub struct Invitations {
    pub title: String,
    pub empty: String,
    pub rows: Vec<InvitationRow>,
}

#[uniffi::remote(Record)]
pub struct InvitationRow {
    pub key: String,
    pub title: String,
    pub when: String,
    pub from: String,
    pub changed: Option<String>,
    pub overlaps: Option<String>,
    pub date: String,
    pub spoken: String,
    pub answers: Vec<PaneAct>,
    pub acts: Vec<PaneAct>,
    pub tip: String,
    pub note: Option<NoteField>,
    pub initials: String,
    pub picture: Option<String>,
}

#[uniffi::remote(Record)]
pub struct EventGhost {
    pub key: String,
    pub all_day: bool,
    pub date: String,
    pub days: u32,
    pub start: i32,
    pub end: i32,
    pub words: String,
}

#[uniffi::remote(Record)]
pub struct ChosenTime {
    pub all_day: bool,
    pub start: String,
    pub end: String,
    pub spoken: String,
}

#[uniffi::remote(Record)]
pub struct ShareSheet {
    pub session: u64,
    pub title: String,
    pub upgrade: Option<String>,
    pub open_in_browser: String,
    pub link: String,
    pub banner: Option<String>,
    pub sections: Vec<ShareSection>,
    pub close: String,
    pub copied: String,
}

#[uniffi::remote(Record)]
pub struct ShareSection {
    pub key: String,
    pub title: String,
    pub about: String,
    pub rows: Vec<ShareRow>,
    pub fields: Vec<SheetField>,
    pub action: String,
}

#[uniffi::remote(Record)]
pub struct ShareRow {
    pub key: String,
    pub title: String,
    pub under: String,
    pub choices: Vec<SheetChoice>,
    pub value: String,
    pub choices_said: String,
    pub acts: Vec<PaneAct>,
    pub label: Option<LabelAsk>,
    pub confirm: Option<Question>,
    pub link: String,
}

#[uniffi::remote(Record)]
pub struct LabelAsk {
    pub title: String,
    pub about: String,
    pub placeholder: String,
    pub value: String,
    pub save: String,
    pub cancel: String,
}

#[uniffi::remote(Record)]
pub struct PaneAct {
    pub act: String,
    pub title: String,
    pub key: Option<String>,
    pub on: bool,
    pub colour: Option<String>,
    pub served: bool,
}

#[uniffi::remote(Record)]
pub struct BusyOffer {
    pub heading: String,
    pub asking: String,
}

#[uniffi::remote(Record)]
pub struct BusyPerson {
    pub email: String,
    pub lines: Vec<String>,
    pub after_answer: String,
    pub colour: Option<String>,
    pub blocks: Vec<BusyBlock>,
    pub hide: String,
    pub show: String,
}

#[uniffi::remote(Record)]
pub struct FindTime {
    pub title: String,
    pub said: String,
    pub start: String,
    pub end: String,
}

#[uniffi::remote(Record)]
pub struct BusyBlock {
    pub date: String,
    pub start: u32,
    pub end: u32,
    pub lane: u32,
}

#[uniffi::remote(Record)]
pub struct PersonPageWords {
    pub in_event: String,
    pub remove: String,
    pub optional: String,
}

#[uniffi::remote(Record)]
pub struct PanePerson {
    pub name: String,
    pub second: String,
    pub mark: String,
    pub email: String,
    pub removable: bool,
    pub answer: String,
    pub optional: bool,
}

#[uniffi::remote(Record)]
pub struct HeldBar {
    pub words: String,
    pub under: String,
    pub send: String,
    pub discard: String,
}

#[uniffi::remote(Record)]
pub struct NewCard {
    pub title: String,
    pub title_said: String,
    pub hint: String,
    pub lines: Vec<PaneGroup>,
    pub button: String,
    pub button_said: String,
    pub date: String,
    pub refused: Option<String>,
    pub people_settled: bool,
    pub text: String,
    pub seed: Option<NewSeed>,
    pub reminder_title: String,
    pub starts: String,
}

#[uniffi::remote(Record)]
pub struct NewSeed {
    pub account: Option<String>,
    pub title: Option<String>,
    pub people: Vec<SeedPerson>,
    pub notes: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
}

#[uniffi::remote(Record)]
pub struct SeedPerson {
    pub name: String,
    pub address: String,
}

#[uniffi::remote(Enum)]
pub enum CalendarRequest {
    Pane { key: String },
    Edit { key: String, edit: EventEdit, scope: Option<String> },
    Leave { key: String, scope: Option<String> },
    Discard { key: String },
    Drag { key: String, days: i32, minutes: i32, end_only: bool, copy: bool, scope: Option<String>, start_only: bool, to: Option<String> },
    Delete { key: String, scope: Option<String> },
    Remove { key: String },
    Answer { key: String, answer: String, note: Option<String> },
    Duplicate { key: String },
    NewCard { text: String, all_day: bool, start: String, end: String, seed: Option<NewSeed> },
    Make { text: String, all_day: bool, start: String, end: String, seed: Option<NewSeed> },
    Undo,
    Nudge { key: String, by: String, scope: Option<String> },
    Copy { key: String },
    Paste { view: CalendarView, date: String, slot: Option<String> },
    Sheet { sheet: String, calendar: Option<String>, text: Option<String>, languages: Vec<String> },
    SheetEdit { session: u64, edit: SheetEdit },
    SheetFile { session: u64, file: ImportFile },
    SheetDo { session: u64, asked: u32 },
    SheetClose { session: u64 },
    DeleteCalendar { calendar: String, confirmed: bool },
    Dismiss { key: String },
    Booking { key: String, act: String, confirmed: bool },
    Export { calendar: String },
    Job { session: u64 },
    JobFile { session: u64 },
    JobStop { session: u64 },
    Invitations,
    Note { key: String, note: String, answer: Option<String> },
    Busy { key: String, view: CalendarView, date: String, first: Option<String> },
    BusyNew { account: Option<String>, people: Vec<String>, view: CalendarView, date: String, first: Option<String> },
    Mail { key: String, act: String },
    Repeat { key: String, chosen: Option<RepeatChosen> },
    Slot { view: CalendarView, date: String, chosen: Option<ChosenTime>, at: Option<String>, by: String },
    Share { calendar: String },
    ShareEdit { session: u64, edit: ShareEdit },
    ShareClose { session: u64 },
    NewEventWith { name: String, address: String, account: Option<String> },
    FromMessage { account: String, message: u64 },
    Dropped { carried: Vec<String>, at: String },
    Onto { carried: Vec<String>, calendar: String, modifier: DragModifier },
    Reminder { key: String, act: ReminderAct },
    NewReminder { title: String, at: Option<String>, list: Option<String> },
}

#[uniffi::remote(Enum)]
pub enum ReminderAct {
    Pane,
    Ring,
    Edit { edit: ReminderEdit },
    Delete,
    Show,
}

#[uniffi::remote(Enum)]
pub enum ReminderEdit {
    Title { text: String },
    Date { date: String },
    Time { time: Option<String> },
    List { list: String },
    Notes { text: String },
    Url { text: String },
    Priority { priority: String },
    Repeat { repeat: String },
}

#[uniffi::remote(Record)]
pub struct ReminderPane {
    pub key: String,
    pub title: String,
    pub placeholder: String,
    pub date: String,
    pub time: Option<String>,
    pub time_words: Option<String>,
    pub list: String,
    pub lists: Vec<ReminderChoice>,
    pub notes: String,
    pub url: String,
    pub priority: String,
    pub priorities: Vec<ReminderChoice>,
    pub repeat: String,
    pub repeats: Vec<ReminderChoice>,
    pub done: bool,
    pub show_in: Option<String>,
    pub read_only: bool,
    pub labels: Vec<String>,
    pub spoken: String,
}

#[uniffi::remote(Record)]
pub struct ReminderChoice {
    pub key: String,
    pub words: String,
    pub colour: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum DragKind {
    Messages,
    Events,
    Contacts,
    Recipients,
}

#[uniffi::remote(Enum)]
pub enum DragModifier {
    Plain,
    Copy,
    Move,
}

#[uniffi::remote(Enum)]
pub enum DragRequest {
    Out { kind: DragKind, keys: Vec<String> },
    File { kind: DragKind, keys: Vec<String>, index: u32 },
    Over { carried: Vec<String>, onto: DropOnto, modifier: DragModifier },
    Drop { carried: Vec<String>, onto: DropOnto, modifier: DragModifier },
    Files { names: Vec<String>, onto: FilesOnto },
}

#[uniffi::remote(Enum)]
pub enum FilesOnto {
    Calendar,
    ContactsList,
}

#[uniffi::remote(Enum)]
pub enum DropOnto {
    Grid { at: String },
    Field { field: RecipientField },
    Composer,
    NewMessage,
    Place { key: String },
    Calendar { calendar: String },
    AddPeople { key: String },
    TokenField { composer: u64, field: RecipientField },
    Contacts { key: String },
}

#[uniffi::remote(Enum)]
pub enum DragAnswer {
    Out { carried: Vec<String>, files: Vec<String>, text: String, title: String, badge: Option<String>, refused: Option<String> },
    File { name: String },
    Over { words: String, refused: bool },
    Ghost { words: String, start: String, end: String, all_day: bool },
    Dropped { then: DropThen },
    Refused { words: String },
}

#[uniffi::remote(Enum)]
pub enum DropThen {
    Tokens { field: RecipientField, text: String },
    Attach { names: Vec<String>, sizes: Vec<u64>, text: Option<String>, said: String },
    Route { route: Route },
    Done { said: String },
    People { text: String },
    Move { composer: u64, field: RecipientField, at: u32, to: RecipientField },
}

#[uniffi::remote(Enum)]
pub enum ShareEdit {
    Invite { emails: String, access: String },
    Access { person: String, access: String },
    Stop { person: String },
    MakeLink { access: String, label: String },
    Label { link: String, label: String },
    DeleteLink { link: String },
    LinkAccess { access: String },
}

#[uniffi::remote(Enum)]
pub enum SheetEdit {
    Set { field: String, value: String },
    AddReminder { field: String },
    RemoveReminder { field: String, at: u32 },
    SetReminder { field: String, at: u32, value: String, email: bool },
    AddTime { field: String },
    RemoveTime { field: String, at: u32 },
    SetTime { field: String, at: u32, day: String, from: String, to: String },
}

#[uniffi::remote(Record)]
pub struct CalendarSheet {
    pub session: u64,
    pub title: String,
    pub about: String,
    pub action: String,
    pub cancel: String,
    pub fields: Vec<SheetField>,
    pub banner: Option<String>,
    pub ready: bool,
}

#[uniffi::remote(Record)]
pub struct SheetField {
    pub key: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub value: String,
    pub enabled: bool,
    pub limit: u32,
    pub choices: Vec<SheetChoice>,
    pub search: bool,
    pub reminders: Vec<SheetReminder>,
    pub kinds: Vec<SheetChoice>,
    pub add: String,
    pub remove: String,
    pub times: Option<SheetTimes>,
}

#[uniffi::remote(Record)]
pub struct SheetTimes {
    pub days: Vec<SheetChoice>,
    pub starts: Vec<SheetChoice>,
    pub ends: Vec<SheetChoice>,
    pub rows: Vec<SheetTime>,
    pub add: String,
    pub remove: String,
    pub to: String,
    pub day: String,
    pub from: String,
}

#[uniffi::remote(Record)]
pub struct SheetTime {
    pub day: String,
    pub from: String,
    pub to: String,
    pub said: String,
}

#[uniffi::remote(Record)]
pub struct SheetChoice {
    pub value: String,
    pub words: String,
}

#[uniffi::remote(Record)]
pub struct SheetReminder {
    pub value: String,
    pub email: bool,
    pub choices: Vec<SheetChoice>,
    pub said: String,
}

#[uniffi::remote(Record)]
pub struct CalendarJob {
    pub session: u64,
    pub title: String,
    pub words: String,
    pub lines: Vec<String>,
    pub done: u64,
    pub total: u64,
    pub running: bool,
    pub close: String,
    pub save: String,
    pub file: String,
    pub said: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum EventEdit {
    Title { text: String },
    Place { text: String },
    Notes { text: String },
    When { all_day: bool, start: String, end: String },
    Calendar { calendar: String },
    Zone { start: String, end: String },
    Repeat { choice: String },
    Custom { chosen: RepeatChosen },
    AddPeople { text: String },
    RemovePerson { email: String },
    AddReminder,
    RemoveReminder { at: u32 },
    SetReminder { at: u32, value: String, email: bool },
    CalendarReminders,
}

#[uniffi::remote(Enum)]
pub enum CalendarAnswer {
    Pane { pane: EventPane },
    Reminder { pane: ReminderPane, said: Option<String>, undo: bool },
    NewCard { card: NewCard },
    Done { said: String, undo: bool, key: Option<String>, seconds: u32 },
    Held { held: HeldBar },
    Ask { heading: String, choices: Vec<PaneAct> },
    Refused { words: String, retry: bool },
    Nothing,
    Sheet { sheet: CalendarSheet },
    Copied { text: String, said: String },
    Confirm { question: Question, link: Option<String>, said: Option<String>, details: Vec<String> },
    Job { job: CalendarJob },
    File { name: String, said: String },
    Invitations { invitations: Invitations },
    Note { state: NoteState },
    Busy { people: Vec<BusyPerson>, find: Option<FindTime> },
    Show { app: String, route: Route },
    Repeat { page: RepeatPage },
    Slot { chosen: Option<ChosenTime> },
    Share { sheet: ShareSheet, said: Option<String>, copy: Option<String> },
}

#[uniffi::remote(Record)]
pub struct Tint {
    pub edge: String,
    pub fill: u32,
    pub hover: u32,
    pub past_fill: u32,
    pub past_hover: u32,
    pub ink: String,
    pub ground: String,
    pub selected: String,
    pub selected_ink: String,
}

#[uniffi::remote(Record)]
pub struct TileFont {
    pub title: u32,
    pub time: u32,
}

#[uniffi::remote(Record)]
pub struct MonthRoom {
    pub room: u32,
    pub bar: u32,
    pub dot: u32,
}

#[uniffi::remote(Record)]
pub struct DayCell {
    pub date: String,
    pub number: String,
    pub states: Vec<String>,
    pub heat: u8,
    pub spoken: String,
}

#[uniffi::remote(Record)]
pub struct Page {
    pub kind: Option<String>,
    pub title: Option<String>,
    pub words: String,
    pub offers: Vec<Offer>,
}

#[uniffi::remote(Record)]
pub struct Offer {
    pub title: String,
    pub command: Option<String>,
    pub act: Option<String>,
    pub destructive: bool,
    pub suggested: bool,
    pub asks: Option<Question>,
}

#[uniffi::remote(Record)]
pub struct Question {
    pub title: String,
    pub words: String,
    pub confirm: String,
    pub cancel: String,
    pub destructive: bool,
}

#[uniffi::remote(Record)]
pub struct AccountRow {
    pub key: String,
    pub label: String,
    pub address: Option<String>,
    pub tint: Option<String>,
    pub standing: Standing,
}

#[uniffi::remote(Enum)]
pub enum Standing {
    Open { notice: Option<NoticeRow> },
    SignedOut { words: String },
}

#[uniffi::remote(Record)]
pub struct NoticeRow {
    pub kind: String,
    pub words: String,
    pub problem: Option<String>,
    pub offer: Option<String>,
    pub holds: bool,
    pub rank: u8,
}

#[uniffi::remote(Record)]
pub struct PlaceRow {
    pub key: String,
    pub parent: Option<String>,
    pub kind: String,
    pub name: String,
    pub count: u64,
    pub account: Option<String>,
    pub id: Option<u64>,
    pub colour: Option<String>,
    pub opens: Option<String>,
    pub detail: Option<String>,
    pub spoken: Option<String>,
    pub tip: Option<String>,
    pub favorite: Option<u8>,
    pub open: Option<bool>,
    pub route: Option<Route>,
}

#[uniffi::remote(Enum)]
pub enum Naming {
    Folder,
    Label,
    Subfolder,
    Rename,
}

#[uniffi::remote(Enum)]
pub enum PlaceAct {
    MarkAllRead,
    Create { what: Naming, name: String },
    Rename { name: String },
    Colour { hex: String },
    Delete,
    Empty,
    Move { parent: Option<u64> },
    Favorite,
    Unfavorite,
    FavoriteAt { at: u32 },
    Hide,
    Show,
    More { open: bool },
    FolderColoursOff { account: String },
    Undo,
}

#[uniffi::remote(Enum)]
pub enum PlaceRequest {
    Menu { key: String },
    Prompt { key: String, what: Naming },
    Name { key: String, what: Naming, name: String },
    Parents { key: String },
    Ask { key: String, act: PlaceAct },
    Do { key: String, act: PlaceAct },
}

#[uniffi::remote(Enum)]
pub enum PlaceAnswer {
    Menu { sections: Vec<Vec<PlaceItem>> },
    Prompt { prompt: NamePrompt },
    Name { ok: bool, words: String },
    Parents { heading: String, words: String, choices: Vec<ParentChoice>, current: u32, confirm: String, cancel: String },
    Ask { question: Option<Question>, said: Option<String> },
    Done { said: Option<String>, undo: Option<PlaceAct> },
    Refused { words: String },
}

#[uniffi::remote(Record)]
pub struct PlaceItem {
    pub title: String,
    pub enabled: bool,
    pub then: PlaceThen,
}

#[uniffi::remote(Enum)]
pub enum PlaceThen {
    Do { act: PlaceAct },
    Ask { act: PlaceAct },
    Name { what: Naming },
    Parents,
    Colours { menu: ColourMenu },
}

#[uniffi::remote(Record)]
pub struct ColourMenu {
    pub note: Option<String>,
    pub swatches: Vec<Swatch>,
}

#[uniffi::remote(Record)]
pub struct Swatch {
    pub name: String,
    pub hex: String,
    pub current: bool,
}

#[uniffi::remote(Record)]
pub struct NamePrompt {
    pub heading: String,
    pub words: String,
    pub initial: String,
    pub button: String,
}

#[uniffi::remote(Record)]
pub struct ParentChoice {
    pub id: Option<u64>,
    pub words: String,
}

#[uniffi::remote(Record)]
pub struct SidebarRow {
    pub key: String,
    pub kind: String,
    pub name: String,
    pub count: Option<u64>,
    pub account: Option<String>,
    pub colour: Option<String>,
    pub menu: Vec<String>,
    pub settings: Option<String>,
    pub open_at_first: Option<bool>,
}

#[uniffi::remote(Record)]
pub struct ContactRow {
    pub key: String,
    pub kind: String,
    pub account: String,
    pub id: u64,
    pub heading: String,
    pub title: String,
    pub detail: Option<String>,
    pub whose: Option<String>,
    pub spoken: String,
    pub initials: Option<String>,
    pub menu: Vec<String>,
}

#[uniffi::remote(Record)]
pub struct CardRow {
    pub key: String,
    pub kind: String,
    pub section: String,
    pub label: String,
    pub value: String,
    pub detail: Option<String>,
    pub acts: Vec<String>,
    pub helps: Vec<String>,
    pub link: Option<String>,
    pub group: Option<String>,
    pub initials: Option<String>,
    pub whose: Option<String>,
    pub picture: Option<String>,
    pub dimmed: bool,
    pub address: Option<String>,
    pub on: Option<bool>,
    pub route: Option<Route>,
}

#[uniffi::remote(Enum)]
pub enum ListOrder {
    FirstName,
    Surname,
}

#[uniffi::remote(Enum)]
pub enum NameStyle {
    FirstLast,
    LastFirst,
}

#[uniffi::remote(Record)]
pub struct ContactForm {
    pub name: String,
    pub prefix: String,
    pub first: String,
    pub middle: String,
    pub last: String,
    pub suffix: String,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    pub addresses: Vec<AddressForm>,
    pub birthday: String,
    pub title: String,
    pub role: String,
    pub organization: String,
    pub department: String,
    pub more_organizations: Vec<OrganizationForm>,
    pub notes: String,
    pub nicknames: Vec<String>,
    pub websites: Vec<String>,
    pub anniversary: String,
    pub gender: String,
    pub languages: Vec<String>,
    pub time_zones: Vec<String>,
    pub picture: Option<String>,
}

#[uniffi::remote(Record)]
pub struct AddressForm {
    pub street: String,
    pub postal_code: String,
    pub city: String,
    pub region: String,
    pub country: String,
}

#[uniffi::remote(Record)]
pub struct OrganizationForm {
    pub name: String,
    pub department: String,
}

#[uniffi::remote(Record)]
pub struct ContactsAccount {
    pub user_id: String,
    pub label: String,
}

#[uniffi::remote(Record)]
pub struct ContactsWords {
    pub window: String,
    pub search: String,
    pub add: String,
    pub new_contact: String,
    pub new_group: String,
    pub edit: String,
    pub done: String,
    pub cancel: String,
    pub save: String,
    pub ok: String,
    pub undo: String,
    pub try_again: String,
    pub stop: String,
    pub stopping: String,
    pub merge: String,
    pub merge_all: String,
    pub no_contact_selected: String,
    pub bring_in: String,
    pub delete_own: String,
    pub form: ContactsFormWords,
    pub commands: Vec<MenuItem>,
}

#[uniffi::remote(Record)]
pub struct ContactsFormWords {
    pub account: String,
    pub name: String,
    pub name_parts: String,
    pub prefix: String,
    pub first: String,
    pub middle: String,
    pub last: String,
    pub suffix: String,
    pub email: String,
    pub add_email: String,
    pub phone: String,
    pub add_phone: String,
    pub address: String,
    pub street: String,
    pub postal_code: String,
    pub city: String,
    pub region: String,
    pub country: String,
    pub add_address: String,
    pub remove_address: String,
    pub work: String,
    pub job_title: String,
    pub role: String,
    pub company: String,
    pub department: String,
    pub dates: String,
    pub birthday: String,
    pub birthday_prompt: String,
    pub anniversary: String,
    pub website: String,
    pub add_website: String,
    pub other: String,
    pub nickname: String,
    pub add_nickname: String,
    pub gender: String,
    pub language: String,
    pub add_language: String,
    pub time_zone: String,
    pub add_time_zone: String,
    pub notes: String,
    pub remove: String,
    pub choose_photo: String,
    pub remove_photo: String,
}

#[uniffi::remote(Record)]
pub struct GroupColour {
    pub words: String,
    pub hex: String,
}

#[uniffi::remote(Enum)]
pub enum ContactsRequest {
    Form { key: Option<String>, account: Option<String> },
    AddAddress { key: String, address: String },
    Save { account: String, id: Option<u64>, shown: ContactForm, typed: ContactForm },
    Delete { keys: Vec<String>, asked: bool, style: NameStyle },
    SetGroup { key: String, group: String, member: bool },
    GroupForm { group: Option<String>, account: Option<String> },
    SaveGroup { group: Option<String>, account: Option<String>, name: String, color: String },
    DeleteGroup { group: String, asked: bool },
    Undo { anyway: bool },
    NewFrom { name: String, address: String, pasted: Option<String>, account: Option<String> },
    Paste { text: String, form: ContactForm },
    Pictures { keys: Vec<String> },
    SenderPictures { keys: Vec<String>, dark: bool },
    Groups { keys: Vec<String>, style: NameStyle },
    AddToGroup { keys: Vec<String>, group: String },
    Duplicates,
    Merge { sets: Vec<Vec<String>>, asked: bool, style: NameStyle },
    Share { key: String },
    Encryption { key: String, address: String, change: EncryptionAsk },
    ExportName { keys: Vec<String> },
    Export { keys: Vec<String>, file: String },
    ImportRead { files: Vec<ImportFile>, hint: Option<String> },
    ImportRun { session: u64, account: String },
    ImportStop { session: u64, account: String },
    ImportCancel { session: u64 },
    Words,
    Menu { keys: Vec<String> },
    OnlyIn { keys: Vec<String>, delete: bool, asked: bool },
    Onto { carried: Vec<String>, onto: String, modifier: DragModifier },
}

#[uniffi::remote(Record)]
pub struct ImportFile {
    pub name: String,
    pub length: u64,
    pub unreadable: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum EncryptionAsk {
    PinKey,
    RemoveKey { fingerprint: String },
    Encrypt { on: bool },
    Sign { on: bool },
    Scheme { mime: bool },
}

#[uniffi::remote(Record)]
pub struct Note {
    pub title: String,
    pub words: String,
}

#[uniffi::remote(Record)]
pub struct KeyedPicture {
    pub key: String,
    pub picture: String,
}

#[uniffi::remote(Record)]
pub struct SenderPictureRow {
    pub key: String,
    pub picture: Option<String>,
    pub verified: bool,
    pub lookalike: Option<String>,
}

#[uniffi::remote(Record)]
pub struct GroupChoice {
    pub key: String,
    pub name: String,
    pub colour: String,
    pub members: u64,
}

#[uniffi::remote(Record)]
pub struct DuplicateSet {
    pub keys: Vec<String>,
    pub name: String,
    pub others: String,
    pub whose: Option<String>,
}

#[uniffi::remote(Record)]
pub struct CalendarFacts {
    pub view: CalendarView,
    pub date: String,
    pub sidebar: bool,
    pub day_first: bool,
    pub selected: Option<String>,
}

#[uniffi::remote(Record)]
pub struct ContactsFacts {
    pub selection: Vec<String>,
    pub place: String,
    pub sidebar: bool,
    pub editing: bool,
    pub order: ListOrder,
    pub style: NameStyle,
}

#[uniffi::remote(Enum)]
pub enum ContactsAnswer {
    Form { account: String, id: Option<u64>, title: String, form: ContactForm, accounts: Vec<ContactsAccount>, note: Option<String>, paste: Option<Note> },
    GroupForm { account: String, title: String, name: String, color: String, colours: Vec<GroupColour> },
    Done { said: String, key: Option<String>, undo: bool },
    Unchanged,
    Ask { question: Question },
    Refused { words: String, retry: bool },
    Pasted { form: ContactForm },
    Pictures { found: Vec<KeyedPicture> },
    SenderPictures { found: Vec<SenderPictureRow> },
    Groups { title: String, words: String, groups: Vec<GroupChoice> },
    Duplicates { title: String, words: String, sets: Vec<DuplicateSet>, empty: Option<Note> },
    Shared { name: String, label: String, caption: String, side: u32, dark: Vec<bool>, note: Option<Note> },
    ExportName { name: String, count: u64 },
    Exported { count: u64, said: Option<String>, told: Option<Note> },
    ImportAsk { session: u64, question: Question, accounts: Vec<ContactsAccount> },
    ImportNothing { note: Note },
    ImportProgress { done: u64, of: u64, words: String },
    ImportEnded { said: String, key: Option<String>, undo: bool, offer: Option<Question>, told: Option<Note>, retry: bool },
    Words { words: ContactsWords },
    Menu { menu: Vec<String>, selected: String },
}

#[uniffi::remote(Record)]
pub struct FrameRow {
    pub key: String,
    pub on: bool,
    pub text: String,
    pub words: String,
}

#[uniffi::remote(Enum)]
pub enum KeptRequest {
    Mail { list: Option<String>, shown: Option<String> },
    Calendar { view: CalendarView, date: String },
    Contacts { group: Option<String>, contact: Option<String> },
}

#[uniffi::remote(Record)]
pub struct PageRow {
    pub key: String,
    pub page: Page,
}

#[uniffi::remote(Record)]
pub struct MenuRow {
    pub key: String,
    pub title: String,
    pub items: Vec<MenuItem>,
}

#[uniffi::remote(Record)]
pub struct MenuItem {
    pub title: String,
    pub key: Option<String>,
    pub command: Option<String>,
    pub act: Option<String>,
    pub account: Option<String>,
    pub served: bool,
    pub separator: bool,
    pub confirm: Option<Question>,
}

#[uniffi::remote(Record)]
pub struct Command {
    pub name: String,
    pub account: Option<String>,
    pub ids: Vec<u64>,
    pub threads: bool,
    pub place: Option<u64>,
    pub rows: Vec<String>,
    pub view: Option<u64>,
    pub to: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum Windows {
    InUse,
    Behind,
    Closed,
}

#[uniffi::remote(Enum)]
pub enum MailRow {
    Message(MessageLine),
    Note(NoteLine),
}

#[uniffi::remote(Record)]
pub struct MessageLine {
    pub key: String,
    pub account: String,
    pub id: u64,
    pub conversation: bool,
    pub place: u64,
    pub person: String,
    pub first: String,
    pub initials: String,
    pub address: Option<String>,
    pub subject: String,
    pub time: String,
    pub count: Option<u64>,
    pub unread: bool,
    pub starred: bool,
    pub attachments: bool,
    pub chips: Vec<Chip>,
    pub account_label: Option<String>,
    pub tint: Option<String>,
    pub hover: Vec<RowAct>,
    pub leading: Option<RowAct>,
    pub trailing: Option<RowAct>,
    pub spoken: String,
    pub found: Option<String>,
    pub preview: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Chip {
    pub name: String,
    pub colour: Option<String>,
}

#[uniffi::remote(Record)]
pub struct RowAct {
    pub title: String,
    pub command: String,
}

#[uniffi::remote(Record)]
pub struct NoteLine {
    pub key: String,
    pub kind: String,
    pub title: Option<String>,
    pub words: Option<String>,
    pub menu: Vec<ShapeChoice>,
    pub shaped: bool,
    pub metrics: Option<ListMetrics>,
    pub offers: Vec<Offer>,
}

#[uniffi::remote(Record)]
pub struct ListMetrics {
    pub row: i32,
    pub row_with_chips: i32,
    pub picture: i32,
    pub padding: i32,
    pub gap: i32,
    pub inset: i32,
    pub line: i32,
    pub mark: i32,
    pub preview: i32,
}

#[uniffi::remote(Record)]
pub struct ShapeChoice {
    pub title: String,
    pub command: String,
    pub to: Option<String>,
    pub checked: bool,
    pub heading: bool,
    pub separator: bool,
}

#[uniffi::remote(Record)]
pub struct ReadingRow {
    pub key: String,
    pub kind: String,
    pub title: Option<String>,
    pub words: Option<String>,
    pub offers: Vec<Offer>,
    pub spoken: Option<String>,
    pub unfolds: Vec<String>,
    pub message: Option<MessageCard>,
    pub zoom: Option<i32>,
    pub backgrounds: Option<Backgrounds>,
}

#[uniffi::remote(Record)]
pub struct Backgrounds {
    pub tooltip: String,
    pub choices: Vec<BackgroundChoice>,
}

#[uniffi::remote(Record)]
pub struct BackgroundChoice {
    pub key: String,
    pub title: String,
}

#[uniffi::remote(Record)]
pub struct LockShown {
    pub glyph: String,
    pub tone: String,
    pub words: String,
    pub spoken: String,
    pub detail: Option<String>,
    pub sender: String,
    pub key_heading: Option<String>,
    pub fingerprint: Option<String>,
    pub trusted: Option<String>,
    pub trust: Option<String>,
    pub badge: Option<BadgeShown>,
    pub pane_heading: String,
}

#[uniffi::remote(Record)]
pub struct BadgeShown {
    pub title: String,
    pub said: String,
}

#[uniffi::remote(Record)]
pub struct ShieldShown {
    pub filled: bool,
    pub count: String,
    pub accent: bool,
    pub title: String,
    pub spoken: String,
    pub description: Option<String>,
    pub turn_on: Option<String>,
    pub trackers: Option<ShieldGroup>,
    pub links: Option<ShieldGroup>,
    pub more: bool,
}

#[uniffi::remote(Record)]
pub struct ShieldGroup {
    pub title: String,
    pub rows: Vec<ShieldRow>,
}

#[uniffi::remote(Record)]
pub struct ShieldRow {
    pub title: String,
    pub detail: String,
    pub copy: Option<String>,
    pub copy_tip: Option<String>,
}

#[uniffi::remote(Record)]
pub struct MessageCard {
    pub key: String,
    pub account: String,
    pub id: u64,
    pub sender: String,
    pub initials: String,
    pub address: Option<String>,
    pub recipients: String,
    pub people: Vec<Person>,
    pub subject: String,
    pub time: String,
    pub spoken: String,
    pub unread: bool,
    pub starred: bool,
    pub draft: bool,
    pub opens: bool,
    pub newest: bool,
    pub folded_unread: bool,
    pub account_label: Option<String>,
    pub tint: Option<String>,
    pub answers: Vec<MenuItem>,
    pub reply_all_off: Option<String>,
    pub menu: Vec<MenuItem>,
    pub try_again: String,
    pub kept_in: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Person {
    pub name: String,
    pub address: String,
    pub role: String,
}

#[uniffi::remote(Record)]
pub struct BodyShowing {
    pub quote: bool,
    pub remote: Option<bool>,
    pub embedded: Option<bool>,
    pub background: String,
    pub link_light: Option<String>,
    pub link_dark: Option<String>,
}

#[uniffi::remote(Record)]
pub struct BodyShown {
    pub lines: Vec<NoticeShown>,
    pub quote: Option<BodyOffer>,
    pub light: bool,
    pub on_window: bool,
    pub background: String,
    pub files_title: Option<String>,
    pub save_all: Option<String>,
    pub files: Vec<FileCard>,
}

#[uniffi::remote(Record)]
pub struct NoticeShown {
    pub words: String,
    pub offers: Vec<BodyOffer>,
}

#[uniffi::remote(Record)]
pub struct BodyOffer {
    pub title: String,
    pub act: String,
    pub showing: Option<BodyShowing>,
    pub command: Option<String>,
    pub asks: Option<Question>,
}

#[uniffi::remote(Record)]
pub struct FileCard {
    pub id: u64,
    pub name: String,
    pub mime: String,
    pub size: String,
    pub spoken: String,
    pub tooltip: String,
    pub save: String,
    pub open: String,
}

#[uniffi::remote(Enum)]
pub enum MeetingRequest {
    Open { account: Option<String>, href: String },
    Join { meeting: String, name: String, microphone: bool, camera: bool },
    Admit { meeting: String, request: String },
    Deny { meeting: String, request: String },
    Say { meeting: String, text: String },
    Mute { meeting: String, device: Device, muted: bool },
    Devices { meeting: String, kind: DeviceKind, found: Vec<Found> },
    Choose { meeting: String, kind: DeviceKind, id: Option<String> },
    Trouble { meeting: String, kind: DeviceKind, trouble: Option<Trouble> },
    Share { meeting: String, sharing: bool },
    Shared { meeting: String, report: ShareReport },
    Leave { meeting: String },
}

#[uniffi::remote(Enum)]
pub enum Device {
    Microphone,
    Camera,
}

#[uniffi::remote(Enum)]
pub enum DeviceKind {
    Microphone,
    Camera,
    Speakers,
}

#[uniffi::remote(Enum)]
pub enum Trouble {
    Refused,
    Missing,
    Failed,
}

#[uniffi::remote(Enum)]
pub enum ShareReport {
    Started,
    Ended,
    Cancelled,
    Refused,
    Failed,
}

#[uniffi::remote(Record)]
pub struct Found {
    pub id: String,
    pub name: String,
}

#[uniffi::remote(Record)]
pub struct DevicePicker {
    pub key: String,
    pub kind: DeviceKind,
    pub label: String,
    pub current: String,
    pub spoken: String,
    pub choices: Vec<DeviceChoice>,
}

#[uniffi::remote(Record)]
pub struct DeviceChoice {
    pub id: Option<String>,
    pub name: String,
    pub current: bool,
    pub spoken: String,
}

#[uniffi::remote(Record)]
pub struct Problem {
    pub key: String,
    pub words: String,
}

#[uniffi::remote(Record)]
pub struct MeetingScreen {
    pub key: String,
    pub id: String,
    pub name: String,
    pub me: bool,
    pub stop: Option<String>,
    pub spoken: String,
}

#[uniffi::remote(Enum)]
pub enum MeetingAnswer {
    Opened { meeting: String },
    Done,
    Refused { words: String },
}

#[uniffi::remote(Enum)]
pub enum MeetingRow {
    Head(MeetingHead),
    Lobby(Lobby),
    Waiting(Waiting),
    Note(MeetingNote),
    Device(DevicePicker),
    Problem(Problem),
    Asking(Asking),
    Screen(MeetingScreen),
    Person(MeetingPerson),
    Line(ChatLine),
}

#[uniffi::remote(Record)]
pub struct MeetingHead {
    pub title: String,
    pub beta: String,
    pub status: String,
    pub joined: bool,
    pub leave: Option<String>,
    pub chat: String,
    pub chat_placeholder: String,
    pub microphone: String,
    pub camera: String,
    pub microphone_on: bool,
    pub camera_on: bool,
    pub share: String,
    pub share_on: bool,
    pub share_busy: bool,
}

#[uniffi::remote(Record)]
pub struct Lobby {
    pub who: String,
    pub waiting_room: Option<String>,
    pub locked: Option<String>,
    pub name_label: String,
    pub name: String,
    pub microphone: String,
    pub camera: String,
    pub join: String,
    pub encrypted: String,
}

#[uniffi::remote(Record)]
pub struct Waiting {
    pub words: String,
    pub cancel: String,
}

#[uniffi::remote(Record)]
pub struct MeetingNote {
    pub title: String,
    pub words: String,
    pub close: String,
}

#[uniffi::remote(Record)]
pub struct Asking {
    pub key: String,
    pub request: String,
    pub words: String,
    pub admit: String,
    pub deny: String,
    pub admit_spoken: String,
    pub deny_spoken: String,
}

#[uniffi::remote(Record)]
pub struct MeetingPerson {
    pub key: String,
    pub id: String,
    pub name: String,
    pub tag: String,
    pub me: bool,
    pub microphone_on: bool,
    pub camera_on: bool,
    pub speaking: bool,
    pub spoken: String,
}

#[uniffi::remote(Record)]
pub struct ChatLine {
    pub key: String,
    pub from: String,
    pub time: String,
    pub text: String,
    pub mine: bool,
    pub state: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum LinkOpening {
    Open { href: String, failed: String },
    OpenWith { href: String, app: String, failed: String },
    Ask { href: String, title: String, words: String, before: String, host: String, after: String, cancel: String, copy: String, open: String },
    Refused { href: String, words: String, copy: String },
    Meeting { account: Option<String>, href: String },
}

#[uniffi::remote(Enum)]
pub enum ReadingAnswer {
    Body { body: BodyShown },
    Picture { mime: String, name: Option<String> },
    File { name: String, mime: String, asks: Option<Question> },
    Text { title: String },
    Link { opening: LinkOpening },
    Done { said: Option<String> },
    Refused { words: String, retry: bool },
    Invitation { card: Option<InvitationCard>, line: Option<String> },
    InvitationHeld { said: String, seconds: u32, hold: u64, card: InvitationCard },
    InvitationNote { count: String, ready: bool },
    InvitationSettled { outcome: Settled, card: InvitationCard, said: Option<String> },
    Lock { lock: LockShown },
    Trusted { said: String, undo: String, token: u64 },
    Shield { shield: ShieldShown },
    Print { title: String },
    Asks { question: Question },
    PersonLists { rows: Vec<CardRow> },
}

#[uniffi::remote(Record)]
pub struct InvitationCard {
    pub message: u64,
    pub title: String,
    pub spoken: String,
    pub when: String,
    pub there: Option<String>,
    pub strip: Option<DayStrip>,
    pub meet: Option<MeetLine>,
    pub place: Option<String>,
    pub organiser: String,
    pub calendar: Option<String>,
    pub calendar_colour: Option<String>,
    pub state: Option<String>,
    pub changed: Option<String>,
    pub given: Option<String>,
    pub answers_label: String,
    pub answers: Vec<PaneAct>,
    pub note: Option<NoteField>,
    pub remove: Option<PaneAct>,
    pub remove_tip: Option<String>,
    pub removed: Option<String>,
    pub show: Option<PaneAct>,
    pub show_route: Option<Route>,
    pub undo: String,
    pub try_again: String,
    pub answering: bool,
}

#[uniffi::remote(Record)]
pub struct MeetLine {
    pub service: String,
    pub join: String,
    pub mark: String,
    pub prominent: bool,
    pub soon: Option<String>,
    pub href: String,
}

#[uniffi::remote(Record)]
pub struct DayStrip {
    pub from: String,
    pub to: String,
    pub hours: Vec<u32>,
    pub blocks: Vec<StripBlock>,
    pub own_start: u32,
    pub own_end: u32,
    pub words: String,
    pub clash: bool,
    pub spoken: String,
}

#[uniffi::remote(Record)]
pub struct StripBlock {
    pub colour: String,
    pub start: u32,
    pub end: u32,
    pub clash: bool,
}

#[uniffi::remote(Enum)]
pub enum Settled {
    Sent,
    Undone,
    Replaced,
    Refused,
}

/// What a conversation view asks of one of its messages (`cera_wire::messages::ReadingRequest`, its view the
/// [`OpenView`]'s).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ReadingAsk {
    Body { message: u64, showing: BodyShowing },
    Picture { message: u64, url: String },
    File { message: u64, file: u64 },
    /// A file for Quick Look: as `File`, but one over the preview's size is refused in the preview's words.
    Preview { message: u64, file: u64 },
    Text { message: u64, original: bool },
    Link { message: u64, href: String },
    EditScheduled { message: u64 },
    Unsubscribe { message: u64 },
    ReadReceipt { message: u64 },
    Invitation { message: u64, afresh: bool },
    InvitationAnswer { message: u64, answer: String },
    /// [`Self::InvitationAnswer`] with Reply with a Note's words, which go to every participant with the answer.
    InvitationAnswerNoted { message: u64, answer: String, note: String },
    /// Reply with a Note's field as typed: [`ReadingAnswer::InvitationNote`], the store read only.
    InvitationNote { message: u64, note: String, answer: Option<String> },
    InvitationSettle { message: u64, hold: u64 },
    InvitationUndo { message: u64, hold: u64 },
    InvitationRemove { message: u64 },
    Lock { message: u64 },
    TrustKey { message: u64 },
    UntrustKey { message: u64, token: u64 },
    Shield { message: u64, wait: bool },
    Background { message: u64, background: String },
    Print { message: u64 },
    SaveAsFile { message: u64, confirmed: bool },
    Sender { message: u64, act: String, confirmed: bool },
    PersonLists { message: u64, address: String },
}

impl ReadingAsk {
    fn on(self, view: u64) -> ReadingRequest {
        match self {
            Self::Body { message, showing } => ReadingRequest::Body { view, message, showing },
            Self::Picture { message, url } => ReadingRequest::Picture { view, message, url },
            Self::File { message, file } => ReadingRequest::File { view, message, file, preview: false },
            Self::Preview { message, file } => ReadingRequest::File { view, message, file, preview: true },
            Self::Text { message, original } => ReadingRequest::Text { view, message, original },
            Self::Link { message, href } => ReadingRequest::Link { view, message, href },
            Self::EditScheduled { message } => ReadingRequest::EditScheduled { view, message },
            Self::Unsubscribe { message } => ReadingRequest::Unsubscribe { view, message },
            Self::ReadReceipt { message } => ReadingRequest::ReadReceipt { view, message },
            Self::Invitation { message, afresh } => ReadingRequest::Invitation { view, message, afresh },
            Self::InvitationAnswer { message, answer } => ReadingRequest::InvitationAnswer { view, message, answer, note: None },
            Self::InvitationAnswerNoted { message, answer, note } => ReadingRequest::InvitationAnswer { view, message, answer, note: Some(note) },
            Self::InvitationNote { message, note, answer } => ReadingRequest::InvitationNote { view, message, note, answer },
            Self::InvitationSettle { message, hold } => ReadingRequest::InvitationSettle { view, message, hold },
            Self::InvitationUndo { message, hold } => ReadingRequest::InvitationUndo { view, message, hold },
            Self::InvitationRemove { message } => ReadingRequest::InvitationRemove { view, message },
            Self::Lock { message } => ReadingRequest::Lock { view, message },
            Self::TrustKey { message } => ReadingRequest::TrustKey { view, message },
            Self::UntrustKey { message, token } => ReadingRequest::UntrustKey { view, message, token },
            Self::Shield { message, wait } => ReadingRequest::Shield { view, message, wait },
            Self::Background { message, background } => ReadingRequest::Background { view, message, background },
            Self::Print { message } => ReadingRequest::Print { view, message },
            Self::SaveAsFile { message, confirmed } => ReadingRequest::SaveAsFile { view, message, confirmed },
            Self::Sender { message, act, confirmed } => ReadingRequest::Sender { view, message, act, confirmed },
            Self::PersonLists { message, address } => ReadingRequest::PersonLists { view, message, address },
        }
    }
}

/// A picture of a composer's text: empty where the core has none.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ComposerPicture {
    pub mime: String,
    pub most: u32,
    pub data: Vec<u8>,
}

/// The core's answer to a [`ReadingAsk`], with what it carries: a body's HTML, a picture's or a file's bytes, a
/// message's text.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ReadingReply {
    pub answer: ReadingAnswer,
    pub tail: Vec<u8>,
}

#[uniffi::remote(Record)]
pub struct Selection {
    pub on: Vec<String>,
    pub off: Vec<String>,
    pub hidden: Vec<String>,
    pub menu: Vec<MenuItem>,
    pub several: Option<SeveralSelected>,
}

#[uniffi::remote(Record)]
pub struct SeveralSelected {
    pub title: String,
    pub actions: Vec<MenuItem>,
}

#[uniffi::remote(Record)]
pub struct SettingsFound {
    pub key: String,
    pub page: String,
    pub title: String,
    pub place: String,
    pub target: String,
}

#[uniffi::remote(Record)]
pub struct SettingsRow {
    pub key: String,
    pub page: String,
    pub head: bool,
    pub group: String,
    pub title: String,
    pub setting: String,
    pub meaning: String,
    pub proton: Option<String>,
    pub mark: Option<String>,
    pub slots: Vec<Slot>,
}

#[uniffi::remote(Record)]
pub struct Slot {
    pub account: Option<String>,
    pub label: Option<String>,
    pub control: Control,
}

#[uniffi::remote(Record)]
pub struct Choice {
    pub key: String,
    pub title: String,
}

#[uniffi::remote(Enum)]
pub enum Control {
    Switch { on: bool, words: Option<String> },
    Choice { options: Vec<Choice>, selected: String },
    Stepper { value: i64, min: i64, max: i64, step: i64, unit: String },
    Text { value: String, placeholder: String },
    Button { title: String, act: Option<String>, url: Option<String>, words: Option<String>, destructive: bool, asks: Option<Question> },
    Note { words: String },
    Hotkey { key: String, words: String },
    Pictures { options: Vec<ChoicePicture>, selected: String },
    Area { value: String, placeholder: String, mono: bool },
    Date { value: String },
    Menu { title: String, items: Vec<MenuAct> },
    Zone { zone: String, words: String, change: String },
    Drawing { main: AccountBox, followers: Vec<AccountBox>, arrow: String, arrow_shown: bool },
}

#[uniffi::remote(Record)]
pub struct AccountBox {
    pub name: String,
    pub tag: Option<String>,
    pub detail: String,
}

#[uniffi::remote(Record)]
pub struct MenuAct {
    pub title: String,
    pub setting: String,
    pub act: Option<String>,
    pub enabled: bool,
    pub destructive: bool,
    pub asks: Option<Question>,
    pub separator: bool,
}

#[uniffi::remote(Record)]
pub struct ChoicePicture {
    pub key: String,
    pub title: String,
    pub image: String,
    pub dev_image: String,
}

#[uniffi::remote(Enum)]
pub enum Value {
    Switch(bool),
    Choice(String),
    Number(i64),
    Text(String),
    Press,
}

/// A change of one setting, by the row's setting name (`cera_wire::messages::Change`).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SettingChange {
    pub setting: String,
    pub account: Option<String>,
    pub value: Value,
}

impl From<SettingChange> for Change {
    fn from(change: SettingChange) -> Self {
        Change { setting: change.setting, account: change.account, value: change.value }
    }
}

#[uniffi::remote(Enum)]
pub enum Needs {
    Window,
    Composer,
}

#[uniffi::remote(Enum)]
pub enum Route {
    Present,
    ShowPlace { key: String },
    ShowRow { key: String },
    GoTo { outside: bool },
    Quit,
    Inbox,
    Message { account: String, id: u64 },
    Reply { account: String, id: u64 },
    Event { account: String, calendar: String, event: String, start: i64, all_day: bool },
    Tomorrow,
    ShowDay { view: CalendarView, date: String },
    Invitations,
    NewMessageTo { account: String, to: Vec<String>, subject: String },
    NewEventWith { name: String, address: String, account: Option<String> },
    NewEventFromMessage { account: String, id: u64 },
    NewMessage,
    NewEvent,
    NewContact,
    AddToContacts { name: String, address: String, account: Option<String> },
    OpenDraft { account: String, id: u64 },
    ShowContact { card: String, edit: bool },
    AddAddressTo { card: String, address: String },
    SignIn { account: String },
    Settings,
    Search { query: SearchQuery },
    Found { key: String },
    Meeting { account: Option<String>, href: String },
}

// The composer's (cera_wire::composer).

#[uniffi::remote(Enum)]
pub enum ComposerOpening {
    New { account: Option<String>, to: Vec<String>, subject: String },
    Link { link: String },
    Share { title: String, text: String, link: String },
    Reply { account: String, id: u64, how: String },
    Draft { account: String, id: u64 },
}

#[uniffi::remote(Enum)]
pub enum RecipientField {
    To,
    Cc,
    Bcc,
}

#[uniffi::remote(Record)]
pub struct TextRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub link: Option<String>,
    pub brk: bool,
    pub picture: Option<String>,
}

#[uniffi::remote(Record)]
pub struct TextLine {
    pub kind: String,
    pub ordered: bool,
    pub depth: u8,
    pub quote: u8,
    pub style: Option<String>,
    pub kept: Option<u32>,
    pub kept_kind: Option<String>,
    pub kept_text: String,
    pub runs: Vec<TextRun>,
    pub marker: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Written {
    pub subject: String,
    pub lines: Vec<TextLine>,
}

#[uniffi::remote(Record)]
pub struct RecipientToken {
    pub title: String,
    pub tip: String,
    pub spoken: String,
    pub look: String,
    pub email: Option<String>,
    pub menu: Vec<ComposerOffer>,
    pub copy: String,
}

#[uniffi::remote(Record)]
pub struct FieldTokens {
    pub field: RecipientField,
    pub tokens: Vec<RecipientToken>,
}

#[uniffi::remote(Record)]
pub struct SenderRow {
    pub account: String,
    pub email: String,
    pub shown: String,
    pub group: Option<String>,
}

#[uniffi::remote(Record)]
pub struct ComposerFile {
    pub id: u64,
    pub name: String,
    pub size: String,
    pub look: String,
    pub tip: Option<String>,
    pub public_key: bool,
    pub title: String,
    pub spoken: String,
}

#[uniffi::remote(Record)]
pub struct ComposerOffer {
    pub words: String,
    pub act: String,
    pub target: Option<String>,
    pub section: u32,
    pub checked: bool,
}

#[uniffi::remote(Record)]
pub struct ComposerState {
    pub title: String,
    pub window_title: String,
    pub subject: String,
    pub draft: Option<u64>,
    pub account: String,
    pub sender: String,
    pub senders: Vec<SenderRow>,
    pub fields: Vec<FieldTokens>,
    pub saved: String,
    pub problem: bool,
    pub can_send: bool,
    pub send_tip: String,
    pub schedule: Vec<ComposerOffer>,
    pub expiration: Vec<ComposerOffer>,
    pub expiry_button: Option<String>,
    pub expiry_line: Option<String>,
    pub password: bool,
    pub password_line: Option<String>,
    pub password_tip: String,
    pub password_about: String,
    pub files: Vec<ComposerFile>,
    pub plain: bool,
    pub menu: Vec<ComposerOffer>,
}

#[uniffi::remote(Record)]
pub struct RecipientRow {
    pub title: String,
    pub detail: Option<String>,
    pub kind: String,
    pub initials: Option<String>,
    pub picture: Option<String>,
    pub spoken: String,
}

#[uniffi::remote(Record)]
pub struct MentionRow {
    pub title: String,
    pub detail: Option<String>,
    pub kind: String,
    pub note: Option<String>,
    pub initials: Option<String>,
    pub picture: Option<String>,
    pub spoken: String,
    pub text: String,
    pub link: String,
}

#[uniffi::remote(Record)]
pub struct TimePicking {
    pub purpose: String,
    pub heading: String,
    pub accept: String,
    pub suggested: u64,
}

#[uniffi::remote(Enum)]
pub enum ComposerRequest {
    Open { how: ComposerOpening },
    Save { composer: u64, written: Written },
    Type { composer: u64, field: RecipientField, text: String },
    Mention { composer: u64, query: String },
    Backspace { text: String, link: Option<String> },
    Mentions { composer: u64, written: Written },
    Escape { composer: u64, in_window: bool, written: Written },
    Take { composer: u64, field: RecipientField, text: String, at: u32 },
    Finish { composer: u64, field: RecipientField, text: String },
    Remove { composer: u64, field: RecipientField, at: u32, edit: bool },
    Move { composer: u64, field: RecipientField, at: u32, to: RecipientField },
    From { composer: u64, account: String, email: String, written: Written },
    Password { composer: u64, password: String, again: String, hint: String, set: bool },
    RemovePassword { composer: u64 },
    Expire { composer: u64, key: String },
    RemoveExpiry { composer: u64 },
    Pick { composer: u64, purpose: String, at: u64 },
    Picked { composer: u64, purpose: String, at: u64, written: Written, anyway: bool },
    Send { composer: u64, schedule: Option<String>, written: Written, anyway: bool },
    Discard { composer: u64, written: Written },
    Close { composer: u64, written: Written, quiet: bool },
    Format { composer: u64, plain: bool, written: Written, anyway: bool },
    PublicKey { composer: u64, on: bool },
    ReadReceipt { composer: u64, on: bool },
    Attach { composer: u64, names: Vec<String>, sizes: Vec<u64>, inline: bool },
    Detach { composer: u64, file: u64 },
    Retry { composer: u64, file: u64 },
    BookingLink { composer: u64, page: String },
    FreeTimes { composer: u64 },
    FreeTimesWords { composer: u64, marked: Vec<Vec<bool>>, insert: bool },
    Markers { lines: Vec<TextLine> },
    Link { typed: String },
    Links { text: String },
    Picture { composer: u64, cid: String },
    ShowContact { composer: u64, field: RecipientField, at: u32 },
    Flight { key: u64, act: String },
}

#[uniffi::remote(Record)]
pub struct FreeWeek {
    pub title: String,
    pub note: String,
    pub accept: String,
    pub cancel: String,
    pub hours: Vec<String>,
    pub days: Vec<FreeDay>,
}

#[uniffi::remote(Record)]
pub struct FreeDay {
    pub heading: String,
    pub cells: Vec<FreeCell>,
}

#[uniffi::remote(Record)]
pub struct FreeCell {
    pub state: String,
    pub said: String,
    pub said_marked: String,
}

#[uniffi::remote(Enum)]
pub enum ComposerAnswer {
    Opened { composer: u64, state: ComposerState, lines: Vec<TextLine> },
    Done,
    Gone,
    Refused { words: String },
    Typed { text: Option<String>, rows: Vec<RecipientRow> },
    Mentioning { rows: Vec<MentionRow> },
    Escaped { how: String },
    Body { lines: Vec<TextLine> },
    Asked { question: Question, other: Option<String>, other_act: Option<String> },
    Picking { picking: TimePicking },
    Said { words: String, allowed: bool },
    Markers { markers: Vec<Option<String>> },
    Link { address: Option<String> },
    Links { found: Vec<LinkFound> },
    Kept { units: Option<u32> },
    Week { week: FreeWeek },
    Insert { runs: Vec<TextRun> },
    Picture { mime: String, most: u32 },
}

#[uniffi::remote(Record)]
pub struct Flight {
    pub key: u64,
    pub words: String,
    pub problem: bool,
    pub offers: Vec<FlightOffer>,
}

#[uniffi::remote(Record)]
pub struct FlightOffer {
    pub title: String,
    pub act: String,
}

#[uniffi::remote(Record)]
pub struct GoToRow {
    pub id: String,
    pub title: String,
    pub detail: Option<String>,
    pub kind: String,
    pub key: Option<String>,
    pub opens: bool,
    pub note: Option<String>,
    pub held: bool,
    pub initials: Option<String>,
    pub spoken: String,
    pub found: Option<String>,
}

#[uniffi::remote(Record)]
pub struct SearchQuery {
    pub words: String,
    pub tokens: Vec<SearchToken>,
}

#[uniffi::remote(Enum)]
pub enum SearchToken {
    From { name: String, address: String },
    To { name: String, address: String },
    Subject { words: String },
    Folder { name: String },
    Label { name: String },
    Attachments,
    Date { period: String },
    Account { user_id: String, name: String },
}

#[uniffi::remote(Record)]
pub struct Suggestions {
    pub shown_for: String,
    pub query: SearchQuery,
    pub chips: Vec<SearchChip>,
    pub placeholder: String,
    pub rows: Vec<GoToRow>,
    pub line: Option<String>,
}

#[uniffi::remote(Record)]
pub struct SearchChip {
    pub words: String,
    pub remove: String,
}

#[uniffi::remote(Record)]
pub struct SearchListing {
    pub query: SearchQuery,
    pub chips: Vec<SearchChip>,
    pub placeholder: String,
    pub scope: Option<String>,
    pub title: String,
    pub subtitle: String,
    pub bar: Option<ScopeBar>,
    pub highlight: Option<String>,
    pub narrows: bool,
}

#[uniffi::remote(Record)]
pub struct ScopeBar {
    pub label: String,
    pub all: String,
    pub all_tip: String,
    pub place: String,
    pub place_tip: String,
    pub place_key: String,
    pub narrow: bool,
}

#[uniffi::remote(Enum)]
pub enum SignInEnd {
    SignedIn { account: String },
    Already { account: String, page: Page },
    Ended { page: Page },
    Cancelled,
}

#[uniffi::remote(Enum)]
pub enum Look {
    Windows { seen: Vec<String> },
    Picture { window: String },
}

#[uniffi::remote(Enum)]
pub enum Drawn {
    Picture { window: String, width: i32, height: i32 },
    Nothing { words: String },
}

/// One of the app's windows as it says it is, for an AI agent's look (`cera_wire::messages::Window`, whose `shows` is
/// the window's own words by name).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LookWindow {
    pub window: String,
    pub width: i32,
    pub height: i32,
    pub front: bool,
    pub shows: HashMap<String, String>,
}

impl From<LookWindow> for Window {
    fn from(window: LookWindow) -> Self {
        let shows = window.shows.into_iter().map(|(name, words)| (name, serde_json::Value::String(words))).collect();
        Window { window: window.window, width: window.width, height: window.height, front: window.front, shows: serde_json::Value::Object(shows) }
    }
}

/// One of the three apps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum AppKind {
    Mail,
    Calendar,
    Contacts,
}

impl From<AppKind> for App {
    fn from(kind: AppKind) -> Self {
        match kind {
            AppKind::Mail => Self::Mail,
            AppKind::Calendar => Self::Calendar,
            AppKind::Contacts => Self::Contacts,
        }
    }
}

/// A view an app opens (`cera_wire::views::View`).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ViewKind {
    Accounts,
    Places,
    Pages,
    Menus,
    Settings,
    Preferences,
    /// What the app's frame says: "Updating…", the Dock's badge and date.
    Frame,
    /// One of an account's Mail Rules forms (`cera_wire::views::View::Rules`).
    Rules { session: u64, what: String, account: String, id: Option<String> },
    /// The Contacts window's sidebar.
    ContactsSidebar,
    /// The contacts of `place` (`all` or a group's key) that `find` finds.
    Contacts { place: String, find: String, order: ListOrder, style: NameStyle },
    /// One contact's card, by the key of its list row.
    Card { key: String },
    /// The Calendar window's sidebar.
    CalendarSidebar,
    /// A period of the Calendar window laid out: `view` holding `date` (`YYYY-MM-DD`), the mini month at `mini`'s
    /// month, an hour `hour` points tall, Month's weeks `rows` lines of bars; Week from `first` where scrolled sideways,
    /// `lead` days laid out on each side.
    CalendarPeriod { view: CalendarView, date: String, mini: String, hour: u32, month: MonthRoom, font: TileFont, first: Option<String>, lead: u32 },
    /// Search Events' finds for the line `find`, from the store.
    CalendarSearch { find: String },
    /// Settings' search field: the pages and settings `find` finds, the best first.
    SettingsSearch { find: String },
}

impl From<ViewKind> for View {
    fn from(kind: ViewKind) -> Self {
        match kind {
            ViewKind::Accounts => Self::Accounts,
            ViewKind::Places => Self::Places,
            ViewKind::Pages => Self::Pages,
            ViewKind::Menus => Self::Menus,
            ViewKind::Settings => Self::Settings,
            ViewKind::Preferences => Self::Preferences,
            ViewKind::Frame => Self::Frame,
            ViewKind::Rules { session, what, account, id } => Self::Rules { session, what, account, id },
            ViewKind::ContactsSidebar => Self::ContactsSidebar,
            ViewKind::Contacts { place, find, order, style } => Self::Contacts { place, find, order, style },
            ViewKind::Card { key } => Self::Card { key },
            ViewKind::CalendarSidebar => Self::CalendarSidebar,
            ViewKind::CalendarPeriod { view, date, mini, hour, month, font, first, lead } => Self::CalendarPeriod { view, date, mini, hour, month, font, first, lead },
            ViewKind::CalendarSearch { find } => Self::CalendarSearch { find },
            ViewKind::SettingsSearch { find } => Self::SettingsSearch { find },
        }
    }
}

/// A view's rows, whole, as the core last said them.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ViewRows {
    Accounts { rows: Vec<AccountRow> },
    Places { rows: Vec<PlaceRow> },
    Pages { rows: Vec<PageRow> },
    Menus { rows: Vec<MenuRow> },
    Settings { rows: Vec<SettingsRow> },
    Preferences { rows: Vec<SettingsRow> },
    Frame { rows: Vec<FrameRow> },
    ContactsSidebar { rows: Vec<SidebarRow> },
    Contacts { rows: Vec<ContactRow> },
    Card { rows: Vec<CardRow> },
    Mailbox { rows: Vec<MailRow> },
    Conversation { rows: Vec<ReadingRow> },
    CalendarSidebar { rows: Vec<CalendarRow> },
    CalendarPeriod { rows: Vec<PeriodRow> },
    CalendarSearch { rows: Vec<PeriodRow> },
    SettingsSearch { rows: Vec<SettingsFound> },
    Meeting { rows: Vec<MeetingRow> },
}

impl From<Rows> for ViewRows {
    fn from(rows: Rows) -> Self {
        match rows {
            Rows::Accounts(rows) => Self::Accounts { rows },
            Rows::Places(rows) => Self::Places { rows },
            Rows::Pages(rows) => Self::Pages { rows },
            Rows::Menus(rows) => Self::Menus { rows },
            Rows::Settings(rows) => Self::Settings { rows },
            Rows::Preferences(rows) => Self::Preferences { rows },
            Rows::Frame(rows) => Self::Frame { rows },
            Rows::ContactsSidebar(rows) => Self::ContactsSidebar { rows },
            Rows::Contacts(rows) => Self::Contacts { rows },
            Rows::Card(rows) => Self::Card { rows },
            Rows::Mailbox(rows) => Self::Mailbox { rows },
            Rows::Conversation(rows) => Self::Conversation { rows },
            Rows::CalendarSidebar(rows) => Self::CalendarSidebar { rows },
            Rows::CalendarPeriod(rows) => Self::CalendarPeriod { rows },
            Rows::CalendarSearch(rows) => Self::CalendarSearch { rows },
            Rows::SettingsSearch(rows) => Self::SettingsSearch { rows },
            Rows::Meeting(rows) => Self::Meeting { rows },
        }
    }
}

/// Where the connection stands, for the window.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Connection {
    /// The core is being reached or started: "Starting Cera…", in the window's place.
    Starting { words: String },
    /// Welcome: the views are the core's.
    Connected,
    /// The connection ended: "Reconnecting…" over what was drawn, while it is made again.
    Reconnecting { words: String },
    /// The core is not open (held, the Keychain's trouble): its page in the window's place.
    Holding { page: Page },
    /// Not connected, and not trying until Try Again: the page says why.
    Stopped { page: Page },
    /// Cera was updated: the app restarts as the bundle on disk is now.
    Restarting { words: String },
    /// The tree is not in `/Applications`: Move to Applications.
    Moving { page: Page },
}

/// The platform's check of the core's code.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreCheck {
    Passed { identifier: String },
    Refused { why: String },
}

/// What only the Mac knows and does for the model, and what it tells the app. Called on the model's threads.
#[uniffi::export(with_foreign)]
pub trait AppHost: Send + Sync {
    /// Security's check of the process at the socket `fd`'s other end: Cera's core of this build's team, or why not.
    /// It may wait.
    fn check_core(&self, fd: i32) -> CoreCheck;
    /// Opens the core from this tree through Launch Services, not brought forward (never by its identifier, so a
    /// second copy of Cera never starts another copy's core).
    fn open_core(&self);
    /// Restarts this app as its bundle on disk is now, once: Cera was updated.
    fn restart(&self);
    fn connection(&self, now: Connection);
    /// A route the core carried to this app, and what it needs on the screen.
    fn routed(&self, route: Route, needs: Needs);
    /// Proton refused a change the core had answered done: the words to say.
    fn failed(&self, ask: u64, words: String);
    /// A line for the log and Copy Troubleshooting Information.
    fn note(&self, line: String);
    /// An AI agent looks at this app's windows: answered with [`AppClient::shown`] or [`AppClient::drawn`] for `ask`.
    fn look(&self, ask: u64, look: Look);
    /// The core says something once, to the window in use: the request guard stopped a kind of request.
    fn said(&self, words: String);
}

/// A view's listener.
/// Takes a meeting's pictures ([`AppClient::follow_pictures`]), on the connection's reader: a tile's NV12 picture,
/// `width` by `height` (the luma plane, then the chroma's interleaved), empty where the tile has none now. It copies
/// what it keeps and returns.
#[uniffi::export(with_foreign)]
pub trait PictureListener: Send + Sync {
    fn picture(&self, tile: String, width: u32, height: u32, nv12: Vec<u8>);
}

#[uniffi::export(with_foreign)]
pub trait ViewListener: Send + Sync {
    fn rows(&self, rows: ViewRows);
    /// A mailbox's: what the rows selected can have done to them, each time the selection is said.
    fn selected(&self, selection: Selection);
    /// A mailbox's: the rows selected left it, and `key` is the row to select now (or only to focus, where `select`
    /// is false).
    fn follow(&self, key: String, select: bool);
}

/// A sign-in's listener: its page, then its end, or the connection lost.
#[uniffi::export(with_foreign)]
pub trait SignInListener: Send + Sync {
    /// The page `address` to open in the browser from the front, the code and how it is spoken, and the waiting page.
    fn page(&self, address: String, code: String, spoken: String, shown: Page);
    fn ended(&self, end: SignInEnd);
    /// The connection ended while the sign-in waited.
    fn lost(&self);
}

/// A composer window's listener: what the core says of its session, in order.
#[uniffi::export(with_foreign)]
pub trait ComposerListener: Send + Sync {
    /// How the composer stands now, whole.
    fn state(&self, state: ComposerState);
    /// The save pace asks for the document: answered with [`ComposerRequest::Save`].
    fn wants(&self);
    /// The connection ended: the session is gone with it, and the window says so.
    fn lost(&self);
}

/// What the Calendar app's windows say of a change to events the core made or Proton refused: the words, an Undo to
/// offer, a Try Again to offer (Undo calls [`CalendarRequest::Undo`]).
#[uniffi::export(with_foreign)]
pub trait EventsListener: Send + Sync {
    fn said(&self, words: String, undo: bool, retry: bool);
    /// Where the move keys put the event `key` until they rest; none once the move is made or let go.
    fn ghost(&self, key: String, ghost: Option<EventGhost>);
}

/// What every Mail window's sidebar foot shows of the messages on their way and the drafts just discarded.
#[uniffi::export(with_foreign)]
pub trait FlightsListener: Send + Sync {
    fn flights(&self, flights: Vec<Flight>);
}

/// What a command came to.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Answer {
    /// Done in the store; a later `failed` with `ask` says if Proton refuses it.
    Done { ask: u64, changed: Vec<u64> },
    Refused { words: String },
    /// The connection ended before the core answered: whether it was done is for the views to show.
    Lost { words: String },
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A view kept open across connections.
struct Watched {
    what: View,
    listener: Arc<dyn ViewListener>,
    task: Option<tokio::task::AbortHandle>,
    /// Its number on the wire on this connection, once opened, and the connection.
    wire: Option<(u64, Arc<Client>)>,
}

#[derive(Default)]
struct State {
    client: Option<Arc<Client>>,
    /// A connection is being made: a second Try Again does nothing meanwhile.
    connecting: bool,
    views: HashMap<u64, Watched>,
    /// When each recent connection's welcome came, for those that end at once.
    welcomes: VecDeque<Instant>,
    /// How this app's windows stand, as it last said: said again on each connection.
    windows: Option<Windows>,
    /// The flights as the core last said them, and who shows them.
    flights: Vec<Flight>,
    flights_listener: Option<Arc<dyn FlightsListener>>,
    events_listener: Option<Arc<dyn EventsListener>>,
    /// Each search field's listener (a window's), by the field's number, told the suggestions that grow after an answer.
    find_listeners: HashMap<u64, Arc<dyn FindListener>>,
    /// The conversation in Mail's front window, as it last said: said again on each connection.
    front: Option<String>,
    /// An event or a contact being edited, as it last said: said again on each connection where it is.
    editing: bool,
}

struct Inner {
    app: App,
    tree: String,
    socket: Option<PathBuf>,
    placement: Placement,
    /// The outer app's name (`Cera Mail Dev`), and this app's.
    outer: String,
    name: String,
    restarted: bool,
    host: Arc<dyn AppHost>,
    state: Mutex<State>,
    next: AtomicU64,
    runtime: tokio::runtime::Handle,
}

/// An app's connection to the core process, and everything that follows it.
#[derive(uniffi::Object)]
pub struct AppClient {
    runtime: tokio::runtime::Runtime,
    inner: Arc<Inner>,
}

#[uniffi::export]
impl AppClient {
    /// The model of `app`, called `name`, running from the tree `tree` (`/Applications/Cera Mail.app`) whose volume
    /// is `read_only` or not, the core's socket at `socket` (none where macOS gave no group container), started again
    /// for an update already where `restarted`.
    #[uniffi::constructor]
    pub fn new(
        app: AppKind,
        name: String,
        tree: String,
        read_only: bool,
        socket: Option<String>,
        restarted: bool,
        host: Arc<dyn AppHost>,
    ) -> Arc<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("cera-client")
            .build()
            .expect("the client's runtime starts");
        let outer = std::path::Path::new(&tree)
            .file_stem()
            .map_or_else(|| "Cera Mail".to_owned(), |stem| stem.to_string_lossy().into_owned());
        let inner = Arc::new(Inner {
            app: app.into(),
            placement: cera_wire::tree::placement(&tree, read_only),
            tree,
            socket: socket.map(PathBuf::from),
            outer,
            name,
            restarted,
            host,
            state: Mutex::new(State::default()),
            next: AtomicU64::new(1),
            runtime: runtime.handle().clone(),
        });
        Arc::new(Self { runtime, inner })
    }

    /// Starts: Move to Applications where the tree is elsewhere, else "Starting Cera…" and the connection.
    pub fn start(&self) {
        if let Some(page) = words::move_to_applications(self.inner.placement, &self.inner.outer, &self.inner.name) {
            self.inner.host.note(format!("{} runs from {}, outside /Applications: no core started", self.inner.name, self.inner.tree));
            self.inner.host.connection(Connection::Moving { page });
            return;
        }
        self.inner.host.connection(Connection::Starting { words: words::STARTING.to_owned() });
        Inner::connect(&self.inner);
    }

    /// Try Again on a page of the connection's: connects again, unless it is connected or connecting.
    pub fn try_again(&self) {
        if self.inner.placement != Placement::Applications {
            return;
        }
        locked(&self.inner.state).welcomes.clear();
        self.inner.host.connection(Connection::Starting { words: words::STARTING.to_owned() });
        Inner::connect(&self.inner);
    }

    /// Opens `what`: `listener` is given its rows each time they change, on this connection and the next, until the
    /// view is closed.
    pub fn open(&self, what: ViewKind, listener: Arc<dyn ViewListener>) -> Arc<OpenView> {
        self.open_view(what.into(), listener)
    }

    /// Opens the Mail list of the sidebar row `place` (`PlaceRow::key`), as [`AppClient::open`] does a view; its
    /// selection and scrolling are said through the [`OpenView`].
    pub fn open_mailbox(&self, place: String, listener: Arc<dyn ViewListener>) -> Arc<OpenView> {
        self.open_view(View::Mailbox { place }, listener)
    }

    /// Opens the conversation (or the message alone) of the mailbox row `key` (`MessageLine::key`), its messages
    /// those of the place it is read in or, `whole`, every one; what it asks of its messages and which of them show
    /// are said through the [`OpenView`].
    pub fn open_conversation(&self, key: String, whole: bool, listener: Arc<dyn ViewListener>) -> Arc<OpenView> {
        self.open_view(View::Conversation { key, whole }, listener)
    }

    /// Opens every result of the search `query` (as the core gave it) in the sidebar row `scope`, none for every
    /// mailbox (`SearchListing::scope`), as a Mail list: its selection and scrolling as [`AppClient::open_mailbox`]'s.
    pub fn open_search(&self, query: SearchQuery, scope: Option<String>, listener: Arc<dyn ViewListener>) -> Arc<OpenView> {
        self.open_view(View::MailSearch { query, scope }, listener)
    }

    /// Opens a Proton Meet meeting's rows, by the key [`AppClient::meeting`]'s `Open` gave.
    pub fn open_meeting(&self, meeting: String, listener: Arc<dyn ViewListener>) -> Arc<OpenView> {
        self.open_view(View::Meeting { meeting }, listener)
    }

    /// The pictures of the meeting `meeting`'s call told to `listener` from now, each tile's latest, until
    /// [`AppClient::stop_pictures`]. Not carried over a new connection: the meeting was left with the old one.
    pub fn follow_pictures(&self, meeting: String, listener: Arc<dyn PictureListener>) {
        let Some(client) = locked(&self.inner.state).client.clone() else { return };
        let sink: crate::PictureSink = Arc::new(move |tile: &str, width, height, nv12| listener.picture(tile.to_owned(), width, height, nv12));
        self.runtime.spawn(async move {
            let _ = client.pictures(meeting, Some(sink)).await;
        });
    }

    /// No more pictures of the meeting `meeting`.
    pub fn stop_pictures(&self, meeting: String) {
        let Some(client) = locked(&self.inner.state).client.clone() else { return };
        self.runtime.spawn(async move {
            let _ = client.pictures(meeting, None).await;
        });
    }
}

impl AppClient {
    fn open_view(&self, what: View, listener: Arc<dyn ViewListener>) -> Arc<OpenView> {
        let id = self.inner.next.fetch_add(1, Ordering::SeqCst);
        let client = {
            let mut state = locked(&self.inner.state);
            state.views.insert(id, Watched { what, listener, task: None, wire: None });
            state.client.clone()
        };
        if let Some(client) = client {
            Inner::watch(&self.inner, &client, id);
        }
        Arc::new(OpenView { id, inner: Arc::downgrade(&self.inner) })
    }
}

#[uniffi::export]
impl AppClient {
    /// Does `command`, and gives the core's answer; never sent again.
    pub async fn command(&self, command: Command) -> Answer {
        let lost = || Answer::Lost { words: words::LOST.to_owned() };
        let Some(client) = locked(&self.inner.state).client.clone() else { return lost() };
        match self.runtime.spawn(async move { client.command(command).await }).await {
            Ok(Ok((ask, Outcome::Done { changed }))) => Answer::Done { ask, changed },
            Ok(Ok((_, Outcome::Refused { words }))) => Answer::Refused { words },
            Ok(Err(Lost)) | Err(_) => lost(),
        }
    }

    /// Asks for a change of contacts (the Contacts app's), and gives the core's answer; never sent again. Where the
    /// connection ended, the answer is a refusal Try Again may mend.
    pub async fn contacts(&self, request: ContactsRequest) -> ContactsAnswer {
        let lost = || ContactsAnswer::Refused { words: words::LOST.to_owned(), retry: true };
        let Some(client) = locked(&self.inner.state).client.clone() else { return lost() };
        match self.runtime.spawn(async move { client.contacts(request).await }).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(Lost)) | Err(_) => lost(),
        }
    }

    /// [`AppClient::contacts`] with a file: `tail` is the request's file (the files of an import one after another, a
    /// key), and the answer's file (an export's text) comes with it.
    pub async fn contacts_file(&self, request: ContactsRequest, tail: Vec<u8>) -> ContactsFiled {
        let lost = || ContactsFiled { answer: ContactsAnswer::Refused { words: words::LOST.to_owned(), retry: true }, file: Vec::new() };
        let Some(client) = locked(&self.inner.state).client.clone() else { return lost() };
        match self.runtime.spawn(async move { client.contacts_with(request, tail).await }).await {
            Ok(Ok((answer, file))) => ContactsFiled { answer, file },
            Ok(Err(Lost)) | Err(_) => lost(),
        }
    }

    /// Changes one setting (the Settings window), and gives the core's answer; never sent again. Proton's refusal comes
    /// as [`Answer::Refused`], the setting as it was.
    pub async fn change(&self, change: SettingChange) -> Answer {
        let lost = || Answer::Lost { words: words::LOST.to_owned() };
        let Some(client) = locked(&self.inner.state).client.clone() else { return lost() };
        match self.runtime.spawn(async move { client.change(change.into()).await }).await {
            Ok(Ok((ask, Outcome::Done { changed }))) => Answer::Done { ask, changed },
            Ok(Ok((_, Outcome::Refused { words }))) => Answer::Refused { words },
            Ok(Err(Lost)) | Err(_) => lost(),
        }
    }

    /// Opens a composer on `how`: its state and the save pace's asks come to `listener` until it is gone or the
    /// connection ends. Never sent again; a lost connection is a refusal.
    pub async fn open_composer(&self, how: ComposerOpening, listener: Arc<dyn ComposerListener>) -> ComposerAnswer {
        let lost = || ComposerAnswer::Refused { words: words::LOST.to_owned() };
        let Some(client) = locked(&self.inner.state).client.clone() else { return lost() };
        match self.runtime.spawn(async move { client.composer(ComposerRequest::Open { how }, Vec::new()).await }).await {
            Ok(Ok((answer, events))) => {
                if let Some(mut events) = events {
                    self.runtime.spawn(async move {
                        while let Some(heard) = events.next().await {
                            match heard {
                                ComposerHeard::State(state) => listener.state(*state),
                                ComposerHeard::Wants => listener.wants(),
                            }
                        }
                        listener.lost();
                    });
                }
                answer
            }
            Ok(Err(Lost)) | Err(_) => lost(),
        }
    }

    /// Asks a composer's session, and gives the core's answer; never sent again.
    pub async fn composer(&self, request: ComposerRequest) -> ComposerAnswer {
        self.composer_files(request, Vec::new()).await
    }

    /// [`AppClient::composer`] with files, `tail` their bytes one after another ([`ComposerRequest::Attach`]).
    pub async fn composer_files(&self, request: ComposerRequest, tail: Vec<u8>) -> ComposerAnswer {
        let lost = || ComposerAnswer::Refused { words: words::LOST.to_owned() };
        let Some(client) = locked(&self.inner.state).client.clone() else { return lost() };
        match self.runtime.spawn(async move { client.composer(request, tail).await }).await {
            Ok(Ok((answer, _))) => answer,
            Ok(Err(Lost)) | Err(_) => lost(),
        }
    }

    /// The picture `cid` of a composer's text: its type and bytes (the draft's own copy, nothing asked of Proton),
    /// `most` the longest side it is shown at.
    pub async fn composer_picture(&self, composer: u64, cid: String) -> ComposerPicture {
        let none = || ComposerPicture { mime: String::new(), most: 0, data: Vec::new() };
        let Some(client) = locked(&self.inner.state).client.clone() else { return none() };
        let request = ComposerRequest::Picture { composer, cid };
        match self.runtime.spawn(async move { client.composer_with(request, Vec::new()).await }).await {
            Ok(Ok((ComposerAnswer::Picture { mime, most }, _, data))) => ComposerPicture { mime, most, data },
            _ => none(),
        }
    }

    /// The person changed the composer's text (each keystroke): the core's save pace counts it.
    pub fn composer_typed(&self, composer: u64) {
        let Some(client) = locked(&self.inner.state).client.clone() else { return };
        self.runtime.spawn(async move {
            let _ = client.composer_typed(composer).await;
        });
    }

    /// Where the link `href` goes, asked of the core for `account` (none: the core's choice): an event's Join, Go To's
    /// Join Meeting, each through the core's one route for Proton Meet links (`cera_core::meet::route`). Where the
    /// connection ended, the browser at `href`, as before the core was asked.
    pub async fn link(&self, account: Option<String>, href: String) -> LinkOpening {
        let browser = |href: String| LinkOpening::Open { href, failed: words::LINK_NOT_OPENED.to_owned() };
        let Some(client) = locked(&self.inner.state).client.clone() else { return browser(href) };
        let asked = href.clone();
        match self.runtime.spawn(async move { client.link(account, asked).await }).await {
            Ok(Ok(opening)) => opening,
            Ok(Err(Lost)) | Err(_) => browser(href),
        }
    }

    /// Asks something of a Proton Meet meeting (open one from its link, join, admit, chat, mute, leave), and gives the
    /// core's answer; never sent again.
    pub async fn meeting(&self, request: MeetingRequest) -> MeetingAnswer {
        let lost = || MeetingAnswer::Refused { words: words::LOST.to_owned() };
        let Some(client) = locked(&self.inner.state).client.clone() else { return lost() };
        match self.runtime.spawn(async move { client.meeting(request).await }).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(Lost)) | Err(_) => lost(),
        }
    }

    /// Asks for a change of events (the Calendar app's), and gives the core's answer; never sent again. Where the
    /// connection ended, the answer is a refusal Try Again may mend.
    pub async fn calendar(&self, request: CalendarRequest) -> CalendarAnswer {
        let lost = || CalendarAnswer::Refused { words: words::LOST.to_owned(), retry: true };
        let Some(client) = locked(&self.inner.state).client.clone() else { return lost() };
        match self.runtime.spawn(async move { client.calendar(request).await }).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(Lost)) | Err(_) => lost(),
        }
    }

    /// [`AppClient::calendar`] with a file: `tail` is the request's file (an import's), and the answer's file (an
    /// export's text) comes with it.
    pub async fn calendar_file(&self, request: CalendarRequest, tail: Vec<u8>) -> CalendarFiled {
        let lost = || CalendarFiled { answer: CalendarAnswer::Refused { words: words::LOST.to_owned(), retry: true }, file: Vec::new() };
        let Some(client) = locked(&self.inner.state).client.clone() else { return lost() };
        match self.runtime.spawn(async move { client.calendar_with(request, tail).await }).await {
            Ok(Ok((answer, file))) => CalendarFiled { answer, file },
            Ok(Err(Lost)) | Err(_) => lost(),
        }
    }

    /// Asks of a drag (`cera_wire::drag`): what a drag begun carries and gives, a file it promised, what Cera's items
    /// mean over or dropped on a target. Where the connection ended, a refusal.
    pub async fn drag(&self, request: DragRequest) -> DragFiled {
        let lost = || DragFiled { answer: DragAnswer::Refused { words: words::LOST.to_owned() }, file: Vec::new() };
        let Some(client) = locked(&self.inner.state).client.clone() else { return lost() };
        match self.runtime.spawn(async move { client.drag(request).await }).await {
            Ok(Ok((answer, file))) => DragFiled { answer, file },
            Ok(Err(Lost)) | Err(_) => lost(),
        }
    }

    /// [`AppClient::drag`] waited for on the caller's thread, for what AppKit asks synchronously as a drag begins (the
    /// pasteboard's items, a promised file's name): the core reads what it holds, with no request, so it answers at
    /// once; past [`DRAG_WAIT`] it is a refusal and no drag begins.
    pub fn drag_now(&self, request: DragRequest) -> DragFiled {
        let lost = || DragFiled { answer: DragAnswer::Refused { words: words::LOST.to_owned() }, file: Vec::new() };
        let Some(client) = locked(&self.inner.state).client.clone() else { return lost() };
        let (sent, answered) = std::sync::mpsc::channel();
        self.runtime.spawn(async move {
            let _ = sent.send(client.drag(request).await);
        });
        match answered.recv_timeout(DRAG_WAIT) {
            Ok(Ok((answer, file))) => DragFiled { answer, file },
            _ => lost(),
        }
    }

    /// Asks of a sidebar row (`cera_wire::places`): its menu, the dialogs a name and a parent are asked in, the question
    /// before an act, and the act. Where the connection ended, a refusal. An act's `ask` is what a later `failed` names
    /// where Proton refuses it.
    pub async fn place(&self, request: PlaceRequest) -> PlaceFiled {
        let lost = || PlaceFiled { answer: PlaceAnswer::Refused { words: words::LOST.to_owned() }, ask: 0 };
        let Some(client) = locked(&self.inner.state).client.clone() else { return lost() };
        match self.runtime.spawn(async move { client.place(request).await }).await {
            Ok(Ok((answer, ask))) => PlaceFiled { answer, ask },
            Ok(Err(Lost)) | Err(_) => lost(),
        }
    }

    /// Who says what the core says of the Calendar app's changes (its windows' foot line).
    pub fn listen_events(&self, listener: Arc<dyn EventsListener>) {
        locked(&self.inner.state).events_listener = Some(listener);
    }

    /// Who shows the flights (a Mail app's sidebar foot): given them now and each time they change.
    pub fn listen_flights(&self, listener: Arc<dyn FlightsListener>) {
        let now = {
            let mut state = locked(&self.inner.state);
            state.flights_listener = Some(Arc::clone(&listener));
            state.flights.clone()
        };
        listener.flights(now);
    }

    /// How this app's windows stand now: one on screen in the app in front, shown but behind, or none. Kept, and said
    /// to the core now and on each connection, which paces Proton's event loop by every app's.
    pub fn windows(&self, windows: Windows) {
        let client = {
            let mut state = locked(&self.inner.state);
            if state.windows == Some(windows) {
                return;
            }
            state.windows = Some(windows);
            state.client.clone()
        };
        let Some(client) = client else { return };
        self.runtime.spawn(async move {
            let _ = client.windows(windows).await;
        });
    }

    /// The conversation in Mail's front window (its mailbox row key), or none while no conversation is in front: new
    /// mail in it does not notify. Kept, and said to the core now and on each connection.
    pub fn front(&self, conversation: Option<String>) {
        let client = {
            let mut state = locked(&self.inner.state);
            if state.front == conversation {
                return;
            }
            state.front.clone_from(&conversation);
            state.client.clone()
        };
        let Some(client) = client else { return };
        self.runtime.spawn(async move {
            let _ = client.front(conversation).await;
        });
    }

    /// The routes that put this app's window back where it was kept (`cera_wire::kept`), in order; none where the
    /// connection is lost or nothing was kept.
    pub async fn restore(&self) -> Vec<Route> {
        let Some(client) = locked(&self.inner.state).client.clone() else { return Vec::new() };
        match self.runtime.spawn(async move { client.restore().await }).await {
            Ok(Ok(routes)) => routes,
            Ok(Err(Lost)) | Err(_) => Vec::new(),
        }
    }

    /// Says where this app's window is now, for the next opening to put it back there.
    pub fn keep(&self, request: KeptRequest) {
        let Some(client) = locked(&self.inner.state).client.clone() else { return };
        self.runtime.spawn(async move {
            let _ = client.keep(request).await;
        });
    }

    /// Whether an event or a contact is being edited in this app (an event's card, the new event's, a contact's
    /// form): a restart for an update waits until none is. Kept, and said to the core now and on each connection.
    pub fn editing(&self, editing: bool) {
        let client = {
            let mut state = locked(&self.inner.state);
            if state.editing == editing {
                return;
            }
            state.editing = editing;
            state.client.clone()
        };
        let Some(client) = client else { return };
        self.runtime.spawn(async move {
            let _ = client.editing(editing).await;
        });
    }

    /// Carries `route` to the app `to` (Go To's way to another app; the app in front opens it and yields to it).
    pub fn route(&self, to: AppKind, route: Route, needs: Needs) {
        let Some(client) = locked(&self.inner.state).client.clone() else { return };
        self.runtime.spawn(async move {
            let _ = client.route_needing(to.into(), route, needs).await;
        });
    }

    /// Says what this app's windows show, for a look's `ask`; nothing where the connection has ended.
    pub fn shown(&self, ask: u64, windows: Vec<LookWindow>) {
        let Some(client) = locked(&self.inner.state).client.clone() else { return };
        self.runtime.spawn(async move {
            let _ = client.shown(ask, windows.into_iter().map(Window::from).collect()).await;
        });
    }

    /// Says how a look's picture came out, `png` the window drawn where `drawn` is a picture.
    pub fn drawn(&self, ask: u64, drawn: Drawn, png: Vec<u8>) {
        let Some(client) = locked(&self.inner.state).client.clone() else { return };
        self.runtime.spawn(async move {
            let _ = client.drawn(ask, drawn, png).await;
        });
    }

    /// Begins signing an account in through Proton's page: its page and its end come to `listener`.
    pub fn sign_in(&self, listener: Arc<dyn SignInListener>) -> Arc<SignInHandle> {
        let cancel = Arc::new(Notify::new());
        let client = locked(&self.inner.state).client.clone();
        let Some(client) = client else {
            listener.lost();
            return Arc::new(SignInHandle { cancel });
        };
        let cancelled = Arc::clone(&cancel);
        self.runtime.spawn(async move {
            let Ok(mut signing) = client.sign_in().await else {
                listener.lost();
                return;
            };
            loop {
                let heard = tokio::select! {
                    heard = signing.next() => heard,
                    () = cancelled.notified() => {
                        if signing.cancel().await.is_err() {
                            listener.lost();
                            return;
                        }
                        continue;
                    }
                };
                match heard {
                    Ok(SignInHeard::Page { page, code, spoken, shown }) => listener.page(page, code, spoken, shown),
                    Ok(SignInHeard::Ended(end)) => {
                        listener.ended(end);
                        return;
                    }
                    Err(Lost) => {
                        listener.lost();
                        return;
                    }
                }
            }
        });
        Arc::new(SignInHandle { cancel })
    }

    /// Whether the app is connected now.
    pub fn connected(&self) -> bool {
        locked(&self.inner.state).client.is_some()
    }

    /// Mail's search field (and Go To's message mode): what the core answers, and the suggestions that grow after an
    /// answer, come to `listener`, in the order asked.
    pub fn find(&self, listener: Arc<dyn FindListener>) -> Arc<FindCard> {
        // Each card is a search field of its own in the core, a window's: numbered from 1 (0 is a test's own field).
        let field = self.inner.next.fetch_add(1, Ordering::SeqCst);
        locked(&self.inner.state).find_listeners.insert(field, Arc::clone(&listener));
        let (asks, mut asked) = tokio::sync::mpsc::unbounded_channel::<Find>();
        let card = Arc::new(FindCard { asks, field, inner: Arc::downgrade(&self.inner) });
        let inner = Arc::downgrade(&self.inner);
        self.runtime.spawn(async move {
            while let Some(mut next) = asked.recv().await {
                // Keystrokes that came while the last was answered: only the newest words' rows are asked for.
                while let Find::Type { .. } = next {
                    match asked.try_recv() {
                        Ok(later) => next = later,
                        Err(_) => break,
                    }
                }
                let Some(client) = inner.upgrade().and_then(|inner| locked(&inner.state).client.clone()) else {
                    listener.closed();
                    continue;
                };
                match client.find_in(field, next).await {
                    Ok(FindAnswer::Suggested(suggestions)) => listener.suggested(suggestions),
                    Ok(FindAnswer::Listing(listing)) => listener.listing(listing),
                    Ok(FindAnswer::Open { key }) => listener.opened(key),
                    Ok(FindAnswer::Show { route }) => listener.show(route),
                    Ok(FindAnswer::Refused { words }) => listener.refused(words),
                    Ok(FindAnswer::Closed) | Err(Lost) => listener.closed(),
                }
            }
        });
        card
    }

    /// Go To's card over this app's windows: what the core answers comes to `listener`, in the order asked.
    pub fn go_to(&self, listener: Arc<dyn GoToListener>) -> Arc<GoToCard> {
        let (asks, mut asked) = tokio::sync::mpsc::unbounded_channel::<Asked>();
        let typed = Arc::new(Mutex::new(String::new()));
        let card = Arc::new(GoToCard { asks, typed: Arc::clone(&typed) });
        let inner = Arc::downgrade(&self.inner);
        self.runtime.spawn(async move {
            while let Some(mut next) = asked.recv().await {
                // Keystrokes that came while the last was answered: only the newest text's rows are asked for.
                while let Asked::Go(GoTo::Type { .. }) = next {
                    match asked.try_recv() {
                        Ok(later) => next = later,
                        Err(_) => break,
                    }
                }
                let Asked::Go(go) = next;
                // A level opened by Enter, or the one below shown again: its field holds the text the core lists it
                // for. Opening keeps what was typed since, which the card sent after it.
                let moves = matches!(go, GoTo::Enter { .. } | GoTo::Back);
                let Some(client) = inner.upgrade().and_then(|inner| locked(&inner.state).client.clone()) else {
                    listener.closed();
                    continue;
                };
                match client.go_to(go).await {
                    Ok(GoToAnswer::Listed { level, text, rows, .. }) => {
                        if moves {
                            locked(&typed).clone_from(&text);
                        }
                        listener.listed(GoToHead::from(level), text, rows);
                    }
                    Ok(GoToAnswer::Done { then }) => listener.done(then.map(GoToDone::from)),
                    Ok(GoToAnswer::Closed) | Err(Lost) => listener.closed(),
                    Ok(GoToAnswer::Refused { words }) => listener.refused(words),
                }
            }
        });
        card
    }
}

/// The words of Help ▸ Keyboard Shortcuts the menus do not hold: its search field's, and the space bar's name.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ShortcutsWords {
    pub search: String,
    pub space: String,
}

/// What an App Intent says when it has run, in the core's words (`cera_wire::intents`): the intents' titles and
/// descriptions are literals the build reads, held to the same table by a test.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct IntentWords {
    pub title: String,
    pub description: String,
    pub done: String,
}

/// What a route needs on the screen ([`Route::needs`]), for the apps' own actions that carry a route (New Message To on a
/// contact): the same word the core gives a route sent without one.
#[uniffi::export]
pub fn route_needs(route: Route) -> Needs {
    route.needs()
}

/// The key a recipient token dragged out of a composer's field carries (`cera_wire::drag::recipient_key`): its composer,
/// field and place, and what it writes.
#[uniffi::export]
pub fn drag_recipient_key(composer: u64, field: RecipientField, at: u32, text: String) -> String {
    cera_wire::drag::recipient_key(composer, field, at, &text)
}

/// A line's quote level one more or one less (`cera_wire::composer::quoted`).
#[uniffi::export]
pub fn composer_quoted(quote: u8, more: bool) -> u8 {
    cera_wire::composer::quoted(quote, more)
}

/// The depth an item takes on Indent or Outdent, given the depth of the item above it (`cera_wire::composer::indented`);
/// none where it leaves its list.
#[uniffi::export]
pub fn composer_indented(depth: u8, deeper: bool, above: Option<u8>) -> Option<u8> {
    cera_wire::composer::indented(depth, deeper, above)
}

/// An @mention being typed at the end of `before`, the caret's line up to the caret (`cera_wire::mention`): where its
/// "@" is in UTF-16 units, and what follows it. The core's rule, read by the app with no call to the core since a key
/// press cannot wait for it.
#[derive(uniffi::Record)]
pub struct MentionTyping {
    pub at: u32,
    pub query: String,
}

#[uniffi::export]
pub fn mention_typing(before: String) -> Option<MentionTyping> {
    cera_wire::mention::typing_units(&before).map(|(at, query)| MentionTyping { at, query })
}

/// Whether a space is written after a chosen mention, `next` the character after the caret (empty at the text's end).
#[uniffi::export]
pub fn mention_space_follows(next: String) -> bool {
    cera_wire::mention::space_follows(next.chars().next())
}

#[uniffi::remote(Record)]
pub struct LinkFound {
    pub start: u32,
    pub end: u32,
    pub href: String,
}

/// A name's tooltip that opens the person popover, and what a screen reader hears of it (`cera_wire::people`).
#[uniffi::export]
pub fn person_actions_words(shown: String, address: String) -> String {
    cera_wire::people::actions_for(&shown, &address)
}

/// A sender's picture on its ground (`cera_wire::picture_contrast`, DESIGN.md, "Sender pictures", rule 8): `rgba` is the
/// picture's pixels, four bytes each, not premultiplied, and `ground` the red, green and blue (0 to 1) it is drawn on.
/// The picture drawn on the white or dark plate where it would vanish on the ground, else none (it stands out).
#[uniffi::export]
pub fn picture_on_plate(rgba: Vec<u8>, ground: Vec<f64>) -> Option<Vec<u8>> {
    use cera_wire::picture_contrast::{Ink, on_plate, plate_for};
    let ground: [f64; 3] = ground.try_into().ok()?;
    let plate = plate_for(Ink::of_rgba(&rgba)?, ground)?;
    Some(on_plate(&rgba, plate))
}

/// How long, in seconds, a sender with no picture is not asked about again (`cera_wire::picture_contrast`).
#[uniffi::export]
pub fn no_picture_life_seconds() -> u64 {
    cera_wire::picture_contrast::NO_PICTURE_LIFE_SECS
}

/// The words of the intent called `name` (`new-message`, `new-event`, `show-accounts`, `new-contact`, `find-contact`).
#[uniffi::export]
pub fn intent_words(name: String) -> Option<IntentWords> {
    let intent = cera_wire::intents::find(&name)?;
    Some(IntentWords { title: intent.title.to_owned(), description: intent.description.to_owned(), done: intent.done.to_owned() })
}

/// What an intent says when the app did not reach Cera's background part in time.
#[uniffi::export]
pub fn intent_not_ready_words() -> String {
    cera_wire::intents::NOT_READY.to_owned()
}

/// The name of the command a Focus filter sends the Calendar app's core with the accounts to show.
#[uniffi::export]
pub fn focus_accounts_command() -> String {
    cera_wire::intents::FOCUS_ACCOUNTS.to_owned()
}

/// The non-affiliation notice, as GNOME's About window shows it (AGENTS.md, "Say that we are unofficial"): the Mac's
/// About panel and sign-in page show these words, never their own.
#[uniffi::export]
pub fn about_notice() -> String {
    cera_wire::about::NOTICE.to_owned()
}

/// The words of Mail's search field before the core has answered (`cera_wire::search`): its placeholder, and message
/// mode's title and line.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SearchWords {
    pub placeholder: String,
    pub message_mode_title: String,
    pub message_mode_words: String,
}

#[uniffi::export]
pub fn search_words() -> SearchWords {
    use cera_wire::search;
    SearchWords {
        placeholder: search::PLACEHOLDER.to_owned(),
        message_mode_title: search::MESSAGE_MODE_TITLE.to_owned(),
        message_mode_words: search::MESSAGE_MODE_WORDS.to_owned(),
    }
}

/// Settings' search field's words (`cera_wire::views::settings_search`): its placeholder, and the empty state's title and
/// line where nothing matches `typed`.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SettingsSearchWords {
    pub placeholder: String,
    pub no_results: String,
    pub no_results_words: String,
}

#[uniffi::export]
pub fn settings_search_words(typed: String) -> SettingsSearchWords {
    use cera_wire::views::settings_search;
    SettingsSearchWords {
        placeholder: settings_search::PLACEHOLDER_MAC.to_owned(),
        no_results: settings_search::NO_RESULTS.to_owned(),
        no_results_words: settings_search::no_results_words(&typed),
    }
}

/// The key of Settings' Back for the Mac's input source `source` (`com.apple.keylayout.Danish`), as a menu writes a key:
/// a Danish Apple keyboard has no `[` without ⌥ (`cera_wire::keys`).
#[uniffi::export]
pub fn settings_back_key(source: String) -> String {
    cera_wire::keys::settings_back(&source).to_owned()
}

#[uniffi::export]
pub fn shortcuts_words() -> ShortcutsWords {
    ShortcutsWords { search: crate::words::SEARCH_SHORTCUTS.to_owned(), space: crate::words::SPACE.to_owned() }
}

/// What a pinch on the time grid has made (`cera_wire::zoom::pinch_command`): the command to send, if the pinch has
/// passed a step, and the scale left to count from.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Pinch {
    pub command: Option<String>,
    pub rest: f64,
}

/// The time grid's zoom sums (`cera_wire::zoom`, which GNOME's grid calls through `cera_core::calendar_zoom`): the
/// height the 24 hours need for `hours` shown in a viewport `viewport` tall, so the day always ends at the foot.
#[uniffi::export]
pub fn calendar_grid_height(viewport: f64, hours: i32) -> i32 {
    cera_wire::zoom::grid_height(viewport, hours)
}

/// The scroll that keeps the hour `anchor` pixels down the viewport (none: the hour at the top, or the foot of the day
/// if it was at the foot) where it is when the grid's height goes from `old` to `new`.
#[uniffi::export]
pub fn calendar_scroll_after_zoom(old: f64, new: f64, value: f64, anchor: Option<f64>, page: f64) -> f64 {
    match anchor {
        Some(anchor) => cera_wire::zoom::anchored_scroll(old, new, value, anchor.clamp(0.0, page), page),
        None => cera_wire::zoom::resized_scroll(old, new, value, page),
    }
}

/// The scroll a grid `grid_height` tall opens at: the whole hour before now on a period holding today (`now_hour`),
/// never before Day Starts, with its label whole.
#[uniffi::export]
pub fn calendar_opening_scroll(now_hour: Option<i32>, day_starts: i32, grid_height: f64) -> f64 {
    cera_wire::zoom::opening_scroll(cera_wire::zoom::opening_hour(now_hour, day_starts), grid_height)
}

/// What a pinch of `scale` does (`cera_wire::zoom::pinch_command`).
#[uniffi::export]
pub fn calendar_pinch(scale: f64) -> Pinch {
    let (command, rest) = cera_wire::zoom::pinch_command(scale);
    Pinch { command: command.map(str::to_owned), rest }
}

/// The longest file an import reads, in bytes: the app sends the bytes of no longer one (the core says so in its words).
#[uniffi::export]
pub fn longest_import_file() -> u64 {
    cera_wire::messages::LONGEST_IMPORT_FILE
}

/// The longest key file the Encryption section takes, in bytes.
#[uniffi::export]
pub fn longest_key_file() -> u64 {
    cera_wire::messages::LONGEST_KEY_FILE
}

/// A level of Go To as the card draws it (`cera_wire::messages::GoToLevel`).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct GoToHead {
    pub title: String,
    pub placeholder: String,
    /// The two lines at its top (a person's name and address), where it is about one.
    pub header_title: Option<String>,
    pub header_detail: Option<String>,
    /// How many levels are under it: none at the top, where Escape closes the card.
    pub depth: u32,
    /// A person's level: their card at its top (`cera_wire::messages::PersonCardShown`).
    pub card: Option<PersonCard>,
}

/// The person card, every line the core's (`cera_wire::messages::PersonCardShown`).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PersonCard {
    pub name: String,
    pub initials: String,
    /// The contact's photo, base64 of a JPEG.
    pub picture: Option<String>,
    pub title: Option<String>,
    pub organization: Option<String>,
    pub address: Option<String>,
    /// The lock's words where mail to the address is end to end encrypted.
    pub encrypted: Option<String>,
    /// Proton's badge and its tooltip, where the address is a Proton address.
    pub proton: Option<String>,
    pub proton_said: Option<String>,
    pub account: Option<String>,
    pub given: Option<String>,
    pub spoken: String,
}

impl From<cera_wire::messages::PersonCardShown> for PersonCard {
    fn from(card: cera_wire::messages::PersonCardShown) -> Self {
        let (proton, proton_said) = card.proton.map_or((None, None), |(badge, said)| (Some(badge), Some(said)));
        PersonCard {
            name: card.name,
            initials: card.initials,
            picture: card.picture,
            title: card.title,
            organization: card.organization,
            address: card.address,
            encrypted: card.encrypted,
            proton,
            proton_said,
            account: card.account,
            given: card.given,
            spoken: card.spoken,
        }
    }
}

impl From<cera_wire::messages::GoToLevel> for GoToHead {
    fn from(level: cera_wire::messages::GoToLevel) -> Self {
        let (header_title, header_detail) = level.header.map_or((None, None), |(title, detail)| (Some(title), Some(detail)));
        GoToHead { title: level.title, placeholder: level.placeholder, header_title, header_detail, depth: level.depth, card: level.card.map(|card| PersonCard::from(*card)) }
    }
}

/// What the app does once Enter was done (`cera_wire::messages::GoToThen`).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum GoToDone {
    /// The window of `app`: this app's own, or another's, which this app opens and yields its activation to, the core
    /// carrying `route` to it (docs/design/mac-process-model.md, 4).
    Show { app: AppKind, route: Route, needs: Needs },
    /// The app's own act, by its name: `copy`, `open-link`, `settings`.
    Act { act: String, value: String, said: Option<String> },
}

impl From<GoToThen> for GoToDone {
    fn from(then: GoToThen) -> Self {
        match then {
            GoToThen::Show { app, route, needs } => {
                let app = match app {
                    App::Calendar => AppKind::Calendar,
                    App::Contacts => AppKind::Contacts,
                    App::Mail | App::Tool => AppKind::Mail,
                };
                GoToDone::Show { app, route, needs }
            }
            GoToThen::Act { act, value, said } => GoToDone::Act { act, value, said },
        }
    }
}

/// What Go To's card is told, on the model's threads.
#[uniffi::export(with_foreign)]
pub trait GoToListener: Send + Sync {
    /// A level's rows for `text`, the first highlighted.
    fn listed(&self, level: GoToHead, text: String, rows: Vec<GoToRow>);
    /// Enter was done: the card closes, the focus going back where it was, and the app does `then`.
    fn done(&self, then: Option<GoToDone>);
    /// The card closes: Escape at the top, or the connection lost.
    fn closed(&self);
    /// Nothing was done, in the core's words.
    fn refused(&self, words: String);
}

enum Asked {
    Go(GoTo),
}

/// What the search field is told, on the model's threads.
#[uniffi::export(with_foreign)]
pub trait FindListener: Send + Sync {
    /// The suggestions for `suggestions.shown_for`: the chips, the rows (the first highlighted) and the line under them.
    fn suggested(&self, suggestions: Suggestions);
    /// Every result is listed: open the search list `listing` says, and draw its words.
    fn listing(&self, listing: SearchListing);
    /// A message found opens in the conversation's pane, by its key, the list's selection let go. (Not `open`: UniFFI
    /// writes that name quoted into the C header of a callback's table.)
    fn opened(&self, key: String);
    /// Go To's message mode: Cera Mail shows `route`.
    fn show(&self, route: Route);
    /// Nothing was done, in the core's words.
    fn refused(&self, words: String);
    /// The suggestions closed, or the connection was lost.
    fn closed(&self);
}

/// Mail's search field over the wire (`cera_core::remote::search`): the words typed, sent as they change; Enter, a
/// token taken off, a list asked for and closing, sent in the order they came. The rows, the tokens and what Enter does
/// are the core's.
#[derive(uniffi::Object)]
pub struct FindCard {
    asks: tokio::sync::mpsc::UnboundedSender<Find>,
    /// Its field's number among the app's (`ToCore::Find`).
    field: u64,
    inner: std::sync::Weak<Inner>,
}

impl Drop for FindCard {
    /// The window gone: its listener let go.
    fn drop(&mut self) {
        if let Some(inner) = self.inner.upgrade() {
            locked(&inner.state).find_listeners.remove(&self.field);
        }
    }
}

#[uniffi::export]
impl FindCard {
    /// The suggestions open for `query` over the window `here` (`mail`, `calendar`, `contacts`), `place` the sidebar
    /// row the Mail window shows, searched alone where `narrow`.
    pub fn open(&self, query: SearchQuery, place: Option<String>, narrow: bool, here: String) {
        let _ = self.asks.send(Find::Open { query, place, narrow, here });
    }

    /// The words in the field now.
    pub fn typed(&self, words: String) {
        let _ = self.asks.send(Find::Type { words });
    }

    /// The token at `at` taken off.
    pub fn untoken(&self, at: u32) {
        let _ = self.asks.send(Find::Untoken { at });
    }

    /// Enter, or a click, on row `at` of the rows shown for `shown_for`, the field holding `words`.
    pub fn enter(&self, words: String, shown_for: String, at: u32) {
        let _ = self.asks.send(Find::Enter { words, shown_for, at });
    }

    /// Every result of `query` listed, in `place` where `narrow`.
    pub fn list(&self, query: SearchQuery, place: Option<String>, narrow: bool) {
        let _ = self.asks.send(Find::List { query, place, narrow });
    }

    /// The suggestions closed.
    pub fn close(&self) {
        let _ = self.asks.send(Find::Close);
    }
}

/// The core's answer to a request that carried a file, and the file it brought (an export's text; none otherwise).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ContactsFiled {
    pub answer: ContactsAnswer,
    pub file: Vec<u8>,
}

/// The core's answer to a sidebar row's request, with the ask's number.
#[derive(uniffi::Record)]
pub struct PlaceFiled {
    pub answer: PlaceAnswer,
    pub ask: u64,
}

/// The core's answer to a drag's request, with the file it brings (a file promised to another app, attached to a
/// composer).
#[derive(uniffi::Record)]
pub struct DragFiled {
    pub answer: DragAnswer,
    pub file: Vec<u8>,
}

/// The core's answer to a calendars' sheet request that may carry a file (an export's text).
#[derive(uniffi::Record)]
pub struct CalendarFiled {
    pub answer: CalendarAnswer,
    pub file: Vec<u8>,
}

/// Go To's card: the text typed, sent as it changes; Enter, Escape and closing, sent in the order they came. The rows,
/// their order and what Enter does are the core's (`cera_core::remote`, Go To).
#[derive(uniffi::Object)]
pub struct GoToCard {
    asks: tokio::sync::mpsc::UnboundedSender<Asked>,
    /// The text in the field, as last typed or as a level opened with it.
    typed: Arc<Mutex<String>>,
}

#[uniffi::export]
impl GoToCard {
    /// Opens Go To's top level over the window `here` (`mail`, `calendar`, `contacts`), `text` in its field.
    pub fn open(&self, here: String, text: String) {
        locked(&self.typed).clone_from(&text);
        let _ = self.asks.send(Asked::Go(GoTo::Open { here, text }));
    }

    /// [`GoToCard::open`] over the Mail window whose list is the view `view` ([`OpenView::wire`]): the rows selected in
    /// it give Go To their verbs and commands. `day_first`, the locale's numeric dates, for Snooze's level.
    pub fn open_mail(&self, text: String, view: u64, day_first: bool) {
        locked(&self.typed).clone_from(&text);
        let _ = self.asks.send(Asked::Go(GoTo::OpenMail { text, view, day_first, rows: Vec::new() }));
    }

    /// [`GoToCard::open_mail`] over a conversation's own window, whose view is `view` and whose message is the row
    /// `key`: that message stands for the selection (its actions, its sender, Move to, Label As, Snooze).
    pub fn open_viewer(&self, text: String, view: u64, key: String, day_first: bool) {
        locked(&self.typed).clone_from(&text);
        let _ = self.asks.send(Asked::Go(GoTo::OpenMail { text, view, day_first, rows: vec![key] }));
    }

    /// Move to… (`move-to`), Label As… (`label-as`) or Snooze… (`snooze`) over the Mail list's rows `rows`, by their
    /// keys, in the list `view` where they are a list's (the row after them is selected once they leave it). The
    /// targets, the words and what Enter does are the core's.
    pub fn open_picker(&self, command: String, rows: Vec<String>, view: Option<u64>, day_first: bool) {
        locked(&self.typed).clear();
        let text = String::new();
        let go = match command.as_str() {
            "snooze" => GoTo::OpenSnooze { rows, text, day_first, view },
            "label-as" => GoTo::OpenPicker { picker: cera_wire::messages::Picker::Label, rows, text, view },
            _ => GoTo::OpenPicker { picker: cera_wire::messages::Picker::Move, rows, text, view },
        };
        let _ = self.asks.send(Asked::Go(go));
    }

    /// [`GoToCard::open`] over the Contacts window, with what it shows and has selected, for the commands that act on it.
    pub fn open_contacts(&self, text: String, facts: ContactsFacts) {
        locked(&self.typed).clone_from(&text);
        let _ = self.asks.send(Asked::Go(GoTo::OpenContacts { text, facts }));
    }

    /// [`GoToCard::open`] over the Calendar window, with what it shows; `dates` opens Go To's date mode (⇧⌘T).
    pub fn open_calendar(&self, text: String, facts: CalendarFacts, dates: bool) {
        locked(&self.typed).clone_from(&text);
        let _ = self.asks.send(Asked::Go(GoTo::OpenCalendar { text, facts, dates }));
    }

    /// The time zone picker for the event open (`purpose` `start` or `end`, its zone `current`), `text` in its field.
    pub fn open_zones(&self, text: String, purpose: String, current: Option<String>) {
        locked(&self.typed).clone_from(&text);
        let _ = self.asks.send(Asked::Go(GoTo::OpenZones { text, purpose, current }));
    }

    /// The person popover on a name: Go To's person level for `address`, met as `name` in the account `account` (or
    /// the account of the event `event`, an occurrence's key), over the window `here`, its card on top. Escape at it
    /// closes.
    pub fn open_person(&self, here: String, name: String, address: String, account: Option<String>, event: Option<String>) {
        locked(&self.typed).clear();
        let _ = self.asks.send(Asked::Go(GoTo::OpenPerson { here, name, address, account, event }));
    }

    /// The text in the field now.
    pub fn typed(&self, text: String) {
        locked(&self.typed).clone_from(&text);
        let _ = self.asks.send(Asked::Go(GoTo::Type { text }));
    }

    /// Enter, or a click, on row `at` of the rows the card shows, which are those of `shown_for`. Where the field holds
    /// newer text, the core acts on that text's first row (rule 7).
    pub fn enter(&self, at: u32, shown_for: String) {
        let text = locked(&self.typed).clone();
        let _ = self.asks.send(Asked::Go(GoTo::Enter { text, shown_for, at }));
    }

    /// Escape, or Backspace in the empty field: back a level, or closed at the top.
    pub fn back(&self) {
        let _ = self.asks.send(Asked::Go(GoTo::Back));
    }

    /// Closed without Enter: ⌘K again, a click outside.
    pub fn close(&self) {
        let _ = self.asks.send(Asked::Go(GoTo::Close));
    }
}

/// A view opened. Closed, or dropped, nothing more comes of it.
#[derive(uniffi::Object)]
pub struct OpenView {
    id: u64,
    inner: std::sync::Weak<Inner>,
}

#[uniffi::export]
impl OpenView {
    /// A mailbox's: the person scrolled to the end of what it holds.
    pub fn more(&self) {
        let Some(inner) = self.inner.upgrade() else { return };
        let Some((view, client)) = locked(&inner.state).views.get(&self.id).and_then(|watched| watched.wire.clone()) else { return };
        inner.runtime.spawn(async move {
            let _ = client.more(view).await;
        });
    }

    /// A conversation's: what it asks of message `message`, answered by the core; where the connection ended or the
    /// view is not open on it, a refusal Try Again may mend.
    pub async fn reading(&self, ask: ReadingAsk) -> ReadingReply {
        let lost = || ReadingReply { answer: ReadingAnswer::Refused { words: words::LOST.to_owned(), retry: true }, tail: Vec::new() };
        let Some(inner) = self.inner.upgrade() else { return lost() };
        let Some((view, client)) = locked(&inner.state).views.get(&self.id).and_then(|watched| watched.wire.clone()) else { return lost() };
        match inner.runtime.spawn(async move { client.reading(ask.on(view)).await }).await {
            Ok(Ok((answer, tail))) => ReadingReply { answer, tail },
            Ok(Err(Lost)) | Err(_) => lost(),
        }
    }

    /// A conversation's: message `message`'s body shows on screen, or stopped showing; the core marks it read as
    /// Mark Messages as Read says.
    pub fn showing(&self, message: u64, shown: bool) {
        let Some(inner) = self.inner.upgrade() else { return };
        let Some((view, client)) = locked(&inner.state).views.get(&self.id).and_then(|watched| watched.wire.clone()) else { return };
        inner.runtime.spawn(async move {
            let _ = client.showing(view, message, shown).await;
        });
    }

    /// A mailbox's: the rows selected now, by their keys; the core answers through the listener's `selected`.
    pub fn select(&self, rows: Vec<String>) {
        let Some(inner) = self.inner.upgrade() else { return };
        let Some((view, client)) = locked(&inner.state).views.get(&self.id).and_then(|watched| watched.wire.clone()) else { return };
        inner.runtime.spawn(async move {
            let _ = client.select(view, rows).await;
        });
    }

    /// The view's number on the wire now, for a command acted on in it; none before it is open.
    pub fn wire(&self) -> Option<u64> {
        let inner = self.inner.upgrade()?;
        locked(&inner.state).views.get(&self.id).and_then(|watched| watched.wire.as_ref().map(|(view, _)| *view))
    }

    pub fn close(&self) {
        let Some(inner) = self.inner.upgrade() else { return };
        let watched = locked(&inner.state).views.remove(&self.id);
        if let Some(task) = watched.and_then(|watched| watched.task) {
            task.abort();
        }
    }
}

impl Drop for OpenView {
    fn drop(&mut self) {
        self.close();
    }
}

/// A sign-in under way.
#[derive(uniffi::Object)]
pub struct SignInHandle {
    cancel: Arc<Notify>,
}

#[uniffi::export]
impl SignInHandle {
    /// Cancels it: it ends as cancelled.
    pub fn cancel(&self) {
        self.cancel.notify_one();
    }
}

impl Inner {
    /// Makes the connection on the model's runtime, unless one is being made.
    fn connect(this: &Arc<Self>) {
        {
            let mut state = locked(&this.state);
            if state.connecting || state.client.is_some() {
                return;
            }
            state.connecting = true;
        }
        let inner = Arc::clone(this);
        this.runtime.spawn(async move {
            let reached = inner.reach().await;
            locked(&inner.state).connecting = false;
            match reached {
                Ok((client, events)) => Self::connected(&inner, client, events),
                Err(page) => inner.host.connection(page),
            }
        });
    }

    /// The socket, the core opened where nothing answers, its code checked, hello: the client, or what to show.
    async fn reach(&self) -> Result<(Client, tokio::sync::mpsc::UnboundedReceiver<Event>), Connection> {
        let Some(socket) = self.socket.clone() else {
            return Err(Connection::Stopped { page: words::no_container() });
        };
        let mut opened: Option<Instant> = None;
        loop {
            let host = Arc::clone(&self.host);
            let check = move |fd: std::os::fd::RawFd| match host.check_core(fd) {
                CoreCheck::Passed { .. } => Ok(()),
                CoreCheck::Refused { why } => Err(why),
            };
            match Client::over(&socket, self.app, Some(self.tree.clone()), check).await {
                Ok(connected) => return Ok(connected),
                Err(ConnectError::Unreachable(error)) => {
                    let since = *opened.get_or_insert_with(|| {
                        self.host.note(format!("nothing answers on core.sock ({error}): opening the core"));
                        self.host.open_core();
                        Instant::now()
                    });
                    if since.elapsed() > START_PATIENCE {
                        self.host.note(format!("the core did not start within ten seconds: {error}"));
                        return Err(Connection::Stopped { page: words::did_not_start() });
                    }
                    tokio::time::sleep(TRY_EVERY).await;
                }
                Err(ConnectError::NotPassed(why)) => {
                    self.host.note(format!("the core did not pass the check of its code: {why}"));
                    return Err(Connection::Stopped { page: words::not_passed() });
                }
                Err(ConnectError::Closed) => {
                    self.host.note("the core closed the connection before answering hello: not connecting again until Try Again".to_owned());
                    return Err(Connection::Stopped { page: words::closed_unanswered() });
                }
                Err(ConnectError::Refused { why: Refusal::OtherTree, words }) => {
                    self.host.note(format!("the core is another copy's: {words}"));
                    return Err(Connection::Stopped { page: words::other_tree(words) });
                }
                Err(ConnectError::Refused { why: Refusal::OtherBuild, words }) => {
                    if self.restarted {
                        self.host.note("the core is still another build after this app restarted for it".to_owned());
                        return Err(Connection::Stopped { page: words::still_earlier() });
                    }
                    self.host.note(format!("the core is another build: {words}"));
                    self.host.restart();
                    return Err(Connection::Restarting { words });
                }
                Err(ConnectError::Wire(error)) => {
                    self.host.note(format!("the core's answer to hello could not be read: {error}"));
                    return Err(Connection::Stopped { page: words::closed_unanswered() });
                }
            }
        }
    }

    /// Welcome: the views opened on the new connection, and what the core says followed until it ends.
    fn connected(this: &Arc<Self>, client: Client, mut events: tokio::sync::mpsc::UnboundedReceiver<Event>) {
        let client = Arc::new(client);
        let ids: Vec<u64> = {
            let mut state = locked(&this.state);
            state.client = Some(Arc::clone(&client));
            state.welcomes.push_back(Instant::now());
            while state.welcomes.len() > SHORT_LIVES {
                state.welcomes.pop_front();
            }
            state.views.keys().copied().collect()
        };
        let said = locked(&this.state).windows;
        if let Some(windows) = said {
            let client = Arc::clone(&client);
            this.runtime.spawn(async move {
                let _ = client.windows(windows).await;
            });
        }
        let front = locked(&this.state).front.clone();
        if front.is_some() {
            let client = Arc::clone(&client);
            this.runtime.spawn(async move {
                let _ = client.front(front).await;
            });
        }
        if locked(&this.state).editing {
            let client = Arc::clone(&client);
            this.runtime.spawn(async move {
                let _ = client.editing(true).await;
            });
        }
        this.host.note(format!("connected to the core, which welcomed {}", this.name));
        this.host.connection(Connection::Connected);
        for id in ids {
            Self::watch(this, &client, id);
        }
        let inner = Arc::clone(this);
        this.runtime.spawn(async move {
            while let Some(event) = events.recv().await {
                match event {
                    Event::Routed(route) => inner.host.routed(route, Needs::Window),
                    Event::Needing(route, needs) => inner.host.routed(route, needs),
                    Event::Failed { ask, words } => inner.host.failed(ask, words),
                    Event::Holding(page) => inner.host.connection(Connection::Holding { page }),
                    Event::Look { ask, look } => inner.host.look(ask, look),
                    Event::Said(words) => inner.host.said(words),
                    Event::Selected { view, selection } => {
                        if let Some(listener) = inner.listener_of(&client, view) {
                            listener.selected(selection);
                        }
                    }
                    Event::Follow { view, key, select } => {
                        if let Some(listener) = inner.listener_of(&client, view) {
                            listener.follow(key, select);
                        }
                    }
                    Event::CalendarSaid { words, undo, retry } => {
                        let listener = locked(&inner.state).events_listener.clone();
                        if let Some(listener) = listener {
                            listener.said(words, undo, retry);
                        }
                    }
                    Event::CalendarGhost { key, ghost } => {
                        let listener = locked(&inner.state).events_listener.clone();
                        if let Some(listener) = listener {
                            listener.ghost(key, ghost);
                        }
                    }
                    Event::Flights(flights) => {
                        let listener = {
                            let mut state = locked(&inner.state);
                            state.flights.clone_from(&flights);
                            state.flights_listener.clone()
                        };
                        if let Some(listener) = listener {
                            listener.flights(flights);
                        }
                    }
                    Event::Suggested { field, suggestions } => {
                        let listener = locked(&inner.state).find_listeners.get(&field).cloned();
                        if let Some(listener) = listener {
                            listener.suggested(suggestions);
                        }
                    }
                    Event::Ended => break,
                }
            }
            Self::ended(&inner, &client);
        });
    }

    /// The connection ended: "Reconnecting…" and a new one, unless they keep ending at once.
    fn ended(this: &Arc<Self>, client: &Arc<Client>) {
        let flapping = {
            let mut state = locked(&this.state);
            if !state.client.as_ref().is_some_and(|now| Arc::ptr_eq(now, client)) {
                return;
            }
            state.client = None;
            for watched in state.views.values_mut() {
                if let Some(task) = watched.task.take() {
                    task.abort();
                }
                watched.wire = None;
            }
            state.welcomes.len() >= SHORT_LIVES && state.welcomes.iter().all(|welcome| welcome.elapsed() < SHORT_LIVED * SHORT_LIVES as u32)
        };
        if flapping {
            this.host.note("the connection keeps ending as soon as it is made: not connecting again until Try Again".to_owned());
            this.host.connection(Connection::Stopped { page: words::keeps_closing() });
            return;
        }
        this.host.note("the core closed the connection: reconnecting, no command sent again".to_owned());
        this.host.connection(Connection::Reconnecting { words: words::RECONNECTING.to_owned() });
        Self::connect(this);
    }

    /// The listener of the view the wire numbers `view` on `client`.
    fn listener_of(&self, client: &Arc<Client>, view: u64) -> Option<Arc<dyn ViewListener>> {
        let state = locked(&self.state);
        state
            .views
            .values()
            .find(|watched| watched.wire.as_ref().is_some_and(|(wire, on)| *wire == view && Arc::ptr_eq(on, client)))
            .map(|watched| Arc::clone(&watched.listener))
    }

    /// Opens the view `id` on `client`, its rows given to its listener until the view or the connection closes.
    fn watch(this: &Arc<Self>, client: &Arc<Client>, id: u64) {
        let (what, listener) = {
            let state = locked(&this.state);
            let Some(watched) = state.views.get(&id) else { return };
            (watched.what.clone(), Arc::clone(&watched.listener))
        };
        let client = Arc::clone(client);
        let weak = Arc::downgrade(this);
        let task = this.runtime.spawn(async move {
            let Ok(mut subscription) = client.open(what).await else { return };
            if let Some(this) = weak.upgrade()
                && let Some(watched) = locked(&this.state).views.get_mut(&id)
            {
                watched.wire = Some((subscription.view(), Arc::clone(&client)));
            }
            while let Ok(rows) = subscription.changed().await {
                listener.rows(rows.into());
            }
        });
        let mut state = locked(&this.state);
        match state.views.get_mut(&id) {
            Some(watched) => {
                if let Some(old) = watched.task.replace(task.abort_handle()) {
                    old.abort();
                }
            }
            // Closed meanwhile.
            None => task.abort(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_elsewhere_says_move_to_applications_and_connects_to_nothing() {
        struct Host(Mutex<Vec<Connection>>);
        impl AppHost for Host {
            fn check_core(&self, _fd: i32) -> CoreCheck {
                CoreCheck::Refused { why: "a test".into() }
            }
            fn open_core(&self) {
                panic!("no core is opened from outside /Applications");
            }
            fn restart(&self) {}
            fn connection(&self, now: Connection) {
                locked(&self.0).push(now);
            }
            fn routed(&self, _route: Route, _needs: Needs) {}
            fn failed(&self, _ask: u64, _words: String) {}
            fn note(&self, _line: String) {}
            fn look(&self, _ask: u64, _look: Look) {}
            fn said(&self, _words: String) {}
        }
        let host = Arc::new(Host(Mutex::new(Vec::new())));
        let model = AppClient::new(
            AppKind::Calendar,
            "Cera Calendar Dev".into(),
            "/Users/a/Downloads/Cera Mail Dev.app".into(),
            false,
            Some("/nowhere/core.sock".into()),
            false,
            Arc::clone(&host) as Arc<dyn AppHost>,
        );
        model.start();
        model.try_again();
        let said = locked(&host.0).clone();
        let [Connection::Moving { page }] = said.as_slice() else { panic!("Move to Applications alone, not {said:?}") };
        assert_eq!(page.title.as_deref(), Some("Move Cera Mail Dev to Applications"));
        let offers: Vec<&str> = page.offers.iter().map(|offer| offer.title.as_str()).collect();
        assert_eq!(offers, ["Show in Finder", "Quit Cera Calendar Dev"]);
    }
}

/// How wide a message's column may grow at the person's text size `percentage`, and where it starts to tighten, in
/// logical pixels (`cera_wire::reading::column_width`, which GNOME's pane reads too).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ColumnWidth {
    pub widest: i32,
    pub tightening: i32,
}

#[uniffi::export]
pub fn message_column_width(percentage: i32) -> ColumnWidth {
    let (widest, tightening) = cera_wire::reading::column_width(percentage);
    ColumnWidth { widest, tightening }
}

/// The total zoom of a body: the fit that shrinks a wide body to its view, times the person's size
/// (`cera_wire::reading::fitting_zoom`).
#[uniffi::export]
pub fn message_fitting_zoom(zoom: f64, content: f64, inner: f64, person: f64) -> f64 {
    cera_wire::reading::fitting_zoom(zoom, content, inner, person)
}

/// The person pane's rules and words (`cera_core::person_pane`, which GNOME's pane reads): the window width from which
/// it has a place, its width, its heading, what it says before a conversation is shown, and whether a window of `width`
/// logical pixels has room for it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PanePlace {
    pub min_width: u32,
    pub width: u32,
    pub heading: String,
    pub nothing: String,
}

#[uniffi::export]
pub fn person_pane_place() -> PanePlace {
    PanePlace {
        min_width: cera_wire::reading::PANE_MIN_WIDTH,
        width: cera_wire::reading::PANE_WIDTH,
        heading: cera_wire::reading::PANE_HEADING.to_owned(),
        nothing: cera_wire::reading::PANE_NOTHING.to_owned(),
    }
}

#[uniffi::export]
pub fn person_pane_fits(width: u32) -> bool {
    width >= cera_wire::reading::PANE_MIN_WIDTH
}

/// The title of the button that takes back a key trusted or a sender blocked (`cera_wire::reading::UNDO`).
#[uniffi::export]
pub fn reading_undo_words() -> String {
    cera_wire::reading::UNDO.to_owned()
}

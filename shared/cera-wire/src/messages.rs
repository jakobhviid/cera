//! What follows hello, both ways. The same build is at both ends (`crate::hello`), so these change freely from one
//! build to the next, [`crate::PROTOCOL`] raised with each change.

use serde::{Deserialize, Serialize};

use crate::hello::App;
use crate::views::{Rows, View, ViewChanges};


/// An app's name for one of its open views, its own to choose; the core's answers name it.
pub type ViewId = u64;

/// An app's number for one of its commands, its own to choose; the core's answer names it.
pub type Ask = u64;

/// From an app to the core.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
// A contact's form is large, and a message is made, sent and dropped once: boxing it would break the client's UniFFI types.
#[allow(clippy::large_enum_variant)]
pub enum ToCore {
    /// Opens a view: a snapshot comes, then its changes. Opening asks Proton nothing (rule 4).
    Open { view: ViewId, what: View },
    /// Closes a view: nothing more comes of it.
    Close { view: ViewId },
    /// Does one of the core's commands; one answer comes.
    Command { ask: Ask, command: Command },
    /// Carries `route` to the app `to`, waiting for its hello if it is not running. `needs` is what the route needs
    /// on the screen where the app shows it ([`Needs`]); left out, the app's window comes forward as it always did.
    Route {
        to: App,
        route: Route,
        #[serde(default, skip_serializing_if = "Needs::is_window")]
        needs: Needs,
    },
    /// Changes one setting (the Settings window): kept by the core, on this computer or at Proton, and answered as a
    /// command is ([`FromCore::Answer`], and [`FromCore::Failed`] if Proton refuses it). Asking for the value a
    /// setting has already asks Proton nothing.
    Change { ask: Ask, change: Change },
    /// Begins signing an account in through Proton's page: the page and its code come as [`FromCore::SignInPage`],
    /// then the wait's end as [`FromCore::SignInEnded`]. One sign-in at a time in the core; a second ask while one
    /// waits is given the same page.
    SignIn { ask: Ask },
    /// Stops the sign-in `ask` began: it ends as cancelled.
    CancelSignIn { ask: Ask },
    /// The answer to [`FromCore::Look`] of [`Look::Windows`]: the app's windows, as they are now.
    Shown { ask: Ask, windows: Vec<Window> },
    /// The answer to [`FromCore::Look`] of [`Look::Picture`]: whether the window was drawn, and where it was, the
    /// PNG itself the frame's tail.
    Drawn { ask: Ask, drawn: Drawn },
    /// Go To in this app's window (docs/design/mac-process-model.md, 4): served by the core from the store alone, one
    /// [`FromCore::GoTo`] answering each, in the order asked. One Go To per connection.
    GoTo { ask: Ask, go: GoTo },
    /// Mail's search field, or Go To's message mode from another app's window (DESIGN.md, "Search"): served by the
    /// core, one [`FromCore::Find`] answering each, in the order asked, and the rows found later (the content index's,
    /// Proton's) told as [`FromCore::Suggested`]. One search field per window: `field` names it among the app's (each
    /// Mail window's field and Go To's message mode are their own), each served on its own (DESIGN.md, "Search").
    Find {
        ask: Ask,
        #[serde(default, skip_serializing_if = "is_zero")]
        field: u64,
        find: Find,
    },
    /// A change to the contacts, asked by the Contacts app (`cera_core::remote::contacts_write`): one
    /// [`FromCore::Contacts`] answers it.
    Contacts { ask: Ask, request: ContactsRequest },
    /// The person scrolled to the end of what a mailbox `view` holds: its next page, asked of Proton only where the
    /// store has no more and Proton has (a person's act, rule 4).
    More { view: ViewId },
    /// The rows selected in the mailbox `view`, by their keys, each time they change: the core answers with what the
    /// selection's commands are ([`FromCore::Selected`]), and Go To acts on it. Asks nothing. On a conversation's view
    /// (a viewer, a conversation in a window of its own, which has no list) `rows` name nothing the core needs: the
    /// answer is what the one message shown can have done to it, read again with each `Select`.
    Select { view: ViewId, rows: Vec<String> },
    /// How this app's windows stand, each time that changes and again on each connection: the core process paces
    /// Proton's event loop, the calendars' checks and the content fill by the most in use of its apps' (ARCHITECTURE.md,
    /// "The event loop slows when no window is open"). An app that has not said counts as in use.
    Windows { windows: Windows },
    /// A composer's session (`crate::composer`): one [`FromCore::Composer`] answers it; a file's bytes are the frame's
    /// tail ([`crate::composer::ComposerRequest::Attach`]).
    Composer { ask: Ask, request: crate::composer::ComposerRequest },
    /// The person changed the text of the composer `composer` (a keystroke): the core's save pace counts it, and asks
    /// for the document when a save is due ([`FromCore::ComposerWants`]). Never answered, and asks Proton nothing.
    ComposerTyped { composer: crate::composer::ComposerId },
    /// What a conversation `view` asks of its messages (a body, a picture, a file, a link clicked): one
    /// [`FromCore::Reading`] answers it, what it carries in the frame's tail. Only of a message the view shows.
    Reading { ask: Ask, request: ReadingRequest },
    /// The body of message `message` in the conversation `view` shows on screen (`shown`), or stopped showing (folded,
    /// scrolled away, its window behind): the core marks it read once it has shown for Mark Messages as Read's delay,
    /// if it still shows then, those due together in one request (`cera_core::reading::READS_TOGETHER`).
    Showing { view: ViewId, message: u64, shown: bool },
    /// The conversation in front of the person (its mailbox row key, [`crate::views::MessageLine::key`]), each time it
    /// changes: none while the window is not the one in front. New mail in it does not notify.
    Front { conversation: Option<String> },
    /// A change of events asked by the Calendar app (`cera_core::remote::calendar_edit`): one [`FromCore::Calendar`]
    /// answers it.
    Calendar { ask: Ask, request: CalendarRequest },
    /// Whether an event or a contact is being edited in this app (an event's card or the new event's, a contact's
    /// form), each time that changes: a restart for an update waits until none is (`cera_core::update_restart`).
    /// Asks Proton nothing.
    Editing { editing: bool },
    /// A link to open that is not in a message's body (an event's Join, Go To's Join Meeting), for `account` (none:
    /// the core's choice): the core says where it goes ([`FromCore::Link`]), by the one route every Proton Meet link
    /// takes (`cera_core::meet::route`). Asks Proton nothing.
    Link { ask: Ask, account: Option<String>, href: String },
    /// A drag begun, a file it promised, or Cera's items over or dropped on a target (`crate::drag`): one
    /// [`FromCore::Drag`] answers it, a file's bytes in its tail.
    Drag { ask: Ask, request: crate::drag::DragRequest },
    /// A sidebar row's menu, dialogs and acts (`crate::places`): one [`FromCore::Place`] answers it. A `Do` of an act
    /// asks Proton what the same choice asks in GNOME's window; the rest read the store.
    Place { ask: Ask, request: crate::places::PlaceRequest },
    /// A Proton Meet meeting opened, joined, acted in or left (`crate::meeting`): one [`FromCore::Meeting`] answers it.
    /// Only opening and joining ask Proton (a person's acts); the rest goes over the meeting's own session and call.
    Meeting { ask: Ask, request: crate::meeting::MeetingRequest },
    /// The call's pictures of the meeting `meeting` wanted (`on`) or no longer: each tile's latest comes as a
    /// [`FromCore::Picture`] while wanted, a picture not yet sent replaced by the next. Never answered. Asks Proton
    /// nothing.
    Pictures { meeting: String, on: bool },
    /// Where this app's window is now (`crate::kept`), each time that changes, once the window has been put back where
    /// it was ([`ToCore::Restore`]). Never answered. Asks Proton nothing.
    Kept { request: crate::kept::KeptRequest },
    /// A window just opened asks to be put back where it was kept: [`FromCore::Restored`] answers with the routes that
    /// do it, in order, none where nothing was kept or nothing kept can be found again. Asks Proton nothing.
    Restore { ask: Ask },
}

/// How a body is asked for: its quoted text, its remote content and pictures inside it (none: as the person's mail
/// settings say), and its background (`standard`, `light`, `dark`), and the window's link colour in each style
/// (`#rrggbb`), for a body drawn on the window.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyShowing {
    pub quote: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedded: Option<bool>,
    pub background: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_light: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_dark: Option<String>,
}

/// What a conversation view asks of one of its messages, by the store's ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "asks", rename_all = "kebab-case")]
pub enum ReadingRequest {
    /// The body, cleaned, as `showing` says: [`ReadingAnswer::Body`], the HTML its tail. Four at a time per
    /// conversation, the rest waiting their turn (`cera_core::reading::BODIES_AT_ONCE`).
    Body { view: ViewId, message: u64, showing: BodyShowing },
    /// A picture the body asks for at `url` (`cid:`, `proton-https:`), through Proton's proxy for one from the web:
    /// [`ReadingAnswer::Picture`], its bytes the tail.
    Picture { view: ViewId, message: u64, url: String },
    /// A file of the message, decrypted: [`ReadingAnswer::File`], its bytes the tail. `preview` asks it for Quick
    /// Look: a file over the preview's size ([`crate::PROTOCOL`] 90) is refused in the preview's words, not fetched.
    File {
        view: ViewId,
        message: u64,
        file: u64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        preview: bool,
    },
    /// Show Headers (`original` false) or Show Original: [`ReadingAnswer::Text`], the text the tail.
    Text { view: ViewId, message: u64, original: bool },
    /// A link in the body clicked: what to do with it ([`ReadingAnswer::Link`]).
    Link { view: ViewId, message: u64, href: String },
    /// Edit… on a scheduled message, once the person said yes to its question: the scheduled send cancelled, the
    /// message in Drafts.
    EditScheduled { view: ViewId, message: u64 },
    /// Unsubscribe on a newsletter's notice: the list's own link asked, the message marked at Proton;
    /// [`ReadingAnswer::Done`] once Proton has it.
    Unsubscribe { view: ViewId, message: u64 },
    /// Send Read Receipt on the notice of a message that asks for one (`cera_core::read_receipt`): one request;
    /// [`ReadingAnswer::Done`] once Proton has it, the body then asked for again to show the notice sent.
    ReadReceipt { view: ViewId, message: u64 },
    /// The calendar card of the message (an invitation, or an attendee's answer to an event the person organizes):
    /// [`ReadingAnswer::Invitation`]. `afresh` the first time the conversation shows the message, which reads it
    /// through the SDK's RSVP support; else what was read then, asking Proton nothing.
    Invitation { view: ViewId, message: u64, afresh: bool },
    /// Answers the invitation in the message: `accept`, `maybe` or `decline`. The answer is shown at once and waits the
    /// account's Undo Send delay ([`ReadingAnswer::InvitationHeld`]); [`Self::InvitationSettle`] then waits for its end.
    /// With `note`, Reply with a Note's words to every participant, sent with the answer (and waiting with it).
    InvitationAnswer {
        view: ViewId,
        message: u64,
        answer: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Reply with a Note's field as typed: its count and whether Send may go with the answer chosen (`answer`, none yet),
    /// as the web calendar's Send is enabled against what the person's copy holds: [`ReadingAnswer::InvitationNote`].
    /// Reads the store only.
    InvitationNote { view: ViewId, message: u64, note: String, #[serde(default, skip_serializing_if = "Option::is_none")] answer: Option<String> },
    /// Waits for the end of the answer held as `hold`: [`ReadingAnswer::InvitationSettled`].
    InvitationSettle { view: ViewId, message: u64, hold: u64 },
    /// Undo on the answer held as `hold`, inside its wait: [`ReadingAnswer::Done`], or a refusal where it has gone.
    InvitationUndo { view: ViewId, message: u64, hold: u64 },
    /// Remove from Calendar on a cancelled invitation still in the calendar, mailing no one:
    /// [`ReadingAnswer::Invitation`] with the card saying it is removed, or a refusal.
    InvitationRemove { view: ViewId, message: u64 },
    /// The message's lock, its popover and the Proton badge, read once its body shows (`cera_core::lock`):
    /// [`ReadingAnswer::Lock`]. Asks Proton what the SDK asks to check a signature, once per sender.
    Lock { view: ViewId, message: u64 },
    /// Trust This Key in the lock's popover: the sender's key pinned in their contact; [`ReadingAnswer::Trusted`], whose
    /// `token` [`Self::UntrustKey`] takes back.
    TrustKey { view: ViewId, message: u64 },
    /// Undo on the toast of Trust This Key: the key unpinned, and the contact deleted where Trust This Key made it.
    UntrustKey { view: ViewId, message: u64, token: u64 },
    /// What the protection did to the message, for its shield (`cera_core::privacy`): [`ReadingAnswer::Shield`], read
    /// from the store, asking Proton nothing. `wait` answers only when it changed (or after a while), for a shield
    /// whose answer said `more`.
    Shield { view: ViewId, message: u64, wait: bool },
    /// The message shown on `background` (`standard`, `light`, `dark`), remembered for its sender
    /// (`cera_core::bodies::BySender`): [`ReadingAnswer::Done`]; the body is then asked for again.
    Background { view: ViewId, message: u64, background: String },
    /// Print…: the message as paper has it, its head over its body opened light, as a page: [`ReadingAnswer::Print`],
    /// the HTML its tail.
    Print { view: ViewId, message: u64 },
    /// Save as File…: the message as an `.eml`, [`ReadingAnswer::File`], its bytes the tail; a message that expires is
    /// asked about first ([`ReadingAnswer::Asks`]) unless `confirmed`.
    SaveAsFile { view: ViewId, message: u64, confirmed: bool },
    /// Report Phishing… or Block Sender… (`act`: `report-phishing`, `block-sender`) on the message's sender: asked first
    /// ([`ReadingAnswer::Asks`]) unless `confirmed`, then done ([`ReadingAnswer::Done`]); Block Sender's Undo is the
    /// core's one Undo (`undo`).
    Sender { view: ViewId, message: u64, act: String, confirmed: bool },
    /// The person inspector's Recent Mail and Upcoming Events for `address`, met on the message `message`: read from
    /// every open account's store (`cera_core::person_lists`), asking Proton nothing; [`ReadingAnswer::PersonLists`].
    PersonLists { view: ViewId, message: u64, address: String },
}

impl ReadingRequest {
    /// The view it asks in.
    pub fn view(&self) -> ViewId {
        self.of().0
    }

    /// The message it asks of.
    pub fn message(&self) -> u64 {
        self.of().1
    }

    fn of(&self) -> (ViewId, u64) {
        match self {
            Self::Body { view, message, .. }
            | Self::Picture { view, message, .. }
            | Self::File { view, message, .. }
            | Self::Text { view, message, .. }
            | Self::Link { view, message, .. }
            | Self::EditScheduled { view, message }
            | Self::Unsubscribe { view, message }
            | Self::ReadReceipt { view, message }
            | Self::Invitation { view, message, .. }
            | Self::InvitationAnswer { view, message, .. }
            | Self::InvitationNote { view, message, .. }
            | Self::InvitationSettle { view, message, .. }
            | Self::InvitationUndo { view, message, .. }
            | Self::InvitationRemove { view, message }
            | Self::Lock { view, message }
            | Self::TrustKey { view, message }
            | Self::UntrustKey { view, message, .. }
            | Self::Shield { view, message, .. }
            | Self::Background { view, message, .. }
            | Self::Print { view, message }
            | Self::SaveAsFile { view, message, .. }
            | Self::Sender { view, message, .. }
            | Self::PersonLists { view, message, .. } => (*view, *message),
        }
    }
}

/// The core's answer to a [`ReadingRequest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
pub enum ReadingAnswer {
    Body { body: BodyShown },
    /// A picture of the body: its type, and the name of the file it is where the message sent it inside itself (`cid:`),
    /// which the app gives the web view so a picture dragged out keeps it.
    Picture {
        mime: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// A file's bytes, its name to keep it by, and the question to ask before it is opened, where it runs when opened.
    File {
        name: String,
        mime: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asks: Option<Question>,
    },
    /// A message's own text, `title` its window's ("Headers", "Original").
    Text { title: String },
    Link { opening: LinkOpening },
    /// Done, with what to say, if anything.
    Done {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<String>,
    },
    /// Not done, in the core's words; `retry` where trying again may help.
    Refused { words: String, retry: bool },
    /// The message's calendar card, or the line "Anna accepted “Lunch”" for an attendee's answer put into an event the
    /// person organizes; neither for a message that has no calendar part.
    Invitation {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<crate::invitation::InvitationCard>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<String>,
    },
    /// The answer is held: `said` the words with who is told and when, `seconds` the wait, `hold` its number for Undo
    /// and the wait's end, and the card as it shows meanwhile (the answer chosen, answering).
    InvitationHeld { said: String, seconds: u32, hold: u64, card: crate::invitation::InvitationCard },
    /// The note's field as typed: its count ("12/128") and whether Send may go.
    InvitationNote { count: String, ready: bool },
    /// The held answer ended: how, the card as it now stands where it was sent (or as it was where it was not), and
    /// what to say of it where Proton did not take it.
    InvitationSettled {
        outcome: crate::invitation::Settled,
        card: crate::invitation::InvitationCard,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<String>,
    },
    /// The lock, its popover and the badge.
    Lock { lock: crate::reading::LockShown },
    /// A key trusted: `said` the toast's words, `undo` its button's title, `token` what takes it back.
    Trusted { said: String, undo: String, token: u64 },
    /// What the protection did to the message.
    Shield { shield: crate::reading::ShieldShown },
    /// A page to print: `title` its job's name, the HTML its tail.
    Print { title: String },
    /// Asked before it is done: the question with its two buttons.
    Asks { question: Question },
    /// A person's Recent Mail and Upcoming Events, as the Contacts card's rows say them (`CardRow`s of the kinds
    /// `recent-mail`, `upcoming-event`, `list-empty`, `list-act`), each line opening where its `route` says.
    PersonLists { rows: Vec<crate::views::CardRow> },
}

/// A body as its card shows it besides its HTML: the lines of notices over it, its quote's button, its files, and how
/// it is drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyShown {
    pub lines: Vec<NoticeShown>,
    /// Show Quoted Text or Hide Quoted Text, where it quotes earlier messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<BodyOffer>,
    /// On a white page as it was made.
    pub light: bool,
    /// On the window's own background, in its style: the page is transparent.
    pub on_window: bool,
    /// The background it was asked on: `standard`, `light` or `dark` (the one remembered for its sender, or the one the
    /// switcher chose), for the switcher to mark.
    #[serde(default)]
    pub background: String,
    /// "2 Attachments", where it has files to show; Save All… over two or more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_all: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileCard>,
}

/// One line of notices over a body: its words and its buttons.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticeShown {
    pub words: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<BodyOffer>,
}

/// A body's button: the body asked for again as `showing` says (Load, Show, Show Quoted Text), one of the core's
/// commands on the message (`not-spam`, `unsubscribe`), or Edit… (`edit-scheduled`), which asks `asks` first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyOffer {
    pub title: String,
    pub act: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub showing: Option<BodyShowing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks: Option<Question>,
}

/// A file's card under a body.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileCard {
    pub id: u64,
    pub name: String,
    pub mime: String,
    pub size: String,
    pub spoken: String,
    pub tooltip: String,
    /// Its menu's Save….
    pub save: String,
    /// "Open" or "Open…" where it asks first.
    pub open: String,
}

/// What a link clicked does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "opening", rename_all = "kebab-case")]
pub enum LinkOpening {
    /// Opened at once in the browser; `failed` what to say where the platform cannot open it.
    Open { href: String, failed: String },
    /// Opened at once with the app `app` (Proton's Meet app, Open Meet Links In; its bundle's path on the Mac), never
    /// the address's default app, which may be Cera; `failed` as for `Open`, where the app would not open it.
    OpenWith { href: String, app: String, failed: String },
    /// Asked first: the reason, the address split around its host to bold it where it stands, and the question's
    /// heading and buttons (`cancel` the default, `open` the destructive one).
    Ask { href: String, title: String, words: String, before: String, host: String, after: String, cancel: String, copy: String, open: String },
    /// Not opened, with Copy Link.
    Refused { href: String, words: String, copy: String },
    /// Opened in Cera's Meet window (Open Meet Links In: Cera), which is Mail's: the app that asked routes
    /// [`Route::Meeting`] to Mail, or takes it itself where it is Mail.
    Meeting { account: Option<String>, href: String },
}

/// How an app's windows stand: one on screen in the app in front (`in-use`), shown but behind another app or covered
/// (`behind`), or none shown (`closed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Windows {
    InUse,
    Behind,
    Closed,
}

/// From the core to an app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
// A contact's form is large, and a message is made, sent and dropped once: boxing it would break the client's UniFFI types.
#[allow(clippy::large_enum_variant)]
pub enum FromCore {
    /// A view's rows, whole: first after it opens, and again in place of the changes an app fell behind on.
    Snapshot { view: ViewId, rows: Rows },
    /// What changed in a view since its last snapshot or changes.
    Changes { view: ViewId, changes: ViewChanges },
    /// A command's answer.
    Answer { ask: Ask, outcome: Outcome },
    /// Proton did not take a change the core answered done: the store is as it was, and the app says why.
    Failed { ask: Ask, words: String },
    /// A link the core carries to this app (DESIGN.md, "How the windows link"), with what it `needs` on the screen
    /// ([`Needs`]).
    Routed {
        route: Route,
        #[serde(default, skip_serializing_if = "Needs::is_window")]
        needs: Needs,
    },
    /// The core is not open, and asks Proton nothing (docs/design/mac-process-model.md, 5 and 6): it started held,
    /// or the Keychain would not give the key to the accounts. The one page each app shows in its window's place.
    Holding { page: Page },
    /// The sign-in `ask` began: the page for the app to open in the browser from the front, the code the person
    /// matches there and how a screen reader says it, and the waiting page to show over the code.
    SignInPage { ask: Ask, page: String, code: String, spoken: String, shown: Page },
    /// The sign-in `ask` ended.
    SignInEnded { ask: Ask, end: SignInEnd },
    /// The core says something to the window in use, once: the request guard stopped a kind of request (a loop in Cera,
    /// said as `cera_core::guard::Stop::words`). The app shows it in its front window and never repeats it.
    Said { words: String },
    /// An AI agent looks at Cera (the MCP server's Interface tools, `cera_core::mcp`): the app answers with
    /// [`ToCore::Shown`] or [`ToCore::Drawn`] for this `ask`, at once, never replaying it.
    Look { ask: Ask, look: Look },
    /// The answer to [`ToCore::GoTo`] `ask`.
    GoTo { ask: Ask, answer: GoToAnswer },
    /// The answer to [`ToCore::Find`] `ask`.
    Find { ask: Ask, answer: FindAnswer },
    /// The search field's suggestions grown since its last answer: the content index's matches and Proton's appended
    /// below the rows shown (never between them), a row shown already now saying it was found by both, and the line
    /// under them. For the text `suggestions.shown_for`; an app whose field says something else since drops it. For
    /// the field `field` ([`ToCore::Find`]).
    Suggested {
        #[serde(default, skip_serializing_if = "is_zero")]
        field: u64,
        suggestions: Suggestions,
    },
    /// The answer to [`ToCore::Link`] `ask`.
    Link { ask: Ask, opening: LinkOpening },
    /// The answer to [`ToCore::Drag`] `ask`, a file's bytes the frame's tail.
    Drag { ask: Ask, answer: crate::drag::DragAnswer },
    /// The answer to [`ToCore::Place`] `ask`.
    Place { ask: Ask, answer: crate::places::PlaceAnswer },
    /// The answer to [`ToCore::Restore`] `ask`: the routes that put the window back, in order.
    Restored { ask: Ask, routes: Vec<Route> },
    /// The answer to [`ToCore::Contacts`] `ask`.
    Contacts { ask: Ask, answer: ContactsAnswer },
    /// What the rows selected in the mailbox `view` can have done to them now (`cera_core::mail_window`).
    Selected { view: ViewId, selection: Selection },
    /// Rows selected in the mailbox `view` left it by the person's act: `key` is the row to select next (as Settings'
    /// After Archiving or Deleting says), or, where `select` is false, the one to give the keyboard's focus to with
    /// nothing selected (Back to the List).
    Follow { view: ViewId, key: String, select: bool },
    /// The answer to [`ToCore::Composer`] `ask`.
    Composer { ask: Ask, answer: crate::composer::ComposerAnswer },
    /// How the composer `composer` stands now, whole: a token checked, a file uploaded, the draft saved.
    ComposerState { composer: crate::composer::ComposerId, state: crate::composer::ComposerState },
    /// The save pace asks for the composer's document: the app answers with [`crate::composer::ComposerRequest::Save`].
    ComposerWants { composer: crate::composer::ComposerId },
    /// The messages on their way and the drafts just discarded, said whole to every Mail app each time they change
    /// and as it connects: the sidebar's foot shows them, with Undo.
    Flights { flights: Vec<crate::composer::Flight> },
    /// The answer to [`ToCore::Reading`] `ask`.
    Reading { ask: Ask, answer: ReadingAnswer },
    /// The answer to [`ToCore::Calendar`] `ask`.
    Calendar { ask: Ask, answer: CalendarAnswer },
    /// A change of events that ended after its answer, said to every Calendar app: one that told people sent once its
    /// wait was over, or refused by Proton (`retry` where asking again may help). `undo` says whether Undo has
    /// something to take back now.
    CalendarSaid { words: String, undo: bool, retry: bool },
    /// Where the move keys put the event `key` until they rest, drawn as a ghost; none once the move is made or let go.
    CalendarGhost { key: String, ghost: Option<crate::calendar::EventGhost> },
    /// The answer to [`ToCore::Meeting`] `ask`.
    Meeting { ask: Ask, answer: crate::meeting::MeetingAnswer },
    /// A tile's latest picture in the meeting `meeting` ([`ToCore::Pictures`]): `tile` the person's ID in the meeting,
    /// "me" for this person's own camera; NV12 of `width` by `height` in the frame's tail, an empty tail where the
    /// tile has no picture now.
    Picture { meeting: String, tile: String, width: u32, height: u32 },
}

/// What the rows selected can have done to them: which of the core's commands are on (a verb with an opposite by the
/// way that applies: `mark-unread` where every row is read), which that a selection turns are off now (dimmed), which
/// are left out of the menus (the other way of such a
/// verb, while there is a selection), and the context menu of the rows, in the one order, its sections split by
/// separators.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub on: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<String>,
    pub menu: Vec<crate::views::MenuItem>,
    /// With more than one row selected: what the pane says and offers (DESIGN.md, "Several selected").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub several: Option<SeveralSelected>,
}

/// The pane for several rows selected: "3 Messages Selected" and the actions for all of them, the core's words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeveralSelected {
    pub title: String,
    pub actions: Vec<crate::views::MenuItem>,
}

/// What an app asks of Go To (DESIGN.md, "What Go To is for, and its rules"). The rows, their words, their order and
/// what Enter does are the core's; the app draws the card, moves the highlight and sends Enter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "go", rename_all = "kebab-case")]
pub enum GoTo {
    /// Opens Go To's top level over the app's window `here` (`mail`, `calendar`, `contacts`), `text` in its field:
    /// what it searches is gathered now (rule 7), from the store alone.
    Open { here: String, text: String },
    /// [`GoTo::Open`] over the Contacts window, with what it shows and has selected, for the commands that act on it.
    OpenContacts { text: String, facts: ContactsFacts },
    /// [`GoTo::Open`] over the Calendar window, with what it shows, for its commands, its calendars' rows and the date
    /// row; `dates` opens Go To's date mode instead of its top level (⇧⌘T).
    OpenCalendar {
        text: String,
        facts: CalendarFacts,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        dates: bool,
    },
    /// [`GoTo::Open`] over the Mail window whose list is the view `view` (DESIGN.md, "What Go To is for, and its
    /// rules", rule 4): the rows selected in it, as the core last heard them ([`ToCore::Select`]), give Go To their
    /// verbs ("Move to Receipts", "Label As Travel"), the message in view's actions and sender first, and the
    /// window's commands that apply to them. `day_first`, for Snooze's level opened from it, as
    /// [`GoTo::OpenSnooze`]'s. `rows`, from a window that shows a message and no list (a conversation's own window):
    /// its message, by its key, in place of a list's selection.
    OpenMail {
        text: String,
        view: ViewId,
        #[serde(default = "day_first")]
        day_first: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rows: Vec<String>,
    },
    /// Move to… or Label As… over the Mail list's rows `rows` (by their keys), `text` in its field: the targets and
    /// labels the core offers for them, read from the store; Enter moves or labels, and ⌘Z takes it back. `view`, the
    /// list they are in, where they are a list's: the row after them is selected once they leave it
    /// ([`FromCore::Follow`]), and rows that are not its selection (a hover button's) are named in the title.
    OpenPicker {
        picker: Picker,
        rows: Vec<String>,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<ViewId>,
    },
    /// Snooze's level over the Mail list's rows `rows` (by their keys, [`crate::views::MessageLine::key`]), `text` in
    /// its field (docs/design/typed-times.md): Proton's times, and a time typed read into rows by the core, from the
    /// store alone; Enter snoozes until the row's moment, one request to Proton, and ⌘Z takes it back. `day_first`:
    /// the locale writes numeric dates day first ("3/4" is 3 April first). `view`, as [`GoTo::OpenPicker`]'s.
    OpenSnooze {
        rows: Vec<String>,
        text: String,
        #[serde(default = "day_first")]
        day_first: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<ViewId>,
    },
    /// The time zone picker (`cera_core::zone_picker`) for the event open (`purpose` `start` or `end`, its zone
    /// `current`), `text` in its field: Enter chooses the zone (an act `zone`, its value `<purpose> <zone>`).
    OpenZones {
        text: String,
        purpose: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        current: Option<String>,
    },
    /// The person popover on a name (DESIGN.md, "One person popover everywhere"): Go To's person level for `address`,
    /// met as `name` in the account `account` (Proton's user ID: where New Message writes from and Add to Contacts…
    /// makes the card), over the app's window `here`, its card on top ([`GoToLevel::card`]). Its rows are the person
    /// level's, so the popover and Go To agree; Escape at it closes. From the store alone.
    /// `event`, for a name on an event (its occurrence's key): the event's account is the one met in.
    OpenPerson {
        here: String,
        name: String,
        address: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        event: Option<String>,
    },
    /// The text in the field now: the level's rows for it.
    Type { text: String },
    /// Enter, or a click, on row `at` of the rows shown for `shown_for`, the field holding `text`. Where the two
    /// differ (typed faster than the rows came), the rows are brought up to `text` first and its first row is the one
    /// acted on, never a row of the text before (rule 7).
    Enter { text: String, shown_for: String, at: u32 },
    /// Escape, or Backspace in the empty field: the level below with its text, or closed at the top.
    Back,
    /// Closed: ⌘K again, a click outside the card, the window gone.
    Close,
}

/// What Mail's search field asks (DESIGN.md, "Search"; `cera_core::remote::search`). The rows, the tokens, their words
/// and what Enter does are the core's, as GNOME's field has them (`cera_core::finding`); the app draws the field, its
/// chips and the rows, moves the highlight and sends Enter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "find", rename_all = "kebab-case")]
pub enum Find {
    /// The suggestions open for `query`, over the window `here` (`mail`, or `calendar` and `contacts` for Go To's
    /// message mode, whose results and messages open in Cera Mail): what is searched on this computer is gathered now
    /// (rule 7). `place` is the sidebar row the Mail window shows (or last chose while results show), searched alone
    /// where `narrow` (the scope's switch on the place, for the window's life), every mailbox otherwise.
    Open {
        query: crate::views::SearchQuery,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        narrow: bool,
        here: String,
    },
    /// The words in the field now (the tokens are the core's): the rows for them.
    Type { words: String },
    /// The token at `at` taken off: its chip's ×, or Delete at the field's start for the last.
    Untoken { at: u32 },
    /// Enter, or a click, on row `at` of the rows shown for `shown_for`, the field holding `words`: where the two differ,
    /// the rows are brought up to `words` first and its first row is the one acted on (rule 7).
    Enter { words: String, shown_for: String, at: u32 },
    /// Every result of `query` listed, `place` and `narrow` as [`Find::Open`]'s: Return with no suggestions shown, a
    /// place chosen in the sidebar while results show, the scope's switch.
    List {
        query: crate::views::SearchQuery,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        narrow: bool,
    },
    /// The suggestions closed (Escape, a click elsewhere, the window gone): nothing more is asked for them.
    Close,
}

/// The core's answer to a [`Find`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
pub enum FindAnswer {
    /// The suggestions for what the field holds now.
    Suggested(Suggestions),
    /// Every result is listed: the app opens [`crate::views::View::MailSearch`] for `listing`'s query and scope, and
    /// draws its title, the scope's switch and the sidebar's highlight as it says.
    Listing(SearchListing),
    /// Enter on a message found: the conversation's pane opens `key` (a mailbox row's key: a found message's,
    /// `<account>/0/m<id>`, is read in its conversation at that message), the list's selection let go.
    Open { key: String },
    /// Enter in Go To's message mode: Cera Mail shows `route` ([`Route::Search`], [`Route::Found`]), the app in front
    /// yielding its activation to it.
    Show { route: Route },
    /// Nothing was done, in the core's words (a message gone since, the search field not open).
    Refused { words: String },
    Closed,
}

/// What the search field shows under it and in it: for the words `shown_for`, the query (the tokens as chips before
/// the words), the rows on Go To's engine (the search itself first, highlighted from the start; then the tokens the
/// words find, the messages on this computer, the content index's and Proton's), and the line under them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestions {
    pub shown_for: String,
    pub query: crate::views::SearchQuery,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chips: Vec<SearchChip>,
    /// The field's placeholder: "Search Mail", "Add words" beside chips.
    pub placeholder: String,
    pub rows: Vec<GoToRow>,
    /// "Searching Proton…", "No messages found".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

/// A token's chip in the field: its words, and its ×'s label.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchChip {
    pub words: String,
    pub remove: String,
}

/// A search listed (DESIGN.md, "Search", Return): what the window's title and subtitle say, the scope's switch over
/// the results (none where a Folder or Label token names the place), the sidebar's highlight while they show, and what
/// a place chosen in the sidebar does.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchListing {
    pub query: crate::views::SearchQuery,
    /// The field's chips for the query's tokens, as [`Suggestions::chips`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chips: Vec<SearchChip>,
    /// The field's placeholder beside them, as [`Suggestions::placeholder`].
    #[serde(default)]
    pub placeholder: String,
    /// The sidebar row searched, none for every mailbox: what [`crate::views::View::MailSearch`] is opened with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub title: String,
    pub subtitle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar: Option<ScopeBar>,
    /// The sidebar row highlighted while the results show: the place searched, none for every mailbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    /// A place chosen in the sidebar narrows the search to it ([`Find::List`] with that scope); otherwise (a token names
    /// the place) it ends the search and the place's list opens.
    pub narrows: bool,
}

/// The scope's switch over search results: All Mailboxes, or the place they replaced.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeBar {
    /// What a screen reader hears for the switch: "Search in".
    pub label: String,
    pub all: String,
    pub all_tip: String,
    /// The place's button, named as the subtitle names it, and the sidebar row it searches.
    pub place: String,
    pub place_tip: String,
    pub place_key: String,
    /// The place's button is the one on.
    pub narrow: bool,
}

/// Which picker [`GoTo::OpenPicker`] opens (DESIGN.md, "Move to… and Label As…").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Picker {
    /// Move to… (⇧⌘M).
    Move,
    /// Label As… (⌃⌘L).
    Label,
}

/// What the Calendar window is showing, for Go To's commands over it (`cera_core::calendar_commands::Context` is made
/// from it and from the core's own lists), and what the platform's locale says of how a date typed reads.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarFacts {
    pub view: crate::calendar::CalendarView,
    /// The day the period shown holds (`YYYY-MM-DD`).
    pub date: String,
    /// The sidebar is shown.
    pub sidebar: bool,
    /// The locale writes numeric dates day first ("3/4" is 3 April).
    pub day_first: bool,
    /// The event open in a card or the inspector (its occurrence's key), which the event's commands act on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<String>,
}

fn day_first() -> bool {
    true
}

/// What the Contacts window is showing, for Go To's commands over it (`cera_core::contacts_commands::Context` is made
/// from it and from the core's own stores): the keys the list has selected, the place and the order. The window decides
/// none of what applies.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactsFacts {
    /// The contacts selected, by key, in the list's order.
    pub selection: Vec<String>,
    /// The place the list shows: `all`, or a group's key.
    pub place: String,
    /// The sidebar is shown.
    pub sidebar: bool,
    /// A form is open: nothing else is changed meanwhile.
    pub editing: bool,
    pub order: crate::views::ListOrder,
    pub style: crate::views::NameStyle,
}

/// The core's answer to a [`GoTo`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
pub enum GoToAnswer {
    /// A level's rows for `text`, the first highlighted (rule 7); `line`, where there are none, the dim line under the
    /// field saying why the text gave none ("31 February is not a date."): no row, and it takes no Return.
    Listed {
        level: GoToLevel,
        text: String,
        rows: Vec<GoToRow>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<String>,
    },
    /// Enter was done: the card closes, the focus going back where it was, and the app does `then`.
    Done { then: Option<GoToThen> },
    /// Back past the top, or closed: the card closes.
    Closed,
    /// Nothing was done, in the core's words (a row gone since, Go To not open).
    Refused { words: String },
}

/// A level: what it is, and which one it is about, shown at its top (rule 3: a person's name and address).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoToLevel {
    /// What it is, for a screen reader: "Go To", a person's name.
    pub title: String,
    pub placeholder: String,
    /// The two lines at its top: a person's name and address, an event's title and time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<(String, String)>,
    /// How many levels are under it: none at Go To's top.
    pub depth: u32,
    /// A person's level: their card, drawn at its top (the person popover's and Go To's alike).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<Box<PersonCardShown>>,
}

/// The person card (DESIGN.md, "One person popover everywhere"; `cera_core::person_card::Said`): every line in the
/// core's words, read from the open accounts' stores alone, in the order drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonCardShown {
    /// The name in full: a card's where the address is on one, else the name given, else the address.
    pub name: String,
    /// The initials the picture shows where there is no photo.
    pub initials: String,
    /// The contact's photo, base64 of its bytes (a JPEG of at most 180 pixels as Proton keeps it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organization: Option<String>,
    /// The address, where the name is not it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// The lock's words where mail to the address is end to end encrypted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted: Option<String>,
    /// Proton's badge, and its tooltip, where the address is a Proton address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proton: Option<(String, String)>,
    /// The account it was met in, where several are open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The name the message or event gave, where the card's differs ("Named “Anna B.” here").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given: Option<String>,
    /// What a screen reader says for the card.
    pub spoken: String,
}

/// One row (`cera_core::goto::Row`), as the card draws it. A row has one act, Enter's; there is no check, toggle or
/// selection on it (rules 1, 2 and 6).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoToRow {
    pub id: String,
    /// What Enter does: "Go to Inbox", "Copy Address", "Settings…".
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Its kind's word, dim at its end ("Mailbox", "Person"), or "Suggested".
    pub kind: String,
    /// The key that does the same in this window, as the Mac's menus draw it ("⌥⌘2"); only one that does exactly it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Enter opens a list in the card's place, marked "›" (rule 2).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub opens: bool,
    /// The words dim at its end before its kind: what else Enter does, or why it does nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Enter does nothing while it waits: drawn dimmed, `note` saying why (rule 10).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// A person's initials, for the picture a person's row shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initials: Option<String>,
    /// What a screen reader says for it: "Anna Berg, anna@example.org, Person, opens a list".
    pub spoken: String,
    /// A message the search field found: where it was found, in its tooltip, never as a mark ("Found at Proton").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<String>,
}

/// What the app does once Enter was done in the core.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "then", rename_all = "kebab-case")]
pub enum GoToThen {
    /// The window of the app `app` (this one or another): the app in front opens it and yields its activation to it
    /// (docs/design/mac-process-model.md, 4), and `route` is carried to it.
    Show {
        app: App,
        route: Route,
        /// What the row needs on the screen (`cera_core::one_list::needs`), carried with the route to the app that
        /// shows it.
        #[serde(default, skip_serializing_if = "Needs::is_window")]
        needs: Needs,
    },
    /// The app's own act, by its name: `copy` (`value` put on the pasteboard, `said` shown), `open-link` (`value`
    /// opened in the browser), `settings` (Settings opened at the row `value`, `cera_core::settings_rows`), `command`
    /// (the window's own command `value`, as its menu does it), `said` (done in the core: `said` shown, as a snooze's
    /// "Conversation snoozed until Fri 1 January, 14:00"), and the Calendar window's `show-date` (the day `value`,
    /// `YYYY-MM-DD`, shown in the view shown, or `YYYY-MM-DD week` in Week) and `search-events` (Search Events with
    /// `value` typed).
    Act {
        act: String,
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<String>,
    },
}

/// What a link needs on the screen (`cera_core::one_list::Needs`, DESIGN.md, "Go To from anywhere"): only that, never the
/// other windows. The app shows the window the route is done in (the default), or only what it needs: a composer
/// opens alone, Cera Mail's main window left as it was (hidden, where it was not open). A message in a viewer of its
/// own, which GNOME's Go To from anywhere also opens alone, is no row on the Mac today.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Needs {
    /// The window the route is done in, shown and brought forward (a place, a search, a day, a contact).
    #[default]
    Window,
    /// A composer alone.
    Composer,
}

impl Route {
    /// What the route needs on the screen where no row said it (Go To's rows say it with `cera_core::one_list::needs`,
    /// which agrees): a composer alone for the routes that open one (New Message, Email Attendees, a reply, a draft).
    pub fn needs(&self) -> Needs {
        match self {
            Route::NewMessage | Route::NewMessageTo { .. } | Route::Reply { .. } | Route::OpenDraft { .. } => Needs::Composer,
            _ => Needs::Window,
        }
    }
}

impl Needs {
    /// The default, which the wire leaves out.
    pub fn is_window(&self) -> bool {
        *self == Needs::Window
    }
}

/// What the core asks of an app's windows for an AI agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "look", rename_all = "kebab-case")]
pub enum Look {
    /// Which windows are open and what each shows. `seen` are the accounts (Proton's user IDs) the agent may see: a
    /// window names no other.
    Windows { seen: Vec<String> },
    /// A picture of the window `window` names: `front` (the key window, answered only by the app in front), `first`
    /// (the app's first window, asked once no app is in front), or the kind a window says it is (`mail`, `calendar`,
    /// `contacts`, `preferences`). The app draws it itself; nothing else on the screen is in it.
    Picture { window: String },
}

/// One of an app's windows, as it says it is, for `get_state` (`cera_core::mcp::state::WindowShown`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    /// What it is: `mail`, `viewer` (a message in a window of its own), `calendar`, `contacts`, `preferences`,
    /// `composer`, or `other`.
    pub window: String,
    pub width: i32,
    pub height: i32,
    /// It is the one in front: its app is in front and it is that app's key window.
    pub front: bool,
    /// What it shows, in the window's own words; never an account the agent does not see.
    pub shows: serde_json::Value,
}

/// An app's answer to [`Look::Picture`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "drawn", rename_all = "kebab-case")]
pub enum Drawn {
    /// The window is drawn, as a PNG in the frame's tail, `width` by `height` points; `window` is the kind it is.
    Picture { window: String, width: i32, height: i32 },
    /// No such window here, or it could not be drawn, in words.
    Nothing { words: String },
}

/// A page in a window's place, every word the core's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    /// What it is, for its symbol: `held`, `keychain`, `sign-in`, `waiting`, `ended`, `already`, `signed-out`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Its heading, where it has one ("The Keychain Is Locked").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub words: String,
    /// Its buttons, in order.
    pub offers: Vec<Offer>,
}

/// A page's button: its title, and either the core's command it sends ([`Command`]'s name, alone) or the act the app
/// does itself, by its name (`cera_core::sign_in_page::act`: `sign-in`, `open-page`, `copy-link`, `cancel-sign-in`,
/// `show-account`, `close`, `copy-troubleshooting`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub act: Option<String>,
    /// It asks first and cannot be undone (Remove Account…).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub destructive: bool,
    /// The page's main button, which Return presses.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suggested: bool,
    /// What it asks first, where it asks (Remove Account…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks: Option<Question>,
}

/// A question asked before an offer is done: its heading and body, and its two buttons, the first doing it, the
/// second (the default) not.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub title: String,
    pub words: String,
    pub confirm: String,
    pub cancel: String,
    /// What the first button does destroys something (Delete Forever, Remove Account): the core says so, only then, and
    /// the apps draw that button in their destructive look (red). A question that asks and destroys nothing (Import,
    /// Open in Browser, Try Again) leaves it off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub destructive: bool,
}

impl Question {
    /// The same question, its first button destroying something.
    #[must_use]
    pub fn destroying(mut self) -> Self {
        self.destructive = true;
        self
    }
}

/// How a sign-in ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "end", rename_all = "kebab-case")]
pub enum SignInEnd {
    /// The account `account` (Proton's user ID) is signed in, open and served.
    SignedIn { account: String },
    /// The account `account` was signed in already, and keeps its session: the app says so with `page`, and shows it.
    Already { account: String, page: Page },
    /// Not signed in: the page to show, in the core's words, with the way to start again.
    Ended { page: Page },
    /// Cancelled ([`ToCore::CancelSignIn`]).
    Cancelled,
}

/// One of the core's commands (`cera_core::commands` and its siblings): its name there, its account, the rows it is
/// for, and where they are shown. One message for every command, so a command added to the core reaches the apps
/// with no change here (rule 6).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    /// The command's name in the core's table (`mark-read`).
    pub name: String,
    /// The account's key (Proton's user ID), for a command of one account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The rows it is for, by the IDs the views give them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<u64>,
    /// The rows are conversations (Proton's conversation mode), else messages.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub threads: bool,
    /// The place the rows are shown in, by its ID in the account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<u64>,
    /// The rows it is for, by their keys in a mailbox ([`crate::views::MessageLine::key`]): each names its account, its
    /// place and whether it is a conversation, so rows of several accounts go in one command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<String>,
    /// The mailbox they are acted on in, so the row after them is selected once they leave it ([`FromCore::Follow`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<ViewId>,
    /// Where it goes: Move To's folder, by its sidebar key (`place:<account>:<id>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

/// A change of one setting, by its name in the core's catalog (`cera_core::settings_rows::SettingId::key`, or one of
/// the Accounts page's: `account-name`, `account-tint`, `sign-out`, `remove-account`, `open-at-login-offer`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub setting: String,
    /// The account it is for (Proton's user ID), for a setting of Proton's or of one account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    pub value: Value,
}

/// The value of a [`Change`], of the kind of the control that makes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "kebab-case")]
pub enum Value {
    Switch(bool),
    /// One of a choice's keys.
    Choice(String),
    Number(i64),
    Text(String),
    /// A button pressed.
    Press,
}

/// What a command came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "kebab-case")]
pub enum Outcome {
    /// The store has it, and it is on its way to Proton: `changed` are the rows it changed (none where nothing
    /// needed it, and then Proton is not asked). A later [`FromCore::Failed`] says if Proton refuses it.
    Done { changed: Vec<u64> },
    /// Not done, in the core's words.
    Refused { words: String },
}

/// A link to an app's window, delivered to the app whose window it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "route", rename_all = "kebab-case")]
pub enum Route {
    /// Bring your window forward, opening one if none is open (the menu bar item's "Mail", the Window menu's ⌥⌘1).
    Present,
    /// Bring your window forward at the place `key` (`cera_wire::views::PlaceRow::key`): Go To's "Go to Inbox".
    ShowPlace { key: String },
    /// Mail's window as it was kept: the conversation of the list's row `key` shown beside the list, and the row selected
    /// where the list shows it (`cera_core::windows`, the place restored; GNOME selects the message where the list has
    /// it). Taken after the [`Route::ShowPlace`] that opens the list.
    ShowRow { key: String },
    /// Go To from anywhere (the Mac's global key, set in Settings; DESIGN.md, "Go To from anywhere"). With `outside`, Go
    /// To in a window of its own, for no Cera window is in front: the one list with nothing in view
    /// (`cera_core::one_list::Here::Outside`), over no window of the app. Without, one of the app's windows is in front:
    /// that window's own Go To, the same as ⌘K.
    GoTo { outside: bool },
    /// Quit Cera: the app quits (a composer saves its draft as closing does), before the core does, since an app
    /// whose core went away starts it again (docs/design/mac-process-model.md, 5).
    Quit,
    /// The Inbox in Mail's window, the merged one (the menu bar item's "Inbox: 12 Unread").
    Inbox,
    /// One message in Mail's window, opened as its notification's click opens it: `account` is Proton's user ID, `id`
    /// the message's id in the store.
    Message { account: String, id: u64 },
    /// A reply to the message `id` of `account`, in a window of its own (a notification's Reply).
    Reply { account: String, id: u64 },
    /// One event in Calendar's window, its popover open: where the event is kept, and when it starts (Unix seconds)
    /// and whether it lasts all day, to show its day.
    Event { account: String, calendar: String, event: String, start: i64, all_day: bool },
    /// Tomorrow in Calendar's window ("Tomorrow: 2 events").
    Tomorrow,
    /// Calendar's window on `view` at the day `date` (`YYYY-MM-DD`): where it was left (`crate::kept`).
    ShowDay { view: crate::calendar::CalendarView, date: String },
    /// Calendar's Invitations ("Invitations (2)…").
    Invitations,
    /// A new message from `account` to `to` about `subject`, in a composer (Email Attendees…).
    NewMessageTo { account: String, to: Vec<String>, subject: String },
    /// A new event with the person `address` invited (`name` their name), in Calendar's window (New Event With…), in
    /// the account `account` they were met in.
    NewEventWith {
        name: String,
        address: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// A new event made from the message `id` of `account` (New Event from Message…), in Calendar's window.
    NewEventFromMessage { account: String, id: u64 },
    /// A new message, event or contact, in the window of the app that makes it.
    NewMessage,
    NewEvent,
    NewContact,
    /// A new contact made of a name and an address (Add to Contacts… on a sender or a person), in Contacts' window, in
    /// the account `account` they were met in.
    AddToContacts {
        name: String,
        address: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// The draft `id` of `account` in a composer window: Undo of a send or a discard, Open Draft.
    OpenDraft { account: String, id: u64 },
    /// A contact's card in Contacts' window, by its list row's key (`cera_wire::views::ContactRow::key`), in its
    /// editor where `edit` (a person's Show Contact and Edit Contact in Go To).
    ShowContact { card: String, edit: bool },
    /// Add to Existing Contact…: the contact `card` (a list row's key) in its editor in Contacts' window, `address` added
    /// as one more email ([`ContactsRequest::AddAddress`]), for the person to save as any edit.
    AddAddressTo { card: String, address: String },
    /// The account that must sign in again, `account` its user ID: the app brings its page forward.
    SignIn { account: String },
    /// Settings, in the app last in front.
    Settings,
    /// Every result of a search in Mail's window, with the query in its field (Go To's message mode's Return, a
    /// person's Show Mail).
    Search { query: crate::views::SearchQuery },
    /// A message found, opened in Mail's conversation pane at that message, the list's selection let go: `key` as
    /// [`FindAnswer::Open`]'s.
    Found { key: String },
    /// The Proton Meet meeting `href` names in Mail's Meet window, joined with `account` (none: the core's choice):
    /// its window brought forward where it is open, else opened at the lobby (Open Meet Links In: Cera).
    Meeting {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
        href: String,
    },
}
/// What the Contacts app asks of the core when the person changes a contact or a group (DESIGN.md, "The Contacts
/// window"). Contacts and groups are named by the keys the views carry (`ContactRow::key`, `SidebarRow::key`); the core
/// decides every word, what is kept to undo and what Proton is asked, the app shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "kebab-case")]
// A contact's form is large, and a message is made, sent and dropped once: boxing it would break the client's UniFFI types.
#[allow(clippy::large_enum_variant)]
pub enum ContactsRequest {
    /// The form to edit the contact `key`, or a new contact's, in `account` where the person is in one (the first
    /// account where none). Reads the store only.
    Form { key: Option<String>, account: Option<String> },
    /// The form to edit the contact `key` with `address` as one more email (Add to Existing Contact…), refused where
    /// the contact has it already. Reads the store only.
    AddAddress { key: String, address: String },
    /// Saves a form: `shown` is the form as [`ContactsAnswer::Form`] gave it, `typed` as it is now. A new contact where
    /// `id` is none.
    Save { account: String, id: Option<u64>, shown: crate::views::ContactForm, typed: crate::views::ContactForm },
    /// Deletes the contacts `keys`, after asking where `asked` is not set.
    Delete { keys: Vec<String>, asked: bool, style: crate::views::NameStyle },
    /// Puts the contact `key` in the group `group` (the group's key), or takes it out, in all its addresses.
    SetGroup { key: String, group: String, member: bool },
    /// The form of the group `group`, or of a new group in `account`.
    GroupForm { group: Option<String>, account: Option<String> },
    /// Makes the group `group` is none of in `account`, or renames and recolours `group`.
    SaveGroup { group: Option<String>, account: Option<String>, name: String, color: String },
    /// Deletes the group `group`, after asking where `asked` is not set; its contacts stay.
    DeleteGroup { group: String, asked: bool },
    /// Takes back the last change, asking first where another device changed what it set unless `anyway`.
    Undo { anyway: bool },
    /// A new contact's form with `name` and `address` filled (Add to Contacts…) or the fields read from `pasted` text
    /// (New Contact from the clipboard), in `account` where the person is in one: the account chosen in Save Contacts
    /// In, else this one, else the first. Reads nothing from Proton.
    NewFrom { name: String, address: String, pasted: Option<String>, account: Option<String> },
    /// The fields of `text` as a contact's form (the new contact's paste box): `form` as it is now, which the text
    /// fills where it has something and leaves alone where it has not.
    Paste { text: String, form: crate::views::ContactForm },
    /// The pictures the store holds of the contacts `keys` (the rows in sight); the store only.
    Pictures { keys: Vec<String> },
    /// The pictures of the senders of the Mail list's rows `keys` (their keys in the list, `MessageLine::key`), as the
    /// core's rules give them (`cera_core::senders`), for the style `dark`: the store only, never a request to Proton.
    SenderPictures { keys: Vec<String>, dark: bool },
    /// The groups the contacts `keys` can join (Add to Group…), with the words of the sheet.
    Groups { keys: Vec<String>, style: crate::views::NameStyle },
    /// Puts every address of the contacts `keys` in the group `group`.
    AddToGroup { keys: Vec<String>, group: String },
    /// The sets of duplicates in every account's contacts, from the stores (Look for Duplicates…).
    Duplicates,
    /// Merges each set of contacts (by keys, the first of a set the one kept), asking first where `asked` is not set.
    Merge { sets: Vec<Vec<String>>, asked: bool, style: crate::views::NameStyle },
    /// The QR code of the contact `key`'s card.
    Share { key: String },
    /// Changes how a message to `address` of the contact `key` is encrypted.
    Encryption { key: String, address: String, change: EncryptionAsk },
    /// What an export of the contacts `keys` is to be called, and how many there are.
    ExportName { keys: Vec<String> },
    /// Exports the contacts `keys` as one file, the text of it the answer's tail, their cards fetched first where the store
    /// lacks them; `file` is what it is called, for the toast.
    Export { keys: Vec<String>, file: String },
    /// Reads `files` for an import (their bytes the frame's tail, one file after another, those the system could read):
    /// how many contacts there are and what cannot be made one. `hint` is the account the window shows (the group's or the
    /// card's), where Save Contacts In chose none.
    ImportRead { files: Vec<ImportFile>, hint: Option<String> },
    /// Makes the next contacts of the import `session` in `account`, one request, after the pause the core keeps
    /// between two; asked again until it is done. Asked again after a stop, it goes on from where it stopped.
    ImportRun { session: u64, account: String },
    /// Ends the import `session` where it is: what was made stays.
    ImportStop { session: u64, account: String },
    /// Forgets the import `session`: the person said no, to its first question or to its offer of the rest again.
    ImportCancel { session: u64 },
    /// The words of the window's own controls, asked once as it opens (`cera_core::contacts::window`).
    Words,
    /// The list rows' context menu with the contacts `keys` chosen (several selected), and what the card's place says
    /// of them. Reads the store only.
    Menu { keys: Vec<String> },
    /// "Only in Work"'s Bring In (into the main account) or Delete… (after asking where `asked` is not set) of the
    /// contacts `keys`, all of the follower the list shows: the bond's own acts, as Settings' Sync page makes them.
    OnlyIn { keys: Vec<String>, delete: bool, asked: bool },
    /// Cera's items `carried` (contacts, as [`crate::drag::DragAnswer::Out`] gave them) dropped on the sidebar's row
    /// `onto` (an account's heading or a group) with `modifier` held: joined to a group of their own account, or copied
    /// to another account (and its group), as `cera_core::drag::cards_onto` says.
    Onto { carried: Vec<String>, onto: String, modifier: crate::drag::DragModifier },
}

/// The longest file an import reads, and the longest key file: the app sends the bytes of a file no longer than these
/// (`cera_core::contacts::MAX_IMPORT_FILE` and `MAX_KEY_FILE` are the same, a core test says so).
pub const LONGEST_IMPORT_FILE: u64 = 10_000_000;
pub const LONGEST_KEY_FILE: u64 = 1_000_000;

/// A file chosen to import: its name, how long it is, and why the system could not read it where it could not (in the
/// system's words; its bytes are then not in the tail). A file longer than the core takes is not read: `length` says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportFile {
    pub name: String,
    pub length: u64,
    pub unreadable: Option<String>,
}

/// A change of an address's encryption (`cera_core::contacts::EncryptionChange`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum EncryptionAsk {
    /// Pins the key in the file that is the frame's tail.
    PinKey,
    /// Removes the key with this fingerprint.
    RemoveKey { fingerprint: String },
    Encrypt { on: bool },
    Sign { on: bool },
    /// `mime` for PGP/MIME, else inline.
    Scheme { mime: bool },
}

/// A small thing said in a dialog: its heading and its body.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub title: String,
    pub words: String,
}

/// A contact's picture as the store holds it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyedPicture {
    pub key: String,
    /// The picture's bytes as the card keeps them (a JPEG of at most 180 pixels), base64.
    pub picture: String,
}

/// The picture a Mail row's sender gets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderPictureRow {
    pub key: String,
    /// The picture's bytes (PNG, JPEG, ICO and the like), base64; none for the initials.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// Proton's logo for the sender: drawn with the verified mark.
    pub verified: bool,
    /// What the sender looks like but is not (`This looks like paypal.com, but is not.`), where it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lookalike: Option<String>,
}

/// A group a contact can join.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupChoice {
    /// The group's key (`SidebarRow::key`).
    pub key: String,
    pub name: String,
    /// `#rrggbb`.
    pub colour: String,
    pub members: u64,
}

/// A set of contacts that may be one person: their keys, the first the one a merge keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateSet {
    pub keys: Vec<String>,
    /// The first's name, and the line under it: "With Anna B., a contact with no name".
    pub name: String,
    pub others: String,
    /// The account's label, with two accounts or more.
    pub whose: Option<String>,
}

/// The core's answer to a [`ContactsRequest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
// A contact's form is large, and a message is made, sent and dropped once: boxing it would break the client's UniFFI types.
#[allow(clippy::large_enum_variant)]
pub enum ContactsAnswer {
    /// A contact's form to fill: where it saves (`account`, and `id` for a contact that is edited), what to call the
    /// sheet, the form as it is, the accounts a new contact may go in (the first is chosen) and, in the core's words, a
    /// line to show above it; a new contact's form also has the heading and the line of its paste box (`paste`).
    Form { account: String, id: Option<u64>, title: String, form: crate::views::ContactForm, accounts: Vec<ContactsAccount>, note: Option<String>, paste: Option<Note> },
    /// A group's form: its name and colour, and the colours a group may have.
    GroupForm { account: String, title: String, name: String, color: String, colours: Vec<GroupColour> },
    /// Done: what the window says of it (a toast), `key` the contact it made or changed, and whether Undo has something
    /// to take back now.
    Done { said: String, key: Option<String>, undo: bool },
    /// Nothing to save: the form was left as it was.
    Unchanged,
    /// Asks first; asking again with `asked` (or `anyway`) does it.
    Ask { question: Question },
    /// Not done, in the core's words; `retry` where asking again as it was may help.
    Refused { words: String, retry: bool },
    /// The fields a pasted text gave, in the form as it was with them filled in.
    Pasted { form: crate::views::ContactForm },
    /// The pictures the store holds of the contacts asked about; a contact with none is not listed.
    Pictures { found: Vec<KeyedPicture> },
    /// What the senders asked about get: a row not found is not listed; one with no picture is, with none, for the
    /// initials.
    SenderPictures { found: Vec<SenderPictureRow> },
    /// The groups to choose from, with the sheet's heading and body.
    Groups { title: String, words: String, groups: Vec<GroupChoice> },
    /// The sets of duplicates now, with the sheet's words; `empty` says so where there are none.
    Duplicates { title: String, words: String, sets: Vec<DuplicateSet>, empty: Option<Note> },
    /// The code for a card: `side` modules a side, `dark` its modules row by row (`side * side`), what to call the card,
    /// what a screen reader says of the code and the line that says what is not in it. Where the card has more than a code
    /// holds, `side` is 0 and `note` says so.
    Shared { name: String, label: String, caption: String, side: u32, dark: Vec<bool>, note: Option<Note> },
    /// What an export is called, and how many it has.
    ExportName { name: String, count: u64 },
    /// The contacts as a file (its text the frame's tail): `said` the toast, `told` what was left out, where something was.
    /// Nothing exported has no tail.
    Exported { count: u64, said: Option<String>, told: Option<Note> },
    /// An import read: the question to ask, and the accounts to make them in, the first chosen.
    ImportAsk { session: u64, question: Question, accounts: Vec<ContactsAccount> },
    /// Nothing to import: said in a dialog.
    ImportNothing { note: Note },
    /// One request of the import done: how far it is.
    ImportProgress { done: u64, of: u64, words: String },
    /// An import ended, or stopped: what it says, whether Undo has it, what it offers (the rest again, in the words of a
    /// question whose yes asks [`ContactsRequest::ImportRun`] again) and what Proton refused.
    ImportEnded { said: String, key: Option<String>, undo: bool, offer: Option<Question>, told: Option<Note>, retry: bool },
    /// The words of the window's own controls.
    Words { words: ContactsWords },
    /// The rows' context menu for the contacts asked about (the window's commands by name, an empty name between two
    /// groups), and what the card's place says of them ("3 Contacts Selected").
    Menu { menu: Vec<String>, selected: String },
}

/// The words of the Contacts window's own controls (`cera_core::contacts::window`): the list column's search field and +
/// menu, the card's Edit and the form's Done, the sheets' buttons, the foot line's, the form's fields and the context
/// menus' entries. The window draws them and decides none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactsWords {
    /// The window's name, as the Window menu and VoiceOver say it while no place is shown.
    pub window: String,
    pub search: String,
    /// The list column's + button (its tooltip and what VoiceOver says), and its menu's two entries.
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
    /// "Only in Work"'s two buttons.
    pub bring_in: String,
    pub delete_own: String,
    /// The form's fields, sections and buttons.
    pub form: ContactsFormWords,
    /// Every entry a context menu may hold: its title and its command's name.
    pub commands: Vec<crate::views::MenuItem>,
}

/// The words of a contact's form, in its order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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

/// An account a new contact may be made in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactsAccount {
    pub user_id: String,
    pub label: String,
}

/// A colour a contact group may have.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupColour {
    pub words: String,
    pub hex: String,
}

/// A change of events, asked by the Calendar app (DESIGN.md, "Making and changing events"; `cera_core::calendar_edits`,
/// `cera_core::remote::calendar_edit`). An event is named by its occurrence's key, as the period's rows end theirs
/// (`<user>/<calendar>/<event>/<minute>`), and only one the period open in the app lays out. Times are in the person's
/// zone, `YYYY-MM-DDTHH:MM` (all day: `YYYY-MM-DD`, the end the last day). `scope` is which events of a series
/// (`this`, `following`, `all`), once the series' question was answered; none where it was not asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "kebab-case")]
pub enum CalendarRequest {
    /// The card or the inspector of the event `key`. Reads the store only.
    Pane { key: String },
    /// A field of the event `key` changed in its card or inspector: made at once, or kept until the card leaves it
    /// where the event repeats or has invitees (answered with the held line).
    Edit { key: String, edit: EventEdit, scope: Option<String> },
    /// The card or the inspector leaves the event `key` (closed, another chosen, Send Now): what it kept goes as one
    /// change, which may ask which events first.
    Leave { key: String, scope: Option<String> },
    /// Lets go what the card keeps of the event `key` (Discard, or Escape closing the card).
    Discard { key: String },
    /// The event `key` dragged `days` days and `minutes` minutes on (back where negative), or copied there (`copy`, ⌥
    /// held); its end alone where the bottom edge was dragged (`end_only`), its start alone where the top edge was
    /// (`start_only`). The core snaps it to a quarter of an hour and keeps its length, as GNOME's grid does
    /// (`cera_calendar::editing`). `to` where it changes kind: `all-day` (a timed event dropped on the all-day row,
    /// on its first day moved `days`), or the time an all-day event was dropped at in the hours (`YYYY-MM-DDTHH:MM`, an
    /// hour's event there).
    Drag {
        key: String,
        days: i32,
        minutes: i32,
        end_only: bool,
        copy: bool,
        scope: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        start_only: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
    },
    /// Deletes the event `key` (the header's icon, the Event menu, ⌫): which events asked first for a series with no one
    /// invited.
    Delete { key: String, scope: Option<String> },
    /// Takes the invitation `key` off the person's calendar.
    Remove { key: String },
    /// Answers the invitation `key`: `accept`, `maybe` or `decline`, with a note for everyone where one was written.
    Answer { key: String, answer: String, note: Option<String> },
    /// A copy of the event `key` at the same time, in its calendar.
    Duplicate { key: String },
    /// The new event's card for the sentence `text` over `start`..`end` (Quick Event, a drag across empty time, a double
    /// click): read again as the person types. Asks Proton nothing.
    /// `seed` what the card began from (its [`crate::calendar::NewCard::seed`]), sent back as it came.
    NewCard {
        text: String,
        all_day: bool,
        start: String,
        end: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seed: Option<crate::calendar::NewSeed>,
    },
    /// Makes the event the new event's card shows for `text` over `start`..`end`, from `seed` as its card began.
    Make {
        text: String,
        all_day: bool,
        start: String,
        end: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seed: Option<crate::calendar::NewSeed>,
    },
    /// Takes back the last change (⌘Z).
    Undo,
    /// A move key (`event-earlier`, `event-later`, `event-day-earlier`, `event-day-later`: ⌃⌥ and an arrow) on the event
    /// `key`. The core keeps a burst of presses and makes them one change once the keys rest
    /// (`cera_core::calendar_edits::NUDGE_REST`), as GNOME's window does: a press another comes after is answered with
    /// Nothing, the last with the change's answer (a Drag's). Asked again with `scope` after the series' question, the
    /// move kept is made at once.
    Nudge { key: String, by: String, scope: Option<String> },
    /// Copy (⌘C) of the event `key`: read once and kept in the core for Paste.
    Copy { key: String },
    /// Paste (⌘V) of the event copied, in the period of `view` holding `date` (`YYYY-MM-DD`): at the empty time chosen
    /// (`slot`, `YYYY-MM-DDTHH:MM`) where there is one, else at its own time on the day shown, as GNOME's window pastes.
    Paste { view: crate::calendar::CalendarView, date: String, slot: Option<String> },
    /// Opens one of the calendars' sheets (`cera_core::calendar_sheets`): `new-calendar`, `subscribe-calendar`,
    /// `add-holidays`, `calendar-settings` or `import`; `calendar` the calendar it is for (Settings, Import) or the one
    /// chosen in the sidebar, whose account a new calendar goes to; `text` an address to subscribe to (a `webcal:` link
    /// opened); `languages` the platform's preferred languages, the first first (`en-DK`), which choose a holiday
    /// calendar's language. Reads what the store and the core keep, and Proton only for what the sheet needs that is not
    /// kept (the holidays' directory, a calendar's own settings), as GNOME's dialogs read them.
    Sheet { sheet: String, calendar: Option<String>, text: Option<String>, languages: Vec<String> },
    /// A field of the sheet `session` changed: answered with the sheet as it now is.
    SheetEdit { session: u64, edit: SheetEdit },
    /// The file chosen for the import sheet `session`, its bytes the frame's tail (none where `file.unreadable` says
    /// why): answered with the sheet saying what it holds.
    SheetFile { session: u64, file: ImportFile },
    /// The sheet's action (Create, Subscribe, Add, Save, Import), `asked` the questions already answered yes: answered
    /// with Done (the sheet closes), the sheet again with Proton's refusal, a question to ask first, or an import's job.
    SheetDo { session: u64, asked: u32 },
    /// The sheet `session` closed (Cancel, Escape, done): the core forgets it.
    SheetClose { session: u64 },
    /// Delete Calendar… for the calendar `calendar`: answered with the question before Proton's page opens, or for a
    /// holiday calendar (which Proton takes off with no password) the question and, asked again with `confirmed`, Done.
    DeleteCalendar {
        calendar: String,
        #[serde(default)]
        confirmed: bool,
    },
    /// An act of a booking page's row in the sidebar (`key` its `<user>/<page>`): `copy` (answered with the link to
    /// copy), `delete` (asked first; with `confirmed` it is done).
    Booking { key: String, act: String, confirmed: bool },
    /// Dismiss on the mark of a change Proton refused (`EventPane::mark`): the event `key` unmarked, as Proton keeps it.
    /// Asks Proton nothing; answered with the card again.
    Dismiss { key: String },
    /// Export… of the calendar `calendar`: started at once, answered with its job.
    Export { calendar: String },
    /// How the job `session` stands now (an export or an import on its way): asked while its sheet shows.
    Job { session: u64 },
    /// The file an export made, its text the answer's tail.
    JobFile { session: u64 },
    /// Stops the job `session`: nothing more is asked of Proton; what an import added stays.
    JobStop { session: u64 },
    /// The toolbar's Invitations: the invitations waiting half a year ahead, as the core last read them from the store
    /// (no request: the calendars are filled whole by their own step).
    Invitations,
    /// Reply with a Note's field on the invitation `key` as typed (`note`), the answer chosen (`answer`, none yet):
    /// its count and whether Send may go. Asks nothing.
    Note { key: String, note: String, answer: Option<String> },
    /// The busy times of the invitees of the event `key` (one the person organises), for the days `view` holding `date`
    /// shows in Day and Week, else the event's own day: asked of Proton only here, when the person goes to the event's
    /// people, for the people and days the core does not keep (`cera_core::calendar_busy`); nothing on a plan without busy
    /// slots.
    /// `first` is Week's first day shown where the Mac's Week was scrolled sideways (`View::CalendarPeriod`'s).
    Busy {
        key: String,
        view: crate::calendar::CalendarView,
        date: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        first: Option<String>,
    },
    /// The same for the people a new event's card names once they are settled (`NewCard::people_settled`), the event
    /// going to the default calendar of `account` (the card's seed) or of the first account; the days `view` holding
    /// `date` shows where Day or Week, else the day `date`.
    BusyNew {
        account: Option<String>,
        people: Vec<String>,
        view: crate::calendar::CalendarView,
        date: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        first: Option<String>,
    },
    /// The mail about the event `key` (`show-invitation`, `show-message`, `email-attendees`): answered with where to
    /// show it (the Mail app's message, a composer to the attendees), found in the store; or why not.
    Mail { key: String, act: String },
    /// Repeat's Custom… page for the event `key`, with what is chosen so far (none: the event's own rule, else a
    /// weekly one from its day). Asks nothing.
    Repeat { key: String, chosen: Option<crate::calendar::RepeatChosen> },
    /// The empty time chosen in the grid of `view` holding `date`: `by` `click` at `at` (`YYYY-MM-DDTHH:MM`, a day
    /// `YYYY-MM-DD` in Month or the all-day row), or a key on the time chosen now (`chosen`): `up`, `down`, `left`,
    /// `right`, `longer`, `shorter`; `clear` lets it go. Asks nothing.
    Slot { view: crate::calendar::CalendarView, date: String, chosen: Option<crate::calendar::ChosenTime>, at: Option<String>, by: String },
    /// Share Calendar… for the calendar `calendar`: its people and links read (three requests), or the upgrade notice
    /// on a free plan (none).
    Share { calendar: String },
    /// A change in the Share sheet `session`: answered with the sheet as it now is, and what to say.
    ShareEdit { session: u64, edit: ShareEdit },
    /// The Share sheet `session` closed.
    ShareClose { session: u64 },
    /// A new event with the person `address` invited (`name` as Go To showed them), in a calendar of the account
    /// `account` they were met in where it has one that takes new events: the new event's card.
    NewEventWith {
        name: String,
        address: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// New Event from Message… on the message `message` of `account` (the store's id): the new event's card, titled by
    /// its subject, its people invited, its notes naming it. Reads the store only.
    FromMessage { account: String, message: u64 },
    /// Cera's items `carried` (`crate::drag::DragAnswer::Out`'s) dropped on the grid at `at` (`YYYY-MM-DDTHH:MM` in the
    /// hours, `YYYY-MM-DD` a day): contacts open the new event's card at that time with them invited
    /// (`cera_core::drag::dropped_when`), in their account's calendar where it takes new events. Nothing is made until
    /// its Add. Reads the store only.
    Dropped { carried: Vec<String>, at: String },
    /// Cera's events `carried` dropped on the calendar `calendar` (`<account>/<calendar>`) of the sidebar with `modifier`
    /// held: moved there within their account, copied with ⌥ or into another account, or refused
    /// (`cera_core::drag::event_onto`); answered as a change is (Done with its Undo) or with the reason.
    Onto { carried: Vec<String>, calendar: String, modifier: crate::drag::DragModifier },
    /// An act on the reminder of the period row `key` (`r:…`, DESIGN.md, "Reminders", D-0082): its popover, the ring,
    /// a field of the popover, Delete, or Show in Reminders. A drag of one is a [`CalendarRequest::Drag`] of its key, and
    /// Undo the window's one Undo. Asks Proton nothing: a reminder is the computer's own.
    Reminder { key: String, act: ReminderAct },
    /// A new reminder titled `title` (none: untitled) at `at` (`YYYY-MM-DDTHH:MM`, or a day `YYYY-MM-DD` with no time;
    /// none: the next hour), in the list `list` where chosen: New Reminder, and the new item's Event | Reminder switch.
    /// Answered as a change is, with the reminder's row key once laid out.
    NewReminder {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        list: Option<String>,
    },
}

/// What is done to a reminder ([`CalendarRequest::Reminder`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "act", rename_all = "kebab-case")]
pub enum ReminderAct {
    /// Its popover (a double click, Return), answered with [`CalendarAnswer::Reminder`].
    Pane,
    /// The ring: completed at once with Undo, or its completion taken back; a repeating one moves on to its next date.
    Ring,
    /// A field of its popover changed, written at once with Undo; answered with the popover again.
    Edit { edit: ReminderEdit },
    /// Deleted, with Undo.
    Delete,
    /// Show in Reminders.
    Show,
}

/// A field of a reminder's popover changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "edit", rename_all = "kebab-case")]
pub enum ReminderEdit {
    Title { text: String },
    /// `YYYY-MM-DD`, its time kept.
    Date { date: String },
    /// `HH:MM`, empty for At a Time turned on (the core's time), or none for a day's reminder (At a Time off).
    Time { time: Option<String> },
    /// The list's key, one of the popover's `lists`.
    List { list: String },
    Notes { text: String },
    Url { text: String },
    /// One of the popover's `priorities`' keys.
    Priority { priority: String },
    /// One of the popover's `repeats`' keys.
    Repeat { repeat: String },
}

/// What changed in Share Calendar…'s sheet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "edit", rename_all = "kebab-case")]
pub enum ShareEdit {
    /// Share with the addresses typed (`emails`, separated by commas), each with `access` (`see-all` or `edit`).
    Invite { emails: String, access: String },
    /// The person `person` (their row's key) may now do `access`.
    Access { person: String, access: String },
    /// The person `person` taken off (a member removed, an invitation revoked or deleted).
    Stop { person: String },
    /// A link made with `access` (`limited` or `full`) and the label `label` (may be empty).
    MakeLink { access: String, label: String },
    /// The link `link` labelled `label` (empty takes the label away).
    Label { link: String, label: String },
    /// The link `link` deleted, its question answered.
    DeleteLink { link: String },
    /// A new link's access chosen (`limited` or `full`): what it means said under it. Asks nothing.
    LinkAccess { access: String },
}

/// What changed in a calendars' sheet, by the field's key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "edit", rename_all = "kebab-case")]
pub enum SheetEdit {
    /// A text typed, a choice or a colour chosen: the choice's `value`.
    Set { field: String, value: String },
    /// Add Notification in the reminders field `field`.
    AddReminder { field: String },
    /// The reminder `at` removed.
    RemoveReminder { field: String, at: u32 },
    /// The reminder `at` changed: when (`value`, one of its choices) and by email.
    SetReminder { field: String, at: u32, value: String, email: bool },
    /// Add Time in the booking page's `times` field.
    AddTime { field: String },
    /// The weekly time `at` removed.
    RemoveTime { field: String, at: u32 },
    /// The weekly time `at` changed: its `day`, and the quarters it runs `from` and `to`, each one of the field's choices.
    SetTime { field: String, at: u32, day: String, from: String, to: String },
}

/// What a field of an event's card or inspector changed to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "edit", rename_all = "kebab-case")]
pub enum EventEdit {
    Title { text: String },
    Place { text: String },
    Notes { text: String },
    When { all_day: bool, start: String, end: String },
    /// Moved to the calendar `calendar` (its key, `<user>/<calendar>`), of the same account.
    Calendar { calendar: String },
    /// Its zones: the start's and the end's (IANA names), its times kept as the clock reads them there.
    Zone { start: String, end: String },
    /// Repeat's choice: `none`, or one the Repeat line offers (its act).
    Repeat { choice: String },
    /// Repeat's Custom… page done with what it chose.
    Custom { chosen: crate::calendar::RepeatChosen },
    /// Invitees added: the addresses typed, separated by commas.
    AddPeople { text: String },
    /// The invitee `email` taken off.
    RemovePerson { email: String },
    /// A reminder added (the event's own then, from the calendar's where it had none of its own).
    AddReminder,
    /// The reminder `at` taken off.
    RemoveReminder { at: u32 },
    /// The reminder `at` changed: when (`value`, one of its choices) and by email.
    SetReminder { at: u32, value: String, email: bool },
    /// The calendar's own reminders again.
    CalendarReminders,
}

/// The core's answer to a [`CalendarRequest`].
#[allow(clippy::large_enum_variant, reason = "the apps' bindings mirror the enum as it is; most answers are a pane")]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
pub enum CalendarAnswer {
    /// An event's card or inspector.
    Pane { pane: crate::calendar::EventPane },
    /// A reminder's popover ([`CalendarRequest::Reminder`]), with what the window says of a change just made (`said`,
    /// and whether Undo has something to take back).
    Reminder {
        pane: crate::calendar::ReminderPane,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<String>,
        #[serde(default)]
        undo: bool,
    },
    /// The new event's card.
    NewCard { card: crate::calendar::NewCard },
    /// Done, or waiting to tell people: what the window says (with who is told and when), whether Undo has something to
    /// take back now, and the occurrence's key of an event made, once the period lays it out (for a reminder made, `r:`
    /// and its ID, the end of its period row's key); `seconds` the wait before it is sent, where it tells people.
    Done { said: String, undo: bool, key: Option<String>, seconds: u32 },
    /// Kept by the card until it leaves the event: the line at its foot.
    Held { held: crate::calendar::HeldBar },
    /// Which events of a series the change is for, asked in a popover on the event: its heading, and the choices, the
    /// narrowest first, which Return takes (`act` `this`, `following` or `all`).
    Ask { heading: String, choices: Vec<crate::calendar::PaneAct> },
    /// Not done, in the core's words; `retry` where asking again as it was may help.
    Refused { words: String, retry: bool },
    /// Nothing to do: nothing was kept, or nothing changed.
    Nothing,
    /// One of the calendars' sheets, as it now is.
    Sheet { sheet: crate::calendar::CalendarSheet },
    /// Text for the app to put on the pasteboard (a booking page's link), and what to say once it has.
    Copied { text: String, said: String },
    /// A question before it goes on, its yes asking again with one more question answered (an import of invitations,
    /// a file with parts that cannot be imported) or opening `link` and saying `said` (Delete Calendar…, Proton's page);
    /// `details` the lines a question shows under a disclosure (each part that cannot be imported).
    Confirm {
        question: Question,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        details: Vec<String>,
    },
    /// An export or an import, on its way or ended.
    Job { job: crate::calendar::CalendarJob },
    /// The file an export made (its text the frame's tail), what to call it, and what to say once it is saved.
    File { name: String, said: String },
    /// The toolbar's Invitations.
    Invitations { invitations: crate::calendar::Invitations },
    /// Reply with a Note's field as typed.
    Note { state: crate::calendar::NoteState },
    /// The invitees' busy times (`CalendarRequest::Busy`), each person in the event's order; none where the plan has no
    /// busy slots or the event is not the person's to invite to; and Find a Time's line (`find`) for a timed event they
    /// organise whose people's times are read.
    Busy {
        people: Vec<crate::calendar::BusyPerson>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        find: Option<crate::calendar::FindTime>,
    },
    /// Show this in the app `app` (`mail`, `calendar`, `contacts`: the Mail app's message, a composer): the app in front
    /// opens it and yields its activation to it, as Go To's Show.
    Show { app: String, route: Route },
    /// Repeat's Custom… page.
    Repeat { page: crate::calendar::RepeatPage },
    /// The empty time chosen now, none once let go.
    Slot { chosen: Option<crate::calendar::ChosenTime> },
    /// Share Calendar…'s sheet as it now is; `said` what the window says of the change, `copy` what goes on the
    /// pasteboard (a link made).
    Share {
        sheet: crate::calendar::ShareSheet,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copy: Option<String>,
    },
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A question says it destroys something only when it does: the flag is absent from the wire otherwise, so an older
    /// app reads a question as it always did.
    #[test]
    fn a_question_says_so_only_when_it_destroys() {
        let plain = Question { title: "Import?".into(), words: "w".into(), confirm: "Import".into(), cancel: "Cancel".into(), destructive: false };
        assert!(serde_json::to_value(&plain).expect("JSON").get("destructive").is_none());
        let deleting = plain.clone().destroying();
        let json = serde_json::to_value(&deleting).expect("JSON");
        assert_eq!(json["destructive"], true);
        assert_eq!(serde_json::from_value::<Question>(json).expect("read"), deleting);
        let old: Question = serde_json::from_str(r#"{"title":"t","words":"w","confirm":"c","cancel":"x"}"#).expect("an older sender's");
        assert!(!old.destructive);
    }

    /// A file asked for Quick Look says so; an ordinary ask (Open, Save, a drag) carries no flag, as an older app's.
    #[test]
    fn a_file_asked_for_a_preview_says_so() {
        let open = ReadingRequest::File { view: 1, message: 2, file: 3, preview: false };
        assert!(serde_json::to_value(&open).expect("JSON").get("preview").is_none());
        let look = ReadingRequest::File { view: 1, message: 2, file: 3, preview: true };
        let json = serde_json::to_value(&look).expect("JSON");
        assert_eq!(json["preview"], true);
        assert_eq!(serde_json::from_value::<ReadingRequest>(json).expect("read"), look);
        let old: ReadingRequest = serde_json::from_str(r#"{"asks":"file","view":1,"message":2,"file":3}"#).expect("an older app's");
        assert_eq!(old, open);
    }

    #[test]
    fn a_command_is_its_name_and_what_it_is_for() {
        let ask = ToCore::Command {
            ask: 7,
            command: Command { name: "mark-read".into(), account: Some("u1".into()), ids: vec![3, 4], ..Command::default() },
        };
        let json = serde_json::to_value(&ask).expect("JSON");
        assert_eq!(
            json,
            serde_json::json!({ "type": "command", "ask": 7, "command": { "name": "mark-read", "account": "u1", "ids": [3, 4] } })
        );
        assert_eq!(serde_json::from_value::<ToCore>(json).expect("read"), ask);
    }

    #[test]
    fn a_change_is_its_setting_its_account_and_its_value() {
        let ask = ToCore::Change {
            ask: 2,
            change: Change { setting: "undo-send".into(), account: Some("u1".into()), value: Value::Choice("10".into()) },
        };
        let json = serde_json::to_value(&ask).expect("JSON");
        assert_eq!(
            json,
            serde_json::json!({ "type": "change", "ask": 2, "change": { "setting": "undo-send", "account": "u1", "value": { "kind": "choice", "value": "10" } } })
        );
        assert_eq!(serde_json::from_value::<ToCore>(json).expect("read"), ask);
        let press = ToCore::Change { ask: 3, change: Change { setting: "sign-out".into(), account: None, value: Value::Press } };
        assert_eq!(serde_json::from_str::<ToCore>(&serde_json::to_string(&press).expect("JSON")).expect("read"), press);
    }

    #[test]
    fn a_conversations_asks_and_answers_read_back() {
        let showing = BodyShowing { background: "standard".into(), link_light: Some("#0a84ff".into()), ..BodyShowing::default() };
        let asked = ToCore::Reading { ask: 4, request: ReadingRequest::Body { view: 2, message: 9, showing: showing.clone() } };
        let json = serde_json::to_value(&asked).expect("JSON");
        assert_eq!(
            json,
            serde_json::json!({ "type": "reading", "ask": 4, "request": { "asks": "body", "view": 2, "message": 9,
                "showing": { "quote": false, "background": "standard", "link_light": "#0a84ff" } } })
        );
        assert_eq!(serde_json::from_value::<ToCore>(json).expect("read"), asked);
        let ToCore::Reading { request, .. } = &asked else { unreachable!() };
        assert_eq!((request.view(), request.message()), (2, 9));
        for said in [
            ToCore::Showing { view: 2, message: 9, shown: true },
            ToCore::Front { conversation: Some("u1/3/c7".into()) },
            ToCore::Front { conversation: None },
            ToCore::Reading { ask: 5, request: ReadingRequest::Link { view: 2, message: 9, href: "https://example.org/".into() } },
            ToCore::Reading { ask: 6, request: ReadingRequest::Invitation { view: 2, message: 9, afresh: true } },
            ToCore::Reading { ask: 7, request: ReadingRequest::InvitationAnswer { view: 2, message: 9, answer: "accept".into(), note: Some("Running late".into()) } },
            ToCore::Reading { ask: 11, request: ReadingRequest::InvitationNote { view: 2, message: 9, note: "Running late".into(), answer: Some("accept".into()) } },
            ToCore::Reading { ask: 8, request: ReadingRequest::InvitationSettle { view: 2, message: 9, hold: 3 } },
            ToCore::Reading { ask: 9, request: ReadingRequest::InvitationUndo { view: 2, message: 9, hold: 3 } },
            ToCore::Reading { ask: 10, request: ReadingRequest::InvitationRemove { view: 2, message: 9 } },
        ] {
            assert_eq!(serde_json::from_value::<ToCore>(serde_json::to_value(&said).expect("JSON")).expect("read"), said);
        }
        let card = crate::invitation::InvitationCard {
            message: 9,
            title: "Lunch".into(),
            strip: Some(crate::invitation::DayStrip {
                from: "12:00".into(),
                to: "17:00".into(),
                hours: vec![0, 200],
                blocks: vec![crate::invitation::StripBlock { colour: "#ff0000".into(), start: 0, end: 200, clash: true }],
                own_start: 400,
                own_end: 600,
                ..crate::invitation::DayStrip::default()
            }),
            answers: vec![crate::calendar::PaneAct { act: "accept".into(), title: "Accept".into(), on: true, served: true, ..crate::calendar::PaneAct::default() }],
            show_route: Some(Route::Event { account: "u1".into(), calendar: "c".into(), event: "e".into(), start: 1_800_000_000, all_day: false }),
            ..crate::invitation::InvitationCard::default()
        };
        for answer in [
            ReadingAnswer::Body {
                body: BodyShown {
                    lines: vec![NoticeShown {
                        words: "Remote content is hidden".into(),
                        offers: vec![BodyOffer { title: "Load".into(), act: "load-remote".into(), showing: Some(showing), ..BodyOffer::default() }],
                    }],
                    files: vec![FileCard { id: 1, name: "a.pdf".into(), mime: "application/pdf".into(), size: "2 KB".into(), ..FileCard::default() }],
                    ..BodyShown::default()
                },
            },
            ReadingAnswer::Link {
                opening: LinkOpening::Ask {
                    href: "https://example.org/".into(),
                    title: "Open This Link?".into(),
                    words: "Why".into(),
                    before: "https://".into(),
                    host: "example.org".into(),
                    after: "/".into(),
                    cancel: "Cancel".into(),
                    copy: "Copy Link".into(),
                    open: "Open Anyway".into(),
                },
            },
            ReadingAnswer::Refused { words: "No.".into(), retry: true },
            ReadingAnswer::Invitation { card: None, line: Some("Anna accepted “Lunch”".into()) },
            ReadingAnswer::Invitation { card: Some(card.clone()), line: None },
            ReadingAnswer::InvitationNote { count: "12/128".into(), ready: true },
            ReadingAnswer::InvitationHeld { said: "Accepted “Lunch”. Jane Doe is told in 10 s".into(), seconds: 10, hold: 3, card: card.clone() },
            ReadingAnswer::InvitationSettled { outcome: crate::invitation::Settled::Refused, card, said: Some("It is as it was".into()) },
        ] {
            let message = FromCore::Reading { ask: 4, answer };
            assert_eq!(serde_json::from_value::<FromCore>(serde_json::to_value(&message).expect("JSON")).expect("read"), message);
        }
    }

    #[test]
    fn an_offer_says_only_what_it_has() {
        let offer = Offer { title: "Copy Link".into(), act: Some("copy-link".into()), ..Offer::default() };
        assert_eq!(serde_json::to_value(&offer).expect("JSON"), serde_json::json!({ "title": "Copy Link", "act": "copy-link" }));
        assert_eq!(serde_json::to_value(ToCore::SignIn { ask: 3 }).expect("JSON"), serde_json::json!({ "type": "sign-in", "ask": 3 }));
    }

    #[test]
    fn the_cores_messages_read_back() {
        for message in [
            FromCore::Answer { ask: 1, outcome: Outcome::Done { changed: vec![2] } },
            FromCore::Answer { ask: 2, outcome: Outcome::Refused { words: "No.".into() } },
            FromCore::Routed { route: Route::Present, needs: Needs::Window },
            FromCore::Routed { route: Route::Quit, needs: Needs::Window },
            FromCore::Routed { route: Route::Inbox, needs: Needs::Window },
            FromCore::Routed { route: Route::Message { account: "u1".into(), id: 9 }, needs: Needs::Window },
            FromCore::Routed { route: Route::Reply { account: "u1".into(), id: 9 }, needs: Needs::Window },
            FromCore::Routed {
                route: Route::Event { account: "u1".into(), calendar: "c".into(), event: "e".into(), start: 1_800_000_000, all_day: false },
                needs: Needs::Window,
            },
            FromCore::Routed { route: Route::NewMessageTo { account: "u1".into(), to: vec!["a@example.com".into()], subject: String::new() }, needs: Needs::Composer },
            FromCore::Routed { route: Route::Tomorrow, needs: Needs::Window },
            FromCore::Routed { route: Route::Invitations, needs: Needs::Window },
            FromCore::Routed { route: Route::NewMessage, needs: Needs::Window },
            FromCore::Routed { route: Route::NewEvent, needs: Needs::Window },
            FromCore::Routed { route: Route::NewContact, needs: Needs::Window },
            FromCore::Routed { route: Route::SignIn { account: "u1".into() }, needs: Needs::Window },
            FromCore::Routed { route: Route::Settings, needs: Needs::Window },
            FromCore::Holding {
                page: Page {
                    words: "Held.".into(),
                    offers: vec![Offer { title: "Try Again".into(), command: Some("try-again".into()), ..Offer::default() }],
                    ..Page::default()
                },
            },
            FromCore::SignInPage {
                ask: 3,
                page: "https://account.proton.me/desktop/login".into(),
                code: "ABCD2345".into(),
                spoken: "Sign-in code A B C D 2 3 4 5".into(),
                shown: Page { title: Some("Check".into()), ..Page::default() },
            },
            FromCore::SignInEnded { ask: 3, end: SignInEnd::SignedIn { account: "u1".into() } },
            FromCore::SignInEnded { ask: 4, end: SignInEnd::Ended { page: Page { words: "No.".into(), ..Page::default() } } },
            FromCore::SignInEnded { ask: 5, end: SignInEnd::Already { account: "u1".into(), page: Page::default() } },
            FromCore::Snapshot { view: 1, rows: Rows::Places(vec![]) },
            FromCore::Snapshot { view: 2, rows: Rows::Settings(vec![]) },
            FromCore::Said { words: "Cera stopped asking Proton.".into() },
            FromCore::Look { ask: 5, look: Look::Windows { seen: vec!["u1".into()] } },
            FromCore::Look { ask: 6, look: Look::Picture { window: "front".into() } },
        ] {
            let json = serde_json::to_string(&message).expect("JSON");
            assert_eq!(serde_json::from_str::<FromCore>(&json).expect("read"), message, "{json}");
        }
    }

    #[test]
    fn an_agents_look_and_the_apps_answers_have_these_shapes() {
        use serde_json::json;
        assert_eq!(
            serde_json::to_value(FromCore::Look { ask: 5, look: Look::Windows { seen: vec!["u1".into()] } }).expect("JSON"),
            json!({ "type": "look", "ask": 5, "look": { "look": "windows", "seen": ["u1"] } })
        );
        assert_eq!(
            serde_json::to_value(FromCore::Look { ask: 6, look: Look::Picture { window: "mail".into() } }).expect("JSON"),
            json!({ "type": "look", "ask": 6, "look": { "look": "picture", "window": "mail" } })
        );
        let shown = ToCore::Shown {
            ask: 5,
            windows: vec![Window { window: "mail".into(), width: 900, height: 600, front: true, shows: json!({}) }],
        };
        assert_eq!(
            serde_json::to_value(&shown).expect("JSON"),
            json!({ "type": "shown", "ask": 5, "windows": [{ "window": "mail", "width": 900, "height": 600, "front": true, "shows": {} }] })
        );
        let drawn = ToCore::Drawn { ask: 6, drawn: Drawn::Picture { window: "mail".into(), width: 900, height: 600 } };
        assert_eq!(
            serde_json::to_value(&drawn).expect("JSON"),
            json!({ "type": "drawn", "ask": 6, "drawn": { "drawn": "picture", "window": "mail", "width": 900, "height": 600 } })
        );
        let nothing = ToCore::Drawn { ask: 7, drawn: Drawn::Nothing { words: "None.".into() } };
        assert_eq!(
            serde_json::to_value(&nothing).expect("JSON"),
            json!({ "type": "drawn", "ask": 7, "drawn": { "drawn": "nothing", "words": "None." } })
        );
        for message in [shown, drawn, nothing] {
            let json = serde_json::to_string(&message).expect("JSON");
            assert_eq!(serde_json::from_str::<ToCore>(&json).expect("read"), message, "{json}");
        }
    }
}

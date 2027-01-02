//! The composer over the wire (docs/design/mac.md, 3.2; `cera_core::remote::composer`): a session per composer window
//! in the core process, which holds the draft, its recipients, files and extras and says every word of them; the app's
//! text view holds the live text, and the document crosses as the core's lines ([`TextLine`]) only when the core's save
//! pace asks for it ([`crate::messages::FromCore::ComposerWants`]), on Send and on closing. A kept block (the quoted
//! original, the signature) stays in the core: a line names it by its number, never as HTML the app builds.

use serde::{Deserialize, Serialize};

use crate::messages::Question;

/// The deepest a line is quoted or a list item nested.
pub const DEEPEST: u8 = 8;

/// A line's quote level one more (Quote More) or one less, never past [`DEEPEST`] or below none.
pub fn quoted(quote: u8, more: bool) -> u8 {
    if more { quote.saturating_add(1).min(DEEPEST) } else { quote.saturating_sub(1) }
}

/// The depth an item takes on Indent (`deeper`) or Outdent, given the depth of the item just above it (none where the
/// line above is no item): never more than one past that item's, never past [`DEEPEST`]. None where an item at depth 0
/// leaves its list by Outdent.
pub fn indented(depth: u8, deeper: bool, above: Option<u8>) -> Option<u8> {
    if deeper {
        let limit = above.map_or(0, |above| above.saturating_add(1));
        Some(depth.saturating_add(1).min(limit.max(depth)).min(DEEPEST))
    } else {
        depth.checked_sub(1)
    }
}

/// A link found in a text: where it starts and ends, in UTF-16 units as a text view counts, and the address it takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkFound {
    pub start: u32,
    pub end: u32,
    pub href: String,
}

/// A composer session's number, the core's.
pub type ComposerId = u64;

/// What a composer opens on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "open", rename_all = "kebab-case")]
pub enum ComposerOpening {
    /// A new message from `account`'s default address (none: the first account's), to `to`, about `subject`.
    New {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        to: Vec<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        subject: String,
    },
    /// A new message from the `mailto:` link `link`, as the system handed it to the app (`cera_core::outside::mailto`
    /// reads it strictly in the core: its people, subject and text, never its sender, attachments or other headers),
    /// from the account New Message uses.
    Link { link: String },
    /// A new message from what another app shared with Cera Mail: its Share menu's text, a web page's title and address, or
    /// Services' "New Message with Selection". Read strictly in the core (`cera_core::outside::share`): the subject and
    /// the text of the message are made there, nothing is sent, nothing asked of Proton until the person sends it, and a
    /// share chooses no recipient or sender.
    Share { title: String, text: String, link: String },
    /// A reply, Reply All or Forward (`how`: `reply`, `reply-all`, `forward`) of the message `id` of `account`, or
    /// Forward as Attachment (`forward-as-attachment`): a new message with it attached as an `.eml`, nothing quoted.
    Reply { account: String, id: u64, how: String },
    /// The draft `id` of `account`, as it was saved.
    Draft { account: String, id: u64 },
}

/// A recipient field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RecipientField {
    To,
    Cc,
    Bcc,
}

/// One run of a line: text with its marks and link, a line break, or a picture by its content ID.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextRun {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub strike: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// A line break within the line (Shift+Return).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub brk: bool,
    /// A picture in the text, by its content ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

/// One line of the text view (`cera_core::composer::lines::Line`): a paragraph (`style` its font as read, kept as it
/// came), an item of a list at a depth, or a kept block shown as its text and never edited, named by `kept`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextLine {
    /// `paragraph`, `item` or `kept`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ordered: bool,
    #[serde(default)]
    pub depth: u8,
    #[serde(default)]
    pub quote: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// A kept block's number in the session, and what it is (`quote`, `signature`, `footer`, `other`) and its text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_kind: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kept_text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<TextRun>,
    /// An item's marker as the margin shows it ("1.", "•"), the core's count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker: Option<String>,
}

/// What the person wrote: the subject and the text view's lines.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    pub subject: String,
    pub lines: Vec<TextLine>,
}

/// One token of a field, every word the core's: the name it shows, its tooltip, what a screen reader says, and its
/// look (`lock`, `warning`, `error`, `checking`, `unchecked`, `plain`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipientToken {
    pub title: String,
    pub tip: String,
    pub spoken: String,
    pub look: String,
    /// A person's address (for Copy Address and the person popover); none for a group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// The token's menu, the core's words and order (`cera_core::recipients::typing::token_menu`): its acts are
    /// `edit`, `copy`, `show-contact`, `move-to` (its target the field) and `remove`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<ComposerOffer>,
    /// What Copy Address puts on the pasteboard: the address, or a group's addresses one after another.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub copy: String,
}

/// A field and its tokens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldTokens {
    pub field: RecipientField,
    pub tokens: Vec<RecipientToken>,
}

/// An address From offers: what it shows ("Jane Doe <jane@example.com>"), its account and address.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderRow {
    pub account: String,
    pub email: String,
    pub shown: String,
    /// Its account's label, where From lists two or more accounts: the group it is under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

/// A file of the draft, as its chip shows it: name, size in Proton's words, its look (`waiting`, `uploading`,
/// `offline`, `failed`, `done`) and the reason in its tooltip.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerFile {
    pub id: u64,
    pub name: String,
    pub size: String,
    pub look: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip: Option<String>,
    /// The sender's public key: its × is Attach Public Key taken off. Drawn as a key, with no size, and called
    /// [`ComposerFile::title`] (D-0032).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub public_key: bool,
    /// What the chip is called: the file's name, and "Your public key" for the sender's own key
    /// (`cera_core::composer::window::file_title`).
    #[serde(default)]
    pub title: String,
    /// What a screen reader says of the chip (`cera_core::composer::window::file_spoken`).
    #[serde(default)]
    pub spoken: String,
}

/// A choice of a menu (Schedule Send's, Expiration's, the composer's own): its words, the act it does by name with its
/// target, its section, and whether it shows a mark (the format in force, Attach Public Key on, the expiry chosen).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerOffer {
    pub words: String,
    pub act: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default)]
    pub section: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub checked: bool,
}

/// How a composer stands, said whole each time it changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerState {
    /// The header's title ("New Message", the subject), and the window's, naming the account with two or more.
    pub title: String,
    pub window_title: String,
    /// The subject as the draft holds it.
    pub subject: String,
    /// The draft's local ID once Proton has it (a reply's, after its first save), for the conversation an inline reply
    /// is in not to show it again as a message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<u64>,
    pub account: String,
    pub sender: String,
    pub senders: Vec<SenderRow>,
    pub fields: Vec<FieldTokens>,
    /// The draft's state ("Saved", "Saving…", "Not saved: offline") and whether it is a problem.
    pub saved: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub problem: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub can_send: bool,
    pub send_tip: String,
    /// Schedule Send's choices (`schedule`).
    pub schedule: Vec<ComposerOffer>,
    /// Expiration's choices (`expire`), the one in force marked, and Remove Expiration while there is one.
    pub expiration: Vec<ComposerOffer>,
    /// The Expiration button's words while set ("Expires in 1 day"), and the line above the body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiry_button: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiry_line: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub password: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_line: Option<String>,
    pub password_tip: String,
    /// What the password's sheet says of what recipients outside Proton get.
    pub password_about: String,
    pub files: Vec<ComposerFile>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain: bool,
    /// The composer's own menu (Rich Text, Plain Text; Attach Public Key; Insert's booking links; Discard Draft, which
    /// never asks: Undo covers it).
    pub menu: Vec<ComposerOffer>,
}

/// A row of the list under a recipient field (Go To's rules: the first highlighted, Enter takes it).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipientRow {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub kind: String,
    /// A person's initials, for the picture their row shows (none for a group).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initials: Option<String>,
    /// A person's picture as every list draws it (the contact's photo, else what the sender pictures keep for the
    /// address), base64 of its bytes, read from the stores alone; none for the initials.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    pub spoken: String,
}

/// A row of the list under an @mention's "@" (`cera_core::mentions`, Go To's rules): a person's row as every list of
/// people draws it, and what Enter writes for it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MentionRow {
    /// The name (the address where there is none), the address under it, dim "Person" at its end, and a note where Enter
    /// adds nobody ("In Cc").
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The person's initials, for the picture a person's row shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initials: Option<String>,
    /// The person's picture as every list draws it (the contact's photo, else what the lists kept for the address),
    /// base64 of its bytes, read from the stores alone; none for the initials.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    pub spoken: String,
    /// What Enter writes over the "@" and what follows it ("@Anna Berg"), and the address it is linked to
    /// ("mailto:anna@example.com").
    pub text: String,
    pub link: String,
}

/// A time dialog (Schedule Send's Custom…, Expiration's Custom…), every word and limit the core's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimePicking {
    /// `schedule` or `expiry`, for [`ComposerRequest::Pick`].
    pub purpose: String,
    pub heading: String,
    pub accept: String,
    /// The time it begins at (Unix seconds).
    pub suggested: u64,
}

/// Insert ▸ Free Times…'s week (`cera_core::free_times`), every word the core's: the note under the title, a heading per
/// day and the hour labels down the side, and each day's half hours from the first one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreeWeek {
    pub title: String,
    /// "Shaded: busy in your calendars. Times in Copenhagen."
    pub note: String,
    /// Insert's button, and Cancel's.
    pub accept: String,
    pub cancel: String,
    /// One label per half hour, empty between the hours.
    pub hours: Vec<String>,
    pub days: Vec<FreeDay>,
}

/// One day of [`FreeWeek`]: its heading ("Thu 2") and its half hours.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreeDay {
    pub heading: String,
    pub cells: Vec<FreeCell>,
}

/// One half hour: `free`, `busy` (shaded, still markable) or `past` (not markable), and what a screen reader says of it
/// unmarked and marked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreeCell {
    pub state: String,
    pub said: String,
    pub said_marked: String,
}

/// What an app asks of a composer session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "kebab-case")]
pub enum ComposerRequest {
    /// A composer on `how`: answered [`ComposerAnswer::Opened`].
    Open { how: ComposerOpening },
    /// The document, as the save pace asked for it ([`crate::messages::FromCore::ComposerWants`]): saved now.
    Save { composer: ComposerId, written: Written },
    /// Text typed in a recipient field: tokens made of the addresses before a comma, and the list under it.
    Type { composer: ComposerId, field: RecipientField, text: String },
    /// The people an @mention offers for `query`, what follows its "@" (`crate::mention::typing_units` found it):
    /// answered [`ComposerAnswer::Mentioning`], from the store, nothing asked of Proton.
    Mention { composer: ComposerId, query: String },
    /// What Backspace at the end of the run `text` linked to `link` leaves of it: answered [`ComposerAnswer::Kept`]
    /// (`cera_core::mentions::kept_units`), the core's rule and Proton's own test of the address.
    Backspace { text: String, link: Option<String> },
    /// The text changed in a way that may have changed its mentions: To follows them (`cera_core::mentions::Added`), a
    /// person newly mentioned put in To and one no longer mentioned, whom a mention put there, taken out. Asks Proton of
    /// the new person what putting them in To asks, once.
    Mentions { composer: ComposerId, written: Written },
    /// Escape, with nothing of the composer's own open: what it does, by `cera_core::composer::window::escape`
    /// (`in_window`: the composer is a window's and not a card's), answered [`ComposerAnswer::Escaped`].
    Escape {
        composer: ComposerId,
        in_window: bool,
        written: Written,
    },
    /// Enter or a click on row `at` of the list shown for `text`.
    Take { composer: ComposerId, field: RecipientField, text: String, at: u32 },
    /// The field was left, or Return with no list: an address typed becomes a token.
    Finish { composer: ComposerId, field: RecipientField, text: String },
    /// The token `at` taken off (Remove, Backspace); `edit` gives it back as text.
    Remove { composer: ComposerId, field: RecipientField, at: u32, edit: bool },
    /// The token `at` of `field` moved to `to` (Move to Cc).
    Move { composer: ComposerId, field: RecipientField, at: u32, to: RecipientField },
    /// From: another address, of this account or another.
    From { composer: ComposerId, account: String, email: String, written: Written },
    /// The password typed twice (`again` the second), and its hint; `set` false only checks what Set would do.
    Password { composer: ComposerId, password: String, again: String, hint: String, set: bool },
    RemovePassword { composer: ComposerId },
    /// Expiration's choice by its key; Custom… is answered [`ComposerAnswer::Picking`].
    Expire { composer: ComposerId, key: String },
    RemoveExpiry { composer: ComposerId },
    /// What the time `at` of a time dialog means, and whether it may be accepted.
    Pick { composer: ComposerId, purpose: String, at: u64 },
    /// The time a time dialog accepted: a scheduled send at it, or the expiry; `anyway` as Send's.
    Picked {
        composer: ComposerId,
        purpose: String,
        at: u64,
        written: Written,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        anyway: bool,
    },
    /// Send, now or by Schedule Send's choice `schedule` (Custom… is answered [`ComposerAnswer::Picking`]); `anyway` once the
    /// question before a send without expiration was answered Send Anyway.
    Send {
        composer: ComposerId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schedule: Option<String>,
        written: Written,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        anyway: bool,
    },
    /// Discard Draft (it never asks): the window closes.
    Discard { composer: ComposerId, written: Written },
    /// The window closed: the draft kept, or thrown away when nothing is written. `quiet` is a draft in the reading
    /// pane left for another row: kept as it was, with no "Draft saved" at the sidebar's foot (it is still in Drafts).
    Close {
        composer: ComposerId,
        written: Written,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        quiet: bool,
    },
    /// Rich Text or Plain Text; `anyway` once the question of what would be lost was answered.
    Format { composer: ComposerId, plain: bool, written: Written, anyway: bool },
    /// Attach Public Key on or off.
    PublicKey { composer: ComposerId, on: bool },
    /// Request Read Receipt on or off: the draft's flag, carried by its next save, asking Proton nothing of its own.
    ReadReceipt { composer: ComposerId, on: bool },
    /// Files the app read (the open panel's, a drop, a paste), by name, their bytes one after another in the frame's
    /// tail in this order, `sizes` each one's length; `inline` puts a single picture in the text.
    Attach { composer: ComposerId, names: Vec<String>, sizes: Vec<u64>, inline: bool },
    Detach { composer: ComposerId, file: u64 },
    Retry { composer: ComposerId, file: u64 },
    /// A booking page's link, inserted where the text's caret is: answered with the runs to insert.
    BookingLink { composer: ComposerId, page: String },
    /// Insert ▸ Free Times…: the week from the store (no request), answered [`ComposerAnswer::Week`].
    FreeTimes { composer: ComposerId },
    /// The words the cells marked (one column of flags per day) make, answered [`ComposerAnswer::Said`] (`allowed`
    /// false while nothing is marked), or with `insert` the runs to put at the caret ([`ComposerAnswer::Insert`]).
    FreeTimesWords {
        composer: ComposerId,
        marked: Vec<Vec<bool>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        insert: bool,
    },
    /// The markers of lines given as their kind (`item` or not), list kind, depth and quote level.
    Markers { lines: Vec<TextLine> },
    /// The address a link typed in Link… takes, or none.
    Link { typed: String },
    /// The links in `text` as Proton's composer makes them (`cera_core::linkify`): answered [`ComposerAnswer::Links`].
    Links { text: String },
    /// The picture `cid` of the text, from the draft's own copy (nothing asked of Proton): answered
    /// [`ComposerAnswer::Picture`], its bytes the frame's tail.
    Picture { composer: ComposerId, cid: String },
    /// Show Contact on the token `at` of `field`: Contacts' window at the person's card.
    ShowContact { composer: ComposerId, field: RecipientField, at: u32 },
    /// An act on a message on its way, by its key in [`crate::messages::FromCore::Flights`]: `undo`, `open-draft`,
    /// `retry`, `dismiss`.
    Flight { key: u64, act: String },
}

/// The core's answer to a [`ComposerRequest`].
// A state is large, and an answer is made, sent and dropped once: boxing it would break the client's UniFFI types.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
pub enum ComposerAnswer {
    /// The session `composer`, how it stands, and its text.
    Opened { composer: ComposerId, state: ComposerState, lines: Vec<TextLine> },
    Done,
    /// The window closes: sent, scheduled, discarded or closed.
    Gone,
    Refused { words: String },
    /// Typing's answer: the text the field keeps where it changed (tokens made of the rest), and the list's rows.
    Typed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        rows: Vec<RecipientRow>,
    },
    /// The people an @mention offers, ranked by Go To's engine, at most eight.
    Mentioning { rows: Vec<MentionRow> },
    /// What Escape does: `close` (the composer closes as its close button does, a draft with nothing written thrown
    /// away with it), `close-reply` (a reply with nothing written closes and leaves no draft) or `leave` (a reply with
    /// something written stays, saved, and the focus goes to the conversation).
    Escaped { how: String },
    /// The text as it now stands (From changed its signature, the format changed it).
    Body { lines: Vec<TextLine> },
    /// Asked first: answered by sending the request again with `anyway`, or by a third way where there is one: its
    /// words ("Set Password…") and its act (`password`).
    Asked {
        question: Question,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        other: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        other_act: Option<String>,
    },
    Picking { picking: TimePicking },
    /// What a time or a password means, and whether it may be accepted.
    Said { words: String, allowed: bool },
    Markers { markers: Vec<Option<String>> },
    Link {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        address: Option<String>,
    },
    Links { found: Vec<LinkFound> },
    /// What Backspace leaves of a mention, in UTF-16 units ([`ComposerRequest::Backspace`]): how many units stay (none:
    /// the whole mention goes), or `None` where the run is no mention and Backspace is the text's own.
    Kept {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        units: Option<u32>,
    },
    /// Insert ▸ Free Times…'s week.
    Week { week: FreeWeek },
    /// Runs to insert at the caret (a booking link).
    Insert { runs: Vec<TextRun> },
    /// A picture of the text: its type, the bytes the frame's tail; `most` is the longest side it is shown at
    /// (`cera_core::composer::window::PICTURE_MOST`).
    Picture { mime: String, most: u32 },
}

/// A message on its way, or a draft just discarded, as every Mail window's sidebar foot shows it: the words, whether
/// it is a problem, and its offers (`undo`, `open-draft`, `retry`, `dismiss`) by title and act.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flight {
    pub key: u64,
    pub words: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub problem: bool,
    pub offers: Vec<FlightOffer>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlightOffer {
    pub title: String,
    pub act: String,
}

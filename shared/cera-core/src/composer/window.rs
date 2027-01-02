//! What a composer window shows and allows, the same on every platform (DESIGN.md, "The composer"): the draft's life
//! (nothing written, its save states, a discard and its Undo), when Send is offered and why not, the question before a
//! send without expiration, the words of expiry, of Schedule Send and of a password, a link's address as typed, the
//! choices of the composer's menu, and the time dialog's limits. GNOME's composer and the Mac's (through the core
//! process, `remote::composer`) both read them here, so neither decides.
//!
//! Times are said as the person's clock writes a time of day (`clock`, "14:05" or "2:05 PM"), in the zone of `now`.

use std::time::Duration;

use crate::drafts::{DraftFields, DraftFile, FileState};
use crate::extras::{Expiry, ExpiryReach};
use crate::sending::ScheduleTimes;

/// The longest side, in points, an inline picture is shown at in the text (one of the draft or one just put in): the
/// window scales it down to this, never up. Both platforms read it here.
pub const PICTURE_MOST: u32 = 480;

/// How long a discarded draft can be had back (the Mail window's "Draft discarded" with Undo); it goes, at Proton too,
/// at the latest this long after.
pub const DISCARD_UNDO: Duration = Duration::from_secs(8);

/// What the Mail window says once a draft is discarded, with Undo.
pub const DISCARDED: &str = "Draft discarded";

/// What it says once a draft is closed and kept, with Open.
pub const DRAFT_SAVED: &str = "Draft saved";

/// What it says when Proton refused a discard: the draft stays in Drafts.
pub fn not_discarded_words(problem: &str) -> String {
    format!("The draft was not discarded: {problem}")
}

/// Whether nothing is written in a draft begun here: it says nothing, or only what it began with (a reply's quote and
/// signature, a forward's), and has no files but those it began with (a forward's) and the sender's public key, with
/// none being attached. Such a draft is never saved, and closing it throws it away (DESIGN.md, "The composer").
pub fn nothing_written(fields: &DraftFields, initial: Option<&DraftFields>, files: &[DraftFile], initial_files: &[u64], attaching: usize) -> bool {
    // The sender's key (the account's setting, or the menu's Attach Public Key) is nothing written.
    files.iter().all(|file| file.public_key || initial_files.contains(&file.id))
        && attaching == 0
        && (fields.is_blank() || initial.is_some_and(|initial| initial.says_the_same(fields)))
}

/// What Escape does in a composer once nothing of its own is open (a popover, a menu, the format bar): the maintainer,
/// 2027-01-01, D-0066.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Escape {
    /// A composer in a window closes, as its close button does: its draft saved and kept, or thrown away when nothing
    /// is written ([`nothing_written`]).
    Close,
    /// An inline reply with nothing written closes, its draft thrown away, here and at Proton if it was saved.
    CloseReply,
    /// An inline reply with something written stays, its draft saved, and the focus goes to the conversation.
    Leave,
}

/// What Escape does: a window closes (and a new message with nothing written goes with it, as closing throws such a
/// draft away); an inline reply with nothing written closes and leaves no draft; one with something written is left,
/// its draft saved. "Nothing written" is [`nothing_written`]'s, so GNOME and the Mac draw the same.
pub fn escape(in_window: bool, began_here: bool, nothing_written: bool) -> Escape {
    match (in_window, began_here && nothing_written) {
        (true, _) => Escape::Close,
        (false, true) => Escape::CloseReply,
        (false, false) => Escape::Leave,
    }
}

/// How the draft stands, beside Send on GNOME and in the window's subtitle on the Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveState {
    /// Nothing said yet: a new message.
    Quiet,
    /// The draft is being opened or begun.
    Opening,
    Saving,
    Saved,
    /// The save waits for the network.
    Offline,
    /// Proton refused the save (tried again at the next change).
    Failed(String),
    /// A change of From within the account failed.
    NotChanged(String),
    /// A move to another account's address failed.
    NotMoved(String),
    /// The draft could not be opened.
    CannotOpen(String),
}

impl SaveState {
    /// Its words: "Saved", "Saving…", "Not saved: offline".
    pub fn words(&self) -> String {
        match self {
            Self::Quiet => String::new(),
            Self::Opening => "Opening…".to_owned(),
            Self::Saving => "Saving…".to_owned(),
            Self::Saved => "Saved".to_owned(),
            Self::Offline => "Not saved: offline".to_owned(),
            Self::Failed(problem) => format!("Not saved: {problem}"),
            Self::NotChanged(problem) => format!("Not changed: {problem}"),
            Self::NotMoved(problem) => format!("Not moved: {problem}"),
            Self::CannotOpen(problem) => format!("Could not open: {problem}"),
        }
    }

    /// Something went wrong: shown with a warning in the error colour, since not asking on close rests on the draft
    /// being safe.
    pub fn problem(&self) -> bool {
        matches!(self, Self::Offline | Self::Failed(_) | Self::NotChanged(_) | Self::NotMoved(_) | Self::CannotOpen(_))
    }
}

/// A question a composer asks before it does something: its heading and body, the button that does it (destructive,
/// or not) and the one that does not (the default). Some have a third button between them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub words: String,
    pub confirm: String,
    pub cancel: String,
    /// A middle way, by its act (`password`: Set Password…) and words.
    pub other: Option<(String, String)>,
    /// What the button that does it destroys something (formatting that would be lost), so it is drawn so.
    pub destructive: bool,
}

/// What Discard Draft does now that it never asks (maintainer, 2026-12-30): a draft with nothing written, or never
/// saved at Proton, goes at once and says nothing; one Proton has is held for [`DISCARD_UNDO`] with "Draft discarded"
/// and Undo, and deleted at Proton only then. Both platforms' composers follow it.
pub fn discard_shows_undo(at_proton: bool, began_here: bool, nothing_written: bool) -> bool {
    at_proton && !(began_here && nothing_written)
}

/// Why Send waits for the files, where it does: one being attached, one on its way, or one that failed.
pub fn files_hold_send(attaching: usize, files: &[DraftFile]) -> Option<String> {
    if attaching > 0 {
        return Some("wait for the files to be attached".to_owned());
    }
    if let Some(file) = files.iter().find(|file| matches!(file.state, FileState::Failed(_))) {
        return Some(format!("{} did not upload; retry or remove it", file.name));
    }
    files.iter().find(|file| file.on_its_way()).map(|file| format!("wait for {} to upload", file.name))
}

/// What a file's chip says of where it is: "uploading", "attached", "waiting to be online", "not uploaded: …", or for
/// the sender's key before the draft's first save "attached when the draft is saved"; and its look (`waiting`,
/// `uploading`, `done`, `offline`, `failed`).
pub fn file_said(file: &DraftFile) -> (String, &'static str) {
    match &file.state {
        // The sender's key, or a message forwarded as an attachment, before the draft's first save: it goes up with
        // that save, or with the send's.
        FileState::Waiting if file.until_saved => ("attached when the draft is saved".to_owned(), "waiting"),
        FileState::Waiting | FileState::Uploading => ("uploading".to_owned(), "uploading"),
        FileState::Uploaded => ("attached".to_owned(), "done"),
        FileState::Offline => ("waiting to be online".to_owned(), "offline"),
        FileState::Failed(why) => (format!("not uploaded: {why}"), "failed"),
    }
}

/// The words on the chip of the sender's own public key (the maintainer's word to the PO, 2027-01-01, D-0032: "I want
/// a moden and sleek feel"), in place of the file's name, which its tooltip keeps.
pub const OWN_KEY: &str = "Your public key";

/// What a file's chip is called, with the sender `sender`: [`OWN_KEY`] for the sender's own public key, drawn with a
/// key and no size; the file's name for every other file, a key forwarded with a message too.
pub fn file_title(file: &DraftFile, sender: &str) -> String {
    if file.is_public_key_of(sender) { OWN_KEY.to_owned() } else { file.name.clone() }
}

/// What a screen reader says of a file's chip: its title, its size for a file that is not the sender's key, and where
/// it is ("Your public key, uploading"; "report.pdf, 2 MB, attached").
pub fn file_spoken(file: &DraftFile, sender: &str) -> String {
    let (said, _) = file_said(file);
    if file.is_public_key_of(sender) {
        format!("{OWN_KEY}, {said}")
    } else {
        format!("{}, {}, {said}", file.name, crate::drafts::size_words(file.size))
    }
}

/// A file chip's tooltip: "report.pdf, 2 MB" and, on the next line, where it is.
pub fn file_tip(file: &DraftFile) -> String {
    let (said, _) = file_said(file);
    let mut chars = said.chars();
    let said: String = chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default();
    format!("{}, {}\n{said}", file.name, crate::drafts::size_words(file.size))
}

/// Whether Send and Schedule Send are offered, and why not where they are not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendState {
    pub allowed: bool,
    /// Why not: "add a recipient mail can go to first", "wait for report.pdf to upload".
    pub why: Option<String>,
}

/// Until a recipient mail can go to is there.
pub const NO_RECIPIENT: &str = "add a recipient mail can go to first";

/// Send is offered once there is a recipient mail can go to (`recipient`) and no file holds it (`files`,
/// [`files_hold_send`]); never while the draft is still opening.
pub fn send_state(opening: bool, recipient: bool, files: Option<String>) -> SendState {
    let recipient = recipient && !opening;
    match (recipient, files) {
        (false, _) => SendState { allowed: false, why: Some(NO_RECIPIENT.to_owned()) },
        (true, Some(why)) => SendState { allowed: false, why: Some(why) },
        (true, None) => SendState { allowed: true, why: None },
    }
}

/// Send's tooltip, with the platform's key: "Send (Ctrl+Return): add a recipient mail can go to first".
pub fn send_tip(key: &str, state: &SendState) -> String {
    match &state.why {
        Some(why) => format!("Send ({key}): {why}"),
        None => format!("Send ({key})"),
    }
}

/// "anna@example.com", "anna@example.com and bo@example.com", "a, b and c".
pub fn names(addresses: &[String]) -> String {
    match addresses {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The question before a send whose expiry misses someone, as Proton's web app's "Send without expiration?": none
/// where there is no expiry or it reaches everyone. Its other way is `password`, Set Password….
pub fn unexpiring_question(expiry: Expiry, unreached: &[String]) -> Option<Question> {
    if expiry == Expiry::Never || unreached.is_empty() {
        return None;
    }
    let (who, them) = (names(unreached), if unreached.len() == 1 { "1 Recipient" } else { "Some Recipients" });
    Some(Question {
        title: format!("Send Without Expiration to {them}?"),
        words: format!(
            "{who} cannot receive an expiring message: outside Proton and without a password, it stays in their mailbox. It still expires for the rest."
        ),
        confirm: "Send Anyway".to_owned(),
        cancel: "Cancel".to_owned(),
        other: Some(("password".to_owned(), "Set Password…".to_owned())),
        destructive: false,
    })
}

/// What switching to plain text asks first, saying what would be lost: none when nothing would be (plain words, the
/// signature), when switching to rich text, or in a new message with nothing written yet (Proton's footer's link is
/// the account's, not the person's).
pub fn plain_question(plain: bool, loss: &crate::composer::PlainLoss, nothing_written: bool) -> Option<Question> {
    (plain && !loss.is_none() && !nothing_written).then(|| Question {
        title: "Switch to Plain Text?".to_owned(),
        words: loss.words(),
        confirm: "Switch to Plain Text".to_owned(),
        cancel: "Cancel".to_owned(),
        other: None,
        destructive: true,
    })
}

/// A Unix second in the zone of `now`.
fn zoned(at: u64, now: &jiff::Zoned) -> Option<jiff::Zoned> {
    let at = jiff::Timestamp::from_second(i64::try_from(at).ok()?).ok()?;
    Some(at.to_zoned(now.time_zone().clone()))
}

/// A day and time as Schedule Send's choices say it: "28 December at 08:00".
pub fn date_and_clock(at: u64, now: &jiff::Zoned, clock: &dyn Fn(&jiff::Zoned) -> String) -> String {
    let Some(time) = zoned(at, now) else { return String::new() };
    format!("{} at {}", time.strftime("%-d %B"), clock(&time))
}

/// When a scheduled message goes, as its notice says it: "Monday 28 December at 08:00".
pub fn schedule_words(at: u64, now: &jiff::Zoned, clock: &dyn Fn(&jiff::Zoned) -> String) -> String {
    let Some(time) = zoned(at, now) else { return String::new() };
    format!("{} {}", time.strftime("%A"), date_and_clock(at, now, clock))
}

/// "until 15:04", "until tomorrow at 15:04", "until Sunday 3 January at 15:04".
pub fn until_words(at: u64, now: &jiff::Zoned, clock: &dyn Fn(&jiff::Zoned) -> String) -> String {
    let Some(time) = zoned(at, now) else { return String::new() };
    let days = (time.date() - now.date()).get_days();
    match days {
        0 => format!("until {}", clock(&time)),
        1 => format!("until tomorrow at {}", clock(&time)),
        _ => format!("until {}", schedule_words(at, now, clock)),
    }
}

/// One of a menu's choices: its words, and what it is, by the key a platform acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub key: String,
    pub words: String,
}

/// Schedule Send's choices, each with the day and time it means (DESIGN.md, "The composer"): tomorrow and Monday at
/// 08:00, as Proton gives them (Monday left out on a Sunday, when it is tomorrow's), and Custom… where the plan allows a
/// time of one's own. Keys: `tomorrow`, `monday`, `custom`.
pub fn schedule_choices(times: &ScheduleTimes, now: &jiff::Zoned, clock: &dyn Fn(&jiff::Zoned) -> String) -> Vec<Choice> {
    let mut each = vec![Choice { key: "tomorrow".to_owned(), words: format!("Tomorrow, {}", date_and_clock(times.tomorrow, now, clock)) }];
    if let Some(monday) = times.monday {
        each.push(Choice { key: "monday".to_owned(), words: format!("Monday, {}", date_and_clock(monday, now, clock)) });
    }
    if times.custom {
        each.push(Choice { key: "custom".to_owned(), words: "Custom…".to_owned() });
    }
    each
}

/// Expiration's choices, each saying the time it means as the menu opens ("1 Day, until tomorrow at 14:05": Proton
/// counts the first three from the send, so the time is the one a send now gives), then Custom…. Keys: `1h`, `1d`,
/// `3d`, `1w`, `custom`; [`expiry_of`] makes the expiry of one.
pub fn expiration_choices(now: &jiff::Zoned, clock: &dyn Fn(&jiff::Zoned) -> String) -> Vec<Choice> {
    let seconds = now.timestamp().as_second().max(0).unsigned_abs();
    let mut each: Vec<Choice> = [("1 Hour", 3600, "1h"), ("1 Day", 86400, "1d"), ("3 Days", 3 * 86400, "3d"), ("1 Week", 7 * 86400, "1w")]
        .into_iter()
        .map(|(words, after, key)| Choice { key: key.to_owned(), words: format!("{words}, {}", until_words(seconds + after, now, clock)) })
        .collect();
    each.push(Choice { key: "custom".to_owned(), words: "Custom…".to_owned() });
    each
}

/// Remove Expiration, offered while there is one.
pub const REMOVE_EXPIRATION: &str = "Remove Expiration";

/// The expiry Expiration's choice `key` sets now (`now`, a Unix second): a week is a time, the SDK having no week of
/// its own. None for Custom…, which asks for its time first, and for a key it does not know.
pub fn expiry_of(key: &str, now: u64) -> Option<Expiry> {
    Some(match key {
        "1h" => Expiry::OneHour,
        "1d" => Expiry::OneDay,
        "3d" => Expiry::ThreeDays,
        "1w" => Expiry::At(now + 7 * 86400),
        _ => return None,
    })
}

/// The choice an expiry marks in Expiration's menu: the week stays marked in the window that chose it (`week`, its
/// time), and another time is Custom….
pub fn expiry_choice(expiry: Expiry, week: Option<u64>) -> Option<&'static str> {
    Some(match expiry {
        Expiry::Never => return None,
        Expiry::OneHour => "1h",
        Expiry::OneDay => "1d",
        Expiry::ThreeDays => "3d",
        Expiry::At(at) if week == Some(at) => "1w",
        Expiry::At(_) => "custom",
    })
}

/// What an expiry's button says after "Expires": "in 1 day", or for a time, how long until it ("in 6 days").
pub fn expiry_button_words(expiry: Expiry, now: u64) -> Option<String> {
    Some(match expiry {
        Expiry::Never => return None,
        Expiry::OneHour => "in 1 hour".to_owned(),
        Expiry::OneDay => "in 1 day".to_owned(),
        Expiry::ThreeDays => "in 3 days".to_owned(),
        Expiry::At(at) => {
            let left = at.saturating_sub(now);
            match left {
                _ if left >= 2 * 86400 - 1800 => format!("in {} days", (left + 43200) / 86400),
                _ if left >= 2 * 3600 - 300 => format!("in {} hours", (left + 1800) / 3600),
                _ if left >= 3600 - 60 => "in 1 hour".to_owned(),
                _ => format!("in {} minutes", (left / 60).max(1)),
            }
        }
    })
}

/// What the line above the body says of an expiry: when, and whom it does not reach and what to do about it.
pub fn expiry_row_words(expiry: Expiry, reach: &ExpiryReach, now: &jiff::Zoned, clock: &dyn Fn(&jiff::Zoned) -> String) -> String {
    let when = match expiry {
        Expiry::Never => return String::new(),
        Expiry::OneHour => "Expires 1 hour after it is sent".to_owned(),
        Expiry::OneDay => "Expires 1 day after it is sent".to_owned(),
        Expiry::ThreeDays => "Expires 3 days after it is sent".to_owned(),
        Expiry::At(at) => format!("Expires {}", schedule_words(at, now, clock)),
    };
    let mut said = if reach.unreached.is_empty() && reach.unchecked.is_empty() {
        format!("{when}, for every recipient and in your Sent.")
    } else {
        format!("{when}.")
    };
    if !reach.unreached.is_empty() {
        let (who, verb) = (names(&reach.unreached), if reach.unreached.len() == 1 { "is" } else { "are" });
        said.push_str(&format!(
            " {who} {verb} outside Proton and cannot receive an expiring message: it stays in their mailbox. Set a password to include them."
        ));
    }
    if !reach.unchecked.is_empty() {
        said.push_str(&format!(" Not known yet for {}: still being checked.", names(&reach.unchecked)));
    }
    said
}

/// What the line above the body says of a password (Proton's page keeps such a message 28 days, as Proton's apps say).
pub fn password_row_words(hint: Option<&str>) -> String {
    match hint {
        Some(hint) => format!(
            "Password protected: recipients outside Proton open it on Proton's page with the password (hint: “{hint}”), for 28 days."
        ),
        None => "Password protected: recipients outside Proton open it on Proton's page with the password, for 28 days.".to_owned(),
    }
}

/// The Password button's tooltip.
pub fn password_tip(on: bool) -> &'static str {
    if on { "Password Protected: Change or Remove…" } else { "Password…" }
}

/// What the password's popover or sheet says of what outside recipients get.
pub const PASSWORD_ABOUT: &str = "Recipients outside Proton get a link and open the message on Proton's page with this password, for 28 days. Tell them the password another way. Proton users get it as usual.";

/// The least a password has, as the SDK refuses a shorter one.
pub const PASSWORD_LEAST: usize = 8;

/// What Set would do with the two passwords typed, or why it cannot yet, said before it is pressed.
pub fn password_said(password: &str, repeat: &str) -> (&'static str, bool) {
    let problem = if password.chars().count() < PASSWORD_LEAST {
        Some(if password.is_empty() { "At least 8 characters" } else { "At least 8 characters: Proton wants no fewer" })
    } else if repeat != password {
        Some(if repeat.is_empty() { "Type it again in Repeat" } else { "The two passwords differ" })
    } else {
        None
    };
    (problem.unwrap_or("Set gives the message this password"), problem.is_none())
}

/// The address a link may take, as typed: `http`, `https` and `mailto` as they are, an address with "@" as `mailto:`,
/// anything else as a web address; the composer's document holds only these.
pub fn link_address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() || typed.contains(char::is_whitespace) {
        return None;
    }
    let lower = typed.to_ascii_lowercase();
    if ["http://", "https://", "mailto:"].iter().any(|scheme| lower.starts_with(scheme)) {
        return (typed.len() > lower.find(':').unwrap_or(0) + 1).then(|| typed.to_owned());
    }
    if lower.contains("://") || lower.starts_with("javascript:") {
        return None;
    }
    if !typed.contains('/') && typed.contains('@') {
        return Some(format!("mailto:{typed}"));
    }
    typed.contains('.').then(|| format!("https://{typed}"))
}

/// One of the composer's menu's offers (GNOME's "…" menu; on the Mac the Format and Message menus and Send's): its
/// words and the act it does by name, with a target where the act takes one (`format`'s `rich` or `plain`, a booking
/// page's ID), or a submenu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub words: String,
    pub act: &'static str,
    pub target: Option<String>,
    pub submenu: Vec<Vec<Offer>>,
}

impl Offer {
    fn act(words: &str, act: &'static str) -> Self {
        Self { words: words.to_owned(), act, target: None, submenu: Vec::new() }
    }

    fn with(words: &str, act: &'static str, target: &str) -> Self {
        Self { words: words.to_owned(), act, target: Some(target.to_owned()), submenu: Vec::new() }
    }
}

/// The composer's menu, in sections: folded in a narrow window, Password… and Expiration first; Rich Text and Plain
/// Text, a radio pair; Attach Public Key and Request Read Receipt (check items, the draft's state) and Insert: Free
/// Times… (`crate::free_times`), and Booking Link where the account has a page (each by its name where there are
/// several, `bookings` the pages' IDs and names) in a section of their own; Discard Draft, away
/// from Send; Keyboard Shortcuts. Expiration's submenu is [`expiration_choices`] with Remove Expiration while one is
/// set (`expires`).
pub fn menu_offers(narrow: bool, expires: bool, bookings: &[(String, String)], expirations: &[Choice]) -> Vec<Vec<Offer>> {
    let mut menu = Vec::new();
    if narrow {
        let mut expiration = vec![expirations.iter().map(|choice| Offer::with(&choice.words, "expire", &choice.key)).collect::<Vec<_>>()];
        if expires {
            expiration.push(vec![Offer::act(REMOVE_EXPIRATION, "remove-expiry")]);
        }
        menu.push(vec![
            Offer::act("Password…", "password"),
            Offer { words: "Expiration".to_owned(), act: "expiration", target: None, submenu: expiration },
        ]);
    }
    menu.push(vec![Offer::with("Rich Text", "format", "rich"), Offer::with("Plain Text", "format", "plain")]);
    let mut message = vec![Offer::act("Attach Public Key", "public-key"), Offer::act("Request Read Receipt", "read-receipt")];
    let mut insert = vec![vec![Offer::act("Free Times…", "free-times")]];
    if !bookings.is_empty() {
        insert.push(
            bookings
                .iter()
                .map(|(id, name)| {
                    let words = if bookings.len() == 1 { "Booking Link".to_owned() } else { format!("Booking Link: {name}") };
                    Offer::with(&words, "booking-link", id)
                })
                .collect(),
        );
    }
    message.push(Offer { words: "Insert".to_owned(), act: "insert", target: None, submenu: insert });
    menu.push(message);
    menu.push(vec![Offer::act("Discard Draft", "delete-draft")]);
    menu.push(vec![Offer::act("Keyboard Shortcuts", "show-shortcuts")]);
    menu
}

/// The composer's window title: "New Message", or the subject, with the account's name where there are two or more
/// ("New Message, Work"), for the overview and the Mac's Window menu.
pub fn title(subject: &str, account: Option<&str>) -> String {
    let subject = subject.trim();
    let head = if subject.is_empty() { "New Message" } else { subject };
    match account {
        Some(account) => format!("{head}, {account}"),
        None => head.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(time: &jiff::Zoned) -> String {
        time.strftime("%H:%M").to_string()
    }

    fn now() -> jiff::Zoned {
        // Sunday 27 December 2026, 14:04 UTC.
        jiff::Timestamp::from_second(1_798_380_240).unwrap().to_zoned(jiff::tz::TimeZone::UTC)
    }

    fn file(id: u64, name: &str, state: FileState, public_key: bool) -> DraftFile {
        DraftFile { id, name: name.to_owned(), size: 10, mime: String::new(), state, inline: false, cid: None, public_key, until_saved: false }
    }

    #[test]
    fn escape_closes_a_window_and_an_empty_reply_and_leaves_a_written_one() {
        assert_eq!(escape(true, true, true), Escape::Close, "a new message with nothing written: closed, and closing throws it away");
        assert_eq!(escape(true, true, false), Escape::Close);
        assert_eq!(escape(true, false, true), Escape::Close, "a draft opened from Drafts closes as the button does");
        assert_eq!(escape(false, true, true), Escape::CloseReply, "a reply with nothing written: closed, no draft left");
        assert_eq!(escape(false, true, false), Escape::Leave, "a reply with something written stays, saved");
        assert_eq!(escape(false, false, true), Escape::Leave, "a draft from Drafts in the pane is never thrown away by a key");
    }

    #[test]
    fn the_senders_key_is_called_your_public_key() {
        let key = file(1, "publickey - jane@example.com - 0x1A2B3C4D.asc", FileState::Uploading, true);
        assert_eq!(file_title(&key, "jane@example.com"), OWN_KEY);
        assert_eq!(file_spoken(&key, "jane@example.com"), "Your public key, uploading");
        assert!(file_tip(&key).starts_with("publickey - jane@example.com - 0x1A2B3C4D.asc, "), "the file's name in its tooltip");
        // A key forwarded with a message is another's file, called by its name.
        assert_eq!(file_title(&key, "bo@example.com"), key.name);
        let report = file(2, "report.pdf", FileState::Uploaded, false);
        assert_eq!(file_title(&report, "jane@example.com"), "report.pdf");
        assert_eq!(file_spoken(&report, "jane@example.com"), "report.pdf, 10 bytes, attached");
    }

    #[test]
    fn a_draft_with_only_what_it_began_with_is_nothing_written() {
        let blank = DraftFields::default();
        assert!(nothing_written(&blank, None, &[], &[], 0));
        let key = file(1, "publickey.asc", FileState::Waiting, true);
        assert!(nothing_written(&blank, None, std::slice::from_ref(&key), &[], 0), "the sender's key is nothing written");
        let forwarded = file(2, "report.pdf", FileState::Uploaded, false);
        assert!(nothing_written(&blank, None, std::slice::from_ref(&forwarded), &[2], 0), "a forward's own file");
        assert!(!nothing_written(&blank, None, std::slice::from_ref(&forwarded), &[], 0), "a file attached here");
        assert!(!nothing_written(&blank, None, &[], &[], 1), "a file being attached");
        let reply = DraftFields { subject: "Re: Lunch".into(), ..DraftFields::default() };
        assert!(nothing_written(&reply, Some(&reply), &[], &[], 0), "a reply as it began");
        let written = DraftFields { subject: "Re: Lunch!".into(), ..DraftFields::default() };
        assert!(!nothing_written(&written, Some(&reply), &[], &[], 0));
    }

    #[test]
    fn the_save_states_say_gnomes_words() {
        assert_eq!(SaveState::Saving.words(), "Saving…");
        assert_eq!(SaveState::Saved.words(), "Saved");
        assert_eq!(SaveState::Offline.words(), "Not saved: offline");
        assert_eq!(SaveState::Failed("no".into()).words(), "Not saved: no");
        assert!(SaveState::Offline.problem() && !SaveState::Saved.problem());
    }

    #[test]
    fn send_says_why_it_waits() {
        let failed = file(3, "report.pdf", FileState::Failed("too big".into()), false);
        let uploading = file(4, "notes.txt", FileState::Uploading, false);
        assert_eq!(files_hold_send(1, &[]).as_deref(), Some("wait for the files to be attached"));
        assert_eq!(files_hold_send(0, &[uploading.clone(), failed]).as_deref(), Some("report.pdf did not upload; retry or remove it"));
        assert_eq!(files_hold_send(0, &[uploading]).as_deref(), Some("wait for notes.txt to upload"));
        let none = send_state(false, false, None);
        assert_eq!(send_tip("Ctrl+Return", &none), "Send (Ctrl+Return): add a recipient mail can go to first");
        assert!(!send_state(true, true, None).allowed, "not while the draft opens");
        let ready = send_state(false, true, None);
        assert!(ready.allowed);
        assert_eq!(send_tip("⌘Return", &ready), "Send (⌘Return)");
    }

    #[test]
    fn a_send_that_misses_someones_expiry_asks_first() {
        assert_eq!(unexpiring_question(Expiry::Never, &["bo@example.com".into()]), None);
        assert_eq!(unexpiring_question(Expiry::OneDay, &[]), None);
        let asked = unexpiring_question(Expiry::OneDay, &["bo@example.com".into()]).unwrap();
        assert!(!asked.destructive, "Send Anyway loses nothing");
        assert_eq!(asked.title, "Send Without Expiration to 1 Recipient?");
        assert_eq!(asked.other, Some(("password".to_owned(), "Set Password…".to_owned())));
        let two = unexpiring_question(Expiry::OneDay, &["a@x.ch".into(), "b@x.ch".into()]).unwrap();
        assert!(two.title.ends_with("Some Recipients?") && two.words.starts_with("a@x.ch and b@x.ch cannot"));
    }

    #[test]
    fn times_are_said_as_gnome_says_them() {
        let now = now();
        let at = 1_798_441_200; // Monday 28 December 2026, 07:00 UTC.
        assert_eq!(date_and_clock(at, &now, &clock), "28 December at 07:00");
        assert_eq!(schedule_words(at, &now, &clock), "Monday 28 December at 07:00");
        assert_eq!(until_words(1_798_380_240 + 3600, &now, &clock), "until 15:04");
        assert_eq!(until_words(1_798_380_240 + 86400, &now, &clock), "until tomorrow at 14:04");
        assert_eq!(until_words(1_798_380_240 + 7 * 86400, &now, &clock), "until Sunday 3 January at 14:04");
        let times = ScheduleTimes { tomorrow: at, monday: None, custom: false };
        assert_eq!(schedule_choices(&times, &now, &clock), vec![Choice { key: "tomorrow".into(), words: "Tomorrow, 28 December at 07:00".into() }]);
        let choices = expiration_choices(&now, &clock);
        assert_eq!(choices.iter().map(|choice| choice.key.as_str()).collect::<Vec<_>>(), ["1h", "1d", "3d", "1w", "custom"]);
        assert_eq!(choices[1].words, "1 Day, until tomorrow at 14:04");
    }

    #[test]
    fn a_year_end_tomorrow_is_tomorrow() {
        // Thursday 31 December 2026, 12:00 UTC: GNOME's day count once gave the whole date for New Year's Day.
        let now = jiff::Timestamp::from_second(1_798_718_400).unwrap().to_zoned(jiff::tz::TimeZone::UTC);
        assert_eq!(until_words(1_798_718_400 + 86400, &now, &clock), "until tomorrow at 12:00");
    }

    #[test]
    fn an_expiry_says_when_and_whom_it_misses() {
        let now = now();
        assert_eq!(expiry_button_words(Expiry::OneDay, 0).as_deref(), Some("in 1 day"));
        assert_eq!(expiry_button_words(Expiry::At(6 * 86400 + 100), 100).as_deref(), Some("in 6 days"));
        assert_eq!(expiry_button_words(Expiry::At(3 * 3600), 0).as_deref(), Some("in 3 hours"));
        assert_eq!(expiry_button_words(Expiry::At(600), 0).as_deref(), Some("in 10 minutes"));
        let all = ExpiryReach::default();
        assert_eq!(expiry_row_words(Expiry::OneDay, &all, &now, &clock), "Expires 1 day after it is sent, for every recipient and in your Sent.");
        let missed = ExpiryReach { unreached: vec!["bo@example.com".into()], unchecked: vec!["cy@example.com".into()] };
        assert_eq!(
            expiry_row_words(Expiry::OneHour, &missed, &now, &clock),
            "Expires 1 hour after it is sent. bo@example.com is outside Proton and cannot receive an expiring message: it stays in their mailbox. Set a password to include them. Not known yet for cy@example.com: still being checked."
        );
        assert_eq!(expiry_of("1w", 100), Some(Expiry::At(100 + 7 * 86400)));
        assert_eq!(expiry_of("custom", 100), None);
        assert_eq!(expiry_choice(Expiry::At(5), Some(5)), Some("1w"));
        assert_eq!(expiry_choice(Expiry::At(5), None), Some("custom"));
    }

    #[test]
    fn the_password_says_what_set_would_do() {
        assert_eq!(password_said("", ""), ("At least 8 characters", false));
        assert_eq!(password_said("short", ""), ("At least 8 characters: Proton wants no fewer", false));
        assert_eq!(password_said("longenough", ""), ("Type it again in Repeat", false));
        assert_eq!(password_said("longenough", "longenougH"), ("The two passwords differ", false));
        assert_eq!(password_said("longenough", "longenough"), ("Set gives the message this password", true));
    }

    #[test]
    fn links_take_only_what_the_document_holds() {
        assert_eq!(link_address("https://proton.me").as_deref(), Some("https://proton.me"));
        assert_eq!(link_address("proton.me/mail").as_deref(), Some("https://proton.me/mail"));
        assert_eq!(link_address("anna@example.com").as_deref(), Some("mailto:anna@example.com"));
        assert_eq!(link_address("MAILTO:anna@example.com").as_deref(), Some("MAILTO:anna@example.com"));
        for refused in ["", "javascript:alert(1)", "ftp://example.com", "two words", "plain", "https:"] {
            assert_eq!(link_address(refused), None, "{refused}");
        }
    }

    #[test]
    fn the_menu_offers_what_applies() {
        let plain = menu_offers(false, false, &[], &[]);
        let acts: Vec<Vec<&str>> = plain.iter().map(|section| section.iter().map(|offer| offer.act).collect()).collect();
        assert_eq!(acts, vec![vec!["format", "format"], vec!["public-key", "read-receipt", "insert"], vec!["delete-draft"], vec!["show-shortcuts"]]);
        assert_eq!(plain[1][2].submenu, vec![vec![Offer::act("Free Times…", "free-times")]], "Free Times… always, no booking page");
        let pages = [("a".to_owned(), "Office hours".to_owned()), ("b".to_owned(), "Calls".to_owned())];
        let narrow = menu_offers(true, true, &pages, &[Choice { key: "1h".into(), words: "1 Hour".into() }]);
        assert_eq!(narrow[0][0].act, "password");
        assert_eq!(narrow[0][1].submenu.len(), 2, "the choices, then Remove Expiration");
        assert_eq!(narrow[2][2].submenu[1][1].words, "Booking Link: Calls");
        let one = menu_offers(false, false, &pages[..1], &[]);
        assert_eq!(one[1][2].submenu[1][0].words, "Booking Link");
    }

    #[test]
    fn the_title_names_the_account_with_two() {
        assert_eq!(title("  ", None), "New Message");
        assert_eq!(title("Lunch", Some("Work")), "Lunch, Work");
    }

    #[test]
    fn discard_offers_undo_only_for_a_draft_proton_has() {
        assert!(discard_shows_undo(true, false, true), "a draft opened from Drafts");
        assert!(discard_shows_undo(true, true, false), "begun here and saved");
        assert!(!discard_shows_undo(true, true, true), "nothing written");
        assert!(!discard_shows_undo(false, true, false), "never saved");
    }
}

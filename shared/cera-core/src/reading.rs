//! What reading a message decides, the same for GNOME's conversation pane and the Mac's (DESIGN.md, "The
//! conversation"; docs/design/mac.md, 3.1): how many bodies are fetched at once, how long the messages that came due
//! to be read wait for each other, every word a conversation says (a message's head, its notices and their buttons, the
//! folded unread ones, a body that failed or crashed, a conversation deleted, the messages left out in Trash, a
//! scheduled message's Edit…), the words of its files and links, and the limits of what a dialog or a preview shows.
//! Each window draws them; neither decides them (ROADMAP.md, M3, "Nothing in Swift decides").
//!
//! Times come in already worded (`at`), since each platform writes a time of day its own way: GNOME's in glib's
//! formats, the Mac's through [`head_time`] and [`long_time`] with the person's clock.

use std::time::Duration;

use crate::bodies::{Notice, NoticeLine};
use crate::mail::MailError;
use crate::one_list::BodyAct;
use crate::problem::Problem;

/// How many bodies of one conversation are fetched and opened at once; the rest wait their turn. A thread unfolded all
/// at once asks Proton for a few bodies at a time, never for all of them together (ARCHITECTURE.md, "Mail").
pub const BODIES_AT_ONCE: usize = 4;

/// How long the messages that came due to be read together wait for each other, to go in one request.
pub const READS_TOGETHER: Duration = Duration::from_millis(100);

/// How many recipients a head names before "and N more".
pub const RECIPIENTS_SHOWN: usize = 3;

/// The most of a message's own text (Show Headers, Show Original) a window shows.
pub const MOST_SHOWN: usize = 1024 * 1024;

/// What follows the text where it was cut at [`MOST_SHOWN`].
pub const CUT_NOTE: &str = "\n\n[Only the start is shown; Save as File… gives all of it.]";

/// How much of a text file a file's preview shows.
pub const PREVIEW_TEXT: usize = 200 * 1024;

/// `text` cut at `most` bytes on a character's boundary, and whether it was cut.
pub fn cut(text: &str, most: usize) -> (&str, bool) {
    if text.len() <= most {
        return (text, false);
    }
    let end = (0..=most).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0);
    (&text[..end], true)
}

/// The head a printed message begins with (Print…, DESIGN.md, "The conversation"): its subject, who it is from and to, and
/// when, `when` worded by the window with the person's clock. Plain black on white, whatever the window's colours: paper.
pub fn print_head(subject: &str, from_name: &str, from: &str, to: &str, when: &str) -> String {
    let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let from = if from_name.is_empty() { escape(from) } else { format!("{} &lt;{}&gt;", escape(from_name), escape(from)) };
    let to = if to.is_empty() { String::new() } else { format!("<div>To: {}</div>", escape(to)) };
    format!(
        "<div style=\"font-family:sans-serif;font-size:11pt;color:#000;border-bottom:1px solid #888;margin:0 0 16px;padding:0 0 10px\">\
         <div style=\"font-size:14pt;font-weight:bold\">{}</div><div>From: {from}</div>{to}<div>{}</div></div>",
        escape(subject),
        escape(when)
    )
}

/// A printed message's page: `head` ([`print_head`]) above `body` opened light, in black on white (`color-scheme: light`,
/// text `#000`, page `#fff`), whatever the window's style is: a body with no colour of its own (no background, and text
/// the transformer set none for) comes on paper as black text and never as the dark style's light text (Package V, 15).
/// One page for both platforms' Print.
pub fn print_page(head: &str, body: &str) -> String {
    format!("<div style=\"color-scheme:light;color:#000;background:#fff\">{head}{body}</div>")
}

/// What a screen reader hears on a message's head: who it is from, its subject where it has one, and when.
pub fn head_words(name: &str, subject: &str, when: &str) -> String {
    if subject.trim().is_empty() { format!("From {name}, {when}") } else { format!("From {name}, {subject}, {when}") }
}

/// The recipients' line of a head, as words alone (the Mac's, where each name is not a button of its own): "to Anna
/// Berg, Bob and 4 more", the first [`RECIPIENTS_SHOWN`] by name; empty for none.
pub fn recipients_line(names: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        n if n <= RECIPIENTS_SHOWN => format!("to {}", names.join(", ")),
        n => format!("to {} and {} more", names[..RECIPIENTS_SHOWN].join(", "), n - RECIPIENTS_SHOWN),
    }
}

/// The words of the "and N more" that shows the rest of the recipients.
pub fn more_recipients(rest: usize) -> String {
    format!("and {rest} more")
}

/// The row that opens the folded unread messages, all at once.
pub fn more_unread(count: usize) -> String {
    if count == 1 { "1 more unread message".to_owned() } else { format!("{count} more unread messages") }
}

/// What the row of [`more_unread`] says to a screen reader beside its words.
pub const MORE_UNREAD_SPOKEN: &str = "Opens the unread messages that are folded";

/// What a notice's button does: the body shown again another way, or one of the core's commands on the message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeAct {
    /// The body again with its remote content (Load).
    LoadRemote,
    /// The body again with the pictures sent inside it (Show).
    ShowPictures,
    /// A scheduled message of one's own taken out of Scheduled into the composer (Edit…), asking first
    /// ([`EDIT_SCHEDULED`]).
    EditScheduled,
    /// Not Spam: back to the Inbox, at Proton.
    NotSpam,
    /// Unsubscribe from the mailing list, at Proton.
    Unsubscribe,
    /// Send Read Receipt, at Proton (`read_receipt`).
    SendReadReceipt,
}

impl NoticeAct {
    pub fn title(self) -> &'static str {
        match self {
            Self::LoadRemote => "Load",
            Self::ShowPictures => "Show",
            Self::EditScheduled => "Edit…",
            Self::NotSpam => "Not Spam",
            Self::Unsubscribe => "Unsubscribe",
            Self::SendReadReceipt => crate::read_receipt::SEND,
        }
    }

    /// Its name on the wire: the body's act (`one_list::BodyAct`) or the core's command it is.
    pub fn key(self) -> &'static str {
        match self {
            Self::LoadRemote => BodyAct::LoadRemote.key(),
            Self::ShowPictures => BodyAct::ShowPictures.key(),
            Self::EditScheduled => "edit-scheduled",
            Self::NotSpam => "not-spam",
            Self::Unsubscribe => "unsubscribe",
            Self::SendReadReceipt => "send-read-receipt",
        }
    }
}

/// A notice's words, as a line above the body says them; `at` words its time ("2 January at 14:00").
pub fn notice_words(notice: &Notice, at: &dyn Fn(u64) -> String) -> String {
    match notice {
        Notice::BlockedSender => "You blocked this sender".into(),
        Notice::Phishing { auto: true } => "Proton marked this message as phishing".into(),
        Notice::Phishing { auto: false } => "You marked this message as phishing".into(),
        Notice::Spam { auto: true } => "Proton marked this message as spam".into(),
        Notice::Spam { auto: false } => "You marked this message as spam".into(),
        Notice::Expires(seconds) => format!("Expires on {}", at(*seconds)),
        Notice::AutoDeleted(seconds) => format!("Deleted for good on {}", at(*seconds)),
        Notice::Unsubscribe { already: true } => "Unsubscribed from this mailing list".into(),
        Notice::Unsubscribe { already: false } => "This message is from a mailing list".into(),
        Notice::ScheduledSend(seconds) => format!("Scheduled to send on {}", at(*seconds)),
        Notice::Snoozed(seconds) => format!("Snoozed until {}", at(*seconds)),
        Notice::EmbeddedImagesHidden => "Pictures in this message are hidden".into(),
        Notice::RemoteContentHidden => "Remote content is blocked".into(),
        Notice::UnableToDecrypt => {
            "This message could not be decrypted: Cera does not have the key it was sealed with. What shows is the text as Proton has it."
                .into()
        }
        Notice::SenderNotAuthenticated => "The sender's address could not be verified".into(),
        Notice::ReadReceipt { sent: false } => "The sender has asked for a read receipt".into(),
        Notice::ReadReceipt { sent: true } => crate::read_receipt::SENT.into(),
    }
}

/// A notice's buttons, in the order the line shows them: a scheduled message's Edit…, then what it does at Proton
/// (Not Spam, Unsubscribe), then what shows the body another way (Load, Show).
pub fn notice_acts(notice: &Notice) -> Vec<NoticeAct> {
    match notice {
        Notice::ScheduledSend(_) => vec![NoticeAct::EditScheduled],
        Notice::Phishing { .. } | Notice::Spam { .. } => vec![NoticeAct::NotSpam],
        Notice::Unsubscribe { already: false } => vec![NoticeAct::Unsubscribe],
        Notice::ReadReceipt { sent: false } => vec![NoticeAct::SendReadReceipt],
        Notice::EmbeddedImagesHidden => vec![NoticeAct::ShowPictures],
        Notice::RemoteContentHidden => vec![NoticeAct::LoadRemote],
        _ => Vec::new(),
    }
}

/// A line of notices' words and its buttons: remote content and pictures hidden together are one line with Load and
/// Show (`bodies::notice_lines`).
pub fn line_words(line: &NoticeLine, at: &dyn Fn(u64) -> String) -> (String, Vec<NoticeAct>) {
    match line {
        NoticeLine::One(notice) => (notice_words(notice, at), notice_acts(notice)),
        NoticeLine::Hidden => {
            ("Remote content and pictures in this message are hidden".into(), vec![NoticeAct::LoadRemote, NoticeAct::ShowPictures])
        }
    }
}

/// Show Quoted Text or Hide Quoted Text, as the body's quote is shown now.
pub fn quote_words(shown: bool) -> &'static str {
    if shown { BodyAct::HideQuote.title() } else { BodyAct::ShowQuote.title() }
}

/// What Edit… on a scheduled message asks first: it leaves Scheduled for Drafts and is not sent until it is sent or
/// scheduled again. Its heading, its words, and its buttons (the second, Edit, the default).
pub const EDIT_SCHEDULED: (&str, &str, &str, &str) = (
    "Edit Scheduled Message?",
    "It moves to Drafts so it can be changed, and is not sent until it is sent or scheduled again.",
    "Cancel",
    "Edit",
);

/// What Edit… says where the scheduled send could not be cancelled.
pub fn edit_scheduled_refused(error: &MailError) -> String {
    match error {
        MailError::TooLateToUndo => "Too late to edit: the message was sent".to_owned(),
        MailError::Proton(Problem::Offline) => "Offline: a scheduled message can be changed only online".to_owned(),
        other => format!("Could not edit: {}", crate::sending::flights::words(other)),
    }
}

/// Whether trying again as it is may help a conversation or body that did not open: Proton out of reach, busy or
/// slowing Cera down, or Cera's request guard having stopped the kind for a while.
pub fn retry_helps(error: &MailError) -> bool {
    crate::calendar::out_of_reach(error)
}

/// Why a conversation or a body did not open, in words (never the SDK's own "No connection" or an ID).
pub fn open_words(error: &MailError) -> String {
    match error {
        MailError::Proton(Problem::Offline) => "Cera is offline, and this is not on this computer yet.".to_owned(),
        MailError::Proton(Problem::Stopped(_)) => "Cera stopped asking Proton for a while, so this cannot be fetched now.".to_owned(),
        other => crate::sending::flights::words(other),
    }
}

/// The page of a conversation that did not open: its title, by whether it is offline.
pub fn failed_title(error: &MailError) -> &'static str {
    if matches!(error, MailError::Proton(Problem::Offline)) { "Offline" } else { "The Message Could Not Open" }
}

/// The line in a card whose body did not open.
pub fn body_failed(error: &MailError) -> String {
    format!("The message could not open: {}", open_words(error))
}

/// How a card says its body crashed the web view's process: the first time, it offers Try Again; the second it does
/// not (`again`).
pub fn crash_words(again: bool) -> (&'static str, bool) {
    if again {
        ("This message could not be shown, and trying again did not help.", false)
    } else {
        ("This message could not be shown.", true)
    }
}

/// What a body the web view cannot be trusted to show says.
pub fn unsafe_body(why: &str) -> String {
    format!("The message cannot be shown safely: {why}")
}

/// What a conversation (or one message, `conversation` false) deleted elsewhere says: the page's title and words when
/// nothing of it was read, the banner over what was read, and the way out (a viewer's is Close).
pub struct Gone {
    pub title: &'static str,
    pub words: &'static str,
    pub banner: &'static str,
    pub way_out: &'static str,
}

pub fn gone(conversation: bool, viewer: bool) -> Gone {
    let way_out = if viewer { "Close" } else { "Back to the List" };
    if conversation {
        Gone {
            title: "This Conversation Was Deleted",
            words: "It was deleted at Proton, or from another device.",
            banner: "This conversation was deleted at Proton, or from another device. What shows is what was here.",
            way_out,
        }
    } else {
        Gone {
            title: "This Message Was Deleted",
            words: "It was deleted at Proton, or from another device.",
            banner: "This message was deleted at Proton, or from another device. What shows is what was here.",
            way_out,
        }
    }
}

/// The line over a conversation that leaves some of its messages out where it is read (`threads::in_place`): its words,
/// and its button, Show Messages or, once they show, Hide Messages.
pub fn left_out_line(seen: crate::threads::Seen, all: bool) -> (&'static str, &'static str) {
    let title = match seen {
        crate::threads::Seen::InTrash => "This conversation has messages outside Trash",
        _ => "This conversation has messages in Trash",
    };
    (title, if all { "Hide Messages" } else { "Show Messages" })
}

/// What a message that expires says when it is dragged out: a copy would outlive it (`docs/design/drag-and-drop.md`,
/// section 8). `files` for its files' cards, else the message itself; `until` worded.
pub fn expiring_drag(until: &str, files: bool) -> String {
    if files {
        format!("This message expires on {until}: use Save… to keep its files")
    } else {
        format!("This message expires on {until}: use Save as File… to keep a copy")
    }
}

/// What Save as File asks first of a message that expires: its heading, its words, and its buttons (Cancel the
/// default).
pub const SAVE_A_COPY: (&str, &str, &str, &str) = ("Save a Copy?", "A saved copy will not expire.", "Cancel", "Save…");

/// The heading over a message's files.
pub fn files_title(count: usize) -> String {
    if count == 1 { "1 Attachment".to_owned() } else { format!("{count} Attachments") }
}

/// Save All…, offered over two files or more, and its tooltip.
/// The conversation's pane with no message selected.
pub const NONE_SELECTED: &str = "No Message Selected";

/// What the pane says of a draft selected in Drafts that another composer is writing: in a window of its own (with
/// the button to it), or as a reply in its conversation.
pub const DRAFT_IN_WINDOW: &str = "Being written in a window of its own";
pub const DRAFT_IN_REPLY: &str = "Being written as a reply in its conversation";
pub const SHOW_WINDOW: &str = "Show Window";

/// How a file's card is previewed on the Mac, for its tooltip.
pub const QUICK_LOOK: &str = "Click to preview with Quick Look";

pub const SAVE_ALL: (&str, &str) = ("Save All…", "Save every attachment into a folder");

/// A file's card: what a screen reader says for it, and its tooltip.
pub fn file_spoken(name: &str, size: &str) -> String {
    format!("{name}, {size}")
}

pub fn file_tooltip(name: &str, size: &str, preview: &str) -> String {
    format!("{name}\n{size}\n{preview}")
}

/// What Open is called for a file named `name`: "Open…" where it will ask first (the name says the file runs when
/// opened), as Go To's row says it.
pub fn open_file_words(name: &str) -> &'static str {
    if crate::files::named_risk(name).is_some() { "Open…" } else { "Open" }
}

/// The question before a file that runs when opened: its heading and buttons (Save… the default, Open Anyway the
/// destructive one); its words are the risk's own (`files::Risk::words`).
pub const OPEN_RISKY: (&str, &str, &str, &str) = ("Open This File?", "Cancel", "Open Anyway", "Save…");

/// What Save All says: how many went to the folder `place`, and the first that did not and why.
pub fn saved_words(place: &str, saved: usize, failed: Option<(&str, &str)>) -> String {
    let done = if saved == 1 { format!("Saved 1 attachment to {place}") } else { format!("Saved {saved} attachments to {place}") };
    match failed {
        None => done,
        Some((name, why)) => format!("{done}; {name} was not saved: {why}"),
    }
}

/// The question for a link with a reason not to trust it: its heading and its buttons (Cancel the default, Open
/// Anyway the destructive one). The words are the reason (`links::Warning::words`) and the address with its site in
/// bold (`links::address_parts`).
pub const LINK_QUESTION: (&str, &str, &str, &str) = ("Open This Link?", "Cancel", "Copy Link", "Open Anyway");

/// What a link whose address Cera cannot read says: it is not opened, as where it goes cannot be said or checked.
pub const LINK_REFUSED: &str = "This link was not opened: its address cannot be read";

/// What Unsubscribe says while it is on its way, once done, and where it failed.
pub const UNSUBSCRIBING: &str = "Unsubscribing…";
pub const UNSUBSCRIBED: &str = "Unsubscribed from the mailing list";

pub fn unsubscribe_failed(error: &MailError) -> String {
    format!("Could not unsubscribe: {error}")
}

/// Reply All's tooltip, dimmed, where the message has no one to reply to but the sender.
pub const NO_ONE_ELSE: &str = "No one else to reply to";

/// What a scheduled message says once its sending is cancelled for editing, on a platform whose composer is still to
/// come: it is a draft again.
pub const EDITED_SCHEDULED: &str = "The message is a draft again, in Drafts";

/// What a `mailto:` link says on a platform whose composer is still to come.
pub const MAILTO_LATER: &str = "Cera's own message window writes to this address; it is not here yet";

/// What a link the platform could not open says, with `why` as the platform gave it.
pub fn link_not_opened(why: &str) -> String {
    let why = why.trim().trim_end_matches('.');
    if why.is_empty() { "The link could not be opened".to_owned() } else { format!("The link could not be opened: {why}") }
}

/// A message's time in its head, seen from `now`, in `now`'s zone: the time of day today, "3 Dec, 14:05" this year,
/// "3 Dec 2025, 14:05" before, the time of day in the person's clock (`clock`). The Mac's; GNOME's pane words the
/// same days in glib's formats.
pub fn head_time(seconds: u64, now: &jiff::Zoned, clock: &dyn Fn(&jiff::Zoned) -> String) -> String {
    let Some(at) = zoned(seconds, now) else { return String::new() };
    let time = clock(&at);
    if at.date() == now.date() {
        time
    } else if at.year() == now.year() {
        format!("{}, {time}", at.strftime("%-d %b"))
    } else {
        format!("{}, {time}", at.strftime("%-d %b %Y"))
    }
}

/// A time in a notice's words, in `now`'s zone: "2 January at 14:00", the time of day in the person's clock.
pub fn long_time(seconds: u64, now: &jiff::Zoned, clock: &dyn Fn(&jiff::Zoned) -> String) -> String {
    let Some(at) = zoned(seconds, now) else { return String::new() };
    format!("{} at {}", at.strftime("%-d %B"), clock(&at))
}

/// A printed message's date, as paper says it: "Friday 1 January 2027, 14:05", the time of day in the person's clock.
pub fn print_when(seconds: u64, now: &jiff::Zoned, clock: &dyn Fn(&jiff::Zoned) -> String) -> String {
    let Some(at) = zoned(seconds, now) else { return String::new() };
    format!("{}, {}", at.strftime("%A %-d %B %Y"), clock(&at))
}

fn zoned(seconds: u64, now: &jiff::Zoned) -> Option<jiff::Zoned> {
    let at = jiff::Timestamp::from_second(i64::try_from(seconds).ok()?).ok()?;
    Some(at.to_zoned(now.time_zone().clone()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_printed_head_names_the_message_and_escapes_what_it_is_given() {
        let head = super::print_head("Lunch <now>", "Ana & Co", "ana@example.com", "bob@example.com", "Friday 1 January 2027, 14:05");
        assert!(head.contains("Lunch &lt;now&gt;") && head.contains("Ana &amp; Co &lt;ana@example.com&gt;"), "{head}");
        assert!(head.contains("<div>To: bob@example.com</div>") && head.contains("Friday 1 January 2027, 14:05"));
        assert!(!super::print_head("s", "", "a@b.c", "", "w").contains("To:"), "no recipients, no line");
        assert!(super::print_head("s", "", "a@b.c", "", "w").contains("From: a@b.c"));
    }

    use super::*;

    /// A printed page is black on white whatever the window's style, with the head above the body.
    #[test]
    fn a_printed_page_is_black_on_white_in_the_light_scheme() {
        let page = print_page("<div>head</div>", "<p>body</p>");
        assert_eq!(page, "<div style=\"color-scheme:light;color:#000;background:#fff\"><div>head</div><p>body</p></div>");
    }

    #[test]
    fn a_printed_date_names_the_weekday_and_the_year() {
        let now: jiff::Zoned = "2027-01-01T12:00:00+00:00[UTC]".parse().expect("a time");
        let clock = |at: &jiff::Zoned| at.strftime("%H:%M").to_string();
        assert_eq!(print_when(1_798_812_300, &now, &clock), "Friday 1 January 2027, 14:05");
    }

    #[test]
    fn a_head_is_heard_by_sender_subject_and_time() {
        assert_eq!(head_words("Anna", "Lunch", "12:00"), "From Anna, Lunch, 12:00");
        assert_eq!(head_words("Anna", "  ", "12:00"), "From Anna, 12:00");
    }

    #[test]
    fn the_recipients_are_named_to_three_then_how_many_more() {
        let names: Vec<String> = ["Anna", "Bob", "Cleo", "Dan", "Eve"].iter().map(|name| (*name).to_owned()).collect();
        assert_eq!(recipients_line(&names[..1]), "to Anna");
        assert_eq!(recipients_line(&names[..3]), "to Anna, Bob, Cleo");
        assert_eq!(recipients_line(&names), "to Anna, Bob, Cleo and 2 more");
        assert_eq!(recipients_line(&[]), "");
        assert_eq!(more_unread(1), "1 more unread message");
        assert_eq!(more_unread(4), "4 more unread messages");
    }

    #[test]
    fn a_notices_line_has_its_words_and_its_buttons() {
        let at = |seconds: u64| format!("t{seconds}");
        assert_eq!(line_words(&NoticeLine::Hidden, &at).1, vec![NoticeAct::LoadRemote, NoticeAct::ShowPictures]);
        assert_eq!(line_words(&NoticeLine::One(Notice::Expires(5)), &at), ("Expires on t5".to_owned(), Vec::new()));
        assert_eq!(line_words(&NoticeLine::One(Notice::ScheduledSend(9)), &at).1, vec![NoticeAct::EditScheduled]);
        assert_eq!(line_words(&NoticeLine::One(Notice::Spam { auto: true }), &at).1, vec![NoticeAct::NotSpam]);
        assert!(line_words(&NoticeLine::One(Notice::Unsubscribe { already: true }), &at).1.is_empty());
        assert!(notice_words(&Notice::UnableToDecrypt, &at).starts_with("This message could not be decrypted"));
        assert_eq!(NoticeAct::LoadRemote.key(), "load-remote");
    }

    #[test]
    fn text_is_cut_on_a_characters_boundary() {
        assert_eq!(cut("abc", 5), ("abc", false));
        assert_eq!(cut("æøå", 3), ("æ", true));
    }

    #[test]
    fn a_heads_time_is_the_clock_today_and_the_day_before() {
        let now: jiff::Zoned = "2026-12-30T15:00:00+01:00[Europe/Copenhagen]".parse().expect("time");
        let at = |text: &str| text.parse::<jiff::Zoned>().expect("time").timestamp().as_second() as u64;
        let clock = |at: &jiff::Zoned| at.strftime("%H:%M").to_string();
        assert_eq!(head_time(at("2026-12-30T09:05:00+01:00[Europe/Copenhagen]"), &now, &clock), "09:05");
        assert_eq!(head_time(at("2026-03-03T09:05:00+01:00[Europe/Copenhagen]"), &now, &clock), "3 Mar, 09:05");
        assert_eq!(head_time(at("2025-03-03T09:05:00+01:00[Europe/Copenhagen]"), &now, &clock), "3 Mar 2025, 09:05");
        assert_eq!(long_time(at("2027-01-02T14:00:00+01:00[Europe/Copenhagen]"), &now, &clock), "2 January at 14:00");
    }

    #[test]
    fn a_link_and_a_file_say_what_they_do() {
        assert_eq!(link_not_opened(" No handler. "), "The link could not be opened: No handler");
        assert_eq!(link_not_opened(""), "The link could not be opened");
        assert_eq!(files_title(1), "1 Attachment");
        assert_eq!(saved_words("Downloads", 2, Some(("a.pdf", "full"))), "Saved 2 attachments to Downloads; a.pdf was not saved: full");
        assert_eq!(expiring_drag("2 January at 14:00", true), "This message expires on 2 January at 14:00: use Save… to keep its files");
        assert_eq!(gone(false, true).way_out, "Close");
    }
}

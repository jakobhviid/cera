//! What the Mail window decides, the same for GNOME's window and the Mac's (DESIGN.md, "The Mail window", "The list",
//! "A row"; docs/design/mac.md, 3.1): which commands are on for the rows selected and the triage menu in its order, a
//! row's words and its date, the list's page and its notes, and the words said of an account Proton signed out. Each
//! window draws them; neither decides them (ROADMAP.md, M3, "Nothing in Swift decides").

use std::time::Duration;

use crate::card_names::CardNames;
use crate::commands::{self, Context};
use crate::places::Kind;
use crate::triage;
use crate::views::feed::FeedRow;

/// Rows asked for at a time: about two screens of a tall window. A list shorter than this asks for more until its
/// place has no more to give.
pub const PAGE: usize = 50;

/// Whether a list asks for its next page now, with nobody scrolling: it has fewer rows than a page, its place has more,
/// and the page it asked is not still on its way. A list asked for more while its first page was coming (no rows yet)
/// asked a second page before the first had answered, a request more than the list's own, and only when the first page
/// was slow to come; the end of that ask wakes the list, which looks again. The same for GNOME's list and the Mac's.
pub fn fills_its_page(rows: usize, complete: bool, asking: bool) -> bool {
    !complete && !asking && rows < PAGE
}

/// How long a list or a conversation takes before it shows its spinner: an answer from the store comes sooner, and a
/// spinner for a frame is a flash.
pub const SPINNER_AFTER: Duration = Duration::from_millis(300);

/// The window's commands that mean nothing without an open account: off while none is (the sign-in page shows).
pub const NEEDS_ACCOUNT: [&str; 6] = ["new-message", "undo", "go-to", "search", "filter", "clear-filter"];

/// The commands whose keys a text field needs (Delete and BackSpace, Ctrl+B, Ctrl+U, Ctrl+D, Ctrl+L, Ctrl+Z and the
/// rest), off while an inline reply has the focus (`docs/shortcuts.md`, "Against text editing"). GNOME's names. Go To is
/// not among them: Ctrl+K is Go To in every window, a text's too (maintainer, 2026-12-30).
pub const TEXT_KEYS: [&str; 15] = [
    "archive", "trash", "spam", "read", "star", "delete-forever", "move-to", "label-as", "undo", "filter", "reply",
    "reply-all", "forward", "open-draft", "snooze",
];

/// What a viewer (one message in a window of its own, with no list or places) has no use for: the steps between
/// messages, the filter and the order, another window of Mail. GNOME's names.
pub const NEEDS_LIST: [&str; 17] = [
    "filter",
    "clear-filter",
    "next-message",
    "previous-message",
    "next-unread",
    "previous-unread",
    "show-unread",
    "show-starred",
    "show-attachments",
    "show-to-me",
    "sort-date",
    "sort-sender",
    "sort-subject",
    "sort-size",
    "sort-unread",
    "open-in-window",
    "new-viewer-window",
];

/// What reads the one message shown: its tools, in the conversation's menu alone.
pub const MESSAGE_TOOLS: [&str; 5] = ["show-headers", "show-original", "save-as-file", "print", "light-or-dark"];

/// What is done about a sender and the clock: on where the core's table says each applies.
const BY_THE_TABLE: [&str; 6] = ["snooze", "unsnooze", "report-phishing", "block-sender", "unsubscribe", "new-event-from-message"];

/// The window a command is asked in, beside the rows selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Window {
    /// A viewer: one message in a window of its own, with no list.
    pub viewer: bool,
    /// A text field of the window (an inline reply) has the keyboard.
    pub typing: bool,
    /// At least one account is open.
    pub accounts_open: bool,
}

/// Whether the window lets `name` (GNOME's action name) be on at all, whatever is selected.
pub fn allowed(name: &str, window: Window) -> bool {
    // A viewer has no sidebar, so no Favorites to go to or move to.
    let favorite = crate::favorites::number_of(name).is_some() || crate::favorites::move_number_of(name).is_some();
    !(window.viewer && (NEEDS_LIST.contains(&name) || favorite))
        && !(window.typing && TEXT_KEYS.contains(&name))
        && !(NEEDS_ACCOUNT.contains(&name) && !window.accounts_open)
}

fn applies(name: &str, context: &Context) -> bool {
    commands::definition(name).is_some_and(|definition| (definition.applies)(context))
}

/// Which of the selection's commands are on for `rows` selected in `here`, by GNOME's action names (a verb with an
/// opposite is one action that turns: `read`, `star`, `spam`): what GNOME's window sets as the selection changes.
/// `open-draft` is only ever turned off here; a draft's row turns it on.
pub fn commands_on(rows: &[FeedRow], here: Option<Kind>, context: &Context) -> Vec<(&'static str, bool)> {
    let some = !rows.is_empty();
    let mut on: Vec<(&'static str, bool)> = Vec::new();
    for name in ["archive", "trash", "spam", "read", "star", "move-to", "label-as"] {
        // Archive in Archive and Move to Trash in Trash move nothing: they are off there, as `triage::meaning` says.
        let moves = match name {
            "archive" => here != Some(Kind::Archive),
            "trash" => here != Some(Kind::Trash),
            _ => true,
        };
        on.push((name, some && moves));
    }
    on.push(("delete-forever", some && triage::deletes_forever(here)));
    let answerable = rows.len() == 1 && !matches!(here, Some(Kind::Drafts | Kind::Scheduled));
    for name in ["reply", "reply-all", "forward", "forward-as-attachment", "open-in-window"] {
        on.push((name, answerable));
    }
    for name in MESSAGE_TOOLS {
        on.push((name, rows.len() == 1));
    }
    for name in BY_THE_TABLE {
        on.push((name, applies(name, context)));
    }
    on
}

/// Whether `open-draft` stays on: one row selected in Drafts.
pub fn opens_draft(rows: &[FeedRow], here: Option<Kind>) -> bool {
    rows.len() == 1 && here == Some(Kind::Drafts)
}

/// One entry of the triage menu: its title as the rows stand, the core's command it does (the way that applies, for a
/// verb with an opposite: `mark-unread` where every row is read), and GNOME's action for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub title: &'static str,
    pub command: &'static str,
    pub action: &'static str,
}

/// A part of the triage menu, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Section(Vec<Entry>),
    /// The steps through the list (Next and Previous Unread Message), after the message's tools; a list's alone.
    Steps(Vec<Entry>),
    /// The message's zoom, after the steps; the conversation's menu's alone.
    Zoom,
}

/// The way of a verb with an opposite that the menu offers for `rows` in `here` (`mark-read`, `star`, `spam`), by the
/// core's command name: `mark-unread` where every row is read, `unstar` where every row is starred, `not-spam` in
/// Spam; empty for another command.
pub fn way_of(name: &str, rows: &[FeedRow], here: Option<Kind>) -> &'static str {
    use crate::actions::Act;
    use triage::{Meaning, Verb, meaning};
    match name {
        "mark-read" => {
            if meaning(Verb::Read, rows, here) == Some(Meaning::Mark(Act::Unread)) { "mark-unread" } else { "mark-read" }
        }
        "star" => {
            if meaning(Verb::Star, rows, here) == Some(Meaning::Mark(Act::Unstar)) { "unstar" } else { "star" }
        }
        "spam" => {
            if here == Some(Kind::Spam) { "not-spam" } else { "spam" }
        }
        _ => "",
    }
}

/// GNOME's action for a command of the core's table (`mark-read` and `mark-unread` are `read`, and so on).
pub fn action_of(name: &str) -> &str {
    match name {
        "calendar-window" => "app.calendar",
        "contacts-window" => "app.contacts",
        "preferences" => "app.preferences",
        "refresh" => "app.refresh",
        "not-spam" => "spam",
        "mark-read" | "mark-unread" => "read",
        "unstar" => "star",
        "search-messages" | "search-field" => "search",
        "hide-sidebar" | "show-sidebar" => "sidebar",
        "hide-person-pane" | "show-person-pane" => "person-pane",
        other => other,
    }
}

/// The conversation's menu or a row's context menu (`row_context`), from the message's one list
/// (`one_list::MESSAGE_ACTIONS`): its groups as sections, in its order (the frequent first, the destructive last), with
/// Go To's titles; a verb with an opposite as one entry saying the way it goes. What reads the message shown (its
/// tools), the steps through the list and the zoom are the conversation's menu's alone, after the tools; a viewer has
/// no Open in New Window and no steps.
pub fn triage_menu(rows: &[FeedRow], here: Option<Kind>, context: &Context, viewer: bool, row_context: bool) -> Vec<Part> {
    let [read, star, spam] = triage::menu_words(rows, here);
    let mut parts = Vec::new();
    for group in crate::one_list::MESSAGE_ACTIONS {
        let mut section = Vec::new();
        for name in *group {
            let (title, command): (&'static str, &'static str) = match *name {
                "open-in-window" if viewer => continue,
                "mark-read" => (read, way_of("mark-read", rows, here)),
                "star" => (star, way_of("star", rows, here)),
                "spam" => (spam, way_of("spam", rows, here)),
                "mark-unread" | "unstar" | "not-spam" => continue,
                name if BY_THE_TABLE.contains(&name) && !applies(name, context) => continue,
                "delete-forever" if !triage::deletes_forever(here) => continue,
                // What moves nothing here is not offered: a message already in Trash (a draft too) is deleted
                // forever, not moved to Trash.
                "trash" if here == Some(Kind::Trash) => continue,
                "archive" if here == Some(Kind::Archive) => continue,
                name if row_context && MESSAGE_TOOLS.contains(&name) => continue,
                other => (commands::definition(other).map_or(other, |definition| definition.title), other),
            };
            section.push(Entry { title, command, action: action_of(command) });
        }
        if !section.is_empty() {
            parts.push(Part::Section(section));
        }
        if group.contains(&"show-headers") && !row_context {
            if !viewer {
                // The reading bar's arrows too, which leave it in a narrow pane (GNOME's `header_fit`).
                parts.push(Part::Steps(vec![
                    Entry { title: "Next Message", command: "next-message", action: "next-message" },
                    Entry { title: "Previous Message", command: "previous-message", action: "previous-message" },
                    Entry { title: "Next Unread Message", command: "next-unread", action: "next-unread" },
                    Entry { title: "Previous Unread Message", command: "previous-unread", action: "previous-unread" },
                ]));
            }
            parts.push(Part::Zoom);
        }
    }
    parts
}

/// The Mac's row context menu in the frequent-first order (D-0067, 2027-01-01; docs/design/mac-revamp.md, "Cera Mail"):
/// the answers, then "done with this" and Snooze, the marks, where it goes, the sender and the spam, the event, and
/// Delete Forever… last. Apple's Context menus page asks for the frequent first; GNOME's menu keeps the message's one
/// order ([`crate::one_list::MESSAGE_ACTIONS`]), so this is the Mac's alone. Open in New Window, which the person
/// mostly does by double click, comes first, as it does in the one order.
pub const MAC_ROW_MENU: &[&[&str]] = &[
    &["open-in-window"],
    &["reply", "reply-all", "forward", "forward-as-attachment"],
    &["archive", "trash", "snooze", "unsnooze"],
    &["mark-read", "mark-unread", "star", "unstar"],
    &["move-to", "label-as"],
    &["spam", "not-spam", "block-sender", "report-phishing", "unsubscribe"],
    &["new-event-from-message"],
    &["delete-forever"],
];

/// `parts` (the triage menu of a row's context, [`triage_menu`]) regrouped in [`MAC_ROW_MENU`]'s order: the entries that
/// apply, in its sections; one the order does not name goes in a section of its own at the end.
pub fn mac_row_menu(parts: Vec<Part>) -> Vec<Part> {
    let entries: Vec<Entry> = parts.into_iter().filter_map(|part| if let Part::Section(entries) = part { Some(entries) } else { None }).flatten().collect();
    let mut sections: Vec<Vec<Entry>> = vec![Vec::new(); MAC_ROW_MENU.len() + 1];
    for entry in entries {
        let at = MAC_ROW_MENU.iter().position(|group| group.contains(&entry.command)).unwrap_or(MAC_ROW_MENU.len());
        sections[at].push(entry);
    }
    for (at, section) in sections.iter_mut().enumerate().take(MAC_ROW_MENU.len()) {
        section.sort_by_key(|entry| MAC_ROW_MENU[at].iter().position(|name| *name == entry.command));
    }
    sections.into_iter().filter(|section| !section.is_empty()).map(Part::Section).collect()
}

/// What the list's header says of how much is in the place, under its title (DESIGN.md, "The list", Header): unread
/// mail where the place counts it, the drafts and the scheduled messages, which count all; none when the count is
/// nothing.
pub fn count_words(kind: Option<Kind>, count: u64) -> Option<String> {
    if count == 0 {
        return None;
    }
    Some(match kind {
        Some(Kind::Drafts) => format!("{count} {}", if count == 1 { "draft" } else { "drafts" }),
        Some(Kind::Scheduled) => format!("{count} scheduled"),
        Some(Kind::Outbox) => format!("{count} waiting"),
        _ => format!("{count} unread"),
    })
}

/// The list header's subtitle: whose the place is ("All Accounts" when merged, the account's label for one account's
/// place among several), then how much is in it ("All Accounts, 21 unread"; with one account "21 unread"; nothing
/// unread drops the count), then what the filter and the order hide or change ([`crate::list_views::words`]), after a
/// dot. Empty when there is nothing to say. GNOME sets it under the place's title; the Mac reads the same words.
pub fn list_subtitle(whose: Option<&str>, kind: Option<Kind>, count: u64, shape: Option<&str>) -> String {
    let first = match (whose, count_words(kind, count)) {
        (Some(whose), Some(count)) => Some(format!("{whose}, {count}")),
        (Some(whose), None) => Some(whose.to_owned()),
        (None, count) => count,
    };
    [first, shape.map(str::to_owned)].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")
}

/// What the commands acting on a whole selection are, by the core's command names (a verb with an opposite as the way
/// that applies): the marks, the moves and the two ways of "done with this", in the message's one order. The replies, the
/// message's tools and what is done to the newest message alone (a block, a report) act on one message and are not here.
const ON_SEVERAL: [&str; 13] = [
    "mark-read", "mark-unread", "star", "unstar", "move-to", "label-as", "snooze", "unsnooze", "spam", "not-spam", "archive", "trash",
    "delete-forever",
];

/// The pane for several rows selected (DESIGN.md, "The list", "Several selected"): how many, in words, and the actions
/// for all of them, each as the triage menu words it for these rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Several {
    /// "3 Messages Selected", or "3 Conversations Selected" where every row is a conversation.
    pub title: String,
    /// The actions that apply to the whole selection, in the menu's order, each with its title for these rows.
    pub actions: Vec<Entry>,
}

/// What the pane for `rows` selected in `here` says and offers.
pub fn several_selected(rows: &[FeedRow], here: Option<Kind>, context: &Context) -> Several {
    let threads = !rows.is_empty() && rows.iter().all(|row| row.row.conversation);
    let title = format!("{} {} Selected", rows.len(), if threads { "Conversations" } else { "Messages" });
    let mut actions = Vec::new();
    for part in triage_menu(rows, here, context, false, true) {
        if let Part::Section(entries) = part {
            actions.extend(entries.into_iter().filter(|entry| ON_SEVERAL.contains(&entry.command)));
        }
    }
    Several { title, actions }
}

/// What is said of an account Proton signed out: the messages being written from it closed, with how many of their
/// drafts Proton has.
pub fn signed_out_words(name: &str, closed: usize, drafts: usize) -> String {
    let saved = match (closed, drafts) {
        (0, _) | (_, 0) => String::new(),
        (1, _) => ", and the draft is in Drafts".to_owned(),
        (n, d) if d == n => ", and their drafts are in Drafts".to_owned(),
        (_, d) => format!(", and {d} drafts are in Drafts"),
    };
    match closed {
        0 => format!("{name} was signed out"),
        1 => format!("{name} was signed out; its message was closed{saved}"),
        n => format!("{name} was signed out; its {n} messages were closed{saved}"),
    }
}

/// Which of a list's kinds of day a row's time falls on: the time of day today, "Yesterday", the weekday within the
/// week, the day this year, the date before; as GNOME's and Apple's mail apps date their lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    Today,
    Yesterday,
    ThisWeek,
    ThisYear,
    Before,
}

impl Day {
    /// The kind of day `date` is, seen from `today`.
    pub fn of(date: jiff::civil::Date, today: jiff::civil::Date) -> Self {
        let days_ago = |days: i64| today.checked_sub(jiff::Span::new().days(days)).is_ok_and(|then| then == date);
        if date == today {
            Self::Today
        } else if days_ago(1) {
            Self::Yesterday
        } else if (2..7).any(days_ago) {
            Self::ThisWeek
        } else if date.year() == today.year() {
            Self::ThisYear
        } else {
            Self::Before
        }
    }
}

/// A row's time, seen from `now`, in `now`'s zone: the clock's words today (`clock`, the platform's, 24 or 12 hours as
/// the person has it), "Yesterday", the weekday, "3 Dec" this year, "3 Dec 2025" before. The Mac's words; GNOME's
/// window gives the same kinds of day in the desktop's own formats.
pub fn row_time(seconds: u64, now: &jiff::Zoned, clock: &dyn Fn(&jiff::Zoned) -> String) -> String {
    let Some(at) = i64::try_from(seconds).ok().and_then(|seconds| jiff::Timestamp::from_second(seconds).ok()) else {
        return String::new();
    };
    let at = at.to_zoned(now.time_zone().clone());
    match Day::of(at.date(), now.date()) {
        Day::Today => clock(&at),
        Day::Yesterday => "Yesterday".to_owned(),
        Day::ThisWeek => at.strftime("%A").to_string(),
        Day::ThisYear => at.strftime("%-d %b").to_string(),
        Day::Before => at.strftime("%-d %b %Y").to_string(),
    }
}

/// Whether a place's rows name who the mail went to, not who sent it (DESIGN.md, "The list").
pub fn names_recipients(kind: Option<Kind>) -> bool {
    matches!(kind, Some(Kind::Sent | Kind::Drafts | Kind::Scheduled | Kind::Outbox))
}

/// Whether a search's rows name who the mail went to: where it searched one place (`narrow`, no token naming another)
/// and that place is Sent, Drafts, Scheduled or Outbox, a result reads as its row does in that list, the sender being
/// always the person (DESIGN.md, "Search"; the maintainer, 2027-01-02, D-0121). Every mailbox, or a token's place, names
/// the sender.
pub fn search_names_recipients(narrow: bool, scope: Option<Kind>) -> bool {
    narrow && names_recipients(scope)
}

/// What a trackpad's swipe does on a row in `here` (docs/design/mac.md, 3.1, as Mail): to the right, Mark as Read or
/// Unread as the row stands; to the left, Archive, or Move to Trash where it is in Archive already. Each by its title
/// and the core's command. A swipe never deletes for good.
pub fn swipes(row: &crate::mail::MessageRow, here: Option<Kind>) -> [(&'static str, &'static str); 2] {
    let leading = if row.unread { ("Mark as Read", "mark-read") } else { ("Mark as Unread", "mark-unread") };
    let trailing = if here == Some(Kind::Archive) { ("Move to Trash", "trash") } else { ("Archive", "archive") };
    [leading, trailing]
}

/// What a row shows where the message gives nothing.
pub const NO_RECIPIENTS: &str = "(No Recipients)";
pub const NO_SENDER: &str = "(No Sender)";
pub const NO_SUBJECT: &str = "(No Subject)";

/// A label's chip under a row: its name, and its colour as `#RRGGBB`; the count of the rest has none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub name: String,
    pub colour: Option<String>,
}

/// The chips of a row's labels where `most` show: the first `most`, then "+N" for the rest (Comfortable shows two,
/// Compact one).
pub fn chips(labels: &[crate::mail::RowLabel], most: usize) -> Vec<Chip> {
    let mut chips: Vec<Chip> =
        labels.iter().take(most).map(|label| Chip { name: label.name.clone(), colour: Some(label.colour.clone()) }).collect();
    if labels.len() > most {
        chips.push(Chip { name: format!("+{}", labels.len() - most), colour: None });
    }
    chips
}

/// A row's words, as both windows show them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowWords {
    /// Who it is from (or, in Sent, Drafts and the like, to): a card's name where the address is on one, else the name
    /// the message gives, else the address; [`NO_SENDER`] or [`NO_RECIPIENTS`] for no one.
    pub person: String,
    /// The first person alone, for the picture's initials; empty where the row names no one.
    pub first: String,
    /// The address beside the name, for the pointer, where a name shows.
    pub address: Option<String>,
    pub subject: String,
    /// The number of messages in a conversation, shown where it is more than one.
    pub count: Option<u64>,
    /// What a screen reader says for it, in order: unread, starred, who, subject, messages, attachments, time, where it
    /// was found, and last the preview line where the row shows one (Relaxed: D-0106), so a person who moves on has
    /// heard the rest first and one who waits hears what a sighted person sees.
    pub spoken: String,
    /// Where a search's row was found, said in its tooltip, never as a mark.
    pub found: Option<&'static str>,
}

/// The words of `feed`'s row for an account (`user_id`), naming people by `names`; with `recipients`, who it went to.
/// `time` is the row's time as the window words it; `preview` is the preview line the row shows (Relaxed's, where the
/// store holds the body), none where its density draws none.
pub fn row_words(feed: &FeedRow, names: &CardNames, user_id: Option<&str>, recipients: bool, time: &str, preview: Option<&str>) -> RowWords {
    let row = &feed.row;
    let (person, address) = if recipients {
        let to = names.recipients(user_id, row);
        (if to.is_empty() { NO_RECIPIENTS.to_owned() } else { to }, None)
    } else {
        let from_name = names.senders(user_id, row);
        let from = [from_name.as_str(), row.from.as_str()].into_iter().find(|text| !text.is_empty()).unwrap_or_default().to_owned();
        let address = (!from_name.is_empty()).then(|| row.from.clone());
        (if from.is_empty() { NO_SENDER.to_owned() } else { from }, address)
    };
    let first = if person == NO_SENDER || person == NO_RECIPIENTS {
        String::new()
    } else {
        person.split(", ").next().unwrap_or_default().to_owned()
    };
    let subject = if row.subject.is_empty() { NO_SUBJECT.to_owned() } else { row.subject.clone() };
    let found = feed.found.map(crate::searching::Origin::words);
    let unread = if row.unread { "Unread. " } else { "" };
    let starred = if row.starred { "Starred. " } else { "" };
    let messages = if row.messages > 1 { format!(", {} messages", row.messages) } else { String::new() };
    let attachment = if row.attachments { ", with attachments" } else { "" };
    let found_said = found.map(|words| format!(". {words}")).unwrap_or_default();
    let preview_said = preview.map(str::trim).filter(|text| !text.is_empty()).map(|text| format!(". {text}")).unwrap_or_default();
    let spoken = format!(
        "{unread}{starred}{} {person}, {subject}{messages}{attachment}, {time}{found_said}{preview_said}",
        if recipients { "To" } else { "From" }
    );
    RowWords { person, first, address, subject, count: (row.messages > 1).then_some(row.messages), spoken, found }
}

/// What a list shows: a place's rows (`filtered` where a filter hides some), or Proton's search, `narrow` where it
/// searched one place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listing {
    Place { filtered: bool },
    Search { narrow: bool },
}

/// The page of a list with nothing in it: its title and the words under it.
pub fn empty_page(listing: Listing) -> (&'static str, Option<&'static str>) {
    match listing {
        Listing::Search { narrow: true } => ("No Results", Some("Proton searched the subjects, senders and recipients here.")),
        Listing::Search { narrow: false } => ("No Results", Some("Proton searched the subjects, senders and recipients of every mailbox.")),
        Listing::Place { filtered: true } => ("No Messages", Some("Nothing here matches the filter.")),
        Listing::Place { filtered: false } => ("No Messages", None),
    }
}

/// The note over a list, where it has one: the accounts still loading past the first paint (by their names), else a
/// list read from the store before it holds the whole place (so a partial order is never taken for the whole), else,
/// over search results, what was searched (`search_note`).
pub fn list_note(late: &[String], partial: Option<(u64, u64)>, search_note: Option<&str>) -> Option<String> {
    if !late.is_empty() {
        return Some(format!("Still loading the mail of {}…", late.join(" and ")));
    }
    if let Some((have, total)) = partial {
        return Some(format!("Sorted from the {have} of {total} on this computer so far; the rest are still coming."));
    }
    search_note.map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::{MessagePerson, MessageRow, RowLabel};

    fn feed(subject: &str, unread: bool, starred: bool) -> FeedRow {
        FeedRow {
            account: 0,
            row: MessageRow { id: 1, subject: subject.into(), unread, starred, messages: 1, ..MessageRow::default() },
            found: None,
            preview: None,
        }
    }

    #[test]
    fn the_toast_for_an_account_signed_out_says_what_closed() {
        assert_eq!(signed_out_words("Work", 0, 0), "Work was signed out");
        assert_eq!(signed_out_words("Work", 1, 1), "Work was signed out; its message was closed, and the draft is in Drafts");
        assert_eq!(signed_out_words("Work", 2, 2), "Work was signed out; its 2 messages were closed, and their drafts are in Drafts");
        assert_eq!(signed_out_words("Work", 3, 1), "Work was signed out; its 3 messages were closed, and 1 drafts are in Drafts");
        assert_eq!(signed_out_words("Work", 2, 0), "Work was signed out; its 2 messages were closed");
    }

    #[test]
    fn a_rows_day_is_today_yesterday_its_weekday_this_year_or_before() {
        let today = jiff::civil::date(2026, 12, 30);
        assert_eq!(Day::of(today, today), Day::Today);
        assert_eq!(Day::of(jiff::civil::date(2026, 12, 29), today), Day::Yesterday);
        assert_eq!(Day::of(jiff::civil::date(2026, 12, 24), today), Day::ThisWeek);
        assert_eq!(Day::of(jiff::civil::date(2026, 12, 23), today), Day::ThisYear);
        assert_eq!(Day::of(jiff::civil::date(2025, 12, 31), today), Day::Before);
        // Over a year's turn the day before is still Yesterday.
        assert_eq!(Day::of(jiff::civil::date(2025, 12, 31), jiff::civil::date(2026, 1, 1)), Day::Yesterday);
    }

    #[test]
    fn a_rows_time_is_the_clock_today_and_the_date_before() {
        let now: jiff::Zoned = "2026-12-30T15:00:00+01:00[Europe/Copenhagen]".parse().expect("time");
        let at = |text: &str| text.parse::<jiff::Zoned>().expect("time").timestamp().as_second() as u64;
        let clock = |at: &jiff::Zoned| at.strftime("%H:%M").to_string();
        assert_eq!(row_time(at("2026-12-30T09:05:00+01:00[Europe/Copenhagen]"), &now, &clock), "09:05");
        assert_eq!(row_time(at("2026-12-29T09:05:00+01:00[Europe/Copenhagen]"), &now, &clock), "Yesterday");
        assert_eq!(row_time(at("2026-12-26T09:05:00+01:00[Europe/Copenhagen]"), &now, &clock), "Saturday");
        assert_eq!(row_time(at("2026-03-03T09:05:00+01:00[Europe/Copenhagen]"), &now, &clock), "3 Mar");
        assert_eq!(row_time(at("2025-03-03T09:05:00+01:00[Europe/Copenhagen]"), &now, &clock), "3 Mar 2025");
    }

    #[test]
    fn a_row_says_who_and_what_with_fallbacks_for_nothing() {
        let names = CardNames::default();
        let mut row = feed("", true, true);
        let words = row_words(&row, &names, None, false, "09:05", None);
        assert_eq!((words.person.as_str(), words.first.as_str(), words.subject.as_str()), (NO_SENDER, "", NO_SUBJECT));
        assert_eq!(words.spoken, "Unread. Starred. From (No Sender), (No Subject), 09:05");
        row.row.from = "anna@example.org".into();
        row.row.senders = vec![MessagePerson { name: "Anna Berg".into(), address: "anna@example.org".into() }];
        row.row.subject = "Hello".into();
        row.row.messages = 3;
        row.row.attachments = true;
        let words = row_words(&row, &names, None, false, "09:05", None);
        assert_eq!(words.person, "Anna Berg");
        assert_eq!(words.address.as_deref(), Some("anna@example.org"));
        assert_eq!(words.count, Some(3));
        assert_eq!(words.spoken, "Unread. Starred. From Anna Berg, Hello, 3 messages, with attachments, 09:05");
        let to = row_words(&row, &names, None, true, "09:05", None);
        assert_eq!((to.person.as_str(), to.first.as_str()), (NO_RECIPIENTS, ""));
    }

    /// A Relaxed row's screen-reader label ends with its preview line, after sender, subject and time (and where a search
    /// found it); a row whose density draws no preview, or whose body is not held yet, says none (D-0106).
    #[test]
    fn a_relaxed_rows_label_ends_with_its_preview_line() {
        let names = CardNames::default();
        let mut row = feed("Hello", false, false);
        row.row.from = "anna@example.org".into();
        let plain = row_words(&row, &names, None, false, "09:05", None).spoken;
        assert_eq!(plain, "From anna@example.org, Hello, 09:05");
        let said = row_words(&row, &names, None, false, "09:05", Some("  The plan for Monday is ready.  ")).spoken;
        assert_eq!(said, "From anna@example.org, Hello, 09:05. The plan for Monday is ready.");
        assert_eq!(row_words(&row, &names, None, false, "09:05", Some("")).spoken, plain, "a line not held yet says nothing");
    }

    #[test]
    fn a_swipe_marks_one_way_and_archives_or_trashes_the_other() {
        let unread = feed("a", true, false);
        assert_eq!(swipes(&unread.row, Some(Kind::Inbox)), [("Mark as Read", "mark-read"), ("Archive", "archive")]);
        let read = feed("a", false, false);
        assert_eq!(swipes(&read.row, Some(Kind::Archive)), [("Mark as Unread", "mark-unread"), ("Move to Trash", "trash")]);
        assert!(names_recipients(Some(Kind::Sent)) && !names_recipients(Some(Kind::Inbox)) && !names_recipients(None));
        // A search in Sent, Drafts or Outbox names the recipients; in another place, or over every mailbox, the sender.
        for kind in [Kind::Sent, Kind::Drafts, Kind::Outbox] {
            assert!(search_names_recipients(true, Some(kind)), "{kind:?}");
            assert!(!search_names_recipients(false, Some(kind)), "{kind:?} named by a token or searched wide");
        }
        assert!(!search_names_recipients(true, Some(Kind::Inbox)) && !search_names_recipients(true, None));
    }

    #[test]
    fn chips_are_the_first_labels_then_how_many_more() {
        let labels: Vec<RowLabel> =
            ["Travel", "Receipts", "Work"].iter().map(|name| RowLabel { name: (*name).into(), colour: "#123456".into() }).collect();
        let two = chips(&labels, 2);
        assert_eq!(two.iter().map(|chip| chip.name.as_str()).collect::<Vec<_>>(), ["Travel", "Receipts", "+1"]);
        assert_eq!(two[2].colour, None);
        assert_eq!(chips(&labels[..1], 2).len(), 1);
    }

    #[test]
    fn the_list_says_what_is_loading_partial_or_searched() {
        assert_eq!(list_note(&["Work".into(), "Home".into()], Some((1, 2)), None).as_deref(), Some("Still loading the mail of Work and Home…"));
        assert_eq!(
            list_note(&[], Some((10, 40)), Some("searched")).as_deref(),
            Some("Sorted from the 10 of 40 on this computer so far; the rest are still coming.")
        );
        assert_eq!(list_note(&[], None, Some("searched")).as_deref(), Some("searched"));
        assert_eq!(list_note(&[], None, None), None);
        assert_eq!(empty_page(Listing::Place { filtered: false }), ("No Messages", None));
        assert_eq!(empty_page(Listing::Place { filtered: true }).1, Some("Nothing here matches the filter."));
    }

    #[test]
    fn the_headers_subtitle_says_whose_and_how_many_unread() {
        assert_eq!(list_subtitle(Some("All Accounts"), Some(Kind::Inbox), 21, None), "All Accounts, 21 unread");
        assert_eq!(list_subtitle(Some("Jane Doe"), Some(Kind::Inbox), 8, None), "Jane Doe, 8 unread");
        assert_eq!(list_subtitle(None, Some(Kind::Inbox), 21, None), "21 unread");
        assert_eq!(list_subtitle(Some("All Accounts"), Some(Kind::Inbox), 0, None), "All Accounts", "nothing unread drops the count");
        assert_eq!(list_subtitle(None, Some(Kind::Inbox), 0, None), "");
        assert_eq!(list_subtitle(None, Some(Kind::Inbox), 3, Some("Unread · Oldest First")), "3 unread \u{b7} Unread · Oldest First");
        assert_eq!(list_subtitle(Some("Work"), Some(Kind::Folder), 0, Some("Starred")), "Work \u{b7} Starred");
        assert_eq!(list_subtitle(None, Some(Kind::Drafts), 1, None), "1 draft");
        assert_eq!(list_subtitle(None, Some(Kind::Drafts), 4, None), "4 drafts");
        assert_eq!(list_subtitle(None, Some(Kind::Scheduled), 2, None), "2 scheduled");
        assert_eq!(list_subtitle(None, None, 2, None), "2 unread", "a place of no known kind counts unread, as the sidebar does");
    }

    #[test]
    fn several_selected_say_how_many_and_offer_what_acts_on_all() {
        let context = Context::default();
        let mut one = feed("a", true, false);
        one.row.conversation = true;
        let mut two = feed("b", false, true);
        two.row.conversation = true;
        let rows = [one.clone(), two.clone(), one.clone()];
        let several = several_selected(&rows, Some(Kind::Inbox), &context);
        assert_eq!(several.title, "3 Conversations Selected");
        let titles: Vec<&str> = several.actions.iter().map(|entry| entry.title).collect();
        assert!(titles.contains(&"Archive") && titles.contains(&"Move to Trash") && titles.contains(&"Move to…") && titles.contains(&"Label As…"));
        assert!(!titles.iter().any(|title| title.starts_with("Reply") || title.starts_with("Forward") || title.starts_with("Open in")), "{titles:?}");
        assert!(!titles.iter().any(|title| title.starts_with("Block") || title.starts_with("Report")), "what acts on one message is not offered: {titles:?}");
        let read = several.actions.iter().find(|entry| entry.action == "read").expect("a mark");
        assert_eq!(read.command, "mark-read", "one is unread, so the way is Mark as Read");
        let mixed = [feed("a", false, false), feed("b", false, false)];
        let messages = several_selected(&mixed, Some(Kind::Inbox), &context);
        assert_eq!(messages.title, "2 Messages Selected");
        assert_eq!(messages.actions.iter().find(|entry| entry.action == "read").expect("a mark").command, "mark-unread", "all read: the way is Mark as Unread");
        // What moves nothing in the place is not offered, and Trash deletes for good.
        let in_archive = several_selected(&mixed, Some(Kind::Archive), &context);
        assert!(!in_archive.actions.iter().any(|entry| entry.command == "archive"));
        let in_trash = several_selected(&mixed, Some(Kind::Trash), &context);
        assert!(in_trash.actions.iter().any(|entry| entry.command == "delete-forever") && !in_trash.actions.iter().any(|entry| entry.command == "trash"));
    }

    #[test]
    fn the_selections_commands_follow_the_rows_and_the_place() {
        let context = Context::default();
        let on = |rows: &[FeedRow], here| commands_on(rows, here, &context).into_iter().filter(|(_, on)| *on).map(|(name, _)| name).collect::<Vec<_>>();
        assert!(on(&[], Some(Kind::Inbox)).is_empty());
        let one = [feed("a", true, false)];
        let inbox = on(&one, Some(Kind::Inbox));
        assert!(inbox.contains(&"archive") && inbox.contains(&"reply") && !inbox.contains(&"delete-forever"));
        let trash = on(&one, Some(Kind::Trash));
        assert!(trash.contains(&"delete-forever"));
        let drafts = on(&one, Some(Kind::Drafts));
        assert!(!drafts.contains(&"reply") && drafts.contains(&"show-headers"));
        let two = [feed("a", true, false), feed("b", false, false)];
        assert!(!on(&two, Some(Kind::Inbox)).contains(&"forward"));
        assert!(opens_draft(&one, Some(Kind::Drafts)) && !opens_draft(&two, Some(Kind::Drafts)));
        let window = Window { viewer: true, typing: false, accounts_open: true };
        assert!(!allowed("next-unread", window) && !allowed("open-in-window", window) && allowed("archive", window));
        assert!(!allowed("archive", Window { typing: true, ..window }));
        assert!(!allowed("new-message", Window::default()));
    }

    #[test]
    fn the_triage_menu_offers_the_way_that_applies_in_the_lists_order() {
        let context = Context { selected: 1, ..Context::default() };
        let read = [feed("a", false, true)];
        let parts = triage_menu(&read, Some(Kind::Spam), &context, false, true);
        let entries: Vec<Entry> = parts.iter().filter_map(|part| if let Part::Section(entries) = part { Some(entries.clone()) } else { None }).flatten().collect();
        let commands: Vec<&str> = entries.iter().map(|entry| entry.command).collect();
        assert!(commands.contains(&"mark-unread") && !commands.contains(&"mark-read"));
        assert!(commands.contains(&"unstar") && commands.contains(&"not-spam") && commands.contains(&"delete-forever"));
        assert_eq!(entries.iter().find(|entry| entry.command == "mark-unread").map(|entry| (entry.title, entry.action)), Some(("Mark as Unread", "read")));
        // A row's menu has no tools, steps or zoom; the conversation's has them after the tools.
        assert!(!commands.contains(&"show-headers"));
        assert!(!parts.iter().any(|part| matches!(part, Part::Steps(_) | Part::Zoom)));
        let pane = triage_menu(&read, Some(Kind::Inbox), &context, false, false);
        let tools = pane.iter().position(|part| matches!(part, Part::Section(entries) if entries[0].command == "show-headers")).expect("tools");
        assert!(matches!(pane[tools + 1], Part::Steps(_)) && pane[tools + 2] == Part::Zoom);
        let viewer = triage_menu(&read, Some(Kind::Inbox), &context, true, false);
        assert!(!viewer.iter().any(|part| matches!(part, Part::Steps(_))));
        assert!(!viewer.iter().any(|part| matches!(part, Part::Section(entries) if entries.iter().any(|entry| entry.command == "open-in-window"))));
        // Open in New Window comes first, Delete Forever last, as the one list orders them.
        let first = triage_menu(&read, Some(Kind::Trash), &context, false, true);
        let all: Vec<&str> = first.iter().filter_map(|part| if let Part::Section(entries) = part { Some(entries.iter().map(|entry| entry.command).collect::<Vec<_>>()) } else { None }).flatten().collect();
        assert_eq!(all.first(), Some(&"open-in-window"));
        assert_eq!(all.last(), Some(&"delete-forever"));
    }

    #[test]
    fn the_macs_row_menu_puts_the_frequent_first_and_has_snooze() {
        // A conversation in the Inbox, as Snooze is offered for those only.
        let context = Context { selected: 1, threads: true, place: Some(Kind::Inbox), ..Context::default() };
        let mut row = feed("a", false, false);
        row.row.conversation = true;
        let rows = [row];
        let parts = mac_row_menu(triage_menu(&rows, Some(Kind::Inbox), &context, false, true));
        let sections: Vec<Vec<&str>> = parts
            .iter()
            .filter_map(|part| if let Part::Section(entries) = part { Some(entries.iter().map(|entry| entry.command).collect()) } else { None })
            .collect();
        let flat: Vec<&str> = sections.concat();
        let at = |name: &str| flat.iter().position(|candidate| *candidate == name).unwrap_or_else(|| panic!("{name} in {flat:?}"));
        // Reply, Reply All, Forward, Forward as Attachment; Archive, Trash, Snooze; Mark as Unread, Star; Move To,
        // Label As; Move to Spam, Block Sender, Report Phishing; New Event from Message.
        let expected = ["reply", "reply-all", "forward", "forward-as-attachment", "archive", "trash", "snooze", "mark-unread", "star", "move-to", "label-as", "spam", "block-sender", "report-phishing", "new-event-from-message"];
        let positions: Vec<usize> = expected.iter().map(|name| at(name)).collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{flat:?}");
        assert!(sections.iter().all(|section| !section.is_empty()));
        // No menu bar's tools in a row's menu, and none of the entries is lost by the regrouping.
        let before = triage_menu(&rows, Some(Kind::Inbox), &context, false, true);
        let count = |parts: &[Part]| parts.iter().map(|part| if let Part::Section(entries) = part { entries.len() } else { 0 }).sum::<usize>();
        assert_eq!(count(&before), count(&parts));
    }

    #[test]
    fn a_draft_in_trash_is_offered_delete_forever_and_not_move_to_trash() {
        let context = Context { selected: 1, place: Some(Kind::Trash), ..Context::default() };
        let mut draft = feed("d", false, true);
        draft.row.draft = true;
        let rows = [draft];
        let menu: Vec<&str> = triage_menu(&rows, Some(Kind::Trash), &context, false, true)
            .iter()
            .filter_map(|part| if let Part::Section(entries) = part { Some(entries.iter().map(|entry| entry.command).collect::<Vec<_>>()) } else { None })
            .flatten()
            .collect();
        assert!(menu.contains(&"delete-forever") && !menu.contains(&"trash"), "{menu:?}");
        let on = commands_on(&rows, Some(Kind::Trash), &context);
        let is_on = |name: &str| on.iter().any(|(candidate, on)| *candidate == name && *on);
        assert!(is_on("delete-forever") && !is_on("trash"), "{on:?}");
        // Elsewhere Move to Trash is offered and on, and Delete Forever is not offered in the Inbox.
        let inbox = triage_menu(&rows, Some(Kind::Inbox), &context, false, true);
        assert!(inbox.iter().any(|part| matches!(part, Part::Section(entries) if entries.iter().any(|entry| entry.command == "trash"))));
    }

    #[test]
    fn a_short_list_asks_for_more_only_once_its_page_has_come() {
        // No rows yet and the first page on its way: nothing more is asked (the request more than the list's own).
        assert!(!fills_its_page(0, false, true));
        // The page has come short of a page, and the place has more: the next page.
        assert!(fills_its_page(3, false, false));
        // A full page, or a place with no more to give, asks nothing.
        assert!(!fills_its_page(PAGE, false, false));
        assert!(!fills_its_page(3, true, false));
    }
}

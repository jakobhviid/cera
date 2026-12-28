//! What Go To and every list on its engine show, row by row (DESIGN.md, "What Go To is for, and its rules"; Vox
//! Nubis's `docs/palette.md`, section 2): the one row type both apps draw, the rows a selection gives for a verb with
//! an opposite, the creation row's condition, a person's actions, and the last row that hands its text to the search
//! field. The windows draw these and rank them with `quickpick`; what a row says Enter does is decided here, so GNOME
//! and the Mac cannot disagree.
//!
//! **The test** for every row: from what is on the screen, can the person tell exactly what Enter will do, without
//! remembering anything done earlier in the list?

use quickpick::{Entry, Kind as EntryKind};

use crate::commands::{Platform, definition};
use crate::pickers::{Blocked, LabelChange, LabelTarget, Target, fold_name};
use crate::places::Kind as PlaceKind;

/// What a row is, said dimly at its end (rule 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Mailbox,
    Folder,
    Label,
    Person,
    Event,
    /// One of the person's calendars, in the Calendar window: its rows show or hide it.
    Calendar,
    Message,
    Command,
    Setting,
    /// The last row, which hands the text to the search field (rule 11).
    Search,
    /// A creation row (rule 9).
    New,
    /// A search token in the search field's suggestions ("From: Anna Berg", "With Attachments"): Enter adds it to the
    /// field (`cera_core::finding`).
    Filter,
}

impl RowKind {
    /// The word shown at the row's end.
    pub fn word(self) -> &'static str {
        match self {
            RowKind::Mailbox => "Mailbox",
            RowKind::Folder => "Folder",
            RowKind::Label => "Label",
            RowKind::Person => "Person",
            RowKind::Event => "Event",
            RowKind::Calendar => "Calendar",
            RowKind::Message => "Message",
            RowKind::Command => "Command",
            RowKind::Setting => "Setting",
            RowKind::Search => "Search",
            RowKind::New => "New",
            RowKind::Filter => "Filter",
        }
    }
}

/// One row of Go To or a picker. **A row has exactly one act, Enter's (a click is the same), and no state of its
/// own** (rules 1, 2 and 6): what Enter does is in its title, with "…" when Enter opens a window that asks for more
/// and [`Row::opens`] when Enter opens a list in the same place. There is no check, toggle or selection here, and one
/// must not be added: a list that needs one is a form with a token field, not a palette list (rule 6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The same in every run, for what is learned: `place:`, `cmd:`, `move:`, `add:`, `remove:`, `person:`, ...
    pub id: String,
    /// What Enter does: "Archive", "Go to Inbox", "Label As Travel", "Move to…".
    pub title: String,
    /// The second line: how many rows the act changes, the folders a folder is inside, a person's address.
    pub detail: Option<String>,
    pub kind: RowKind,
    /// The key that does the same from the window, in the platform's notation (a GTK accelerator, a Mac key
    /// equivalent), so the next time Go To is not needed. Only the key that does exactly this row.
    pub key: Option<String>,
    /// Enter opens a list in the same place, marked "›" at the row's end (rule 2).
    pub opens: bool,
    /// A verb on the selection: ranked as a command, and listed by a leading `>`.
    pub verb: bool,
    /// Matched as the title is, never shown: a place's or a label's name alone, so "trav" finds "Label As Travel".
    pub name: Option<String>,
    /// A few words people type for it, matched as word starts.
    pub aliases: Vec<String>,
    /// Asks first, so never shown before anything is typed.
    pub destructive: bool,
    /// How many coarse tiers lower it ranks: a place with a move of the same name ranks below the move.
    pub rank_offset: u8,
    /// Said dimly at the row's end, before its kind: what else Enter does ("new in Work"), or why it does nothing.
    pub note: Option<Note>,
}

/// The words at a row's end ([`Row::note`]), and the accounts they name, each drawn in its tint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub words: String,
    /// The accounts' labels as the words have them.
    pub accounts: Vec<String>,
    /// Enter does nothing (an account at its plan's limit, so a move is never half done): the row is drawn dimmed and
    /// the words say why.
    pub held: bool,
}

impl Row {
    pub fn new(id: impl Into<String>, kind: RowKind, title: impl Into<String>) -> Self {
        Row {
            id: id.into(),
            title: title.into(),
            detail: None,
            kind,
            key: None,
            opens: false,
            verb: false,
            name: None,
            aliases: Vec::new(),
            destructive: false,
            rank_offset: 0,
            note: None,
        }
    }

    pub fn note(mut self, note: Option<Note>) -> Self {
        self.note = note;
        self
    }

    /// Enter does nothing on it ([`Note::held`]).
    pub fn is_held(&self) -> bool {
        self.note.as_ref().is_some_and(|note| note.held)
    }

    pub fn detail(mut self, detail: Option<String>) -> Self {
        self.detail = detail;
        self
    }

    pub fn key(mut self, key: Option<String>) -> Self {
        self.key = key;
        self
    }

    pub fn opens(mut self) -> Self {
        self.opens = true;
        self
    }

    pub fn verb(mut self) -> Self {
        self.verb = true;
        self
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn aliases<S: Into<String>>(mut self, aliases: impl IntoIterator<Item = S>) -> Self {
        self.aliases = aliases.into_iter().map(Into::into).collect();
        self
    }

    pub fn destructive(mut self, destructive: bool) -> Self {
        self.destructive = destructive;
        self
    }

    pub fn rank_offset(mut self, offset: u8) -> Self {
        self.rank_offset = offset;
        self
    }

    /// The engine's entry for ranking it.
    pub fn entry(&self) -> Entry {
        let kind = match self.kind {
            _ if self.verb => EntryKind::Command,
            RowKind::Command | RowKind::Search | RowKind::New | RowKind::Filter => EntryKind::Command,
            RowKind::Setting => EntryKind::Setting,
            _ => EntryKind::Place,
        };
        let entry = Entry::new(self.id.clone(), kind, self.title.clone())
            .aliases(self.aliases.iter().cloned())
            .shortcut(self.key.clone())
            .destructive(self.destructive)
            .rank_offset(self.rank_offset);
        let entry = match &self.name {
            Some(name) => entry.other_title(name.clone()),
            None => entry,
        };
        match &self.detail {
            Some(detail) if self.kind == RowKind::Person || matches!(self.kind, RowKind::Mailbox | RowKind::Folder) => {
                entry.detail(detail.clone()).terms([detail.clone()])
            }
            Some(detail) => entry.detail(detail.clone()),
            None => entry,
        }
    }

    /// What a screen reader says for the row: its title, its second line, its kind, its key as the window shows it
    /// (`key_label`), and the mark (as Vox's rule 2 has it: "Anna Berg, Person, opens a list").
    pub fn spoken(&self, key_label: Option<&str>) -> String {
        let mark = self.opens.then_some("opens a list");
        let note = self.note.as_ref().map(|note| note.words.as_str());
        let held = self.is_held().then_some("unavailable");
        [Some(self.title.as_str()), self.detail.as_deref(), note, Some(self.kind.word()), key_label, mark, held]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// How many of the rows selected have something: a label, a star, being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    pub have: usize,
    pub of: usize,
}

/// Which way a verb with an opposite goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Label As, Star, Mark as Read.
    Add,
    /// Remove Label, Unstar, Mark as Unread.
    Remove,
}

/// The rows a verb with an opposite shows over a selection (rule 5), each with how many rows it changes: adding where
/// no row has it, removing where every row has it, both where some have it, adding first. Enter on either makes every
/// selected row match it.
pub fn ways(held: Held) -> Vec<(Way, usize)> {
    let have = held.have.min(held.of);
    match (have, held.of) {
        (_, 0) => Vec::new(),
        (0, of) => vec![(Way::Add, of)],
        (have, of) if have == of => vec![(Way::Remove, of)],
        (have, of) => vec![(Way::Add, of - have), (Way::Remove, have)],
    }
}

/// What a key that turns a verb both ways does (Ctrl+D, Ctrl+U): adds while any row lacks it, else removes. The row it
/// does is the one that shows the key.
pub fn toggled(held: Held) -> Way {
    if held.have < held.of { Way::Add } else { Way::Remove }
}

/// The second line of a verb's row: how many rows it changes, when more than one row is selected.
fn changes(of: usize, words: String) -> Option<String> {
    (of > 1).then_some(words)
}

/// Go To's and Label As…'s rows for the labels offered (`targets`, with how many of the `of` rows selected have each):
/// "Label As Travel" where no row has it, "Remove Label Travel" where every row has it, both where some have it, each
/// saying how many it changes. Their IDs are `add:` or `remove:` and the label's key ([`label_pick`]).
pub fn label_rows(targets: &[LabelTarget], of: usize, accounts: &[String]) -> Vec<Row> {
    let mut rows = Vec::new();
    for target in targets {
        for (way, count) in ways(Held { have: target.have, of }) {
            let (id, title, words) = match way {
                Way::Add => (format!("add:{}", target.key), format!("Label As {}", target.name), format!("adds to {count}")),
                Way::Remove => {
                    (format!("remove:{}", target.key), format!("Remove Label {}", target.name), format!("removes from {count}"))
                }
            };
            // Only adding makes a label where an account lacks it, or cannot.
            let note = match way {
                Way::Add => {
                    let blocked: Vec<(usize, Blocked)> = target.blocked.iter().map(|&account| (account, Blocked::AtLimit)).collect();
                    made_note(&target.make, &blocked, None, "label", accounts)
                }
                Way::Remove => None,
            };
            rows.push(Row::new(id, RowKind::Label, title).detail(changes(of, words)).name(target.name.clone()).verb().note(note));
        }
    }
    rows
}

/// "Work", "Work and Personal", "Work, Home and Personal".
fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The note of a target some accounts lack (`kind` "folder" or "label"): why Enter does nothing where an account
/// cannot make it ("Work is at its folder limit"), else where Enter makes it first ("new in Work", with a nested
/// folder's `path`, "new in Work: Shopping/Receipts"). `accounts` are the accounts' labels by their place.
fn made_note(make: &[usize], blocked: &[(usize, Blocked)], path: Option<&str>, kind: &str, accounts: &[String]) -> Option<Note> {
    let name = |account: usize| accounts.get(account).cloned().unwrap_or_else(|| format!("Account {}", account + 1));
    if !blocked.is_empty() {
        let full: Vec<String> = blocked.iter().filter(|(_, why)| *why == Blocked::AtLimit).map(|(account, _)| name(*account)).collect();
        let taken: Vec<String> = blocked.iter().filter(|(_, why)| *why == Blocked::NameTaken).map(|(account, _)| name(*account)).collect();
        let words = if !full.is_empty() {
            let verb = if full.len() == 1 { "is at its" } else { "are at their" };
            format!("{} {verb} {kind} limit", and_list(&full))
        } else {
            let verb = if taken.len() == 1 { "has" } else { "have" };
            format!("{} {verb} a {kind} of that name elsewhere", and_list(&taken))
        };
        let mut named = full;
        named.extend(taken);
        return Some(Note { words, accounts: named, held: true });
    }
    if make.is_empty() {
        return None;
    }
    let named: Vec<String> = make.iter().map(|&account| name(account)).collect();
    let words = match path {
        Some(path) => format!("new in {}: {path}", and_list(&named)),
        None => format!("new in {}", and_list(&named)),
    };
    Some(Note { words, accounts: named, held: false })
}

/// The note of the creation row where an account the selection touches has no room for one more folder or label
/// (`without_room`, its accounts by place): Enter does nothing, and the words say why.
pub fn creation_note(without_room: &[usize], creates: Creates, accounts: &[String]) -> Option<Note> {
    let kind = match creates {
        Creates::Folder => "folder",
        Creates::Label => "label",
    };
    let blocked: Vec<(usize, Blocked)> = without_room.iter().map(|&account| (account, Blocked::AtLimit)).collect();
    made_note(&[], &blocked, None, kind, accounts)
}

/// The label and the way of a label row's ID.
pub fn label_pick(id: &str) -> Option<(Way, &str)> {
    if let Some(key) = id.strip_prefix("add:") {
        return Some((Way::Add, key));
    }
    id.strip_prefix("remove:").map(|key| (Way::Remove, key))
}

/// What a label row does in each account: the label added to every row selected, or taken from every row. Every other
/// label stays as it is.
pub fn label_change(target: &LabelTarget, way: Way) -> Vec<(usize, LabelChange)> {
    target
        .each
        .iter()
        .map(|&(account, id)| {
            let change = match way {
                Way::Add => LabelChange { add: vec![id], remove: Vec::new() },
                Way::Remove => LabelChange { add: Vec::new(), remove: vec![id] },
            };
            (account, change)
        })
        .collect()
}

/// Go To's and Move to…'s rows for where the rows selected can go: "Move to Receipts", "in Work" under a folder inside
/// another; Move to Archive, Trash and Spam with the keys of the commands that do the same on `platform` (Archive,
/// Move to Trash, Move to Spam: a target is offered only where the rows are not, so the key does the move). Their IDs
/// are `move:` and the target's key.
pub fn move_rows(targets: &[Target], platform: Platform, accounts: &[String]) -> Vec<Row> {
    targets
        .iter()
        .map(|target| {
            let kind = if target.kind == PlaceKind::Folder { RowKind::Folder } else { RowKind::Mailbox };
            let within = (!target.within.is_empty()).then(|| format!("in {}", target.within.join(" ▸ ")));
            let command = match target.kind {
                PlaceKind::Archive => Some("archive"),
                PlaceKind::Trash => Some("trash"),
                PlaceKind::Spam => Some("spam"),
                _ => None,
            };
            let key = command.and_then(definition).and_then(|command| command.key(platform));
            let path = (!target.within.is_empty()).then(|| {
                target.within.iter().chain([&target.name]).cloned().collect::<Vec<_>>().join("/")
            });
            let makes: Vec<usize> = target.make.iter().map(|make| make.account).collect();
            let note = made_note(&makes, &target.blocked, path.as_deref(), "folder", accounts);
            Row::new(format!("move:{}", target.key), kind, format!("Move to {}", target.name))
                .detail(within)
                .key(key)
                .name(target.name.clone())
                .verb()
                .note(note)
        })
        .collect()
}

/// A place's row in Go To: "Go to Receipts", found by its name; `whose` (the account, in a list of several) under it.
pub fn place_row(key: &str, name: &str, kind: Option<PlaceKind>, whose: Option<&str>) -> Row {
    let kind = match kind {
        Some(PlaceKind::Folder) => RowKind::Folder,
        Some(PlaceKind::Label) => RowKind::Label,
        _ => RowKind::Mailbox,
    };
    Row::new(format!("place:{key}"), kind, format!("Go to {name}")).name(name).detail(whose.map(str::to_owned))
}

/// What a creation row makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Creates {
    Folder,
    Label,
}

/// The creation row for `typed` (rule 9): "New Folder “Recipts”", only when no name offered (`names`) is the text
/// typed, compared as [`fold_name`] does; the caller puts it last. Its ID is `new:`.
pub fn creation<'a>(typed: &str, names: impl IntoIterator<Item = &'a str>, creates: Creates) -> Option<Row> {
    let words = typed.trim();
    if words.is_empty() || names.into_iter().any(|name| fold_name(name) == fold_name(words)) {
        return None;
    }
    let what = match creates {
        Creates::Folder => "New Folder",
        Creates::Label => "New Label",
    };
    Some(Row::new("new:", RowKind::New, format!("{what} “{words}”")))
}

/// A person's row in Go To: their name (or address), the address under it, and "›": Enter opens their actions
/// (rule 3). Its ID is `person:` and the address.
pub fn person_row(name: &str, address: &str) -> Row {
    let title = if name.trim().is_empty() { address } else { name };
    Row::new(format!("person:{address}"), RowKind::Person, title)
        .detail(Some(address.to_owned()))
        .aliases([address.to_owned()])
        .opens()
}

/// The window a person's actions are offered from: its own act comes first before anything is learned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    Mail,
}

/// A person's actions as they exist today, the window's own act first (rule 3): Show Mail, New Message, then Show
/// Contact and Edit Contact for a person who is a contact, or Add to Contacts… for one who is not (it opens a new
/// card filled with their name and address, so it asks for more), New Event With… (the Calendar window's form, with them
/// invited), then Copy Address. Their IDs are `act:` and the action's name; none has a key of its own (Ctrl+N is a new
/// message to no one).
pub fn person_actions(window: Window, in_contacts: bool) -> Vec<Row> {
    match window {
        Window::Mail => {
            let mut rows = vec![
                Row::new("act:show-mail", RowKind::Command, "Show Mail").aliases(["messages", "search"]),
                Row::new("act:new-message", RowKind::Command, "New Message").aliases(["write", "compose", "email"]),
            ];
            if in_contacts {
                rows.push(Row::new("act:show-contact", RowKind::Command, "Show Contact").aliases(["card", "details", "address book"]));
                rows.push(Row::new("act:edit-contact", RowKind::Command, "Edit Contact").aliases(["change", "modify", "edit card"]));
            } else {
                rows.push(Row::new("act:add-contact", RowKind::Command, "Add to Contacts…").aliases(["save contact", "new contact", "address book"]));
            }
            rows.push(new_event_with());
            rows.push(Row::new("act:copy-address", RowKind::Command, "Copy Address").aliases(["clipboard"]));
            rows
        }
    }
}

/// New Event With…: the Calendar window's form for a new event with the person invited, saved only on Save (rule 2: it
/// opens a window that asks for more).
fn new_event_with() -> Row {
    Row::new("act:new-event-with", RowKind::Command, "New Event With…").aliases(["meeting", "invite", "calendar"])
}

/// A contact's row in Go To in the Contacts window: their name (or first address), their address under it (with the
/// account's label when two accounts are open), and "›": Enter opens their actions (rule 3). Its ID is `contact:` and
/// the contact's key.
pub fn contact_row(key: &str, name: &str, addresses: &[String], whose: Option<&str>) -> Row {
    let title = if name.trim().is_empty() { addresses.first().map_or("No Name", String::as_str) } else { name };
    let detail = match (addresses.first(), whose) {
        (Some(address), Some(whose)) => Some(format!("{address} · {whose}")),
        (Some(address), None) => Some(address.clone()),
        (None, whose) => whose.map(str::to_owned),
    };
    Row::new(format!("contact:{key}"), RowKind::Person, title).detail(detail).aliases(addresses.iter().cloned()).opens()
}

/// How many of a contact's addresses get verbs of their own in Go To: a few, since a list shows about seven
/// (rule 3).
const ADDRESSES_WITH_VERBS: usize = 2;

/// A contact's actions in the Contacts window (rule 3), Show Contact first as the window's own act, then Edit Contact:
/// with one address Show Mail, New Message and Copy Address; with several each of those for the first two, naming
/// the address; then New Event With… for the first address; with none, Show Contact and Edit Contact alone. Their IDs
/// are `act:` and the action's name, and the address after a colon for one of several.
pub fn contact_actions(addresses: &[String]) -> Vec<Row> {
    let mut rows = vec![
        Row::new("act:show-contact", RowKind::Command, "Show Contact").aliases(["card", "details", "open"]),
        Row::new("act:edit-contact", RowKind::Command, "Edit Contact").aliases(["change", "modify", "edit card"]),
    ];
    let several = addresses.len() > 1;
    for address in addresses.iter().take(ADDRESSES_WITH_VERBS) {
        for (verb, id, aliases) in [
            ("New Message", "new-message", ["write", "compose", "email"]),
            ("Show Mail", "show-mail", ["messages", "search", "conversations"]),
            ("Copy Address", "copy-address", ["clipboard", "", ""]),
        ] {
            let (row_id, title) = if several {
                (format!("act:{id}:{address}"), match id {
                    "new-message" => format!("New Message to {address}"),
                    "show-mail" => format!("Show Mail with {address}"),
                    _ => format!("Copy {address}"),
                })
            } else {
                (format!("act:{id}"), verb.to_owned())
            };
            rows.push(Row::new(row_id, RowKind::Command, title).aliases(aliases.into_iter().filter(|alias| !alias.is_empty())));
        }
    }
    if !addresses.is_empty() {
        rows.push(new_event_with());
    }
    rows
}

/// Go To's last row for what is typed (rule 11): "Search Mail for “…”", which hands the text to the search field and
/// lists the results there; `key` the search field's key. None for nothing typed. Its ID is `search:`.
pub fn search_row(typed: &str, key: Option<String>) -> Option<Row> {
    let words = typed.trim();
    (!words.is_empty()).then(|| Row::new("search:", RowKind::Search, format!("Search Mail for “{words}”")).key(key))
}

/// A calendar as Go To offers it in the Calendar window: its key (its account's and its own ID), its name, whose it
/// is in a list of several accounts, and whether it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarPlace {
    pub key: String,
    pub name: String,
    pub whose: Option<String>,
    pub shown: bool,
}

/// The Calendar window's rows for the calendars (rule 5: the way that applies, said): "Hide Work" for one shown,
/// "Show Work" for one hidden, and "Show Only Work" while it is not already the only one shown, and "Calendar Settings
/// for Work", which opens its settings (read-only ones included: they say why). Their IDs are `calendar-show:`,
/// `calendar-hide:`, `calendar-only:` and `calendar-settings:` and the calendar's key.
pub fn calendar_rows(calendars: &[CalendarPlace]) -> Vec<Row> {
    let shown = calendars.iter().filter(|calendar| calendar.shown).count();
    let mut rows = Vec::new();
    for calendar in calendars {
        let (way, title) = if calendar.shown { ("hide", "Hide") } else { ("show", "Show") };
        rows.push(
            Row::new(format!("calendar-{way}:{}", calendar.key), RowKind::Calendar, format!("{title} {}", calendar.name))
                .name(calendar.name.clone())
                .detail(calendar.whose.clone()),
        );
        if calendars.len() > 1 && !(calendar.shown && shown == 1) {
            rows.push(
                Row::new(format!("calendar-only:{}", calendar.key), RowKind::Calendar, format!("Show Only {}", calendar.name))
                    .name(calendar.name.clone())
                    .detail(calendar.whose.clone())
                    .aliases(["only", "just"]),
            );
        }
        rows.push(
            Row::new(format!("calendar-settings:{}", calendar.key), RowKind::Calendar, format!("Calendar Settings for {}", calendar.name))
                .name(calendar.name.clone())
                .detail(calendar.whose.clone())
                .aliases(["settings", "rename", "colour", "color", "description", "reminders", "event length", "info"]),
        );
    }
    rows
}

/// An event's row in Go To, from every window: its title, its time and calendar under it, and "›": Enter opens its
/// actions (rule 3). Its ID is `event:` and the event's key.
pub fn event_row(key: &str, title: &str, when: &str, calendar: &str) -> Row {
    let title = if title.trim().is_empty() { "(No Title)" } else { title };
    Row::new(format!("event:{key}"), RowKind::Event, title).detail(Some(format!("{when} · {calendar}"))).opens()
}

/// What an event's actions are decided over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventFacts {
    /// It has a meeting link.
    pub link: bool,
    /// The person was invited to it, with their answer so far; `None` when they were not.
    pub invited: Option<Option<crate::invitations::Answer>>,
    /// It was cancelled by its organizer: nothing is answered.
    pub cancelled: bool,
    /// The person can change it (its calendar is theirs to write to), so it can be duplicated.
    pub can_change: bool,
    /// It invites someone besides the person (an organiser or attendees), whom Email Attendees… writes to.
    pub attendees: bool,
    /// Its notes name the message it was made from (`cera_core::calendar::named_message`), which Show Message opens.
    pub from_message: bool,
}

/// An event's actions (rule 3): Open, which shows it in the Calendar window with its popover; Join Meeting when it
/// has a link; for an invitation, Accept, Maybe and Decline, each but the answer given (rule 10: Enter on it would
/// do nothing), and Show Invitation in Mail; Show Message for one made from a message; Email Attendees… where it
/// invites anyone (a composer to them all, the title as its subject); Duplicate where the calendar takes a copy. Their
/// IDs are `act:` and the action's name.
pub fn event_actions(facts: EventFacts) -> Vec<Row> {
    use crate::invitations::Answer;
    let mut rows = vec![Row::new("act:open-event", RowKind::Command, "Open").aliases(["show", "view", "details"])];
    if facts.link {
        rows.push(Row::new("act:join", RowKind::Command, "Join Meeting").aliases(["call", "video", "meet", "zoom"]));
    }
    if let Some(given) = facts.invited {
        if !facts.cancelled {
            for (answer, id, title, aliases) in [
                (Answer::Yes, "act:accept", "Accept", ["yes", "going", "attend"]),
                (Answer::Maybe, "act:maybe", "Maybe", ["tentative", "perhaps", "might"]),
                (Answer::No, "act:decline", "Decline", ["no", "not going", "reject"]),
            ] {
                if given != Some(answer) {
                    rows.push(Row::new(id, RowKind::Command, title).aliases(aliases));
                }
            }
        }
        rows.push(Row::new("act:show-invitation", RowKind::Command, "Show Invitation in Mail").aliases(["message", "mail", "email"]));
    }
    if facts.from_message {
        rows.push(Row::new("act:show-message", RowKind::Command, "Show Message").aliases(["mail", "email", "source"]));
    }
    if facts.attendees {
        rows.push(Row::new("act:email-attendees", RowKind::Command, "Email Attendees…").aliases(["write", "mail", "invitees"]));
    }
    // Rule 10: left out where the calendar cannot take a copy (a subscribed or a read-only one).
    if facts.can_change {
        rows.push(Row::new("act:duplicate", RowKind::Command, "Duplicate").aliases(["copy", "copy of", "again"]));
    }
    rows
}

/// How many of the rows have each label: the labels on each row (`rows`), counted per label, in the order first met.
pub fn label_counts<'a>(rows: impl IntoIterator<Item = &'a [u64]>) -> Vec<(u64, usize)> {
    let mut counts: Vec<(u64, usize)> = Vec::new();
    for labels in rows {
        for label in labels {
            match counts.iter_mut().find(|(known, _)| known == label) {
                Some((_, count)) => *count += 1,
                None => counts.push((*label, 1)),
            }
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(name: &str, have: usize) -> LabelTarget {
        LabelTarget {
            key: format!("label:{}", name.to_lowercase()),
            name: name.into(),
            color: None,
            have,
            each: vec![(0, 30), (1, 130)],
            make: Vec::new(),
            blocked: Vec::new(),
        }
    }

    fn shown(rows: &[Row]) -> Vec<(&str, Option<&str>)> {
        rows.iter().map(|row| (row.title.as_str(), row.detail.as_deref())).collect()
    }

    #[test]
    fn a_verb_with_an_opposite_shows_the_way_that_applies_adding_first() {
        assert_eq!(ways(Held { have: 0, of: 5 }), [(Way::Add, 5)], "none has it");
        assert_eq!(ways(Held { have: 5, of: 5 }), [(Way::Remove, 5)], "all have it");
        assert_eq!(ways(Held { have: 2, of: 5 }), [(Way::Add, 3), (Way::Remove, 2)], "some: both, adding first");
        assert!(ways(Held { have: 0, of: 0 }).is_empty(), "nothing selected");
        assert_eq!(toggled(Held { have: 2, of: 5 }), Way::Add, "the toggle key adds while any row lacks it");
        assert_eq!(toggled(Held { have: 5, of: 5 }), Way::Remove);
    }

    #[test]
    fn label_rows_say_which_way_and_how_many() {
        assert_eq!(shown(&label_rows(&[target("Travel", 0)], 1, &[])), [("Label As Travel", None)], "one row: no count");
        assert_eq!(shown(&label_rows(&[target("Travel", 1)], 1, &[])), [("Remove Label Travel", None)]);
        assert_eq!(shown(&label_rows(&[target("Travel", 0)], 3, &[])), [("Label As Travel", Some("adds to 3"))]);
        assert_eq!(shown(&label_rows(&[target("Travel", 3)], 3, &[])), [("Remove Label Travel", Some("removes from 3"))]);
        let some = label_rows(&[target("Travel", 2), target("Bills", 0)], 5, &[]);
        assert_eq!(
            shown(&some),
            [("Label As Travel", Some("adds to 3")), ("Remove Label Travel", Some("removes from 2")), ("Label As Bills", Some("adds to 5"))]
        );
        assert_eq!(label_pick(&some[1].id), Some((Way::Remove, "label:travel")));
        assert_eq!(label_pick(&some[0].id), Some((Way::Add, "label:travel")));
        assert!(some.iter().all(|row| row.verb && !row.opens && row.name.is_some()));
    }

    #[test]
    fn a_label_row_changes_that_label_alone_in_every_account() {
        let travel = target("Travel", 1);
        assert_eq!(
            label_change(&travel, Way::Add),
            [(0, LabelChange { add: vec![30], remove: vec![] }), (1, LabelChange { add: vec![130], remove: vec![] })]
        );
        assert_eq!(label_change(&travel, Way::Remove)[1].1, LabelChange { add: vec![], remove: vec![130] });
    }

    #[test]
    fn the_creation_row_shows_only_without_an_exact_match() {
        let names = ["Receipts", "Work"];
        let row = creation("Recipts", names, Creates::Folder).expect("no folder of that name");
        assert_eq!(row.title, "New Folder “Recipts”");
        assert_eq!(row.kind, RowKind::New);
        assert!(creation(" receipts ", names, Creates::Folder).is_none(), "an exact match, case and spaces aside");
        assert!(creation("  ", names, Creates::Label).is_none(), "nothing typed");
        assert_eq!(creation("Rec", names, Creates::Label).expect("a prefix is not a match").title, "New Label “Rec”");
    }

    #[test]
    fn a_person_opens_their_actions_and_the_window_s_own_comes_first() {
        let peter = person_row("Peter Berg", "peter@example.org");
        assert!(peter.opens, "a person has no one act people want most");
        assert_eq!(peter.detail.as_deref(), Some("peter@example.org"), "which Peter");
        assert_eq!(peter.spoken(None), "Peter Berg, peter@example.org, Person, opens a list");
        assert_eq!(person_row("", "a@example.org").title, "a@example.org");
        let actions = person_actions(Window::Mail, true);
        let titles: Vec<&str> = actions.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["Show Mail", "New Message", "Show Contact", "Edit Contact", "New Event With…", "Copy Address"]);
        assert!(actions.iter().all(|row| !row.opens && row.key.is_none()), "each does itself; none has a key that would do it");
        let stranger = person_actions(Window::Mail, false);
        let titles: Vec<&str> = stranger.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["Show Mail", "New Message", "Add to Contacts…", "New Event With…", "Copy Address"], "no card to show or edit: one to make");
    }

    #[test]
    fn a_contact_opens_their_actions_with_show_contact_first() {
        let anna = contact_row("u/7", "Anna Berg", &["anna@example.org".to_owned()], Some("Jane"));
        assert!(anna.opens && anna.id == "contact:u/7");
        assert_eq!(anna.detail.as_deref(), Some("anna@example.org · Jane"), "which Anna, in whose account");
        assert_eq!(anna.spoken(None), "Anna Berg, anna@example.org · Jane, Person, opens a list");
        assert_eq!(contact_row("u/8", "", &["x@example.org".to_owned()], None).title, "x@example.org");
        assert_eq!(contact_row("u/9", "", &[], None).title, "No Name");
        let titles = |addresses: &[&str]| {
            let addresses: Vec<String> = addresses.iter().map(|address| (*address).to_owned()).collect();
            contact_actions(&addresses).into_iter().map(|row| row.title).collect::<Vec<_>>()
        };
        assert_eq!(titles(&[]), ["Show Contact", "Edit Contact"]);
        assert_eq!(titles(&["a@example.org"]), ["Show Contact", "Edit Contact", "New Message", "Show Mail", "Copy Address", "New Event With…"]);
        let several = titles(&["a@example.org", "b@example.org", "c@example.org"]);
        assert_eq!(several.len(), 9, "about seven: the first two addresses get verbs, and Show Contact, Edit Contact and New Event With…");
        assert_eq!(several.last().map(String::as_str), Some("New Event With…"), "one, for the first address");
        assert_eq!(several[2], "New Message to a@example.org");
        assert!(several.iter().all(|title| !title.contains("c@example.org")));
    }

    #[test]
    fn places_say_go_to_and_moves_say_move_to() {
        let row = place_row("folder:1", "Receipts", Some(PlaceKind::Folder), None);
        assert_eq!((row.title.as_str(), row.kind, row.name.as_deref()), ("Go to Receipts", RowKind::Folder, Some("Receipts")));
        let target = Target {
            key: "folder:work/clients".into(),
            name: "Clients".into(),
            within: vec!["Work".into()],
            kind: PlaceKind::Folder,
            color: None,
            each: vec![(0, 21)],
            make: Vec::new(),
            blocked: Vec::new(),
        };
        let archive = Target {
            key: "archive".into(),
            name: "Archive".into(),
            within: vec![],
            kind: PlaceKind::Archive,
            color: None,
            each: vec![(0, 3)],
            make: Vec::new(),
            blocked: Vec::new(),
        };
        let rows = move_rows(&[target, archive], Platform::Linux, &[]);
        assert_eq!(shown(&rows), [("Move to Clients", Some("in Work")), ("Move to Archive", None)]);
        assert_eq!(rows[0].entry().kind, EntryKind::Command, "a verb, listed by `>`");
        assert_eq!((rows[0].key.as_deref(), rows[1].key.as_deref()), (None, Some("<Control>e")), "Archive's key does the same");
        assert!(search_row(" ", None).is_none());
        assert_eq!(search_row("anna", Some("<Control><Shift>k".into())).expect("a row").title, "Search Mail for “anna”");
    }

    #[test]
    fn a_move_or_label_an_account_lacks_says_where_it_is_made_or_why_it_waits() {
        use crate::pickers::Make;
        let accounts = ["Work".to_owned(), "Personal".to_owned()];
        let mut receipts = Target {
            key: "folder:shopping/receipts".into(),
            name: "Receipts".into(),
            within: vec!["Shopping".into()],
            kind: PlaceKind::Folder,
            color: None,
            each: vec![(0, 21)],
            make: vec![Make { account: 1, parent: None, path: vec!["Shopping".into(), "Receipts".into()] }],
            blocked: Vec::new(),
        };
        let rows = move_rows(std::slice::from_ref(&receipts), Platform::Linux, &accounts);
        assert_eq!(rows[0].title, "Move to Receipts", "the row stays the move");
        let note = rows[0].note.clone().expect("a note");
        assert_eq!((note.words.as_str(), note.held), ("new in Personal: Shopping/Receipts", false));
        assert_eq!(note.accounts, ["Personal"]);
        assert!(rows[0].spoken(None).contains("new in Personal"));

        receipts.make.clear();
        receipts.blocked = vec![(1, Blocked::AtLimit)];
        let rows = move_rows(&[receipts], Platform::Linux, &accounts);
        let note = rows[0].note.clone().expect("a note");
        assert_eq!((note.words.as_str(), note.held), ("Personal is at its folder limit", true));
        assert!(rows[0].is_held());

        let mut travel = target("Travel", 1);
        travel.make = vec![1];
        let rows = label_rows(&[travel], 2, &accounts);
        assert_eq!(rows[0].note.as_ref().map(|note| note.words.as_str()), Some("new in Personal"), "adding makes it");
        assert_eq!(rows[1].note, None, "taking it off makes nothing");

        let note = creation_note(&[0, 1], Creates::Label, &accounts).expect("held");
        assert_eq!((note.words.as_str(), note.held), ("Work and Personal are at their label limit", true));
        assert_eq!(creation_note(&[], Creates::Folder, &accounts), None);
    }

    #[test]
    fn calendar_rows_say_which_way_and_show_only_where_it_changes_something() {
        let place = |key: &str, name: &str, shown: bool| CalendarPlace { key: key.into(), name: name.into(), whose: None, shown };
        let rows = calendar_rows(&[place("a/work", "Work", true), place("a/home", "Home", false)]);
        let titles: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Hide Work", "Calendar Settings for Work", "Show Home", "Show Only Home", "Calendar Settings for Home"],
            "Work is already the only one shown"
        );
        assert_eq!(rows[1].id, "calendar-settings:a/work");
        assert_eq!(rows[0].id, "calendar-hide:a/work");
        assert!(rows.iter().all(|row| row.kind == RowKind::Calendar && !row.opens));
        let one = calendar_rows(&[place("a/work", "Work", true)]);
        assert_eq!(one.len(), 2, "one calendar: no Show Only");
    }

    #[test]
    fn an_event_opens_its_actions() {
        let row = event_row("u/c/e", "Lunch", "Fri 8 Jan, 12:30", "Work");
        assert!(row.opens);
        assert_eq!(row.detail.as_deref(), Some("Fri 8 Jan, 12:30 · Work"));
        assert_eq!(row.spoken(None), "Lunch, Fri 8 Jan, 12:30 · Work, Event, opens a list");
        let titles = |rows: Vec<Row>| rows.into_iter().map(|row| row.title).collect::<Vec<_>>();
        assert_eq!(titles(event_actions(EventFacts::default())), ["Open"]);
        assert_eq!(titles(event_actions(EventFacts { link: true, ..EventFacts::default() })), ["Open", "Join Meeting"]);
        let invited = EventFacts { invited: Some(None), ..EventFacts::default() };
        assert_eq!(titles(event_actions(invited)), ["Open", "Accept", "Maybe", "Decline", "Show Invitation in Mail"]);
        let accepted = EventFacts { invited: Some(Some(crate::invitations::Answer::Yes)), ..EventFacts::default() };
        assert_eq!(titles(event_actions(accepted)), ["Open", "Maybe", "Decline", "Show Invitation in Mail"], "the answer given is not offered again");
        let cancelled = EventFacts { cancelled: true, ..invited };
        let changeable = EventFacts { can_change: true, ..EventFacts::default() };
        assert_eq!(titles(event_actions(changeable)), ["Open", "Duplicate"], "a copy only where the calendar can take one");
        assert_eq!(titles(event_actions(cancelled)), ["Open", "Show Invitation in Mail"]);
        let from_mail = EventFacts { from_message: true, attendees: true, can_change: true, ..EventFacts::default() };
        assert_eq!(titles(event_actions(from_mail)), ["Open", "Show Message", "Email Attendees…", "Duplicate"]);
        let asked = EventFacts { attendees: true, ..invited };
        assert_eq!(titles(event_actions(asked)), ["Open", "Accept", "Maybe", "Decline", "Show Invitation in Mail", "Email Attendees…"]);
    }

    #[test]
    fn labels_are_counted_over_the_rows() {
        let rows: [&[u64]; 3] = [&[30, 31], &[30], &[]];
        assert_eq!(label_counts(rows), [(30, 2), (31, 1)]);
    }

    #[test]
    fn ways_cover_every_selection_state() {
        for of in [0, 1, 2, 50] {
            for have in 0..=of {
                let expected = match (have, of) {
                    (_, 0) => Vec::new(),
                    (0, _) => vec![(Way::Add, of)],
                    (have, _) if have == of => vec![(Way::Remove, of)],
                    _ => vec![(Way::Add, of - have), (Way::Remove, have)],
                };
                assert_eq!(ways(Held { have, of }), expected, "{have} of {of}");
            }
        }
    }

    #[test]
    fn label_rows_count_singular_and_plural_changes() {
        let one = label_rows(&[target("Travel", 1)], 2, &[]);
        assert_eq!(
            shown(&one),
            [("Label As Travel", Some("adds to 1")), ("Remove Label Travel", Some("removes from 1"))]
        );
        let many = label_rows(&[target("Travel", 25)], 50, &[]);
        assert_eq!(
            shown(&many),
            [("Label As Travel", Some("adds to 25")), ("Remove Label Travel", Some("removes from 25"))]
        );
        let one_selected = label_rows(&[target("Travel", 0)], 1, &[]);
        assert_eq!(shown(&one_selected), [("Label As Travel", None)]);
        assert!(label_rows(&[target("Travel", 0)], 0, &[]).is_empty());
    }

    #[test]
    fn calendar_rows_cover_one_several_and_mixed_calendars() {
        let place = |key: &str, name: &str, shown: bool| CalendarPlace {
            key: key.into(),
            name: name.into(),
            whose: None,
            shown,
        };
        let check = |calendars: &[CalendarPlace], expected: &[&str]| {
            let rows = calendar_rows(calendars);
            // Rule 5's rows only: each calendar's Calendar Settings row is not a verb with an opposite.
            let titles: Vec<&str> =
                rows.iter().map(|row| row.title.as_str()).filter(|title| title.starts_with("Hide ") || title.starts_with("Show ")).collect();
            assert_eq!(titles, expected.to_vec());
        };
        check(&[place("a/work", "Work", true)], &["Hide Work"]);
        check(
            &[place("a/work", "Work", true), place("a/home", "Home", true)],
            &["Hide Work", "Show Only Work", "Hide Home", "Show Only Home"],
        );
        check(
            &[place("a/work", "Work", false), place("a/home", "Home", false)],
            &["Show Work", "Show Only Work", "Show Home", "Show Only Home"],
        );
        check(
            &[place("a/work", "Work", true), place("a/home", "Home", false)],
            &["Hide Work", "Show Home", "Show Only Home"],
        );
        check(
            &[
                place("a/work", "Work", true),
                place("a/home", "Home", true),
                place("a/personal", "Personal", false),
            ],
            &[
                "Hide Work",
                "Show Only Work",
                "Hide Home",
                "Show Only Home",
                "Show Personal",
                "Show Only Personal",
            ],
        );
        assert!(calendar_rows(&[]).is_empty());
    }

    #[test]
    fn label_changes_make_every_account_match() {
        let travel = target("Travel", 1);
        let added = label_change(&travel, Way::Add);
        assert_eq!(added.len(), 2);
        assert_eq!(added[0].1.add, vec![30]);
        assert_eq!(added[1].1.add, vec![130]);
        assert!(added.iter().all(|(_, change)| change.remove.is_empty()));

        let removed = label_change(&travel, Way::Remove);
        assert_eq!(removed.len(), 2);
        assert_eq!(removed[0].1.remove, vec![30]);
        assert_eq!(removed[1].1.remove, vec![130]);
        assert!(removed.iter().all(|(_, change)| change.add.is_empty()));
    }
}

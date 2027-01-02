//! What Go To and every list on its engine show, row by row (DESIGN.md, "What Go To is for, and its rules"; Vox
//! Nubis's `docs/palette.md`, section 2): the one row type both apps draw, the rows a selection gives for a verb with
//! an opposite, the creation row's condition, and the last row that hands its text to the search
//! field. The windows draw these and rank them with `quickpick`; what a row says Enter does is decided here, so GNOME
//! and the Mac cannot disagree.
//!
//! **The test** for every row: from what is on the screen, can the person tell exactly what Enter will do, without
//! remembering anything done earlier in the list?

pub mod learned;
pub mod order;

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
    /// A time zone in the zone picker (`crate::zone_picker`): Enter chooses it.
    Zone,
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
            RowKind::Zone => "Time Zone",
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
    /// The act deletes (Move to Trash, Delete, Delete Forever, Remove, Discard: `crate::deleting`), so the apps draw it
    /// in their destructive look where it is drawn as a control; undone or not, it asks nothing by being so.
    pub deletes: bool,
    /// How many coarse tiers lower it ranks: a place with a move of the same name ranks below the move.
    pub rank_offset: u8,
    /// Said dimly at the row's end, before its kind: what else Enter does ("new in Work"), or why it does nothing.
    pub note: Option<Note>,
    /// About the thing in view (an open message, the event or contact selected): offered first, before anything is
    /// typed and within its match's tier (`cera_core::one_list`).
    pub in_view: bool,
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
        let id = id.into();
        let deletes = crate::deleting::deletes(&id);
        Row {
            id,
            title: title.into(),
            detail: None,
            kind,
            key: None,
            opens: false,
            verb: false,
            name: None,
            aliases: Vec::new(),
            destructive: false,
            deletes,
            rank_offset: 0,
            note: None,
            in_view: false,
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

    /// About the thing in view ([`Row::in_view`]).
    pub fn in_view(mut self) -> Self {
        self.in_view = true;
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

/// Go To's verbs on the rows selected (rule 4), as GNOME's window and the Mac's core both offer them: where the rows
/// can go, "Move to Receipts" (Archive, Trash and Spam are commands of their own, so their targets give no row here),
/// and the labels they can be given or have taken off, "Label As Travel", "Remove Label Travel", only once the labels
/// are counted (`labels`, with how many rows are selected): unread, a row could not say which way Enter goes. With
/// them the names a place of the same name must rank below ([`below_verbs`]): every target's and every label's.
pub fn selection_verbs(
    moves: Vec<Target>,
    labels: &[LabelTarget],
    counted: Option<usize>,
    platform: Platform,
    accounts: &[String],
) -> (Vec<Row>, Vec<String>) {
    let mut twins: Vec<String> = moves.iter().map(|target| fold_name(&target.name)).collect();
    twins.extend(labels.iter().map(|target| fold_name(&target.name)));
    let moves: Vec<Target> = moves.into_iter().filter(|target| !matches!(target.kind, PlaceKind::Archive | PlaceKind::Trash | PlaceKind::Spam)).collect();
    let mut verbs = move_rows(&moves, platform, accounts);
    if let Some(of) = counted {
        verbs.extend(label_rows(labels, of, accounts));
    }
    (verbs, twins)
}

/// The place rows, each whose name a verb has (`twins`, [`selection_verbs`]) ranked a coarse tier below it (rule 4: a
/// move, Archive, Move to Trash or a label first, then "Go to …").
pub fn below_verbs(places: Vec<Row>, twins: &[String]) -> Vec<Row> {
    places.into_iter().map(|row| if row.name.as_deref().is_some_and(|name| twins.contains(&fold_name(name))) { row.rank_offset(1) } else { row }).collect()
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

/// Go To's last row for what is typed (rule 11): "Search Mail for “…”", which hands the text to the search field and
/// lists the results there; `key` the search field's key. None for nothing typed. Its ID is `search:`.
pub fn search_row(typed: &str, key: Option<String>) -> Option<Row> {
    let words = typed.trim();
    (!words.is_empty()).then(|| Row::new("search:", RowKind::Search, format!("Search Mail for “{words}”")).key(key))
}

/// A calendar as Go To offers it in the Calendar window: its key (its account's and its own ID), its name, whose it
/// is in a list of several accounts, who shared it where another of its account has its name, and whether it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarPlace {
    pub key: String,
    pub name: String,
    pub whose: Option<String>,
    /// The one who shared it ("Anna Berg"), given only where it tells it from another calendar of the account of the
    /// same name ([`alike`]).
    pub shared_by: Option<String>,
    pub shown: bool,
}

impl CalendarPlace {
    /// The row's second line: the account in a list of several, then "Shared by Anna Berg" where it is given.
    pub fn detail(&self) -> Option<String> {
        let shared = self.shared_by.as_ref().map(|owner| format!("Shared by {owner}"));
        match (&self.whose, shared) {
            (Some(whose), Some(shared)) => Some(format!("{whose} · {shared}")),
            (Some(whose), None) => Some(whose.clone()),
            (None, shared) => shared,
        }
    }
}

/// Which of the calendars, each given as its account and its name, have the name of another of the same account
/// (without regard to case): the ones whose rows would otherwise look alike in Go To.
pub fn alike<'a>(calendars: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<bool> {
    let all: Vec<(&str, String)> = calendars.into_iter().map(|(account, name)| (account, name.trim().to_lowercase())).collect();
    all.iter().map(|one| all.iter().filter(|other| *other == one).count() > 1).collect()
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
                .detail(calendar.detail()),
        );
        if calendars.len() > 1 && !(calendar.shown && shown == 1) {
            rows.push(
                Row::new(format!("calendar-only:{}", calendar.key), RowKind::Calendar, format!("Show Only {}", calendar.name))
                    .name(calendar.name.clone())
                    .detail(calendar.detail())
                    .aliases(["only", "just"]),
            );
        }
        rows.push(
            Row::new(format!("calendar-settings:{}", calendar.key), RowKind::Calendar, format!("Calendar Settings for {}", calendar.name))
                .name(calendar.name.clone())
                .detail(calendar.detail())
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
        let place = |key: &str, name: &str, shown: bool| CalendarPlace { key: key.into(), name: name.into(), whose: None, shared_by: None, shown };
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

    /// Two calendars of one account with one name are told apart on the second line, by who shared the one that is
    /// not the person's own; calendars of one name in different accounts, or of different names, are not.
    #[test]
    fn calendars_of_one_name_in_one_account_say_who_shared_them() {
        assert_eq!(alike([("a", "Family"), ("a", "family "), ("a", "Work"), ("b", "Work")]), [true, true, false, false]);
        let shared = CalendarPlace { key: "a/2".into(), name: "Family".into(), whose: Some("Jane".into()), shared_by: Some("Anna Berg".into()), shown: true };
        let own = CalendarPlace { shared_by: None, key: "a/1".into(), ..shared.clone() };
        let rows = calendar_rows(&[own, shared]);
        let lines: Vec<Option<&str>> = rows.iter().map(|row| row.detail.as_deref()).collect();
        assert_eq!(lines[0], Some("Jane"));
        assert_eq!(lines[3], Some("Jane · Shared by Anna Berg"));
        assert!(rows[3..].iter().all(|row| row.detail.as_deref() == Some("Jane · Shared by Anna Berg")), "every row of the shared one says so");
        let alone = CalendarPlace { whose: None, ..rows_place() };
        assert_eq!(alone.detail().as_deref(), Some("Shared by Anna Berg"));
    }

    fn rows_place() -> CalendarPlace {
        CalendarPlace { key: "a/2".into(), name: "Family".into(), whose: None, shared_by: Some("Anna Berg".into()), shown: true }
    }

    #[test]
    fn calendar_rows_cover_one_several_and_mixed_calendars() {
        let place = |key: &str, name: &str, shown: bool| CalendarPlace {
            key: key.into(),
            name: name.into(),
            whose: None,
            shared_by: None,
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

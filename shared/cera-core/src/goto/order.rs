//! **Go To's order**, the same for every list on its engine and on both platforms (DESIGN.md, "What Go To is for, and
//! its rules", "What is in view comes first", rule 7): what shows for the text typed in one level. Before anything is
//! typed, the thing in view's few ([`crate::one_list::IN_VIEW_FIRST`]) and then what the level's [`Before`] says;
//! typed, the ranked matches, a row learned for the text first and the thing in view lifted one coarse tier
//! ([`crate::one_list::context_first`]); then the creation row (rule 9), a row read from the text (rule 8), and the
//! search row last (rule 11). A level whose field takes a time (Snooze's, `crate::snoozing::Level`) puts the rows read
//! from the text first ([`Of::reads_first`]), and beside them keeps only the rows whose words the text starts, so
//! "sun" read as Sunday does not drag in every row through the letters of "Snooze Until". Move to…'s first row before anything is typed, once it was used, says "Suggested".
//!
//! The rows are gathered as the level opens ([`Order::new`]) and ordered only by what is typed and what is learned
//! (rule 7): GNOME's windows and the Mac's core process both ask [`Order::rows`], and draw what it gives.

use std::collections::HashMap;
use std::time::SystemTime;

use quickpick::{Candidate, Hit, Query, Ranker};

use super::learned::Learned;
use super::{Creates, Note, Row, creation, search_row};

/// What shows before anything is typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Before {
    /// A picker's or a person's: every row, those used most lately first.
    All,
    /// Go To's top level: the rows whose IDs start with one of these, those used most lately first, then in the order
    /// given, at most this many (a contacts list has thousands, so it is never what shows first).
    With(&'static [&'static str], usize),
}

/// The creation row a level offers (rule 9): what it makes, the names it must not match, and its note where Enter
/// would do nothing (an account the selection touches at its plan's limit).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Create {
    pub creates: Creates,
    pub names: Vec<String>,
    pub note: Option<Note>,
}

impl Create {
    pub fn new(creates: Creates, names: Vec<String>) -> Self {
        Create { creates, names, note: None }
    }
}

/// A row as shown: the row, the word at its end (its kind's, or "Suggested"), and for a message the search field
/// found, where it was found ("Found on this computer", `cera_core::searching::Origin`), in its tooltip and spoken
/// with it: no mark on the row, since a row's marks say what Enter does (rule 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub row: Row,
    pub kind: &'static str,
    pub found: Option<&'static str>,
}

impl Shown {
    pub fn of(row: Row) -> Self {
        Shown { kind: row.kind.word(), row, found: None }
    }
}

/// A level as the core makes it (`crate::one_list`): its words, its rows, and how they show. The window keeps it with
/// what Enter does there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    /// What it is, for a screen reader and the card's title: "Go To", "Move to…", a person's name.
    pub title: String,
    pub placeholder: String,
    /// Which one it is about, shown at the top: a person's name and address (rule 3).
    pub header: Option<(String, String)>,
    pub rows: Vec<Row>,
    pub before: Before,
    pub create: Option<Create>,
    /// Go To's last row (rule 11), with the search field's key.
    pub search: Option<Option<String>>,
    pub suggest: bool,
}

impl List {
    /// A level of `rows` under `words`, every row shown before anything is typed, those used most lately first.
    pub fn new(words: crate::one_list::people::LevelWords, rows: Vec<Row>) -> Self {
        List { title: words.title, placeholder: words.placeholder, header: words.header, rows, before: Before::All, create: None, search: None, suggest: false }
    }

    /// What [`Order::rows`] orders, with what is learned in `learned`.
    pub fn of<'a>(&'a self, learned: &'a Learned) -> Of<'a> {
        Of { rows: &self.rows, before: self.before, create: self.create.as_ref(), reads: None, reads_first: false, search: self.search.as_ref(), suggest: self.suggest, learned }
    }
}

/// The rows read from the text typed, where it reads as something (rule 8): the Calendar's date row and "New Event
/// “…”", a snooze's typed time. Each says what the text was read as; text that reads as nothing gives none.
pub type Reads<'a> = &'a dyn Fn(&str) -> Vec<Row>;

/// What a level orders, borrowed from it.
#[derive(Clone, Copy)]
pub struct Of<'a> {
    /// The level's rows, as [`Order::new`] was given them.
    pub rows: &'a [Row],
    pub before: Before,
    /// The creation row (rule 9).
    pub create: Option<&'a Create>,
    /// The rows read from what is typed (rule 8), last before the search row.
    pub reads: Option<Reads<'a>>,
    /// The rows read come first, and where there are any, a row of the level beside them only where each word typed
    /// starts one of its title's words (a time field's level: Snooze's).
    pub reads_first: bool,
    /// Go To's last row (rule 11), with the search field's key.
    pub search: Option<&'a Option<String>>,
    /// Move to…: the first row before anything is typed, once it was used, is marked "Suggested".
    pub suggest: bool,
    pub learned: &'a Learned,
}

/// A level's rows, folded once for ranking as it opens.
pub struct Order {
    candidates: Vec<Candidate>,
    index: HashMap<String, usize>,
}

impl Order {
    pub fn new(rows: &[Row]) -> Self {
        let candidates = rows.iter().map(|row| Candidate::new(row.entry())).collect();
        let index = rows.iter().enumerate().map(|(at, row)| (row.id.clone(), at)).collect();
        Order { candidates, index }
    }

    /// The rows for `text`: before anything is typed what `before` says, else the ranked matches; then the creation
    /// row, the row read from the text, then Go To's search row.
    pub fn rows(&self, of: Of<'_>, text: &str) -> Vec<Shown> {
        let query = Query::parse(text);
        let in_view = |id: &str| self.index.get(id).is_some_and(|&at| of.rows[at].in_view);
        let hits: Vec<Hit> = of.learned.with(|store| {
            let ranker = Ranker::new(store, SystemTime::now());
            // The thing in view's few first, before anything is typed (`one_list`); typed, its rows come first within
            // their match's tier.
            let first: Vec<Hit> = if query.is_empty() {
                let near: Vec<Candidate> = self.candidates.iter().filter(|candidate| in_view(candidate.id())).cloned().collect();
                ranker.initial(&near, crate::one_list::IN_VIEW_FIRST)
            } else {
                Vec::new()
            };
            let rest = match (query.is_empty(), of.before) {
                (false, _) => crate::one_list::context_first(ranker.rank(&query, &self.candidates), in_view),
                (true, Before::All) => ranker.initial(&self.candidates, usize::MAX),
                (true, Before::With(prefixes, limit)) => {
                    let shown: Vec<Candidate> = self
                        .candidates
                        .iter()
                        .filter(|candidate| prefixes.iter().any(|prefix| candidate.id().starts_with(prefix)))
                        .cloned()
                        .collect();
                    ranker.initial(&shown, limit)
                }
            };
            let shown: Vec<String> = first.iter().map(|hit| hit.id().to_owned()).collect();
            first.into_iter().chain(rest.into_iter().filter(|hit| !shown.iter().any(|id| id == hit.id()))).collect()
        });
        let mut shown: Vec<Shown> =
            hits.iter().filter_map(|hit| self.index.get(hit.id())).map(|&at| Shown::of(of.rows[at].clone())).collect();
        if of.suggest
            && text.trim().is_empty()
            && let Some(first) = shown.first_mut()
            && of.learned.used(&first.row.id)
        {
            first.kind = "Suggested";
        }
        if let Some(create) = of.create
            && let Some(row) = creation(text, create.names.iter().map(String::as_str), create.creates)
        {
            shown.push(Shown::of(row.note(create.note.clone())));
        }
        if let Some(reads) = of.reads
            && !query.commands_only
        {
            let read: Vec<Shown> = reads(text).into_iter().map(Shown::of).collect();
            if of.reads_first && !read.is_empty() {
                let beside: Vec<Shown> = shown.into_iter().filter(|shown| words_start(text, &shown.row.title) && !read.iter().any(|known| known.row.id == shown.row.id)).collect();
                shown = read.into_iter().chain(beside).collect();
            } else {
                shown.extend(read);
            }
        }
        if let Some(key) = of.search
            && !query.commands_only
            && let Some(row) = search_row(text, key.clone())
        {
            shown.push(Shown::of(row));
        }
        shown
    }
}

/// Whether each word of `text` starts a word of `title`, in any case: "next week" starts "Snooze Until Next Week",
/// "sun" starts nothing in "Snooze Until Tomorrow".
fn words_start(text: &str, title: &str) -> bool {
    let words: Vec<String> = title.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_lowercase).collect();
    text.split_whitespace().map(str::to_lowercase).all(|typed| words.iter().any(|word| word.starts_with(&typed)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goto::RowKind;
    use crate::one_list::people::{BEFORE_KINDS, BEFORE_MOST};

    const BEFORE: Before = Before::With(BEFORE_KINDS, BEFORE_MOST);

    fn of<'a>(rows: &'a [Row], before: Before, learned: &'a Learned) -> Of<'a> {
        Of { rows, before, create: None, reads: None, reads_first: false, search: None, suggest: false, learned }
    }

    fn ids(shown: &[Shown]) -> Vec<&str> {
        shown.iter().map(|shown| shown.row.id.as_str()).collect()
    }

    /// The thing in view's few show first before anything is typed, then what shows there otherwise; typed, they come
    /// first within their match's tier, never above a better match (`one_list`).
    #[test]
    fn the_thing_in_view_comes_first() {
        let rows = vec![
            Row::new("place:inbox", RowKind::Mailbox, "Go to Inbox"),
            Row::new("place:archive", RowKind::Mailbox, "Go to Archive"),
            Row::new("cmd:reply", RowKind::Command, "Reply").in_view(),
            Row::new("cmd:archive", RowKind::Command, "Archive").in_view(),
            Row::new("person:arch@example.org", RowKind::Person, "Archie").opens(),
        ];
        let learned = Learned::none();
        let order = Order::new(&rows);
        let of = of(&rows, BEFORE, &learned);
        assert_eq!(ids(&order.rows(of, "")), ["cmd:reply", "cmd:archive", "place:inbox", "place:archive", "person:arch@example.org"]);
        assert_eq!(ids(&order.rows(of, "arch"))[0], "cmd:archive", "the message's Archive before the person and the place");
        assert_eq!(ids(&order.rows(of, "go to arch"))[0], "place:archive", "a better match stays above");
    }

    /// A row learned for the text comes first, before a better match; picked with nothing typed, it heads the list
    /// before anything is typed.
    #[test]
    fn what_is_learned_comes_first() {
        let folder = tempfile::tempdir().expect("a folder");
        let learned = Learned::shared(&folder.path().join("goto.json"));
        let rows = vec![
            Row::new("place:inbox", RowKind::Mailbox, "Go to Inbox"),
            Row::new("place:invoices", RowKind::Folder, "Go to Invoices"),
            Row::new("person:ina@example.org", RowKind::Person, "Ina").opens(),
        ];
        let order = Order::new(&rows);
        let of = of(&rows, BEFORE, &learned);
        assert_ne!(ids(&order.rows(of, "in"))[0], "place:invoices");
        learned.learn("place:invoices", "in").expect("kept");
        learned.learn("place:invoices", "in").expect("kept");
        assert_eq!(ids(&order.rows(of, "in"))[0], "place:invoices", "learned for the text");
        learned.learn("place:inbox", "").expect("kept");
        assert_eq!(ids(&order.rows(of, ""))[0], "place:inbox", "used lately heads the empty list");
    }

    /// The creation row and the search row come last, and a leading `>` (commands alone) leaves the search row out;
    /// Move to…'s first row says "Suggested" once it was used.
    #[test]
    fn the_creation_and_search_rows_come_last() {
        let rows = vec![Row::new("move:folder:1", RowKind::Folder, "Move to Receipts").verb()];
        let learned = Learned::none();
        let create = Create::new(Creates::Folder, vec!["Receipts".to_owned()]);
        let search = Some("⇧⌘K".to_owned());
        let order = Order::new(&rows);
        let of = Of { create: Some(&create), search: Some(&search), ..of(&rows, Before::All, &learned) };
        let titles: Vec<String> = order.rows(of, "rec").into_iter().map(|shown| shown.row.title).collect();
        assert_eq!(titles, ["Move to Receipts", "New Folder “rec”", "Search Mail for “rec”"]);
        let exact: Vec<String> = order.rows(of, "receipts").into_iter().map(|shown| shown.row.title).collect();
        assert_eq!(exact, ["Move to Receipts", "Search Mail for “receipts”"], "no creation row for a name that is there");
        assert!(order.rows(of, ">rec").iter().all(|shown| shown.row.kind != RowKind::Search));

        let folder = tempfile::tempdir().expect("a folder");
        let used = Learned::shared(&folder.path().join("pickers.json"));
        let suggesting = Of { suggest: true, learned: &used, ..of };
        assert_eq!(order.rows(suggesting, "")[0].kind, "Folder", "nothing used yet");
        used.learn("move:folder:1", "").expect("kept");
        assert_eq!(order.rows(suggesting, "")[0].kind, "Suggested");
    }

    /// A time field's level puts the rows read first, and beside them only rows whose words the text starts; where
    /// nothing is read, the rows match by name as everywhere.
    #[test]
    fn a_time_fields_reads_come_first() {
        let rows = vec![
            Row::new("snooze:tomorrow", RowKind::Command, "Snooze Until Tomorrow"),
            Row::new("snooze:next-week", RowKind::Command, "Snooze Until Next Week"),
            Row::new("snooze:this-weekend", RowKind::Command, "Snooze Until This Weekend"),
        ];
        let learned = Learned::none();
        let order = Order::new(&rows);
        let read = |text: &str| -> Vec<Row> {
            match text {
                "sun" => vec![Row::new("snooze:at:1", RowKind::Command, "Snooze Until Sun 3 January, 09:00")],
                "next week" => vec![rows[1].clone()],
                "week" => vec![Row::new("snooze:at:2", RowKind::Command, "Snooze Until Mon 4 January, 09:00")],
                _ => Vec::new(),
            }
        };
        let of = Of { reads: Some(&read), reads_first: true, ..of(&rows, Before::All, &learned) };
        assert_eq!(ids(&order.rows(of, "sun")), ["snooze:at:1"], "no row dragged in through the letters of Snooze Until");
        assert_eq!(ids(&order.rows(of, "next week")), ["snooze:next-week"], "a row read and named is one row");
        assert_eq!(ids(&order.rows(of, "week")), ["snooze:at:2", "snooze:next-week", "snooze:this-weekend"]);
        assert_eq!(ids(&order.rows(of, "tom")), ["snooze:tomorrow"], "nothing read: by name");
    }
}

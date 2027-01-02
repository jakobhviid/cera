//! The Contacts window's list (DESIGN.md, "The Contacts window"): every open account's contacts merged, sorted by first
//! name or surname, grouped under letter headings, and found by what is typed over names and addresses. None of it
//! asks Proton: it works over what [`OpenAccount::contacts`] read from the store, so a window reads again whenever
//! [`OpenAccount::watch_contacts`] rings.

use mail_stash::params;
use quickpick::fold;
use sqlite_watcher::watcher::TableObserver;

use crate::contacts::{ContactRow, NameParts};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// One account's contacts, as the list is made from them.
#[derive(Clone, Debug)]
pub struct Source {
    pub user_id: String,
    /// The account's label, shown on each of its contacts when two accounts or more are open.
    pub label: String,
    pub rows: Vec<ContactRow>,
    /// The main account this one holds copies of while copies are on ([`OpenAccount::in_area_of`]): then its `rows` are
    /// its own contacts alone (the copies are left out of the read), shown apart from the main account's, which is the
    /// one address book the window looks like (DESIGN.md, "Accounts", the bond).
    pub follows: Option<String>,
}

/// One contact in the merged list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub user_id: String,
    /// The SDK's local ID, which is the account's own.
    pub id: u64,
    /// The name as the card keeps it; empty for a contact with only an address.
    pub name: String,
    pub emails: Vec<String>,
    /// The account's label, with two accounts or more; with copies on, with two address books or more (a follower's
    /// contacts belong to none of them).
    pub whose: Option<String>,
}

impl Entry {
    /// The address an action on the contact acts on: the one asked for, else the contact's first. Read from the list's
    /// own addresses, so an action on a contact (Go To's New Message, Show Mail, Copy Address) needs no card and asks
    /// Proton nothing.
    pub fn address(&self, asked: Option<&str>) -> Option<String> {
        asked.map(str::to_owned).or_else(|| self.emails.first().cloned())
    }
}

/// Which name the list sorts by (DESIGN.md: "sort by first name or surname").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    FirstName,
    Surname,
}

/// How a name is written (DESIGN.md: "name order First Last or Last, First").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    FirstLast,
    LastFirst,
}

/// A name's first and last parts, which the list sorts by: the last name and the first and middle names of
/// [`NameParts::split`], so a title before the name or a degree after it ("Prof. Jane Doe, PhD") is neither; a name it
/// gives no last name for, by its words (the last word the surname, the rest the first names). One word is a first
/// name.
pub fn split_name(name: &str) -> (String, String) {
    let parts = NameParts::split(name);
    if !parts.last.is_empty() {
        let first = [parts.first.as_str(), parts.middle.as_str()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
        return (first, parts.last);
    }
    let words: Vec<&str> = name.split_whitespace().collect();
    match words.split_last() {
        Some((last, first)) if !first.is_empty() => (first.join(" "), (*last).to_owned()),
        Some((only, _)) => ((*only).to_owned(), String::new()),
        None => (String::new(), String::new()),
    }
}

impl Entry {
    /// Its key in a window: the account and the contact.
    pub fn key(&self) -> String {
        format!("{}/{}", self.user_id, self.id)
    }

    /// What the list calls it: the name in the style, else its first address, else "No Name".
    pub fn title(&self, style: Style) -> String {
        if self.name.trim().is_empty() {
            return self.emails.first().cloned().unwrap_or_else(|| "No Name".to_owned());
        }
        match style {
            Style::FirstLast => self.name.split_whitespace().collect::<Vec<_>>().join(" "),
            // The last name first, the title and the degree kept: "Doe, Prof. Jane, PhD".
            Style::LastFirst => {
                let parts = NameParts::split(&self.name);
                match split_name(&self.name) {
                    (first, last) if !last.is_empty() && !parts.last.is_empty() => {
                        let given = [parts.prefix.as_str(), first.as_str()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
                        let turned = if given.is_empty() { last } else { format!("{last}, {given}") };
                        if parts.suffix.is_empty() { turned } else { format!("{turned}, {}", parts.suffix) }
                    }
                    (first, last) if !last.is_empty() => format!("{last}, {first}"),
                    (first, _) => first,
                }
            }
        }
    }

    /// What the list sorts by: the name by the order, then the other part, else the address.
    fn sort_text(&self, order: Order) -> String {
        if self.name.trim().is_empty() {
            return self.emails.first().cloned().unwrap_or_default();
        }
        let (first, last) = split_name(&self.name);
        match order {
            Order::FirstName => format!("{first} {last}"),
            Order::Surname if last.is_empty() => first,
            Order::Surname => format!("{last} {first}"),
        }
    }

    /// The letter heading it goes under: the sort text's first letter, else "#".
    pub fn heading(&self, order: Order) -> String {
        heading_of(&self.sort_text(order))
    }
}

/// The contacts of `sources` in one list, in the sources' order; each knows its account's label when there are two
/// accounts or more. While a source follows another (copies are on) the window looks like one account: the accounts
/// that follow none are the address books, labelled only if there are several, and a follower's contacts are its own,
/// unlabelled, and listed apart ([`apart`]: never under All Contacts).
pub fn merge(sources: &[Source]) -> Vec<Entry> {
    let books = sources.iter().filter(|source| source.follows.is_none()).count();
    let several = if books < sources.len() { books > 1 } else { sources.len() > 1 };
    sources
        .iter()
        .flat_map(|source| {
            let labelled = several && source.follows.is_none();
            source.rows.iter().map(move |row| Entry {
                user_id: source.user_id.clone(),
                id: row.id,
                name: row.name.clone(),
                emails: row.emails.clone(),
                whose: labelled.then(|| source.label.clone()),
            })
        })
        .collect()
}

/// The accounts whose contacts are listed apart from All Contacts, by user ID: the followers while copies are on
/// (each is "Only in Work"). All Contacts lists every other entry of [`merge`].
pub fn apart(sources: &[Source]) -> Vec<String> {
    sources.iter().filter(|source| source.follows.is_some()).map(|source| source.user_id.clone()).collect()
}

/// One letter heading and its contacts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub heading: String,
    pub entries: Vec<Entry>,
}

/// The letter a text's first letter makes: Danish letters stand as their own (Æ, Ø, Å), other accents give their
/// letter's heading (É under E); no letter, "#".
fn heading_of(text: &str) -> String {
    let Some(first) = text.chars().find(|character| character.is_alphabetic()) else { return "#".to_owned() };
    if matches!(first.to_lowercase().next(), Some('æ' | 'ø' | 'å')) {
        return first.to_uppercase().collect();
    }
    let folded = fold::fold(&first.to_string()).as_string();
    folded.chars().next().filter(|letter| letter.is_alphabetic()).map_or_else(|| first.to_uppercase().collect(), |letter| letter.to_uppercase().collect())
}

/// A text's place in the order: its letters folded, Danish letters after z (æ, ø, å) as Denmark orders them, a text
/// with no letter first of all of its kind last.
fn collation(text: &str) -> (bool, Vec<u32>) {
    let letters_first = text.chars().find(|character| character.is_alphabetic()).is_some();
    let key = text
        .chars()
        .flat_map(char::to_lowercase)
        .map(|character| match character {
            'æ' => u32::from('z') + 1,
            'ø' => u32::from('z') + 2,
            'å' => u32::from('z') + 3,
            other => fold::fold(&other.to_string()).chars().first().map_or(u32::from(other), |folded| u32::from(*folded)),
        })
        .collect();
    (!letters_first, key)
}

/// Whether `entry` is found by `query`: every word typed is in its name or one of its addresses, folded as Go To folds
/// (case, accents, Danish letters typed plainly). Nothing typed finds every contact.
pub fn found(entry: &Entry, query: &str) -> bool {
    let words: Vec<String> = query.split_whitespace().map(|word| fold::fold(word).as_string()).collect();
    if words.is_empty() {
        return true;
    }
    let mut haystack = fold::fold(&entry.name).as_string();
    for email in &entry.emails {
        haystack.push(' ');
        haystack.push_str(&fold::fold(email).as_string());
    }
    words.iter().all(|word| haystack.contains(word.as_str()))
}

/// The list as the window shows it: `entries` that `query` finds, sorted by `order`, under their letter headings, a
/// heading with no letter ("#") last. A window keeps a [`Book`] instead, which folds and sorts once per read.
pub fn sections(entries: &[Entry], order: Order, query: &str) -> Vec<Section> {
    Book::new(entries.to_vec()).sections(order, query, |_| true)
}

/// One order of a book: each entry's place in `entries`, sorted, with its heading.
type Sorted = Vec<(usize, String)>;

/// What a [`Book`] has done since it was made, counted: a test holds a book to the work it promises (each text folded
/// once, each order sorted once, a keystroke only filtering) rather than to the time that work takes, which a loaded
/// machine changes (ARCHITECTURE.md, "Counting requests", the rule for tests that measure).
#[derive(Debug, Default)]
pub struct Work {
    folded: std::sync::atomic::AtomicUsize,
    sorts: std::sync::atomic::AtomicUsize,
    compared: std::sync::atomic::AtomicUsize,
    tested: std::sync::atomic::AtomicUsize,
}

/// A copy of a book's [`Work`] at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Done {
    /// Texts folded: each name and address once, when the book is made, and each word typed, for each keystroke.
    pub folded: usize,
    /// Orders sorted: each once, the first time it is asked.
    pub sorts: usize,
    /// Pairs of entries the sorts compared.
    pub compared: usize,
    /// Entries a keystroke's words were looked for in: every entry, once, for each keystroke.
    pub tested: usize,
}

impl Work {
    fn add(counter: &std::sync::atomic::AtomicUsize, by: usize) {
        counter.fetch_add(by, std::sync::atomic::Ordering::Relaxed);
    }

    fn get(counter: &std::sync::atomic::AtomicUsize) -> usize {
        counter.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// The merged list made ready to show (review-contacts-robustness.md, R8): each contact's name and addresses folded
/// once, and the list sorted once in each order the first time it is asked, so a keystroke only filters the folded
/// text; and each contact found by its key at once. Made from a read of the store, off the window's thread.
#[derive(Debug, Default)]
pub struct Book {
    entries: Vec<Entry>,
    /// Each entry's name and addresses folded, as what is typed is folded.
    haystacks: Vec<String>,
    by_first_name: std::sync::OnceLock<Sorted>,
    by_surname: std::sync::OnceLock<Sorted>,
    keys: std::collections::HashMap<String, usize>,
    /// The entries that are the person's own card ([`is_mine`]), listed first under [`MY_CARD`].
    mine: Vec<bool>,
    work: Work,
}

/// The heading over the person's own card at the top of the list, as Contacts.app shows it (DESIGN.md, the contact card,
/// "My Card").
pub const MY_CARD: &str = "My Card";

/// Whether a contact with `emails` is the person's own card: it holds an address of an open account. `own` are the
/// accounts' addresses as Proton compares them ([`crate::mail::canonical`], `OpenAccount::own_addresses`). Found from
/// the addresses alone, with no marking (D-0062).
pub fn is_mine(emails: &[String], own: &std::collections::HashSet<String>) -> bool {
    !own.is_empty() && emails.iter().any(|email| own.contains(&crate::mail::canonical(email)))
}

impl Book {
    pub fn new(entries: Vec<Entry>) -> Self {
        let work = Work::default();
        let haystacks = entries
            .iter()
            .map(|entry| {
                let mut haystack = fold::fold(&entry.name).as_string();
                for email in &entry.emails {
                    haystack.push(' ');
                    haystack.push_str(&fold::fold(email).as_string());
                }
                Work::add(&work.folded, 1 + entry.emails.len());
                haystack
            })
            .collect();
        let keys = entries.iter().enumerate().map(|(at, entry)| (entry.key(), at)).collect();
        let mine = vec![false; entries.len()];
        Self { entries, haystacks, by_first_name: Default::default(), by_surname: Default::default(), keys, mine, work }
    }

    /// The book with the person's own cards known: each contact holding one of `own` (the open accounts' addresses, as
    /// Proton compares them) is listed first, under [`MY_CARD`], and not again under its letter.
    #[must_use]
    pub fn with_own(mut self, own: &std::collections::HashSet<String>) -> Self {
        self.mine = self.entries.iter().map(|entry| is_mine(&entry.emails, own)).collect();
        self
    }

    /// Whether the contact with `key` is the person's own card.
    pub fn is_mine(&self, key: &str) -> bool {
        self.keys.get(key).is_some_and(|at| self.mine[*at])
    }

    /// What the book has done so far, counted ([`Work`]).
    pub fn done(&self) -> Done {
        Done {
            folded: Work::get(&self.work.folded),
            sorts: Work::get(&self.work.sorts),
            compared: Work::get(&self.work.compared),
            tested: Work::get(&self.work.tested),
        }
    }

    /// The contact of `user_id`'s account with this `name` and, where one was kept, this `address` among its addresses:
    /// how a window finds again a contact it kept from one run to the next, since the store's own IDs are numbered anew
    /// when Proton's refresh stores the contacts again. None when no contact is so (it is gone, or the account is).
    pub fn find_kept(&self, user_id: &str, name: &str, address: Option<&str>) -> Option<&Entry> {
        self.entries.iter().find(|entry| {
            entry.user_id == user_id && entry.name == name && address.is_none_or(|kept| entry.emails.iter().any(|email| email.eq_ignore_ascii_case(kept)))
        })
    }

    /// The contact with the key `key` ([`Entry::key`]).
    pub fn get(&self, key: &str) -> Option<&Entry> {
        self.keys.get(key).map(|at| &self.entries[*at])
    }

    fn sorted(&self, order: Order) -> &Sorted {
        let cell = match order {
            Order::FirstName => &self.by_first_name,
            Order::Surname => &self.by_surname,
        };
        cell.get_or_init(|| {
            Work::add(&self.work.sorts, 1);
            let mut keyed: Vec<(usize, (bool, Vec<u32>), String)> = self
                .entries
                .iter()
                .enumerate()
                .map(|(at, entry)| (at, collation(&entry.sort_text(order)), entry.heading(order)))
                .collect();
            keyed.sort_by(|(a, a_key, _), (b, b_key, _)| {
                Work::add(&self.work.compared, 1);
                let (a, b) = (&self.entries[*a], &self.entries[*b]);
                a_key.cmp(b_key).then_with(|| a.user_id.cmp(&b.user_id)).then(a.id.cmp(&b.id))
            });
            keyed.into_iter().map(|(at, _, heading)| (at, heading)).collect()
        })
    }

    /// The contacts `keep` keeps that `query` finds ([`found`]), sorted by `order`, under their letter headings, a
    /// heading with no letter ("#") last; the person's own cards first, under [`MY_CARD`] ([`Book::with_own`]).
    pub fn sections(&self, order: Order, query: &str, keep: impl Fn(&Entry) -> bool) -> Vec<Section> {
        let words: Vec<String> = query.split_whitespace().map(|word| fold::fold(word).as_string()).collect();
        Work::add(&self.work.folded, words.len());
        let shown = |at: usize| keep(&self.entries[at]) && words.iter().all(|word| self.haystacks[at].contains(word.as_str()));
        let mut sections: Vec<Section> = Vec::new();
        let mine: Vec<Entry> = self.sorted(order).iter().filter(|(at, _)| self.mine[*at] && shown(*at)).map(|(at, _)| self.entries[*at].clone()).collect();
        if !mine.is_empty() {
            sections.push(Section { heading: MY_CARD.to_owned(), entries: mine });
        }
        for (at, heading) in self.sorted(order) {
            Work::add(&self.work.tested, 1);
            let entry = &self.entries[*at];
            if self.mine[*at] || !shown(*at) {
                continue;
            }
            match sections.last_mut() {
                Some(last) if last.heading == *heading => last.entries.push(entry.clone()),
                _ => sections.push(Section { heading: heading.clone(), entries: vec![entry.clone()] }),
            }
        }
        sections
    }
}

impl From<Vec<Entry>> for Book {
    fn from(entries: Vec<Entry>) -> Self {
        Self::new(entries)
    }
}

impl std::ops::Deref for Book {
    type Target = [Entry];

    fn deref(&self) -> &[Entry] {
        &self.entries
    }
}

/// The contact with the address `address` (compared as mail compares: case aside), the first in the list's order.
pub fn with_address<'a>(entries: &'a [Entry], address: &str) -> Option<&'a Entry> {
    let wanted = address.trim().to_lowercase();
    entries.iter().find(|entry| entry.emails.iter().any(|email| email.trim().to_lowercase() == wanted))
}

/// The tables a contact and its groups are kept in: the SDK's list watch's two (`ContactListWatcher`), the cards, and
/// the groups (the group, and the links of its addresses and of its contacts), which the SDK's watch leaves out, so a
/// group made, renamed, recoloured or deleted on another device would show only when a contact next changed.
const TABLES: [&str; 7] = [
    "contacts",
    "contact_emails",
    "contact_cards",
    "contact_group",
    "contact_email_groups",
    "contact_contact_groups",
    super::picture::PICTURES,
];

struct ContactTables {
    ring: Box<dyn Fn() + Send + Sync>,
}

impl TableObserver for ContactTables {
    fn tables(&self) -> Vec<String> {
        TABLES.map(str::to_owned).to_vec()
    }

    fn on_tables_changed(&self, _: &std::collections::BTreeSet<String>) {
        (self.ring)();
    }
}

/// Rings when an account's contacts or groups change ([`OpenAccount::watch_contacts`]); a window then reads
/// [`OpenAccount::contacts`] again, from the store.
/// It rings too when the account's contacts area changes (`contacts::area::settle`: a bond's copies left out or shown
/// again), so every window reads the cards the area shows.
pub struct ContactsChanged(mail_stash::stash::WatcherHandle, tokio::sync::watch::Receiver<u64>);

impl ContactsChanged {
    /// Waits for the next change; changes in a burst ring once. `false` when the store's channel has closed (the
    /// store went away): nothing will ring again, and a loop that waits here must end, for a closed channel answers
    /// at once, every time, and the loop would spin.
    pub async fn next(&mut self) -> bool {
        tokio::select! {
            rang = rang(&self.0.receiver) => rang,
            Ok(()) = self.1.changed() => {
                self.1.borrow_and_update();
                true
            }
        }
    }
}

/// One wait on a watcher's channel: the next ring, with a burst's others taken with it; `false` once it is closed.
async fn rang(receiver: &flume::Receiver<()>) -> bool {
    if receiver.recv_async().await.is_err() {
        return false;
    }
    while receiver.try_recv().is_ok() {}
    true
}

impl OpenAccount {
    /// Watches the account's contacts, their addresses, their cards and their groups in the SDK's store: Proton's
    /// events (a contact or a group changed elsewhere, or Proton's refresh), Cera's own changes, the contacts' first
    /// sync and the cards' fill ([`OpenAccount::fill_contact_cards`], so the list shows each picture as its card, or
    /// the picture it names on the web, arrives) all ring it. It asks Proton nothing.
    pub async fn watch_contacts(&self) -> Result<ContactsChanged, MailError> {
        super::picture::tables(&mut self.context().user_stash().connection()).await?;
        let handle = self
            .context()
            .user_stash()
            .subscribe_to(|sender| {
                // A watch whose window went away has no one to tell.
                let ring = move || {
                    let _ = sender.send(());
                };
                Box::new(ContactTables { ring: Box::new(ring) }) as Box<dyn TableObserver>
            })
            .await
            .map_err(sdk)?;
        Ok(ContactsChanged(handle, self.area_held().subscribe()))
    }

    /// The contacts with an address in the group `group` (Proton's ID for it), as the store has them: no request.
    /// While the account follows a main account open beside it, Cera's copies are left out (`contacts::area`).
    pub async fn contact_group_members(&self, group: &str) -> Result<Vec<u64>, MailError> {
        let hidden = self.hidden_contacts().await?;
        let tether = self.context().user_stash().connection();
        let members: Vec<u64> = tether
            .query_values(
                "SELECT DISTINCT contact_emails.local_contact_id AS value FROM contact_email_groups \
                 JOIN contact_emails ON contact_emails.local_id = contact_email_groups.local_contact_email_id \
                 WHERE contact_email_groups.local_contact_group_id = (SELECT local_id FROM contact_group WHERE remote_id = ? LIMIT 1)",
                params![group.to_owned()],
            )
            .await
            .map_err(sdk)?;
        Ok(members.into_iter().filter(|id| !hidden.contains(id)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The SDK's watcher channel closing (its store dropped) answers every wait at once: `rang` says so, where the
    /// loops that wait on it would otherwise take each answer for a ring and spin.
    #[tokio::test]
    async fn a_closed_channel_ends_the_wait_and_a_burst_rings_once() {
        let (sender, receiver) = flume::unbounded();
        for _ in 0..3 {
            sender.send(()).expect("sent");
        }
        assert!(rang(&receiver).await, "a burst is one ring");
        assert!(receiver.try_recv().is_err(), "and the rest of it is taken");
        drop(sender);
        assert!(!rang(&receiver).await, "closed: no more rings");
        assert!(!rang(&receiver).await, "and it stays so");
    }

    fn row(id: u64, name: &str, emails: &[&str]) -> ContactRow {
        ContactRow { id, name: name.to_owned(), emails: emails.iter().map(|email| (*email).to_owned()).collect() }
    }

    fn source(user: &str, rows: Vec<ContactRow>) -> Source {
        Source { user_id: user.to_owned(), label: format!("{user}'s"), rows, follows: None }
    }

    fn names(sections: &[Section]) -> Vec<(String, Vec<String>)> {
        sections.iter().map(|section| (section.heading.clone(), section.entries.iter().map(|entry| entry.name.clone()).collect())).collect()
    }

    /// A contact kept from one run is found by its account, name and address, though Proton's refresh has numbered it anew.
    #[test]
    fn a_kept_contact_is_found_again_by_name_and_address_not_by_the_stores_number() {
        let before = Book::new(merge(&[source("a", vec![row(1, "Anna Berg", &["anna@example.org", "ab@work.test"]), row(2, "Bo", &[])])]));
        let kept = before.find_kept("a", "Anna Berg", Some("anna@example.org")).map(|entry| (entry.user_id.clone(), entry.name.clone(), entry.emails.first().cloned())).unwrap();
        let after = Book::new(merge(&[source("a", vec![row(41, "Bo", &[]), row(42, "Anna Berg", &["anna@example.org", "ab@work.test"])])]));
        assert_eq!(after.find_kept(&kept.0, &kept.1, kept.2.as_deref()).map(|entry| entry.id), Some(42), "numbered anew, the same contact");
        assert_eq!(after.find_kept("a", "Bo", None).map(|entry| entry.id), Some(41), "a contact with no address is found by its name");
        assert!(after.find_kept("a", "Anna Berg", Some("someone@else.test")).is_none(), "another address is another contact");
        assert!(after.find_kept("b", "Anna Berg", Some("anna@example.org")).is_none(), "another account's");
        assert!(after.find_kept("a", "Deleted Person", None).is_none(), "gone since");
    }

    /// The person's own card, a contact holding an address of an open account (as Proton compares them), is listed first
    /// under "My Card" and not again under its letter; it follows the search as every row does.
    #[test]
    fn my_card_is_first_under_its_heading_and_found_by_the_accounts_addresses() {
        let book = Book::new(merge(&[source("a", vec![row(1, "Anna Berg", &["anna@acme.example"]), row(2, "Jane Doe", &["Jane.Doe@proton.test"]), row(3, "Bo", &["bo@acme.example"])])]));
        let own: std::collections::HashSet<String> = [crate::mail::canonical("janedoe@proton.test")].into_iter().collect();
        assert_eq!(names(&book.sections(Order::FirstName, "", |_| true))[0].0, "A", "no own addresses known: no My Card");
        let book = book.with_own(&own);
        assert!(book.is_mine("a/2") && !book.is_mine("a/1"));
        assert_eq!(
            names(&book.sections(Order::FirstName, "", |_| true)),
            [("My Card".to_owned(), vec!["Jane Doe".to_owned()]), ("A".to_owned(), vec!["Anna Berg".to_owned()]), ("B".to_owned(), vec!["Bo".to_owned()])]
        );
        assert_eq!(names(&book.sections(Order::FirstName, "anna", |_| true)), [("A".to_owned(), vec!["Anna Berg".to_owned()])], "the search hides it too");
        assert_eq!(
            names(&book.sections(Order::FirstName, "@acme.example", |_| true)),
            [("A".to_owned(), vec!["Anna Berg".to_owned()]), ("B".to_owned(), vec!["Bo".to_owned()])],
            "Also at Their Organisation's search finds the domain's contacts"
        );
    }

    #[test]
    fn two_accounts_merge_with_their_label_and_one_has_none() {
        let a = source("a", vec![row(1, "Anna Berg", &["anna@example.org"])]);
        let b = source("b", vec![row(1, "Bo Christensen", &[])]);
        let merged = merge(&[a.clone(), b]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].whose.as_deref(), Some("a's"));
        assert_eq!(merged[1].key(), "b/1", "the same local ID in two accounts is two contacts");
        assert_eq!(merge(&[a])[0].whose, None, "one account: no label");
    }

    /// While Work holds copies of Private's contacts the list looks like one account: no label on a row, and Work's own
    /// contacts are listed apart. With two address books besides the follower, the books keep their labels.
    #[test]
    fn with_copies_on_the_list_looks_like_one_account_and_a_followers_own_contacts_are_apart() {
        let private = source("private", vec![row(1, "Anna Berg", &["anna@example.org"])]);
        let work = Source { follows: Some("private".to_owned()), ..source("work", vec![row(1, "Bo Christensen", &[]), row(2, "Cy Dam", &[])]) };
        let merged = merge(&[private.clone(), work.clone()]);
        assert!(merged.iter().all(|entry| entry.whose.is_none()), "no account on any row: {merged:?}");
        assert_eq!(merged.len(), 3, "a follower's own contacts are in the list, to be shown apart");
        assert_eq!(apart(&[private.clone(), work.clone()]), ["work"]);
        let home = source("home", vec![row(1, "Di Eg", &[])]);
        let three = merge(&[private.clone(), home.clone(), work.clone()]);
        assert_eq!(three[0].whose.as_deref(), Some("private's"), "two address books: labelled");
        assert_eq!(three[2].whose, None, "the follower's own, never labelled");
        assert!(apart(&[private.clone(), home]).is_empty(), "no copies: nothing apart");
        assert_eq!(merge(&[private, source("work", vec![row(1, "Bo Christensen", &[])])])[1].whose.as_deref(), Some("work's"), "no copies: as ever");
    }

    #[test]
    fn the_list_is_grouped_by_letter_and_sorted_by_the_order() {
        let entries = merge(&[source(
            "a",
            vec![
                row(1, "Anna Berg", &[]),
                row(2, "bo christensen", &[]),
                row(3, "Åse Dal", &[]),
                row(4, "Zoe Adler", &[]),
                row(5, "Ørsted", &[]),
                row(6, "Ægir Hansen", &[]),
                row(7, "+45 1234", &[]),
                row(8, "Éric Dahl", &[]),
            ],
        )]);
        let first = names(&sections(&entries, Order::FirstName, ""));
        let headings: Vec<&str> = first.iter().map(|(heading, _)| heading.as_str()).collect();
        assert_eq!(headings, ["A", "B", "E", "Z", "Æ", "Ø", "Å", "#"], "Danish letters after Z in Denmark's order, then #");
        assert_eq!(first[0].1, ["Anna Berg"]);
        let surname = names(&sections(&entries, Order::Surname, ""));
        let headings: Vec<&str> = surname.iter().map(|(heading, _)| heading.as_str()).collect();
        assert_eq!(headings, ["A", "B", "C", "D", "H", "Ø", "#"], "by surname");
        assert_eq!(surname[3].1, ["Éric Dahl", "Åse Dal"], "Dahl before Dal, whatever the accent on the first name");
    }

    #[test]
    fn a_name_is_written_in_the_style_and_a_contact_without_one_by_its_address() {
        let anna = merge(&[source("a", vec![row(1, "Anna Marie Berg", &[]), row(2, "Cher", &[]), row(3, "", &["x@example.org"]), row(4, " ", &[])])]);
        assert_eq!(anna[0].title(Style::FirstLast), "Anna Marie Berg");
        assert_eq!(anna[0].title(Style::LastFirst), "Berg, Anna Marie");
        let professor = Entry { name: "Prof. Jane Doe, PhD".to_owned(), ..anna[0].clone() };
        assert_eq!(professor.title(Style::LastFirst), "Doe, Prof. Jane, PhD", "the title and the degree kept");
        assert_eq!(professor.title(Style::FirstLast), "Prof. Jane Doe, PhD");
        assert_eq!(split_name("Prof. Jane Doe, PhD"), ("Jane".to_owned(), "Doe".to_owned()), "sorted by the name, not the title");
        assert_eq!(split_name("Jane Mary Doe"), ("Jane Mary".to_owned(), "Doe".to_owned()));
        assert_eq!(anna[1].title(Style::LastFirst), "Cher", "one word is a first name");
        assert_eq!(anna[2].title(Style::LastFirst), "x@example.org");
        assert_eq!(anna[3].title(Style::FirstLast), "No Name");
        assert_eq!(anna[2].heading(Order::Surname), "X", "a contact with only an address is filed by it");
    }

    #[test]
    fn typing_finds_names_and_addresses_with_danish_letters_plainly() {
        let entries = merge(&[source("a", vec![row(1, "Søren Åbo", &["soren@example.org"]), row(2, "Anna Berg", &["ab@work.example"])])]);
        let shown = |query: &str| names(&sections(&entries, Order::FirstName, query)).into_iter().flat_map(|(_, names)| names).collect::<Vec<_>>();
        assert_eq!(shown("").len(), 2);
        assert_eq!(shown("soren"), ["Søren Åbo"], "ø typed as o");
        assert_eq!(shown("aabo"), ["Søren Åbo"], "å typed as aa");
        assert_eq!(shown("berg anna"), ["Anna Berg"], "every word, in any order");
        assert_eq!(shown("work.example"), ["Anna Berg"], "addresses too");
        assert!(shown("berg søren").is_empty(), "every word must be found");
        assert!(shown("zzz").is_empty());
    }

    #[test]
    fn a_person_is_found_by_their_address_whatever_its_case() {
        let entries = merge(&[source("a", vec![row(1, "Anna", &["Anna@Example.org"])]), source("b", vec![row(1, "Other", &[])])]);
        assert_eq!(with_address(&entries, " anna@example.ORG ").map(Entry::key).as_deref(), Some("a/1"));
        assert!(with_address(&entries, "nobody@example.org").is_none());
    }
}

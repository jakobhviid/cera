//! The Contacts app's views (DESIGN.md, "The Contacts window"; docs/design/mac.md, 3.4): the sidebar, the list and
//! the card, each from the stores of the open accounts and nothing else. The stores are read once for every window
//! that has them open, again for the account whose contacts rang ([`Data`]); the list and the card are made from them
//! as the window asks, in the words GNOME's window uses (`contacts::page`, `contacts::sidebar`). Opening a view asks
//! Proton nothing; a card the store lacks is fetched once, when the person's selection has rested, as GNOME's is
//! (`Reads::SETTLE`), the person's own use of the contact.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use cera_wire::frame::Frame;
use cera_wire::messages::{Route, ViewId};
use cera_wire::views::{CardRow, ContactRow, ListOrder, NameStyle, Rows, SidebarRow, ViewChanges};
use tokio::sync::{mpsc, watch};

use super::Served;
use super::views::{Shared, feed, shared};
use crate::contacts::page::{self, Extras, LineKind};
use crate::contacts::sidebar;
use crate::contacts::{Book, CardRead, ContactGroupRow, ContactRow as StoredRow, ContactsChanged, Entry, Order, Source, Standing, Style};
use crate::core::OpenAccount;

/// How long a change to the contacts waits for more before the stores are read again.
const SETTLE: Duration = Duration::from_millis(50);

/// One open account's contacts and groups as the windows hold them.
#[derive(Debug)]
pub(super) struct Held {
    user_id: String,
    label: String,
    /// The plan allows contact groups.
    paid: bool,
    groups: Vec<ContactGroupRow>,
    rows: Vec<StoredRow>,
    /// The contacts in each group, by the group's key in the sidebar.
    members: HashMap<String, HashSet<u64>>,
    /// The main account this one holds copies of while copies are on (`OpenAccount::in_area_of`): `rows` are then its
    /// own contacts alone, listed apart as "Only in Work".
    follows: Option<String>,
    /// The follower's first copy is under way.
    copying: bool,
    /// The account's own addresses, as Proton compares them: a contact holding one is My Card.
    own: Vec<String>,
}

/// Every open account's contacts, merged, and each group's members.
#[derive(Debug, Default)]
pub(super) struct Data {
    held: Vec<Held>,
    book: Book,
}

impl Data {
    fn new(held: Vec<Held>) -> Self {
        let sources: Vec<Source> = held.iter().map(|held| Source { user_id: held.user_id.clone(), label: held.label.clone(), rows: held.rows.clone(), follows: held.follows.clone() }).collect();
        // The person's own card, a contact holding an address of an open account, first under "My Card".
        let own: HashSet<String> = held.iter().flat_map(|held| held.own.iter().cloned()).collect();
        Self { book: Book::new(crate::contacts::merge(&sources)).with_own(&own), held }
    }

    /// No account's contacts are read yet.
    pub(super) fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// The routes that put the Contacts window back at `place`: the group if its account still has it, then the contact
    /// if it is still there (found again by its name and address, since the store numbers contacts anew).
    pub(super) fn restore(&self, place: &crate::windows::ContactsPlace) -> Vec<cera_wire::messages::Route> {
        use cera_wire::messages::Route;
        let mut routes = Vec::new();
        if let Some(group) = &place.group
            && self.held.iter().any(|held| held.user_id == group.account && held.groups.iter().any(|known| known.id == group.id))
        {
            routes.push(Route::ShowPlace { key: sidebar::group_key(&group.account, &group.id) });
        }
        if let Some(at) = &place.contact
            && let Some(entry) = self.book.find_kept(&at.account, &at.name, at.address.as_deref())
        {
            routes.push(Route::ShowContact { card: entry.key(), edit: false });
        }
        routes
    }

    /// The contact with `key` (`Entry::key`).
    pub(super) fn entry(&self, key: &str) -> Option<&Entry> {
        self.book.get(key)
    }

    /// Every account's sets of duplicates (`contacts::duplicates`), the account's label with two accounts or more: from
    /// what the stores hold, no request.
    pub(super) fn duplicate_sets(&self) -> Vec<cera_wire::messages::DuplicateSet> {
        let several = self.held.len() > 1;
        let mut found = Vec::new();
        for held in &self.held {
            for set in crate::contacts::duplicates(&held.rows) {
                let named: Vec<(u64, String)> = set.iter().map(|id| (*id, crate::contacts::words::name_of(&held.rows, *id))).collect();
                found.push(cera_wire::messages::DuplicateSet {
                    keys: set.iter().map(|id| format!("{}/{id}", held.user_id)).collect(),
                    name: named.first().map(|(_, name)| name.clone()).unwrap_or_default(),
                    others: crate::contacts::words::others_line(&named),
                    whose: several.then(|| held.label.clone()),
                });
            }
        }
        found
    }

    /// A contact's name by its key, its first address where it has none: as a set of duplicates names it.
    pub(super) fn name_of(&self, key: &str) -> String {
        let Some((user, id)) = key.rsplit_once('/') else { return String::new() };
        let Ok(id) = id.parse::<u64>() else { return String::new() };
        self.held.iter().find(|held| held.user_id == user).map(|held| crate::contacts::words::name_of(&held.rows, id)).unwrap_or_default()
    }

    /// How many sets of duplicates there are, for the list's banner.
    fn duplicate_count(&self) -> usize {
        self.held.iter().map(|held| crate::contacts::duplicates(&held.rows).len()).sum()
    }

    /// Whether the account `user_id`'s plan has contact groups and it has one, and the name of the group `place` (its
    /// key) where `place` is a group of that plan.
    pub(super) fn grouping(&self, user_id: &str) -> bool {
        self.held.iter().any(|held| held.user_id == user_id && held.paid && !held.groups.is_empty())
    }

    /// An open account's plan has groups, so one can be made.
    pub(super) fn can_make_groups(&self) -> bool {
        self.held.iter().any(|held| held.paid)
    }

    /// The name of the group the list shows at `place`, where its account's plan allows changing it.
    pub(super) fn group_named(&self, place: &str) -> Option<String> {
        let rest = place.strip_prefix("group:")?;
        self.held.iter().filter(|held| held.paid).find_map(|held| {
            let id = rest.strip_prefix(held.user_id.as_str())?.strip_prefix('/')?;
            held.groups.iter().find(|group| group.id == id).map(|group| group.name.clone())
        })
    }

    fn accounts(&self) -> Vec<sidebar::Account<'_>> {
        self.held
            .iter()
            .map(|held| sidebar::Account {
                user_id: &held.user_id,
                label: &held.label,
                paid: held.paid,
                groups: &held.groups,
                follows: held.follows.as_deref(),
                own: held.rows.len(),
                copying: held.copying,
            })
            .collect()
    }

    /// Whether the account `user_id` holds copies of another's now (copies are on): its contacts are "Only in Work".
    pub(super) fn follows(&self, user_id: &str) -> bool {
        self.held.iter().any(|held| held.user_id == user_id && held.follows.is_some())
    }

    /// The name of the group `id` of the account `user_id`.
    pub(super) fn group_name(&self, user_id: &str, id: &str) -> Option<String> {
        self.held.iter().find(|held| held.user_id == user_id)?.groups.iter().find(|group| group.id == id).map(|group| group.name.clone())
    }

    /// The follower the place `only:<account>` lists, where it is one.
    fn only_in(&self, place: &str) -> Option<&Held> {
        let user = place.strip_prefix("only:")?;
        self.held.iter().find(|held| held.user_id == user && held.follows.is_some())
    }

    /// What a list row's menu is made from with the contacts `keys` chosen (`contacts::window::row_menu`).
    pub(super) fn chosen(&self, keys: &[String]) -> crate::contacts::window::Chosen {
        let entries: Vec<&Entry> = keys.iter().filter_map(|key| self.book.get(key)).collect();
        let one_account = entries.first().map(|first| first.user_id.as_str()).filter(|first| entries.iter().all(|entry| entry.user_id == *first));
        crate::contacts::window::Chosen {
            count: entries.len(),
            addressed: entries.len() == 1 && entries.iter().all(|entry| !entry.emails.is_empty()),
            can_group: one_account.is_some_and(|user| self.grouping(user)),
            mergeable: entries.len() > 1 && one_account.is_some(),
        }
    }

    /// The account's label, and the name of its group `key` names and whether the plan allows groups, for a drop on the
    /// sidebar's row `key` (`account:<account>` or `group:<account>/<id>`): its account and the target the drop rule reads.
    pub(super) fn drop_target(&self, key: &str) -> Option<(String, Option<String>, crate::drag::CardsOnto)> {
        if let Some(user) = key.strip_prefix("account:") {
            let held = self.held.iter().find(|held| held.user_id == user)?;
            return Some((held.user_id.clone(), None, crate::drag::CardsOnto { account: held.label.clone(), group: None }));
        }
        let rest = key.strip_prefix("group:")?;
        self.held.iter().find_map(|held| {
            let id = rest.strip_prefix(held.user_id.as_str())?.strip_prefix('/')?;
            let group = held.groups.iter().find(|group| group.id == id)?;
            Some((held.user_id.clone(), Some(group.id.clone()), crate::drag::CardsOnto { account: held.label.clone(), group: Some((group.name.clone(), held.paid)) }))
        })
    }
}

/// One account's contacts read from its store: no request.
async fn read_account(user_id: &str, label: &str, open: &OpenAccount) -> Held {
    let rows = open.contacts().await.unwrap_or_default();
    let groups = open.contact_groups().await.unwrap_or_default();
    let paid = open.can_edit_contact_groups().await.unwrap_or(false);
    let mut members = HashMap::new();
    for group in &groups {
        if let Ok(ids) = open.contact_group_members(&group.id).await {
            members.insert(sidebar::group_key(user_id, &group.id), ids.into_iter().collect());
        }
    }
    // Whether copies are on (from the store), and whether the first is under way, as GNOME's window reads them.
    let follows = open.in_area_of();
    let copying = follows.is_some()
        && matches!(crate::contacts::bond::standing(open).await, Ok(crate::contacts::bond::Standing::Follows { phase, .. }) if phase != crate::contacts::bond::Phase::Following);
    let own = open.own_addresses().await.unwrap_or_default();
    Held { user_id: user_id.to_owned(), label: label.to_owned(), paid, groups, rows, members, follows, copying, own }
}

/// Keeps the contacts current from the stores: read when an account comes or goes, and, for the account whose store
/// rang, again a moment after its changes.
async fn keep(mut accounts: watch::Receiver<Arc<Vec<Served>>>, sender: watch::Sender<Arc<Data>>) {
    loop {
        let served = Arc::clone(&accounts.borrow_and_update());
        let mut open: Vec<(&Served, Arc<OpenAccount>)> = Vec::new();
        for served in served.iter() {
            if let Some(account) = &served.open {
                open.push((served, Arc::clone(account)));
            }
        }
        let mut rings: Vec<ContactsChanged> = Vec::new();
        for (served, account) in &open {
            match account.watch_contacts().await {
                Ok(ring) => rings.push(ring),
                Err(error) => {
                    tracing::warn!(%error, account = %served.account.user_id, "an account's contacts cannot be watched");
                    // A watch that is not there never rings: nothing is waited for from it.
                }
            }
        }
        let mut held: Vec<Held> = Vec::new();
        for (served, account) in &open {
            held.push(read_account(&served.account.user_id, &served.label, account).await);
        }
        sender.send_replace(Arc::new(Data::new(held)));
        if rings.len() != open.len() {
            // Without a ring for each account the indices below would mean other accounts: wait for the accounts alone.
            if accounts.changed().await.is_err() {
                return;
            }
            continue;
        }
        loop {
            let rung = async {
                if rings.is_empty() {
                    std::future::pending::<usize>().await
                } else {
                    let waits = rings.iter_mut().enumerate().map(|(at, ring)| Box::pin(async move { (at, ring.next().await) }));
                    let ((at, alive), _, _) = futures::future::select_all(waits).await;
                    if alive { at } else { usize::MAX }
                }
            };
            tokio::select! {
                changed = accounts.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    break;
                }
                at = rung => {
                    // A store that closed has nothing more to say: the accounts are read again when they change.
                    let Some((served, account)) = open.get(at) else {
                        if accounts.changed().await.is_err() {
                            return;
                        }
                        break;
                    };
                    tokio::time::sleep(SETTLE).await;
                    let now = read_account(&served.account.user_id, &served.label, account).await;
                    let before = sender.borrow().clone();
                    let mut held: Vec<Held> = Vec::new();
                    for old in before.held.iter() {
                        if old.user_id == now.user_id {
                            continue;
                        }
                        held.push(Held {
                            user_id: old.user_id.clone(),
                            label: old.label.clone(),
                            paid: old.paid,
                            groups: old.groups.clone(),
                            rows: old.rows.clone(),
                            members: old.members.clone(),
                            follows: old.follows.clone(),
                            copying: old.copying,
                            own: old.own.clone(),
                        });
                    }
                    held.push(now);
                    // The accounts in the order they are served.
                    let order: Vec<&str> = open.iter().map(|(served, _)| served.account.user_id.as_str()).collect();
                    held.sort_by_key(|held| order.iter().position(|user| *user == held.user_id).unwrap_or(usize::MAX));
                    sender.send_replace(Arc::new(Data::new(held)));
                }
            }
        }
    }
}

impl super::views::Views {
    /// The contacts as the windows hold them now; none while no window has them open.
    pub(super) fn contacts_now(&self) -> Option<Arc<Data>> {
        let shared = self.contacts.lock().unwrap_or_else(std::sync::PoisonError::into_inner).upgrade()?;
        let data = shared.current.borrow().clone();
        Some(data)
    }

    pub(super) fn contacts(&self, accounts: &watch::Sender<Arc<Vec<Served>>>) -> Arc<Shared<Arc<Data>>> {
        let accounts = accounts.subscribe();
        shared(&self.contacts, Arc::new(Data::default()), move |sender| tokio::spawn(keep(accounts, sender)))
    }
}

/// The sidebar's rows now.
fn sidebar_rows(data: &Data) -> Vec<SidebarRow> {
    sidebar::lines(&data.accounts())
        .into_iter()
        .enumerate()
        .map(|(at, line)| match line {
            sidebar::Line::All => SidebarRow {
                key: "all".into(),
                kind: "all".into(),
                name: "All Contacts".into(),
                count: None,
                account: None,
                colour: None,
                menu: Vec::new(),
                settings: None,
                // Whether the sidebar shows at first, as the accounts are (D-0076): the window keeps what the person chooses.
                open_at_first: Some(sidebar::starts_open(data.held.iter().map(|held| held.follows.is_some()))),
            },
            sidebar::Line::Heading(name) => SidebarRow { key: format!("heading:{at}"), kind: "heading".into(), name, count: None, account: None, colour: None, menu: Vec::new(), settings: None, open_at_first: None },
            sidebar::Line::AccountHeading { text, user_id } => {
                SidebarRow { key: format!("account:{user_id}"), kind: "account".into(), name: text, count: None, account: Some(user_id), colour: None, menu: Vec::new(), settings: None, open_at_first: None }
            }
            sidebar::Line::Note(name) => SidebarRow { key: format!("note:{at}"), kind: "note".into(), name: name.into(), count: None, account: None, colour: None, menu: Vec::new(), settings: None, open_at_first: None },
            sidebar::Line::Group { key, name, color, members } => {
                let account = data.held.iter().find(|held| key.strip_prefix("group:").and_then(|rest| rest.strip_prefix(held.user_id.as_str())).is_some_and(|rest| rest.starts_with('/')));
                SidebarRow {
                    key,
                    kind: "group".into(),
                    name,
                    count: Some(members as u64),
                    account: account.map(|held| held.user_id.clone()),
                    colour: Some(color),
                    menu: crate::contacts::window::commands(&crate::contacts::window::group_menu()),
                    settings: None,
                open_at_first: None,
                }
            }
            sidebar::Line::NewGroup(user_id) => {
                SidebarRow { key: format!("new-group:{user_id}"), kind: "new-group".into(), name: crate::contacts::window::NEW_GROUP.into(), count: None, account: Some(user_id), colour: None, menu: Vec::new(), settings: None, open_at_first: None }
            }
            // Only while copies are on: a follower's own contacts, and the foot line that opens Settings at Copy Contacts To.
            sidebar::Line::OnlyIn { key, text, user_id, count } => {
                SidebarRow { key, kind: "only-in".into(), name: text, count: Some(count as u64), account: Some(user_id), colour: None, menu: Vec::new(), settings: None, open_at_first: None }
            }
            sidebar::Line::Copies(name) => SidebarRow {
                key: format!("copies:{at}"),
                kind: "copies".into(),
                name,
                count: None,
                account: None,
                colour: None,
                menu: Vec::new(),
                settings: crate::settings_page::go_to_target("set:copy-contacts-to"),
                open_at_first: None,
            },
        })
        .collect()
}

/// A list row's menu as the Mac draws it (`contacts::window::row_menu`): Show Mail only where the Mac serves it
/// (`mac_menus::CARD_ACTS`), as the card's buttons.
pub(super) fn row_commands(chosen: &crate::contacts::window::Chosen) -> Vec<String> {
    let served = crate::mac_menus::CARD_ACTS.contains(&"show-mail");
    let menu: Vec<Vec<crate::contacts::window::Item>> = crate::contacts::window::row_menu(chosen)
        .into_iter()
        .map(|group| group.into_iter().filter(|item| served || *item != crate::contacts::window::SHOW_MAIL).collect::<Vec<_>>())
        .filter(|group| !group.is_empty())
        .collect();
    crate::contacts::window::commands(&menu)
}

/// The list's rows for `place` (`all` or a group's key) and `find`, under their letter headings; one note row, in the
/// words of an empty list, where none is shown.
fn list_rows(data: &Data, place: &str, find: &str, order: ListOrder, style: NameStyle) -> Vec<ContactRow> {
    let order = match order {
        ListOrder::FirstName => Order::FirstName,
        ListOrder::Surname => Order::Surname,
    };
    let style = match style {
        NameStyle::FirstLast => Style::FirstLast,
        NameStyle::LastFirst => Style::LastFirst,
    };
    let group = data.held.iter().find_map(|held| held.members.get(place).map(|members| (held.user_id.as_str(), members)));
    let only = data.only_in(place);
    let in_group = place != "all";
    // A follower's own contacts are listed apart ("Only in Work"), never under All Contacts.
    let apart: HashSet<&str> = data.held.iter().filter(|held| held.follows.is_some()).map(|held| held.user_id.as_str()).collect();
    let keep = |entry: &Entry| match (group, only) {
        (Some((user, members)), _) => entry.user_id == user && members.contains(&entry.id),
        (None, Some(follower)) => entry.user_id == follower.user_id,
        // A group that is gone lists nothing; the window is told by the sidebar.
        (None, None) => !in_group && !apart.contains(entry.user_id.as_str()),
    };
    let mut rows = Vec::new();
    // "Only in Work"'s notice over its list, whose Bring In and Delete… act on the contacts selected.
    if let Some(follower) = only {
        let main = follower.follows.as_deref().and_then(|main| data.held.iter().find(|held| held.user_id == main)).map(|held| held.label.as_str()).unwrap_or_default();
        let words = crate::contacts::bond::say::only_in_note(main, &follower.label);
        rows.push(ContactRow {
            key: "only-in".into(),
            kind: "only-in".into(),
            account: follower.user_id.clone(),
            id: 0,
            heading: String::new(),
            title: words.clone(),
            detail: None,
            whose: None,
            spoken: words,
            initials: None,
            menu: Vec::new(),
        });
    }
    // The banner atop All Contacts, read from the stores (GNOME's "Possible duplicates").
    let sets = data.duplicate_count();
    if sets > 0 && !in_group && find.trim().is_empty() {
        rows.push(ContactRow {
            key: "duplicates".into(),
            kind: "duplicates".into(),
            account: String::new(),
            id: 0,
            heading: String::new(),
            title: crate::contacts::words::banner(sets),
            detail: None,
            whose: None,
            spoken: crate::contacts::words::banner(sets),
            initials: None,
            menu: Vec::new(),
        });
    }
    for section in data.book.sections(order, find, keep) {
        for entry in section.entries {
            let title = entry.title(style);
            let detail = (!entry.name.trim().is_empty()).then(|| entry.emails.first().cloned()).flatten();
            let spoken = [Some(title.as_str()), detail.as_deref(), entry.whose.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(", ");
            rows.push(ContactRow {
                key: entry.key(),
                kind: "contact".into(),
                account: entry.user_id.clone(),
                id: entry.id,
                heading: section.heading.clone(),
                title,
                detail,
                whose: entry.whose.clone(),
                spoken,
                initials: Some(crate::initials::initials(&crate::initials::avatar_name(&entry.title(Style::FirstLast)))),
                menu: row_commands(&data.chosen(std::slice::from_ref(&entry.key()))),
            });
        }
    }
    if !rows.iter().any(|row| row.kind == "contact") {
        rows.clear();
        let (title, words) = sidebar::empty_words(!find.trim().is_empty(), in_group);
        rows.push(ContactRow {
            key: "note".into(),
            kind: "note".into(),
            account: String::new(),
            id: 0,
            heading: String::new(),
            title: title.into(),
            detail: Some(words.into()),
            whose: None,
            spoken: format!("{title}. {words}"),
            initials: None,
            menu: Vec::new(),
        });
    }
    rows
}

pub(super) async fn sidebar(inner: Arc<super::Inner>, view: ViewId, out: mpsc::Sender<Frame>) {
    let open = inner.views.contacts(&inner.accounts);
    let current = open.current.clone();
    feed(view, current, |data| Some(sidebar_rows(data)), Rows::ContactsSidebar, ViewChanges::ContactsSidebar, out).await;
    drop(open);
}

pub(super) async fn list(inner: Arc<super::Inner>, view: ViewId, place: String, find: String, order: ListOrder, style: NameStyle, out: mpsc::Sender<Frame>) {
    let open = inner.views.contacts(&inner.accounts);
    let current = open.current.clone();
    // Nothing is sent until the stores are first read.
    let served = inner.accounts.subscribe();
    feed(
        view,
        current,
        move |data| (!data.held.is_empty() || served.borrow().iter().all(|served| served.open.is_none())).then(|| list_rows(data, &place, &find, order, style)),
        Rows::Contacts,
        ViewChanges::Contacts,
        out,
    )
    .await;
    drop(open);
}

// ---- the card ----

/// What a card view knows: the contact as the list has it, what the store holds of the card, and how it came to be as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct CardState {
    /// Where the contact stands: `Gone` when it was deleted elsewhere.
    gone: bool,
    entry: Option<Entry>,
    read: Option<CardRead>,
    extras: Option<Extras>,
    /// The card could not be read, in words (the store's, or Proton's).
    unreadable: Option<String>,
    /// Recent Mail and Upcoming Events with the contact, from the stores (`person_lists`).
    lists: Option<crate::person_lists::Lists>,
}

fn base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn card_row(key: &str, kind: &str) -> CardRow {
    CardRow { key: key.to_owned(), kind: kind.to_owned(), ..CardRow::default() }
}

/// The card's rows: a notice for what it lacks, the head, the actions, the sections' lines, the groups, the notes and
/// "Signed", as GNOME's card draws them.
fn card_rows(state: &CardState) -> Vec<CardRow> {
    let mut rows = Vec::new();
    if state.gone {
        let mut row = card_row("gone", "gone");
        row.label = "This Contact Is Gone".into();
        row.value = "It was deleted on another device or on the web, so there is nothing more to show.".into();
        rows.push(row);
        return rows;
    }
    let Some(entry) = &state.entry else { return rows };
    let card = state.read.as_ref().map(|read| &read.card);
    if let Some(words) = state.unreadable.clone().or_else(|| state.read.as_ref().and_then(CardRead::line)) {
        let mut row = card_row("notice", "notice");
        row.value = words;
        let retry = state.read.as_ref().is_some_and(CardRead::worth_retrying) || state.unreadable.is_some();
        if retry {
            row.acts.push("try-again".into());
        }
        rows.push(row);
    }
    let name = page::shown_name(entry, card);
    let mut head = card_row("head", "head");
    head.value = name.clone();
    head.detail = card.and_then(page::subtitle);
    head.initials = Some(crate::initials::initials(&crate::initials::avatar_name(&name)));
    head.whose = entry.whose.clone();
    head.picture = state.read.as_ref().and_then(|read| read.picture.as_deref()).map(base64);
    rows.push(head);
    // The card's actions the Mac does (`mac_menus::CARD_ACTS`); Show Mail carries Mail's search for the first address.
    let actions = [("show-mail", "Show Mail"), ("new-message", "New Message"), ("new-event-with", "New Event With…"), ("copy-address", "Copy Address")];
    for (act, title) in actions.into_iter().filter(|(act, _)| crate::mac_menus::CARD_ACTS.contains(act)) {
        let mut row = card_row(&format!("action:{act}"), "action");
        row.label = title.into();
        row.acts.push(act.into());
        if act == "show-mail" {
            row.route = entry.emails.first().map(|address| mail_search(address));
        }
        // Only a contact with an address can be written to, shown mail with or met at an event.
        row.dimmed = entry.emails.is_empty();
        row.detail = (act == "new-message").then(|| "suggested".to_owned());
        rows.push(row);
    }
    for section in page::sections(entry, card) {
        for (at, line) in section.lines.iter().enumerate() {
            let mut row = card_row(&format!("line:{}:{at}", section.title), "line");
            row.section = section.title.into();
            row.label = line.label.into();
            row.value = line.value.clone();
            match &line.kind {
                LineKind::Address => row.acts.push("new-message".into()),
                LineKind::Website { link } => {
                    if let Some(link) = link {
                        row.acts.push("open-link".into());
                        row.link = Some(link.clone());
                    }
                }
                LineKind::Logo { picture } => row.picture = Some(base64(picture)),
                LineKind::Copyable | LineKind::Plain => {}
            }
            if !matches!(line.kind, LineKind::Plain | LineKind::Logo { .. }) {
                row.acts.insert(0, "copy".into());
            }
            row.helps = row.acts.iter().map(|act| line_help(act, &line.kind).to_owned()).collect();
            rows.push(row);
        }
    }
    if let (Some(card), Some(extras)) = (card, &state.extras) {
        if !card.emails.is_empty()
            && let Some(part) = page::groups(extras.paid, &extras.all, &extras.joined)
        {
            for group in &part.joined {
                let mut row = card_row(&format!("group:{}", group.id), "group");
                row.section = "Groups".into();
                row.label = "Group".into();
                row.value = group.name.clone();
                row.group = Some(sidebar::group_key(&entry.user_id, &group.id));
                row.acts.push("leave-group".into());
                row.helps.push(crate::contacts::window::LEAVE_GROUP.into());
                row.dimmed = !part.paid;
                rows.push(row);
            }
            let mut add = card_row("add-group", "add-group");
            add.section = "Groups".into();
            add.label = "Add to Group".into();
            add.dimmed = part.reason.is_some();
            add.detail = part.reason.map(str::to_owned);
            // The groups it can join, as the sidebar's keys (`SetGroup`'s) and names in order.
            for group in &part.others {
                let mut option = card_row(&format!("join:{}", group.id), "join-group");
                option.section = "Groups".into();
                option.value = group.name.clone();
                option.group = Some(sidebar::group_key(&entry.user_id, &group.id));
                option.acts.push("join-group".into());
                rows.push(option);
            }
            rows.push(add);
        }
        if let Some(notes) = page::notes(card) {
            let mut row = card_row("notes", "notes");
            row.section = "Notes".into();
            row.value = notes;
            rows.push(row);
        }
        if let Some(encryption) = &extras.encryption {
            rows.extend(encryption_rows(&encryption.addresses));
        }
        if let Some(lists) = state.lists.as_ref().filter(|lists| !lists.mine) {
            rows.extend(person_list_rows(lists, entry.emails.first().map(String::as_str)));
            rows.extend(history_rows(lists));
        }
        if extras.encryption.as_ref().is_some_and(|encryption| encryption.signed) {
            let mut row = card_row("signed", "signed");
            row.value = "Signed".into();
            row.detail = Some("This contact's details were signed with your key and have not been changed since.".into());
            rows.push(row);
        }
    }
    rows
}

/// What a card line's button for `act` is called: "Copy Address" on an address's line, "Copy" on another's.
fn line_help(act: &str, kind: &LineKind) -> &'static str {
    use crate::contacts::window;
    match act {
        "copy" if matches!(kind, LineKind::Address) => window::COPY_THE_ADDRESS,
        "new-message" => window::WRITE,
        "open-link" => window::OPEN_WEBSITE,
        _ => window::COPY,
    }
}

/// Where a line opens on the Mac: a message in Cera Mail's conversation pane at it, as a search's found message opens,
/// since the Mac's Mail window takes a plain message route only for a message in the Inbox; an event as it is.
fn mac_route(route: &Route) -> Route {
    match route {
        Route::Message { account, id } => Route::Found { key: super::search::found_key(account, *id) },
        other => other.clone(),
    }
}

/// Cera Mail's search for a person (Show Mail, Show All Mail): every message with their address, as GNOME's card and Go
/// To's `act:show-mail` search for it.
pub(super) fn mail_search(address: &str) -> Route {
    crate::person_lists::mail_search(address)
}

/// The card's Recent Mail and Upcoming Events: for each list its lines (each opening where its `route` says), or the words
/// the list says when the stores hold nothing; Show All Mail last under the mail where the Mac serves it, with Mail's
/// search for `address` (the person's first). Every word and every choice is the core's (`person_lists`), as GNOME's
/// card and person pane read them.
pub(super) fn person_list_rows(lists: &crate::person_lists::Lists, address: Option<&str>) -> Vec<CardRow> {
    let show_all = crate::mac_menus::CARD_ACTS.contains(&"show-mail") && address.is_some();
    let mut rows = Vec::new();
    for (at, section) in lists.sections(show_all).into_iter().enumerate() {
        let kind = if at == 0 { "recent-mail" } else { "upcoming-event" };
        let prefix = if at == 0 { "recent" } else { "upcoming" };
        for (n, line) in section.lines.iter().enumerate() {
            let mut row = card_row(&format!("{prefix}:{n}"), kind);
            row.section = section.title.into();
            row.label = line.title.clone();
            row.value = line.title.clone();
            row.detail = Some(line.detail.clone());
            row.on = Some(line.unread);
            row.route = Some(mac_route(&line.route));
            row.acts.push("open-route".into());
            rows.push(row);
        }
        if section.lines.is_empty() {
            let mut row = card_row(&format!("empty:{}", section.title), "list-empty");
            row.section = section.title.into();
            row.value = section.empty.into();
            rows.push(row);
        }
        if let Some(title) = section.show_all {
            let mut row = card_row("all-mail", "list-act");
            row.section = section.title.into();
            row.label = title.into();
            row.acts.push("show-mail".into());
            row.route = address.map(mail_search);
            rows.push(row);
        }
    }
    rows
}

/// The card's history after Recent Mail and Upcoming Events (DESIGN.md, the contact card, "A person's history";
/// docs/design/contact-card.md): Recent Events and Files From Them as lines (`recent-event`, `file`) or the words each
/// says when the stores hold nothing (`list-empty`); then Often Interacting With, a row for each person in the line's
/// order (`often-with`: the name, what follows it on the line as `detail`, where it opens), and Also at Their
/// Organisation (`organisation`: its words, and the search that lists them as `link`, which the window puts in its
/// search field, act `find-contacts`), each only where it has someone. Every word and choice is the core's.
pub(super) fn history_rows(lists: &crate::person_lists::Lists) -> Vec<CardRow> {
    let mut rows = Vec::new();
    for (section, (kind, prefix)) in lists.more().into_iter().zip([("recent-event", "past"), ("file", "file")]) {
        for (n, line) in section.lines.iter().enumerate() {
            let mut row = card_row(&format!("{prefix}:{n}"), kind);
            row.section = section.title.into();
            row.label = line.title.clone();
            row.value = line.title.clone();
            row.detail = Some(line.detail.clone());
            row.on = Some(line.unread);
            row.route = Some(mac_route(&line.route));
            row.acts.push("open-route".into());
            row.helps.push(line.spoken.clone());
            rows.push(row);
        }
        if section.lines.is_empty() {
            let mut row = card_row(&format!("empty:{}", section.title), "list-empty");
            row.section = section.title.into();
            row.value = section.empty.into();
            rows.push(row);
        }
    }
    for (n, person) in lists.often.iter().enumerate() {
        let mut row = card_row(&format!("often:{n}"), "often-with");
        row.section = crate::person_lists::OFTEN_WITH.into();
        row.label = lists.often_spoken();
        row.value = person.name.clone();
        row.detail = Some(person.after.to_owned());
        row.route = Some(person.route.clone());
        row.acts.push("open-route".into());
        rows.push(row);
    }
    if let Some(organisation) = &lists.organisation {
        let mut row = card_row("organisation", "organisation");
        row.section = crate::person_lists::ALSO_AT.into();
        row.value = organisation.words.clone();
        row.link = Some(organisation.find.clone());
        row.acts.push("find-contacts".into());
        rows.push(row);
    }
    rows
}

/// The card's Encryption section: for each address a row with what it says in words, then its keys, and for an address
/// outside Proton the switches and the scheme, as GNOME's section decides them (the web app's settings for an address);
/// every state and every word is the core's, and the app draws them.
fn encryption_rows(addresses: &[crate::contacts::AddressEncryption]) -> Vec<CardRow> {
    use crate::contacts::words;
    use crate::contacts::Scheme;
    let mut rows = Vec::new();
    for (at, address) in addresses.iter().enumerate() {
        let secure = address.proton || (address.keys.iter().any(|key| key.can_encrypt) && address.encrypt != Some(false));
        let mut head = card_row(&format!("encryption:{at}"), "encryption");
        head.section = words::ENCRYPTION_HEADING.into();
        head.value = address.email.clone();
        head.detail = Some(address.summary());
        head.address = Some(address.email.clone());
        head.on = Some(secure);
        rows.push(head);
        for (index, key) in address.keys.iter().enumerate() {
            let mut row = card_row(&format!("key:{at}:{index}"), "key");
            row.section = words::ENCRYPTION_HEADING.into();
            row.label = words::PUBLIC_KEY.into();
            row.value = key.fingerprint.clone();
            row.detail = key.why_not.map(str::to_owned);
            row.address = Some(address.email.clone());
            rows.push(row);
            let mut remove = card_row(&format!("remove-key:{at}:{index}"), "remove-key");
            remove.section = words::ENCRYPTION_HEADING.into();
            remove.label = words::REMOVE_KEY.into();
            remove.value = key.fingerprint.clone();
            remove.address = Some(address.email.clone());
            remove.acts.push("remove-key".into());
            rows.push(remove);
        }
        if !address.proton {
            if !address.keys.is_empty() {
                let mut row = card_row(&format!("encrypt:{at}"), "switch");
                row.section = words::ENCRYPTION_HEADING.into();
                row.label = words::ENCRYPT_EMAILS.into();
                row.on = Some(address.encrypt != Some(false));
                row.address = Some(address.email.clone());
                row.acts.push("encrypt".into());
                rows.push(row);
            }
            let encrypted = !address.keys.is_empty() && address.encrypt != Some(false);
            let mut sign = card_row(&format!("sign:{at}"), "switch");
            sign.section = words::ENCRYPTION_HEADING.into();
            sign.label = words::SIGN_EMAILS.into();
            sign.detail = encrypted.then(|| words::SIGNED_AUTOMATICALLY.to_owned());
            sign.on = Some(encrypted || address.sign == Some(true));
            sign.dimmed = encrypted;
            sign.address = Some(address.email.clone());
            sign.acts.push("sign".into());
            rows.push(sign);
            if encrypted || address.sign == Some(true) {
                let mut row = card_row(&format!("scheme:{at}"), "scheme");
                row.section = words::ENCRYPTION_HEADING.into();
                row.label = words::PGP_SCHEME.into();
                let mime = address.scheme != Some(Scheme::Inline);
                row.value = (if mime { words::PGP_MIME } else { words::PGP_INLINE }).into();
                row.address = Some(address.email.clone());
                rows.push(row);
                // The two schemes to choose from, the one in use marked.
                for (name, title, chosen) in [("mime", words::PGP_MIME, mime), ("inline", words::PGP_INLINE, !mime)] {
                    let mut choice = card_row(&format!("scheme:{at}:{name}"), "choice");
                    choice.section = words::ENCRYPTION_HEADING.into();
                    choice.label = title.into();
                    choice.on = Some(chosen);
                    choice.address = Some(address.email.clone());
                    choice.acts.push(format!("scheme-{name}"));
                    rows.push(choice);
                }
            }
        }
        let mut import = card_row(&format!("import-key:{at}"), "import-key");
        import.section = words::ENCRYPTION_HEADING.into();
        import.label = words::IMPORT_KEY.into();
        import.address = Some(address.email.clone());
        import.acts.push("import-key".into());
        rows.push(import);
    }
    rows
}

/// One contact's card: the store's at once (the name and addresses meanwhile), and from Proton once if the store lacks it,
/// the selection having rested. Followed through the store's changes by Proton's ID, since a refresh numbers every
/// contact anew; a store change never causes a fetch.
pub(super) async fn card(inner: Arc<super::Inner>, view: ViewId, key: String, out: mpsc::Sender<Frame>) {
    let Some((user, id)) = key.rsplit_once('/').and_then(|(user, id)| Some((user.to_owned(), id.parse::<u64>().ok()?))) else { return };
    let open = {
        let accounts = inner.accounts.borrow();
        accounts.iter().find(|served| served.account.user_id == user).and_then(|served| served.open.clone())
    };
    let Some(account) = open else { return };
    let data = inner.views.contacts(&inner.accounts);
    let mut listed = data.current.clone();
    let (sender, current) = watch::channel(CardState::default());
    // Every open account's store is read for the lists: the person's mail and events may be in any of them.
    let lists_from: Vec<crate::one_list::people::Labelled> = {
        let accounts = inner.accounts.borrow();
        let several = accounts.iter().filter(|served| served.open.is_some()).count() > 1;
        accounts
            .iter()
            .filter_map(|served| served.open.clone().map(|open| (served.account.user_id.clone(), several.then(|| served.label.clone()), open)))
            .collect()
    };
    let keeper = keep_card(account, id, key.clone(), &mut listed, sender, lists_from, (Arc::clone(&inner.serving.clock), Arc::clone(&inner.serving.names)));
    let sending = feed(view, current, |state: &CardState| (state.entry.is_some() || state.gone).then(|| card_rows(state)), Rows::Card, ViewChanges::Card, out);
    tokio::select! {
        () = keeper => {}
        () = sending => {}
    }
    drop(data);
}

async fn keep_card(
    account: Arc<OpenAccount>,
    first: u64,
    key: String,
    listed: &mut watch::Receiver<Arc<Data>>,
    sender: watch::Sender<CardState>,
    lists_from: Vec<crate::one_list::people::Labelled>,
    // The person's clock and the platform's date names, which the lists' times are written in.
    (clock, names): (super::Clock, Arc<cera_calendar::view::DateNames>),
) {
    let mut id = first;
    let remote = account.contact_remote_id(id).await;
    let mut ring = account.watch_contacts().await.ok();
    // The mail and the events the lists read: a change in any account's store reads them again (never a fetch).
    let mut stores = crate::person_lists::watch(&lists_from);
    let mut fetched = false;
    let mut unreadable: Option<String> = None;
    let mut rested = Box::pin(tokio::time::sleep(crate::contacts::Reads::SETTLE));
    let mut waiting_to_fetch = true;
    loop {
        let mut gone = false;
        if let Some(remote) = &remote {
            match account.contact_standing(id, remote).await {
                Standing::Same => {}
                Standing::Moved(now) => id = now,
                Standing::Gone => gone = true,
            }
        }
        let entry = {
            let data = listed.borrow_and_update();
            let wanted = format!("{}/{id}", key.rsplit_once('/').map_or("", |(user, _)| user));
            data.book.get(&wanted).cloned()
        };
        let stored = if gone { None } else { account.stored_contact(id).await.ok().flatten() };
        let extras = if gone || stored.is_none() { None } else { Some(account.card_extras(id).await) };
        // The two lists, from the stores alone: read again with the card, when a store they read changes, and once a minute
        // (an event's time passes with no change).
        let lists = match &entry {
            Some(entry) if !gone => Some(crate::person_lists::read_card(&lists_from, &entry.emails, &jiff::Zoned::now(), &*clock, &names).await),
            _ => None,
        };
        let state = CardState { gone, entry, read: stored.clone(), extras, unreadable: unreadable.clone(), lists };
        sender.send_if_modified(|kept| {
            let moved = *kept != state;
            if moved {
                *kept = state;
            }
            moved
        });
        if gone {
            // Nothing more to wait for: the window shows the way back.
            std::future::pending::<()>().await;
        }
        let missing = stored.is_none() && !fetched;
        let wait_ring = async {
            match &mut ring {
                Some(ring) => {
                    if !ring.next().await {
                        std::future::pending::<()>().await;
                    }
                }
                None => std::future::pending::<()>().await,
            }
        };
        let wait_stores = async {
            if !stores.next().await {
                std::future::pending::<()>().await;
            }
        };
        tokio::select! {
            () = wait_ring => { tokio::time::sleep(SETTLE).await; }
            () = wait_stores => {}
            () = tokio::time::sleep(crate::calendar::found::AGAIN) => {}
            changed = listed.changed() => { if changed.is_err() { return; } }
            () = &mut rested, if missing && waiting_to_fetch => {
                waiting_to_fetch = false;
                fetched = true;
                match account.read_contact(id).await {
                    Ok(_) => unreadable = None,
                    Err(error) => unreadable = Some(format!("The contact could not be read: {error}")),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(user: &str, label: &str, paid: bool, groups: Vec<ContactGroupRow>, rows: Vec<(u64, &str, &[&str])>, members: Vec<(&str, Vec<u64>)>) -> Held {
        Held {
            user_id: user.into(),
            label: label.into(),
            paid,
            groups,
            rows: rows.into_iter().map(|(id, name, emails)| StoredRow { id, name: name.into(), emails: emails.iter().map(|email| (*email).to_owned()).collect() }).collect(),
            members: members.into_iter().map(|(group, ids)| (sidebar::group_key(user, group), ids.into_iter().collect())).collect(),
            follows: None,
            copying: false,
            own: Vec::new(),
        }
    }

    fn group(id: &str, name: &str) -> ContactGroupRow {
        ContactGroupRow { id: id.into(), name: name.into(), color: "#112233".into(), members: 1 }
    }

    #[test]
    fn the_encryption_rows_say_what_each_address_does_and_what_can_be_changed() {
        use crate::contacts::{AddressEncryption, PinnedKey, Scheme};
        let key = |can_encrypt: bool| PinnedKey { fingerprint: "AAAA BBBB".into(), can_encrypt, why_not: (!can_encrypt).then_some("Expired") };
        let address = |email: &str, proton: bool, keys: Vec<PinnedKey>, encrypt: Option<bool>, sign: Option<bool>, scheme: Option<Scheme>| AddressEncryption {
            email: email.into(),
            proton,
            keys,
            encrypt,
            sign,
            scheme,
        };
        let kinds = |rows: &[CardRow]| rows.iter().map(|row| row.key.clone()).collect::<Vec<_>>();
        // A Proton address: its keys are Proton's, so only Import Key is offered.
        let proton = encryption_rows(&[address("a@proton.me", true, vec![], None, None, None)]);
        assert_eq!(kinds(&proton), ["encryption:0", "import-key:0"]);
        assert_eq!(proton[0].on, Some(true));
        assert_eq!(proton[0].detail.as_deref(), Some("Uses Proton's keys"));
        // An address with no key: it can be signed, not encrypted; the scheme waits for a reason.
        let bare = encryption_rows(&[address("b@example.org", false, vec![], None, None, None)]);
        assert_eq!(kinds(&bare), ["encryption:0", "sign:0", "import-key:0"]);
        assert_eq!((bare[0].on, bare[1].on, bare[1].dimmed, bare[1].detail.as_deref()), (Some(false), Some(false), false, None));
        let signing = encryption_rows(&[address("b@example.org", false, vec![], None, Some(true), None)]);
        assert_eq!(kinds(&signing), ["encryption:0", "sign:0", "scheme:0", "scheme:0:mime", "scheme:0:inline", "import-key:0"]);
        assert_eq!((signing[2].value.as_str(), signing[3].on, signing[4].on), ("PGP/MIME", Some(true), Some(false)));
        // An address with a key that encrypts: the key, Encrypt emails on, signing automatic (dimmed), the scheme.
        let keyed = encryption_rows(&[address("c@example.org", false, vec![key(true)], None, None, Some(Scheme::Inline))]);
        assert_eq!(kinds(&keyed), ["encryption:0", "key:0:0", "remove-key:0:0", "encrypt:0", "sign:0", "scheme:0", "scheme:0:mime", "scheme:0:inline", "import-key:0"]);
        assert_eq!(keyed[0].on, Some(true));
        assert_eq!((keyed[3].on, keyed[4].on, keyed[4].dimmed), (Some(true), Some(true), true));
        assert_eq!(keyed[4].detail.as_deref(), Some("Emails are automatically signed"));
        assert_eq!((keyed[5].value.as_str(), keyed[6].on, keyed[7].on), ("PGP/Inline", Some(false), Some(true)));
        assert_eq!((keyed[2].label.as_str(), keyed[2].value.as_str(), keyed[2].acts.as_slice()), ("Remove Key", "AAAA BBBB", ["remove-key".to_owned()].as_slice()));
        assert!(keyed.iter().all(|row| row.address.as_deref() == Some("c@example.org") || row.kind == "encryption" && row.address.is_some()));
        // Encryption turned off, or a key that cannot encrypt: the address is not secure and the key says why.
        let off = encryption_rows(&[address("d@example.org", false, vec![key(true)], Some(false), None, None)]);
        assert_eq!((off[0].on, off[3].on, off[4].on, off[4].dimmed), (Some(false), Some(false), Some(false), false));
        let expired = encryption_rows(&[address("e@example.org", false, vec![key(false)], None, None, None)]);
        assert_eq!((expired[0].on, expired[1].detail.as_deref()), (Some(false), Some("Expired")));
        // Two addresses: each its own rows, numbered.
        let two = encryption_rows(&[address("a@proton.me", true, vec![], None, None, None), address("b@example.org", false, vec![], None, None, None)]);
        assert_eq!(kinds(&two), ["encryption:0", "import-key:0", "encryption:1", "sign:1", "import-key:1"]);
    }

    #[test]
    fn the_list_is_the_contacts_by_letter_in_the_style_asked() {
        let data = Data::new(vec![held("u1", "Work", false, vec![], vec![(1, "Anna Berg", &["anna@example.org"]), (2, "Bo Aaen", &[]), (3, "", &["only@example.org"])], vec![])]);
        let rows = list_rows(&data, "all", "", ListOrder::Surname, NameStyle::LastFirst);
        let found: Vec<(&str, &str, &str)> = rows.iter().map(|row| (row.heading.as_str(), row.title.as_str(), row.key.as_str())).collect();
        assert_eq!(found, [("A", "Aaen, Bo", "u1/2"), ("B", "Berg, Anna", "u1/1"), ("O", "only@example.org", "u1/3")]);
        assert_eq!(rows[1].detail.as_deref(), Some("anna@example.org"));
        assert_eq!(rows[2].detail, None, "a title that is an address says it once");
        assert_eq!(rows[0].whose, None, "one account: no label");
    }

    #[test]
    fn a_group_lists_its_members_alone_and_what_is_found_by_typing_narrows_it() {
        let data = Data::new(vec![held(
            "u1",
            "Work",
            true,
            vec![group("g1", "Family")],
            vec![(1, "Anna Berg", &[]), (2, "Bo Aaen", &[])],
            vec![("g1", vec![2])],
        )]);
        let key = sidebar::group_key("u1", "g1");
        let rows = list_rows(&data, &key, "", ListOrder::FirstName, NameStyle::FirstLast);
        assert_eq!(rows.iter().map(|row| row.title.as_str()).collect::<Vec<_>>(), ["Bo Aaen"]);
        let none = list_rows(&data, &key, "anna", ListOrder::FirstName, NameStyle::FirstLast);
        assert_eq!((none[0].kind.as_str(), none[0].title.as_str()), ("note", "No Results"));
        let empty = list_rows(&Data::new(vec![held("u1", "Work", true, vec![group("g1", "Family")], vec![], vec![("g1", vec![])])]), &key, "", ListOrder::FirstName, NameStyle::FirstLast);
        assert_eq!(empty[0].title, "No Contacts in This Group");
    }

    #[test]
    fn two_accounts_say_whose_each_contact_is_and_a_group_is_of_its_account_alone() {
        let data = Data::new(vec![
            held("u1", "Work", true, vec![group("g", "Team")], vec![(1, "Anna", &[])], vec![("g", vec![1])]),
            held("u2", "Home", true, vec![], vec![(1, "Anna", &[])], vec![]),
        ]);
        let all = list_rows(&data, "all", "", ListOrder::FirstName, NameStyle::FirstLast);
        assert_eq!(all.iter().map(|row| (row.key.as_str(), row.whose.as_deref())).collect::<Vec<_>>(), [("u1/1", Some("Work")), ("u2/1", Some("Home"))]);
        let team = list_rows(&data, &sidebar::group_key("u1", "g"), "", ListOrder::FirstName, NameStyle::FirstLast);
        assert_eq!(team.iter().map(|row| row.key.as_str()).collect::<Vec<_>>(), ["u1/1"], "the other account's contact of the same number is not in it");
        let side = sidebar_rows(&data);
        let keys: Vec<&str> = side.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys[0], "all");
        assert!(keys.contains(&"group:u1/g") && keys.contains(&"new-group:u1") && keys.contains(&"account:u2"), "{keys:?}");
        let group = side.iter().find(|row| row.kind == "group").expect("the group");
        assert_eq!((group.account.as_deref(), group.count), (Some("u1"), Some(1)));
    }

    /// While Work holds copies of Private's contacts the window is one account, as GNOME's is: All Contacts lists
    /// Private's alone, Work's own are "Only in Work" with its notice over them, the foot says "Copied to Work", and a
    /// group row and a contact row carry the core's menus.
    #[test]
    fn with_copies_on_the_window_is_one_account_and_the_rows_carry_their_menus() {
        let mut work = held("w", "Work", true, vec![], vec![(1, "Newcomer", &["new@example.org"])], vec![]);
        work.follows = Some("p".into());
        let data = Data::new(vec![held("p", "Private", true, vec![group("g", "Friends")], vec![(1, "Anna Berg", &["anna@example.org"]), (2, "Bo", &[])], vec![]), work]);
        let side = sidebar_rows(&data);
        let kinds: Vec<(&str, &str)> = side.iter().map(|row| (row.kind.as_str(), row.name.as_str())).collect();
        assert!(kinds.contains(&("only-in", "Only in Work (1)")) && kinds.contains(&("copies", "Copied to Work")), "{kinds:?}");
        assert!(!side.iter().any(|row| row.kind == "account"), "one address book: no account headings");
        let friends = side.iter().find(|row| row.kind == "group").expect("the group");
        assert_eq!(friends.menu, ["rename-group", "", "delete-group"]);
        assert!(side.iter().filter(|row| row.kind != "group").all(|row| row.menu.is_empty()));

        let all = list_rows(&data, "all", "", ListOrder::FirstName, NameStyle::FirstLast);
        assert_eq!(all.iter().map(|row| row.key.as_str()).collect::<Vec<_>>(), ["p/1", "p/2"], "Work's own are listed apart");
        let served = crate::mac_menus::CARD_ACTS.contains(&"show-mail");
        assert_eq!(all[0].menu[0], if served { "show-mail-with" } else { "new-message-to" }, "Show Mail only where the Mac serves it");
        assert!(all[0].menu.contains(&"copy-address".to_owned()));
        assert_eq!(all[1].menu[0], "edit-contact", "no address: nothing to write to");
        let only = list_rows(&data, "only:w", "", ListOrder::FirstName, NameStyle::FirstLast);
        assert_eq!(only.iter().map(|row| row.kind.as_str()).collect::<Vec<_>>(), ["only-in", "contact"]);
        assert_eq!(only[0].title, crate::contacts::bond::say::only_in_note("Private", "Work"));
        assert!(data.follows("w") && !data.follows("p"));
        let copies = side.iter().find(|row| row.kind == "copies").expect("the foot line");
        assert_eq!(copies.settings.as_deref(), Some("sync|copy-contacts-to|"), "it opens Settings at Copy Contacts To");
    }

    #[test]
    fn several_chosen_and_a_drop_read_the_rules_from_the_rows() {
        let data = Data::new(vec![
            held("u1", "Work", true, vec![group("g", "Team")], vec![(1, "Anna", &["a@example.org"]), (2, "Bo", &[])], vec![]),
            held("u2", "Home", false, vec![group("h", "Old")], vec![(1, "Cy", &[])], vec![]),
        ]);
        let same = data.chosen(&["u1/1".into(), "u1/2".into()]);
        assert_eq!((same.count, same.addressed, same.can_group, same.mergeable), (2, false, true, true));
        let across = data.chosen(&["u1/1".into(), "u2/1".into()]);
        assert_eq!((across.can_group, across.mergeable), (false, false));
        let (user, group, target) = data.drop_target("group:u1/g").expect("a group");
        assert_eq!((user.as_str(), group.as_deref(), target.group), ("u1", Some("g"), Some(("Team".to_owned(), true))));
        let (_, _, free) = data.drop_target("group:u2/h").expect("a free plan's group");
        assert_eq!(free.group, Some(("Old".to_owned(), false)));
        let (user, group, heading) = data.drop_target("account:u2").expect("a heading");
        assert_eq!((user.as_str(), group, heading.account.as_str()), ("u2", None, "Home"));
        assert!(data.drop_target("all").is_none());
    }

    #[test]
    fn a_card_not_yet_read_is_its_name_and_the_addresses_the_list_knows() {
        let entry = Entry { user_id: "u".into(), id: 1, name: "Anna Berg".into(), emails: vec!["anna@example.org".into()], whose: None };
        let rows = card_rows(&CardState { entry: Some(entry), ..CardState::default() });
        let kinds: Vec<&str> = rows.iter().map(|row| row.kind.as_str()).collect();
        // The card's actions the Mac does (`mac_menus::CARD_ACTS`), Show Mail with Mail's search for the first address.
        assert_eq!(kinds, ["head", "action", "action", "action", "action", "line"]);
        let acts: Vec<&str> = rows.iter().filter(|row| row.kind == "action").map(|row| row.acts[0].as_str()).collect();
        assert_eq!(acts, crate::mac_menus::CARD_ACTS);
        assert_eq!(rows[1].route, Some(mail_search("anna@example.org")), "Show Mail: every message with her address");
        assert!(rows[2..5].iter().all(|row| row.route.is_none()), "the others open no route");
        assert_eq!(rows[0].value, "Anna Berg");
        assert_eq!(rows[0].initials.as_deref(), Some("AB"));
        assert_eq!(rows[5].acts, ["copy", "new-message"]);
        assert_eq!(rows[5].helps, ["Copy Address", "New Message"], "each act's words, in its order");
    }

    /// Recent Mail and Upcoming Events as rows: each line opens where the core says, an empty list says so, and Show All Mail is
    /// offered only where the Mac serves Show Mail.
    #[test]
    fn the_lists_are_rows_that_open_where_the_core_says() {
        use crate::person_lists::{Line, Lists, NO_EVENTS, Route};
        let mail = Line::new("Budget", "Anna \u{b7} Yesterday", "Unread, Budget, Anna, Yesterday", true, Route::Message { account: "u".into(), id: 7 });
        let lists = Lists { mail: vec![mail], ..Lists::default() };
        let rows = person_list_rows(&lists, Some("anna@example.org"));
        let keys: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
        let shows_all = crate::mac_menus::CARD_ACTS.contains(&"show-mail");
        let mut expected = vec!["recent:0"];
        if shows_all {
            expected.push("all-mail");
        }
        expected.push("empty:Upcoming Events");
        assert_eq!(keys, expected);
        if shows_all {
            let all = rows.iter().find(|row| row.kind == "list-act").expect("Show All Mail");
            assert_eq!((all.acts.as_slice(), all.route.clone()), (["show-mail".to_owned()].as_slice(), Some(mail_search("anna@example.org"))));
        }
        let nobody = person_list_rows(&lists, None);
        assert!(!nobody.iter().any(|row| row.kind == "list-act"), "no address, nothing to search for: no Show All Mail");
        assert_eq!((rows[0].section.as_str(), rows[0].kind.as_str()), ("Recent Mail", "recent-mail"));
        assert_eq!((rows[0].value.as_str(), rows[0].detail.as_deref(), rows[0].on), ("Budget", Some("Anna \u{b7} Yesterday"), Some(true)));
        assert_eq!(rows[0].route, Some(Route::Found { key: super::super::search::found_key("u", 7) }));
        assert_eq!(rows[0].acts, ["open-route"]);
        let empty = rows.last().expect("a row");
        assert_eq!((empty.kind.as_str(), empty.value.as_str(), empty.route.clone()), ("list-empty", NO_EVENTS, None));
        assert_eq!(rows.iter().any(|row| row.kind == "list-act"), shows_all);
    }

    /// The history as rows: Recent Events and Files From Them as lines or their empty words, Often Interacting With a row
    /// for each person in the line's order, Also at Their Organisation with the search it puts in the list's field; the
    /// two lines only where they have someone.
    #[test]
    fn the_history_is_rows_and_the_two_lines_only_where_they_have_someone() {
        use crate::person_lists::{FILES_FROM_THEM, Line, Lists, NO_PAST, Organisation, Person, Route};
        let file = Line::new("plan.pdf", "Budget \u{b7} Yesterday", "plan.pdf, Budget, Yesterday", false, Route::Message { account: "u".into(), id: 9 });
        let bob = Person { name: "Bob Smith".into(), after: " and ", route: Route::ShowContact { card: "u/2".into(), edit: false } };
        let carl = Person { name: "carl@example.org".into(), after: "", route: mail_search("carl@example.org") };
        let lists = Lists {
            files: vec![file],
            often: vec![bob, carl],
            organisation: Some(Organisation { words: "3 other contacts at acme.example".into(), find: "@acme.example".into() }),
            ..Lists::default()
        };
        let rows = history_rows(&lists);
        let kinds: Vec<&str> = rows.iter().map(|row| row.kind.as_str()).collect();
        assert_eq!(kinds, ["list-empty", "file", "often-with", "often-with", "organisation"]);
        assert_eq!(rows[0].value, NO_PAST);
        assert_eq!((rows[1].section.as_str(), rows[1].route.clone()), (FILES_FROM_THEM, Some(Route::Found { key: super::super::search::found_key("u", 9) })));
        assert_eq!((rows[2].value.as_str(), rows[2].detail.as_deref()), ("Bob Smith", Some(" and ")));
        assert_eq!(rows[2].label, "Bob Smith and carl@example.org", "the whole line, as read aloud");
        assert_eq!(rows[3].route, Some(mail_search("carl@example.org")));
        assert_eq!((rows[4].link.as_deref(), rows[4].acts.as_slice()), (Some("@acme.example"), ["find-contacts".to_owned()].as_slice()));
        let bare = history_rows(&Lists::default());
        assert!(!bare.iter().any(|row| row.kind == "often-with" || row.kind == "organisation"), "nobody: the two lines are left out");
        assert_eq!(bare.len(), 2, "the two lists say they are empty");
    }

    #[test]
    fn a_card_that_lacks_something_says_so_first_and_offers_try_again_where_it_may_help() {
        let entry = Entry { user_id: "u".into(), id: 1, name: "Anna".into(), emails: vec![], whose: None };
        let read = CardRead {
            problems: vec![crate::contacts::CardProblem::NotFetched(crate::problem::Problem::Offline)],
            ..CardRead::default()
        };
        let rows = card_rows(&CardState { entry: Some(entry.clone()), read: Some(read), ..CardState::default() });
        assert_eq!(rows[0].kind, "notice");
        assert!(rows[0].value.starts_with("This contact's details could not be fetched"), "{}", rows[0].value);
        assert_eq!(rows[0].acts, ["try-again"]);
        assert!(rows.iter().filter(|row| row.kind == "action").all(|row| row.dimmed), "no address: nothing to write to");
        let gone = card_rows(&CardState { gone: true, entry: Some(entry), ..CardState::default() });
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].kind, "gone");
    }
}

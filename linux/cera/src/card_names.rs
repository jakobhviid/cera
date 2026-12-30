//! The names on the open accounts' contact cards, held for every window on GNOME (`cera_core::card_names`; DESIGN.md,
//! "A person's name"): a person whose address is on a card is named by the card wherever a window names them, and with
//! no card by the name they gave. The names are read from the stores (one query an account, no request) as the
//! accounts open, and again a moment after an account's contacts change (`OpenAccount::watch_contacts`: a card renamed,
//! added or deleted, here or at Proton), and what shows a name follows them ([`follow`], [`connect`]), so the rows
//! already drawn are named again from memory, asking Proton nothing.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::time::Duration;

use cera_core::card_names::CardNames;
use cera_core::core::OpenAccount;
use gtk::glib;
use gtk::prelude::*;

use crate::tasks;

/// What follows the names: told after each read, kept while it says so.
type Follower = Box<dyn Fn(&CardNames) -> bool>;

thread_local! {
    static NAMES: RefCell<Arc<CardNames>> = RefCell::new(Arc::new(CardNames::default()));
    static FOLLOWERS: RefCell<Vec<Follower>> = const { RefCell::new(Vec::new()) };
    /// The accounts watched, by user ID, and their watches.
    static WATCHED: RefCell<(Vec<String>, Vec<tokio::task::AbortHandle>)> = const { RefCell::new((Vec::new(), Vec::new())) };
    /// The accounts the next read reads, in their order.
    static ACCOUNTS: RefCell<Vec<Arc<OpenAccount>>> = const { RefCell::new(Vec::new()) };
    /// A read is due a moment after a ring, so a burst of changes reads once.
    static DUE: Cell<bool> = const { Cell::new(false) };
}

/// How long after an account's contacts ring the names are read again: a burst of changes (Proton's refresh stores
/// every contact again) reads once.
const SETTLE: Duration = Duration::from_millis(400);

/// The names as last read.
pub fn get() -> Arc<CardNames> {
    NAMES.with(|names| Arc::clone(&names.borrow()))
}

/// The open accounts the names are read from, in the model's order: the accounts a sender's picture is looked for in,
/// so the picture is the card's that names the person (`OpenAccount::sender_picture_among`).
pub fn accounts() -> Vec<Arc<OpenAccount>> {
    ACCOUNTS.with(|kept| kept.borrow().clone())
}

/// Calls `apply` now with the names, and again after each read while `object` lives: a label naming a person stays
/// named by the card.
pub fn follow<O: IsA<glib::Object>>(object: &O, apply: impl Fn(&O, &CardNames) + 'static) {
    apply(object, &get());
    let weak = object.downgrade();
    connect(move |names| match weak.upgrade() {
        Some(object) => {
            apply(&object, names);
            true
        }
        None => false,
    });
}

/// Calls `changed` after each read of the names, until it answers false.
pub fn connect(changed: impl Fn(&CardNames) -> bool + 'static) {
    FOLLOWERS.with(|followers| followers.borrow_mut().push(Box::new(changed)));
}

/// Follows the contacts of `accounts` (the open ones, in the model's order): reads the names now, and again whenever
/// one's contacts change. The same accounts as before change nothing.
pub fn watch(accounts: Vec<Arc<OpenAccount>>) {
    let ids: Vec<String> = accounts.iter().map(|account| account.user_id.clone()).collect();
    if WATCHED.with(|watched| watched.borrow().0 == ids) {
        return;
    }
    let mut handles = Vec::new();
    for account in &accounts {
        let (sender, receiver) = async_channel::unbounded::<()>();
        let account = Arc::clone(account);
        let task = tasks::runtime().spawn(async move {
            let Ok(mut watch) = account.watch_contacts().await else { return };
            loop {
                if !watch.next().await || sender.send(()).await.is_err() {
                    break;
                }
            }
        });
        handles.push(task.abort_handle());
        glib::spawn_future_local(async move {
            while receiver.recv().await.is_ok() {
                read_soon();
            }
        });
    }
    let old = WATCHED.with(|watched| watched.replace((ids, handles)));
    for handle in old.1 {
        handle.abort();
    }
    ACCOUNTS.with(|kept| kept.replace(accounts));
    read();
    // An account added or signed out changes whose card gives a sender's picture: the pictures shown are asked again.
    crate::pictures::refresh_soon();
}

/// Reads the names again a moment from now, once for a burst.
fn read_soon() {
    if DUE.with(|due| due.replace(true)) {
        return;
    }
    glib::timeout_add_local_once(SETTLE, || {
        DUE.with(|due| due.set(false));
        read();
    });
}

/// Save Contacts In changed (`crate::settings`): the account chosen reads first, so the names are read again in that
/// order and the pictures asked again, from the stores, asking Proton nothing.
pub fn save_in_changed() {
    read();
    crate::pictures::refresh_soon();
}

/// Reads the names from the stores and tells those following them, when they changed. The account chosen in Save
/// Contacts In names a person before any other.
fn read() {
    let accounts = ACCOUNTS.with(|kept| kept.borrow().clone());
    let save_in = crate::settings::get().save_contacts_in;
    tasks::run(async move { CardNames::read(&accounts).await.with_save_in(save_in) }, |names| {
        if *get() == names {
            return;
        }
        set(names);
        // The contacts changed: the people Go To and its lists are made from are read again with them.
        crate::one_list::reread();
    });
}

/// Holds `names` and tells those following them.
fn set(names: CardNames) {
    let names = Arc::new(names);
    NAMES.with(|kept| kept.replace(Arc::clone(&names)));
    // Taken out while they are told, so one may follow anew as it is told.
    let followers = FOLLOWERS.with(|followers| followers.take());
    let kept: Vec<Follower> = followers.into_iter().filter(|follower| follower(&names)).collect();
    FOLLOWERS.with(|followers| {
        let mut followers = followers.borrow_mut();
        let added = std::mem::take(&mut *followers);
        *followers = kept;
        followers.extend(added);
    });
}

#[cfg(test)]
pub(crate) fn set_for_test(names: CardNames) {
    set(names);
}

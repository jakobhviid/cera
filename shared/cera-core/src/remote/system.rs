//! What the core process does with the computer's own stores (the Mac's; ROADMAP.md, MP): the local CalDAV and CardDAV
//! server for other apps ([`LocalServer`]) and the contacts synced in from the system's address books
//! ([`system_contacts::Runner`] over the platform's [`Books`]), each following the accounts served, with the rows the
//! Sync page of Settings draws them by (`settings_page::SystemPage`). GNOME runs the same core parts from its own
//! window process (`local_dav.rs`, `system_contacts.rs`).
//!
//! **What it asks Proton** is what the parts ask: the server nothing for a read and the window's own edit for a write;
//! the sync its own budget (`tests/core/guard.rs`, `contacts_from_the_system_keep_to_their_budget`), never while the
//! request guard has stopped anything or the platform holds the background back, unless the person asked.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use tokio::sync::watch;

use super::Served;
use super::background::Conditions;
use crate::core::{Account, OpenAccount};
use crate::dav::LocalServer;
use crate::keyring::Keyring;
use crate::settings_page::{BookRow, BooksShown, ServeAccount, SystemPage};
use crate::system_contacts::{self, Access, Books, Runner};

/// The computer's own stores, as the core process keeps them.
pub struct System {
    pub dav: Arc<LocalServer>,
    /// Contacts from the system, where the platform reads its address books.
    pub contacts: Option<Arc<Runner>>,
}

impl System {
    /// The parts of a process whose data folder is `data`: the server keeping credentials in `keyring`, and the sync
    /// over `books` where there are any. Nothing runs until [`System::follow`].
    pub fn new(data: &Path, keyring: Arc<dyn Keyring>, books: Option<Arc<dyn Books>>) -> Arc<Self> {
        Arc::new(Self { dav: LocalServer::new(data, keyring), contacts: books.map(Runner::new) })
    }

    /// Rings whenever what the Sync page shows of them may have changed.
    pub fn told(&self) -> Vec<watch::Receiver<u64>> {
        let mut told = vec![self.dav.told()];
        if let Some(contacts) = &self.contacts {
            told.push(contacts.told());
        }
        told
    }

    /// Follows the accounts served until the handles are aborted: the server serves each open account turned on and
    /// lets go of one signed out (its credentials forgotten); the contacts' runs start [`system_contacts::FIRST_AFTER`]
    /// after, then every [`system_contacts::EVERY`].
    pub fn follow(
        self: &Arc<Self>,
        accounts: watch::Receiver<Arc<Vec<Served>>>,
        guard: Arc<crate::guard::Guard>,
        conditions: Option<Arc<dyn Conditions>>,
    ) -> Vec<tokio::task::AbortHandle> {
        let mut tasks = vec![tokio::spawn(Arc::clone(self).serve(accounts.clone())).abort_handle()];
        if let Some(contacts) = &self.contacts {
            tasks.push(tokio::spawn(runs(Arc::clone(contacts), accounts, guard, conditions)).abort_handle());
        }
        tasks
    }

    async fn serve(self: Arc<Self>, mut accounts: watch::Receiver<Arc<Vec<Served>>>) {
        let mut was_open: HashSet<String> = HashSet::new();
        loop {
            let served = Arc::clone(&accounts.borrow_and_update());
            let open = open_of(&served);
            let now_open: HashSet<String> = open.iter().map(|(account, _)| account.user_id.clone()).collect();
            let gone: Vec<String> = was_open.difference(&now_open).cloned().collect();
            for problem in self.dav.follow(&open, &gone).await {
                tracing::warn!("an account could not be served to other apps: {problem}");
            }
            // Signed out (by the person or by Proton): its credentials go with it.
            for user_id in gone.iter().filter(|user_id| !served.iter().any(|each| each.account.user_id == **user_id && each.open.is_some())) {
                if let Err(problem) = self.dav.signed_out(user_id).await {
                    tracing::warn!("an account's credentials for other apps were not forgotten: {problem}");
                }
            }
            was_open = now_open;
            if accounts.changed().await.is_err() {
                return;
            }
        }
    }

    /// The Sync page's rows of these parts, read from the stores and the platform (no request).
    pub async fn page(&self, served: &[Served]) -> SystemPage {
        let open = open_of(served);
        let mut serve = Vec::new();
        for (account, open) in &open {
            let on = open.dav_on().await;
            let credentials = if on { self.dav.shown_credentials(&account.user_id).await.ok() } else { None };
            serve.push(ServeAccount { user_id: account.user_id.clone(), label: label_of(served, account), on, credentials });
        }
        let books = match &self.contacts {
            None => None,
            Some(contacts) => Some(match contacts.access().await {
                Access::NotAsked => BooksShown::Ask,
                Access::Denied => BooksShown::Refused(system_contacts::DENIED.to_owned()),
                Access::Allowed => match contacts.books().await {
                    Err(why) => BooksShown::Refused(why),
                    Ok(books) => {
                        let mut chosen = Vec::new();
                        for (account, open) in &open {
                            chosen.push((account, open.system_books().await.unwrap_or_default()));
                        }
                        BooksShown::Read(
                            books
                                .into_iter()
                                .map(|book| {
                                    let into = chosen
                                        .iter()
                                        .find(|(_, books)| books.iter().any(|each| each.id == book.id))
                                        .map(|(account, _)| (account.user_id.clone(), label_of(served, account)));
                                    let state = into.as_ref().map(|(user_id, _)| contacts.state(user_id, &book.id)).unwrap_or_default();
                                    BookRow { book, into, state }
                                })
                                .collect(),
                        )
                    }
                },
            }),
        };
        let accounts = open.iter().map(|(account, _)| (account.user_id.clone(), label_of(served, account))).collect();
        SystemPage { serve, server_line: self.dav.line(), url: self.dav.url(), books, accounts }
    }
}

fn open_of(served: &[Served]) -> Vec<(Account, Arc<OpenAccount>)> {
    served.iter().filter_map(|each| each.open.as_ref().map(|open| (each.account.clone(), Arc::clone(open)))).collect()
}

fn label_of(served: &[Served], account: &Account) -> String {
    served.iter().find(|each| each.account.user_id == account.user_id).map(|each| each.label.clone()).unwrap_or_default()
}

/// The contacts' runs the person did not ask for: after a while, then every quarter of an hour, not while the request
/// guard has stopped anything or the platform holds the background back.
async fn runs(
    contacts: Arc<Runner>,
    accounts: watch::Receiver<Arc<Vec<Served>>>,
    guard: Arc<crate::guard::Guard>,
    conditions: Option<Arc<dyn Conditions>>,
) {
    tokio::time::sleep(system_contacts::FIRST_AFTER).await;
    loop {
        let held = conditions.as_ref().is_some_and(|conditions| conditions.held_back());
        if guard.stops_made().is_empty() && !held {
            let open = open_of(&accounts.borrow()).into_iter().map(|(_, open)| open).collect();
            contacts.run(open);
        }
        tokio::time::sleep(system_contacts::EVERY).await;
    }
}

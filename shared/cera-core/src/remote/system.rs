//! What the core process does with the computer's own stores (the Mac's; ROADMAP.md, MP and MP2): the local CalDAV and
//! CardDAV server for other apps ([`LocalServer`]), the contacts synced in from the system's address books
//! ([`system_contacts::Runner`] over the platform's [`Books`]), and, over the platform's calendar store
//! ([`EventStore`]), the events mirror ([`Mirrors`]) and the calendars synced in ([`system_calendars::Runner`]), each
//! following the accounts served, with the rows the Sync page of Settings draws them by (`settings_page::SystemPage`).
//! GNOME runs the same core parts from its own window process (`local_dav.rs`, `system_contacts.rs`,
//! `system_calendar.rs`, `system_calendars.rs`).
//!
//! **What it asks Proton** is what the parts ask: the server nothing for a read and the window's own edit for a write;
//! the mirror nothing (`guard.rs`, `the_system_calendar_asks_proton_nothing`); each sync its own budget (`guard.rs`,
//! `contacts_from_the_system_keep_to_their_budget`, `calendars_from_the_system_keep_to_their_budget`), never while the
//! request guard has stopped anything or the platform holds the background back, unless the person asked.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use tokio::sync::watch;

use super::Served;
use super::background::Conditions;
use crate::calendar::event_store::{EventStore, RecordCalendar, RecordCalendars};
use crate::core::{Account, OpenAccount};
use crate::dav::LocalServer;
use crate::keyring::Keyring;
use crate::settings_page::{BookRow, BooksShown, CalendarInto, CalendarRow, CalendarTarget, CalendarsShown, MirrorAccount, MirrorPage, ServeAccount, SystemPage};
use crate::system_calendars;
use crate::system_contacts::{self, Access, Books, Runner};
use crate::system_mirror::Mirrors;

/// The computer's own stores, as the core process keeps them.
pub struct System {
    pub dav: Arc<LocalServer>,
    /// Contacts from the system, where the platform reads its address books.
    pub contacts: Option<Arc<Runner>>,
    /// The events mirror into the platform's calendar store, where it has one.
    pub mirrors: Option<Arc<Mirrors>>,
    /// Calendars from the system, over the same store.
    pub calendars: Option<Arc<system_calendars::Runner>>,
    /// This computer's reminders in the Calendar window (D-0082), where the platform keeps any.
    pub reminders: Option<Arc<crate::reminders::Reminders>>,
}

impl System {
    /// The parts of a process whose data folder is `data`: the server keeping credentials in `keyring`, the contacts'
    /// sync over `books` and the calendars' mirror and sync over `events`, where there are any. Nothing runs until
    /// [`System::follow`].
    pub fn new(data: &Path, keyring: Arc<dyn Keyring>, books: Option<Arc<dyn Books>>, events: Option<Arc<dyn EventStore>>) -> Arc<Self> {
        Self::with_reminders(data, keyring, books, events, None)
    }

    /// The same, with the platform's store of reminders for the Calendar window (`crate::reminders`), its setting kept
    /// in the process's settings file.
    pub fn with_reminders(
        data: &Path,
        keyring: Arc<dyn Keyring>,
        books: Option<Arc<dyn Books>>,
        events: Option<Arc<dyn EventStore>>,
        reminders: Option<Arc<dyn crate::reminders::Store>>,
    ) -> Arc<Self> {
        let record = events.map(|events| RecordCalendar::new(data, events));
        let calendars = record.as_ref().map(|record| system_calendars::Runner::new(RecordCalendars::new(Arc::clone(record))));
        let reminders = reminders.map(|store| crate::reminders::Reminders::new(store, Some(data.join(crate::preferences::FILE))));
        Arc::new(Self { dav: LocalServer::new(data, keyring), contacts: books.map(Runner::new), mirrors: record.map(Mirrors::new), calendars, reminders })
    }

    /// Rings whenever what the Sync page shows of them may have changed.
    pub fn told(&self) -> Vec<watch::Receiver<u64>> {
        let mut told = vec![self.dav.told()];
        if let Some(contacts) = &self.contacts {
            told.push(contacts.told());
        }
        if let Some(mirrors) = &self.mirrors {
            told.push(mirrors.told());
        }
        if let Some(calendars) = &self.calendars {
            told.push(calendars.told());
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
            tasks.push(tokio::spawn(runs(Arc::clone(contacts), accounts.clone(), Arc::clone(&guard), conditions.clone())).abort_handle());
        }
        if let Some(mirrors) = &self.mirrors {
            tasks.push(tokio::spawn(mirror(Arc::clone(mirrors), accounts.clone())).abort_handle());
        }
        if let Some(calendars) = &self.calendars {
            tasks.push(tokio::spawn(calendar_runs(Arc::clone(calendars), accounts, guard, conditions)).abort_handle());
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
                                    let found = chosen.iter().find_map(|(account, books)| {
                                        let one = books.iter().find(|each| each.id == book.id)?;
                                        Some(((account.user_id.clone(), label_of(served, account)), one.synced_at.is_some()))
                                    });
                                    let state = found.as_ref().map(|((user_id, _), _)| contacts.state(user_id, &book.id)).unwrap_or_default();
                                    let synced_before = found.as_ref().is_some_and(|(_, synced)| *synced);
                                    BookRow { book, into: found.map(|(into, _)| into), state, synced_before }
                                })
                                .collect(),
                        )
                    }
                },
            }),
        };
        let accounts = open.iter().map(|(account, _)| (account.user_id.clone(), label_of(served, account))).collect();
        let (mirror, calendars, calendar_targets) = self.calendar_page(served, &open).await;
        SystemPage { serve, server_line: self.dav.line(), url: self.dav.url(), books, accounts, mirror, calendars, calendar_targets }
    }

    /// The Sync page's rows of the system's calendars: the mirror's accounts and questions, and the system's calendars
    /// with each one's Proton calendar and state (the stores and the platform, no request).
    async fn calendar_page(&self, served: &[Served], open: &[(Account, Arc<OpenAccount>)]) -> (Option<MirrorPage>, Option<CalendarsShown>, Vec<CalendarTarget>) {
        let mut listed = Vec::new();
        for (account, open) in open {
            // As last listed, from memory or the store: no request.
            listed.push((account, open, open.listed_calendars().await.ok().flatten().unwrap_or_default()));
        }
        let mirror = match &self.mirrors {
            None => None,
            Some(mirrors) => {
                let unavailable = match mirrors.calendar().unavailable().await {
                    // Turning it on asks the person.
                    Some(why) if why == system_calendars::NOT_ASKED => None,
                    other => other,
                };
                let mut accounts = Vec::new();
                for (account, open, calendars) in &listed {
                    let pass = mirrors.pass(&account.user_id);
                    accounts.push(MirrorAccount {
                        user_id: account.user_id.clone(),
                        label: label_of(served, account),
                        calendars: calendars.iter().map(|calendar| (calendar.id.clone(), calendar.name.clone())).collect(),
                        chosen: open.system_calendars().await.unwrap_or_default(),
                        asking: pass.as_ref().map(|pass| pass.asking.clone()).unwrap_or_default(),
                        trouble: pass.and_then(|pass| pass.unavailable),
                    });
                }
                Some(MirrorPage { unavailable, accounts })
            }
        };
        let targets: Vec<CalendarTarget> = listed
            .iter()
            .map(|(account, _, calendars)| CalendarTarget {
                user_id: account.user_id.clone(),
                label: label_of(served, account),
                calendars: calendars.iter().filter(|calendar| calendar.writable && !calendar.disabled).map(|calendar| (calendar.id.clone(), calendar.name.clone())).collect(),
            })
            .collect();
        let calendars = match &self.calendars {
            None => None,
            Some(runner) => Some(match runner.access().await {
                Access::NotAsked => CalendarsShown::Ask,
                Access::Denied => CalendarsShown::Refused(system_calendars::DENIED.to_owned()),
                Access::Allowed => match runner.sources().await {
                    Err(why) => CalendarsShown::Refused(why),
                    Ok(sources) => {
                        let mut chosen = Vec::new();
                        for (account, open, calendars) in &listed {
                            chosen.push((account, calendars, open.calendars_from_system().await.unwrap_or_default()));
                        }
                        CalendarsShown::Read(
                            sources
                                .into_iter()
                                .map(|source| {
                                    let found = chosen.iter().find_map(|(account, calendars, picked)| {
                                        let one = picked.iter().find(|each| each.id == source.id)?;
                                        let name = calendars.iter().find(|calendar| calendar.id == one.calendar_id).map(|calendar| calendar.name.clone()).unwrap_or_default();
                                        Some((
                                            CalendarInto { user_id: account.user_id.clone(), label: label_of(served, account), calendar_id: one.calendar_id.clone(), calendar_name: name },
                                            one.synced_at.is_some(),
                                        ))
                                    });
                                    let state = found.as_ref().map(|(into, _)| runner.state(&into.user_id, &source.id)).unwrap_or_default();
                                    let synced_before = found.as_ref().is_some_and(|(_, synced)| *synced);
                                    CalendarRow { source, into: found.map(|(into, _)| into), state, synced_before }
                                })
                                .collect(),
                        )
                    }
                },
            }),
        };
        (mirror, calendars, targets)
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

/// The events mirror following the accounts served: each open account followed, an account signed out losing its
/// copies, and the first time the accounts are known, the copies of any other account taken away. Every mirror stops
/// with this task.
async fn mirror(mirrors: Arc<Mirrors>, mut accounts: watch::Receiver<Arc<Vec<Served>>>) {
    struct Stop(Arc<Mirrors>);
    impl Drop for Stop {
        fn drop(&mut self) {
            self.0.stop();
        }
    }
    let _stop = Stop(Arc::clone(&mirrors));
    let mut known: HashSet<String> = HashSet::new();
    let mut strays_looked = false;
    loop {
        let served = Arc::clone(&accounts.borrow_and_update());
        let now: HashSet<String> = served.iter().map(|each| each.account.user_id.clone()).collect();
        for gone in known.difference(&now) {
            mirrors.signed_out(gone);
        }
        let open: Vec<Arc<OpenAccount>> = open_of(&served).into_iter().map(|(_, open)| open).collect();
        let first = !strays_looked && !now.is_empty();
        strays_looked |= first;
        mirrors.follow(&open, &now.iter().cloned().collect::<Vec<_>>(), first);
        known = now;
        if accounts.changed().await.is_err() {
            return;
        }
    }
}

/// The calendars' runs the person did not ask for: after a while, then every quarter of an hour, not while the request
/// guard has stopped anything or the platform holds the background back.
async fn calendar_runs(
    calendars: Arc<system_calendars::Runner>,
    accounts: watch::Receiver<Arc<Vec<Served>>>,
    guard: Arc<crate::guard::Guard>,
    conditions: Option<Arc<dyn Conditions>>,
) {
    tokio::time::sleep(system_calendars::FIRST_AFTER).await;
    loop {
        let held = conditions.as_ref().is_some_and(|conditions| conditions.held_back());
        // Not before the person has let Cera read the calendars: a run never asks them.
        if guard.stops_made().is_empty() && !held && calendars.access().await == Access::Allowed {
            let open = open_of(&accounts.borrow()).into_iter().map(|(_, open)| open).collect();
            calendars.run(open);
        }
        tokio::time::sleep(system_calendars::EVERY).await;
    }
}

//! The [`Backend`] over one open account: its calendars and its address book, read from Cera's store alone and
//! written through the windows' own paths (`calendar::dav`, `contacts::dav`).
//!
//! Each collection's path segment is a tag that names nothing (a calendar's ID is Proton's, and says nothing a
//! client needs); the address book is `default`. What a client named an item is kept in [`super::state`].

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use mail_stash::params;
use mail_stash::stash::StashError;

use super::state::{self, Current};
use super::xml::{CALDAV, CARDDAV};
use super::{Backend, Body, Changes, Collection, Condition, DavError, Kind, Listing, Principal, Written};
use crate::calendar::CalendarInfo;
use crate::calendar::dav::incoming;
use crate::contacts::dav::incoming_card;
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// The address book's path segment: an account has one.
pub const ADDRESS_BOOK: &str = "default";

/// How many writes (a `PUT` or a `DELETE`) other apps may make to an account in [`WRITES_WINDOW`]: more than a person
/// makes by hand, few enough that a client caught in a loop costs Proton little. Past it a write is answered 503 with
/// `Retry-After`, and asks Proton nothing.
pub const WRITES: usize = 20;
pub const WRITES_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);

/// The writes of the last [`WRITES_WINDOW`].
#[derive(Default)]
struct Writes {
    at: std::sync::Mutex<std::collections::VecDeque<std::time::Instant>>,
}

impl Writes {
    /// One more write, or how many seconds until one may be made.
    fn take(&self) -> Result<(), DavError> {
        let mut at = self.at.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        while at.front().is_some_and(|first| first.elapsed() >= WRITES_WINDOW) {
            at.pop_front();
        }
        if at.len() >= WRITES {
            let wait = at.front().map_or(WRITES_WINDOW, |first| WRITES_WINDOW.saturating_sub(first.elapsed()));
            return Err(DavError::Paced(wait.as_secs().max(1)));
        }
        at.push_back(std::time::Instant::now());
        Ok(())
    }
}

/// One account as the DAV server serves it.
pub struct AccountDav {
    account: Arc<OpenAccount>,
    principal: Principal,
    /// Held while a collection's record is read or written, and through every write: one client's change at a time
    /// per account, as one person's edits are.
    lock: tokio::sync::Mutex<()>,
    writes: Writes,
}

/// The record's name of a collection, kind and all.
fn record(kind: Kind, id: &str) -> String {
    match kind {
        Kind::Calendar => format!("calendar-{id}"),
        Kind::AddressBook => format!("contacts-{id}"),
    }
}

fn suffix(kind: Kind) -> &'static str {
    match kind {
        Kind::Calendar => ".ics",
        Kind::AddressBook => ".vcf",
    }
}

fn calendar_tag(calendar: &CalendarInfo) -> String {
    super::tag("calendar", &calendar.id)
}

impl AccountDav {
    pub fn new(account: Arc<OpenAccount>, principal: Principal) -> Self {
        AccountDav { account, principal, lock: tokio::sync::Mutex::new(()), writes: Writes::default() }
    }

    pub fn account(&self) -> &Arc<OpenAccount> {
        &self.account
    }

    /// The calendars as last listed (no request); none until a window has listed them once on this computer.
    async fn calendars(&self) -> Result<Vec<CalendarInfo>, DavError> {
        Ok(self.account.listed_calendars().await?.unwrap_or_default())
    }

    async fn calendar(&self, id: &str) -> Result<CalendarInfo, DavError> {
        self.calendars().await?.into_iter().find(|calendar| calendar_tag(calendar) == id).ok_or(DavError::NotFound)
    }

    /// Which collection `id` is.
    async fn kind_of(&self, id: &str) -> Result<(Kind, Option<CalendarInfo>), DavError> {
        if id == ADDRESS_BOOK {
            return Ok((Kind::AddressBook, None));
        }
        Ok((Kind::Calendar, Some(self.calendar(id).await?)))
    }

    /// The collection's items as the store has them now, by UID.
    async fn current(&self, calendar: Option<&CalendarInfo>) -> Result<BTreeMap<String, Current>, DavError> {
        match calendar {
            Some(calendar) => Ok(self.account.dav_events(&calendar.id).await?),
            None => Ok(self.account.dav_cards().await?.into_iter().map(|(key, card)| (key, card.current)).collect()),
        }
    }

    /// The UID of the item named `name`: as the record has it, else the name less its suffix (an item listed by its
    /// UID, or about to be made).
    async fn key_for(&self, kind: Kind, id: &str, name: &str) -> Result<Option<String>, DavError> {
        let mut tether = self.account.context().user_stash().connection();
        Ok(state::key_of(&mut tether, &record(kind, id), name).await?)
    }
}

#[async_trait]
impl Backend for AccountDav {
    fn principal(&self) -> Principal {
        self.principal.clone()
    }

    async fn collections(&self) -> Result<Vec<Collection>, DavError> {
        let mut collections: Vec<Collection> = self
            .calendars()
            .await?
            .into_iter()
            .map(|calendar| Collection {
                id: calendar_tag(&calendar),
                kind: Kind::Calendar,
                name: calendar.name.clone(),
                color: Some(calendar.color.clone()).filter(|color| color.starts_with('#')),
                description: calendar.description.clone(),
                writable: calendar.writable,
            })
            .collect();
        collections.push(Collection {
            id: ADDRESS_BOOK.to_owned(),
            kind: Kind::AddressBook,
            name: "Contacts".to_owned(),
            color: None,
            description: String::new(),
            writable: true,
        });
        Ok(collections)
    }

    async fn listing(&self, collection: &str) -> Result<Listing, DavError> {
        let (kind, calendar) = self.kind_of(collection).await?;
        let _held = self.lock.lock().await;
        let current = self.current(calendar.as_ref()).await?;
        let mut tether = self.account.context().user_stash().connection();
        Ok(state::listing(&mut tether, &record(kind, collection), &current, suffix(kind)).await?)
    }

    async fn changes(&self, collection: &str, token: &str) -> Result<Changes, DavError> {
        let (kind, calendar) = self.kind_of(collection).await?;
        let _held = self.lock.lock().await;
        let current = self.current(calendar.as_ref()).await?;
        let mut tether = self.account.context().user_stash().connection();
        state::changes(&mut tether, &record(kind, collection), &current, suffix(kind), token).await?
    }

    async fn read(&self, collection: &str, names: &[String]) -> Result<Vec<(String, Result<Body, DavError>)>, DavError> {
        let (kind, calendar) = self.kind_of(collection).await?;
        let mut keys = Vec::new();
        for name in names {
            keys.push(self.key_for(kind, collection, name).await?);
        }
        let wanted: Vec<String> = keys.iter().flatten().cloned().collect();
        let mut bodies = match &calendar {
            Some(calendar) => self.account.dav_read_events(calendar, &wanted).await?,
            None => self.account.dav_read_cards(&wanted).await?,
        }
        .into_iter();
        Ok(names
            .iter()
            .zip(keys)
            .map(|(name, key)| (name.clone(), if key.is_some() { bodies.next().unwrap_or(Err(DavError::NotFound)) } else { Err(DavError::NotFound) }))
            .collect())
    }

    async fn write(&self, collection: &str, name: &str, body: &str, condition: &Condition) -> Result<Written, DavError> {
        let (kind, calendar) = self.kind_of(collection).await?;
        let _held = self.lock.lock().await;
        self.writes.take()?;
        let record = record(kind, collection);
        let mut tether = self.account.context().user_stash().connection();
        // Brought in step first, so a name and a UID are as the store has them now.
        let current = self.current(calendar.as_ref()).await?;
        state::listing(&mut tether, &record, &current, suffix(kind)).await?;
        let named = state::key_of(&mut tether, &record, name).await?;
        let namespace = if kind == Kind::Calendar { CALDAV } else { CARDDAV };
        let written = match &calendar {
            Some(calendar) => {
                let incoming = incoming(body)?;
                let uid = incoming.uid.clone();
                check_uid(&mut tether, &record, collection, namespace, name, named.as_deref(), &uid).await?;
                let written = self.account.dav_write_event(calendar, incoming, condition).await?;
                (written, uid)
            }
            None => {
                let card = incoming_card(body)?;
                // A card with no UID is the one named, or a new one under its name.
                let uid = match (&card.uid, &named) {
                    (Some(uid), _) => uid.clone(),
                    (None, Some(named)) => named.clone(),
                    (None, None) => return Err(DavError::refused(CARDDAV, "valid-address-data", "A new card needs a UID")),
                };
                check_uid(&mut tether, &record, collection, namespace, name, named.as_deref(), &uid).await?;
                let key = named.clone().or_else(|| current.contains_key(&uid).then(|| uid.clone()));
                let written = self.account.dav_write_card(key.as_deref(), card, condition).await?;
                // A new card's UID is the client's; its key in the listing is that UID.
                (written, key.unwrap_or(uid))
            }
        };
        if written.0 == Written::Created {
            state::name_item(&mut tether, &record, name, &written.1).await?;
        }
        Ok(written.0)
    }

    async fn remove(&self, collection: &str, name: &str, condition: &Condition) -> Result<(), DavError> {
        let (kind, calendar) = self.kind_of(collection).await?;
        let _held = self.lock.lock().await;
        self.writes.take()?;
        let record = record(kind, collection);
        let mut tether = self.account.context().user_stash().connection();
        let current = self.current(calendar.as_ref()).await?;
        state::listing(&mut tether, &record, &current, suffix(kind)).await?;
        let key = state::key_of(&mut tether, &record, name).await?.ok_or(DavError::NotFound)?;
        match &calendar {
            Some(calendar) => self.account.dav_remove_event(&calendar.id, &key, condition).await,
            None => self.account.dav_remove_card(&key, condition).await,
        }
    }
}

/// Whether an object with `uid` may be written as `name`: an item keeps its UID (a changed one is another item), and
/// a UID is one item's (RFC 4791 5.3.2.1, `no-uid-conflict`).
async fn check_uid(
    tether: &mut mail_stash::stash::Tether,
    record: &str,
    collection: &str,
    namespace: &'static str,
    name: &str,
    named: Option<&str>,
    uid: &str,
) -> Result<(), DavError> {
    if let Some(named) = named
        && named != uid
    {
        return Err(DavError::refused(namespace, "no-uid-conflict", "An item's UID cannot change"));
    }
    if named.is_none()
        && let Some(other) = state::name_of(tether, record, uid).await?
        && other != name
    {
        return Err(DavError::UidConflict { namespace, existing: format!("{collection}/{other}") });
    }
    Ok(())
}

/// Whether the DAV server serves the account: off until the person turns it on (Preferences, the account's page).
/// Kept in the account's own store, so it goes with the account.
impl OpenAccount {
    pub async fn dav_on(&self) -> bool {
        let mut tether = self.context().user_stash().connection();
        if on_table(&mut tether).await.is_err() {
            return false;
        }
        tether
            .do_query("SELECT on_ FROM cera_dav_on WHERE id = 0", vec![], |mut rows| {
                rows.next().ok().flatten().and_then(|row| row.get::<_, i64>(0).ok()).is_some_and(|on| on != 0)
            })
            .await
            .unwrap_or(false)
    }

    pub async fn set_dav_on(&self, on: bool) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        on_table(&mut tether).await?;
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                tx.execute(
                    "INSERT INTO cera_dav_on (id, on_) VALUES (0, ?) ON CONFLICT (id) DO UPDATE SET on_ = excluded.on_",
                    params![i64::from(on)],
                )
                .await?;
                Ok(())
            })
            .await
            .map_err(sdk)
    }
}

async fn on_table(tether: &mut mail_stash::stash::Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("CREATE TABLE IF NOT EXISTS cera_dav_on (id INTEGER PRIMARY KEY CHECK (id = 0), on_ INTEGER NOT NULL)", vec![]).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

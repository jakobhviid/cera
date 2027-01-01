//! The Sync page's acts for the apps through the core process (DESIGN.md, "Sync"; `cera_core::contacts::bond`): Copy
//! Contacts To turned on (its preview is a form, [`crate::rules::copy`]) and off, what was added outside Cera moved into
//! the main account or deleted, and a backup restored or removed. GNOME's Preferences does the same with the same calls
//! and words ([`crate::contacts::bond::say`]); the difference is where the act runs: here it runs in the core process,
//! away from the window that asked, so the window is free while a backup fetches pictures or a restore writes, and the
//! page says what goes on ([`State`], read again every few seconds while it does).
//!
//! **What asks Proton:** the bond's own calls, once each, paced as `tests/core/guard.rs` holds them; the forms and the
//! page read the stores alone.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cera_wire::messages::Outcome;

use super::Inner;
use super::commands::Ran;
use crate::contacts::bond::page::Doing;
use crate::contacts::bond::{self, BackupFile, Leave, Options, OwnContacts, say};
use crate::contacts::{FILL_GAP, IMPORT_GAP};
use crate::core::OpenAccount;
use crate::preferences::Preferences;
use crate::rules::{Form, copy};
use crate::settings_page::names;

/// How long the last result is said on the page.
const SAID_FOR: Duration = Duration::from_secs(120);

/// What is going on on the Sync page besides what the stores say.
#[derive(Default)]
pub(super) struct State {
    busy: Mutex<BTreeMap<String, String>>,
    said: Mutex<Option<(Instant, String)>>,
}

impl State {
    fn busy(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, String>> {
        self.busy.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the account is being backed up, turned off or restored.
    fn is_busy(&self, user: &str) -> bool {
        self.busy().contains_key(user)
    }

    fn begin(&self, user: &str, words: String) {
        self.busy().insert(user.to_owned(), words);
        *self.said.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn end(&self, user: &str, said: String) {
        self.busy().remove(user);
        *self.said.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), said));
    }

    /// What the page shows of it now: the accounts busy and the last result while it is recent.
    pub(super) fn doing(&self, data: &std::path::Path, clock: &crate::remote::Clock) -> Doing {
        let said = self.said.lock().unwrap_or_else(PoisonError::into_inner).as_ref().filter(|(at, _)| at.elapsed() < SAID_FOR).map(|(_, words)| words.clone());
        let made = bond::backups(data).into_iter().filter_map(|file| Some((file.path.file_name()?.to_string_lossy().into_owned(), when(file.made, clock)))).collect();
        Doing { busy: self.busy().clone(), said, made, place: bond::backup_place(data).display().to_string() }
    }

    /// Whether anything is going on: the page reads more often.
    pub(super) fn going(&self) -> bool {
        !self.busy().is_empty()
    }
}

/// A backup's time in words: "1 January 2027, 14:05", the time in the person's clock.
fn when(made: i64, clock: &crate::remote::Clock) -> String {
    match jiff::Timestamp::from_second(made) {
        Ok(at) => {
            let zoned = at.to_zoned(jiff::tz::TimeZone::system());
            format!("{}, {}", zoned.strftime("%-d %B %Y"), clock(&zoned))
        }
        Err(_) => String::new(),
    }
}

fn refused(words: impl Into<String>) -> Ran {
    Ran { outcome: Outcome::Refused { words: words.into() }, pending: Vec::new() }
}

fn done() -> Ran {
    Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: Vec::new() }
}

fn preferences(inner: &Inner) -> Preferences {
    super::settings::preferences(inner)
}

fn options(inner: &Inner) -> Options {
    Options::from_preferences(&preferences(inner))
}

/// An open account served, with the label it is shown by.
fn served(inner: &Inner, user: &str) -> Result<(String, Arc<OpenAccount>), String> {
    let accounts = inner.accounts.borrow();
    match accounts.iter().find(|served| served.account.user_id == user) {
        Some(served) => served.open.clone().map(|open| (served.label.clone(), open)).ok_or_else(|| crate::tray::sign_in_words(&served.label)),
        None => Err("Cera has no such account.".to_owned()),
    }
}

/// The main account (Save Contacts In's, open) and the follower, with their labels.
struct Pair {
    main: Arc<OpenAccount>,
    main_label: String,
    follower: Arc<OpenAccount>,
    follower_label: String,
}

fn pair(inner: &Inner, follower: &str) -> Result<Pair, String> {
    let (follower_label, follower) = served(inner, follower)?;
    let Some(main) = preferences(inner).save_contacts_in else { return Err("Choose a main account first.".to_owned()) };
    let (main_label, main) = served(inner, &main).map_err(|_| "The main account is not open.".to_owned())?;
    Ok(Pair { main, main_label, follower, follower_label })
}

/// The form that turns Copy Contacts To on for `follower`: the preview, from the stores.
pub(super) async fn read_on(inner: &Inner, follower: &Arc<OpenAccount>) -> Result<Form, String> {
    let pair = pair(inner, &follower.user_id)?;
    let preview = bond::preview(&pair.main, &pair.main_label, &pair.follower, &pair.follower_label).await.map_err(|error| say::failed(say::NOT_LOOKED_AT, &error.to_string()))?;
    Ok(Form::CopyOn(Box::new(copy::TurnOn::new(preview))))
}

/// The form that turns it off for `follower`: whose copies it holds.
pub(super) async fn read_off(inner: &Inner, follower: &Arc<OpenAccount>) -> Result<Form, String> {
    let (label, _) = served(inner, &follower.user_id)?;
    let recorded = match bond::standing(follower).await.map_err(|error| error.to_string())? {
        bond::Standing::NotFollowing => return Err(format!("Copy Contacts To is not on for {label}.")),
        bond::Standing::Follows { main, .. } => served(inner, &main).map(|(label, _)| label).unwrap_or_else(|_| "another account".to_owned()),
    };
    Ok(Form::CopyOff(copy::TurnOff { label, recorded }))
}

/// Says the core changed what the page reads.
fn touched(inner: &Inner) {
    super::settings::touched(inner, true);
}

/// Turned on, as the form was answered: both accounts backed up, then the bond made, in the core process while the window
/// goes on; the page says where it is. `own` is the form's choice.
pub(super) fn turn_on(inner: &Inner, follower: &str, own: OwnContacts) -> Ran {
    let pair = match pair(inner, follower) {
        Ok(pair) => pair,
        Err(words) => return refused(words),
    };
    if inner.sync.is_busy(follower) {
        return refused("That account is being worked on already.");
    }
    let bond = Arc::clone(&inner.bond);
    let options = Options { only: Options::live_limit(), ..options(inner) };
    inner.sync.begin(follower, say::backing_up(&pair.main_label, &pair.follower_label));
    touched(inner);
    let (state, revs, user) = (Arc::clone(&inner.sync), inner.revs.clone(), follower.to_owned());
    tokio::spawn(async move {
        let ran = say::turn_on(&pair.main, &pair.main_label, &pair.follower, &pair.follower_label, own, &options, FILL_GAP).await;
        let said = match ran {
            Ok(said) => {
                bond.changed();
                said
            }
            Err(problem) => say::failed(say::NOT_STARTED, &problem),
        };
        state.end(&user, said);
        revs.send_modify(|revs| {
            revs.here += 1;
            revs.proton += 1;
        });
    });
    done()
}

/// Turned off, as the form was answered: the copies removed or kept. The runner is stopped first, so it does not copy to
/// the account it is being taken from.
pub(super) fn turn_off(inner: &Inner, follower: &str, leave: Leave) -> Ran {
    let (label, open) = match served(inner, follower) {
        Ok(found) => found,
        Err(words) => return refused(words),
    };
    if inner.sync.is_busy(follower) {
        return refused("That account is being worked on already.");
    }
    let bond = Arc::clone(&inner.bond);
    let options = options(inner);
    inner.sync.begin(follower, say::TURNING_OFF.to_owned());
    touched(inner);
    let (state, revs, user) = (Arc::clone(&inner.sync), inner.revs.clone(), follower.to_owned());
    tokio::spawn(async move {
        let hold = bond.hold();
        let said = match bond::leave(&open, leave, &options).await {
            Ok(ran) => say::left(&ran, leave, &label),
            Err(error) => say::failed(say::NOT_TURNED_OFF, &error.to_string()),
        };
        drop(hold);
        state.end(&user, said);
        revs.send_modify(|revs| {
            revs.here += 1;
            revs.proton += 1;
        });
    });
    done()
}

/// The file the page named, from the backups there are.
fn backup_named(inner: &Inner, name: &str) -> Result<BackupFile, String> {
    let data = super::settings::data(inner).ok_or("Cera keeps no backups here.")?;
    bond::backups(&data).into_iter().find(|file| file.path.file_name().is_some_and(|each| each == name)).ok_or_else(|| "That backup is gone.".to_owned())
}

/// A change of the Sync page that is one of the bond's acts, by the setting's name; none for any other.
pub(super) async fn change(inner: &Inner, setting: &str) -> Option<Ran> {
    if let Some(rest) = setting.strip_prefix(names::BOND_MOVE) {
        return Some(outside(inner, rest, false));
    }
    if let Some(rest) = setting.strip_prefix(names::BOND_DELETE) {
        return Some(outside(inner, rest, true));
    }
    if let Some(name) = setting.strip_prefix(names::BOND_RESTORE) {
        return Some(restore(inner, name));
    }
    if let Some(name) = setting.strip_prefix(names::BOND_REMOVE) {
        return Some(remove(inner, name));
    }
    None
}

/// Move to the main account, or Delete, what was added outside Cera in a follower: `rest` is the follower and the contacts'
/// IDs, as the page showed them. Delete writes a backup of them first.
fn outside(inner: &Inner, rest: &str, delete: bool) -> Ran {
    let Some((follower, ids)) = rest.split_once(':') else { return refused("That is not something Cera can do.") };
    let ids: Vec<u64> = ids.split(',').filter_map(|id| id.parse().ok()).collect();
    if ids.is_empty() {
        return refused("No contact was named.");
    }
    let pair = match pair(inner, follower) {
        Ok(pair) => pair,
        Err(words) => return refused(words),
    };
    if inner.sync.is_busy(follower) {
        return refused("That account is being worked on already.");
    }
    let bond = Arc::clone(&inner.bond);
    let options = options(inner);
    inner.sync.begin(follower, if delete { say::DELETING.to_owned() } else { say::moving(&pair.main_label) });
    touched(inner);
    let (state, revs, user) = (Arc::clone(&inner.sync), inner.revs.clone(), follower.to_owned());
    tokio::spawn(async move {
        let said = if delete {
            match bond::delete_outside(&pair.follower, say::DELETE_WHY, &ids).await {
                Ok(ran) => say::deleted(&ran),
                Err(error) => say::failed(say::NOT_DELETED, &error.to_string()),
            }
        } else {
            match bond::move_to_main(&pair.main, &pair.follower, &ids, &options).await {
                Ok(ran) => {
                    bond.changed();
                    say::moved(&pair.main_label, &ran)
                }
                Err(error) => say::failed(say::NOT_MOVED, &error.to_string()),
            }
        };
        state.end(&user, said);
        revs.send_modify(|revs| {
            revs.here += 1;
            revs.proton += 1;
        });
    });
    done()
}

/// "Only in Work"'s Bring In or Delete… in Contacts: the same acts as [`outside`], awaited, so the window says how it
/// went; the Sync page shows it under way meanwhile. The follower's label and what was done, or why not, in the bond's
/// words.
pub(super) async fn only_in(inner: &Inner, follower: &str, ids: &[u64], delete: bool) -> Result<String, String> {
    let pair = pair(inner, follower)?;
    if inner.sync.is_busy(follower) {
        return Err("That account is being worked on already.".to_owned());
    }
    inner.sync.begin(follower, if delete { say::DELETING.to_owned() } else { say::moving(&pair.main_label) });
    touched(inner);
    let done = if delete {
        bond::delete_outside(&pair.follower, say::DELETE_WHY, ids).await.map(|ran| say::deleted(&ran)).map_err(|error| say::failed(say::NOT_DELETED, &error.to_string()))
    } else {
        match bond::move_to_main(&pair.main, &pair.follower, ids, &options(inner)).await {
            Ok(ran) => {
                inner.bond.changed();
                Ok(say::moved(&pair.main_label, &ran))
            }
            Err(error) => Err(say::failed(say::NOT_MOVED, &error.to_string())),
        }
    };
    inner.sync.end(follower, done.clone().unwrap_or_else(|words| words));
    inner.revs.send_modify(|revs| {
        revs.here += 1;
        revs.proton += 1;
    });
    done
}

/// The label of the follower and its main account, for "Only in Work"'s notice and question.
pub(super) fn only_in_labels(inner: &Inner, follower: &str) -> Result<(String, String), String> {
    pair(inner, follower).map(|pair| (pair.follower_label, pair.main_label))
}

/// Restore: the account put back as the backup has it.
fn restore(inner: &Inner, name: &str) -> Ran {
    let file = match backup_named(inner, name) {
        Ok(file) => file,
        Err(words) => return refused(words),
    };
    let Some((label, account)) = file.user_id.as_deref().and_then(|user| served(inner, user).ok()) else { return refused("That backup's account is not open.") };
    let user = account.user_id.clone();
    if inner.sync.is_busy(&user) {
        return refused("That account is being worked on already.");
    }
    inner.sync.begin(&user, say::restoring(&label));
    touched(inner);
    let (state, revs) = (Arc::clone(&inner.sync), inner.revs.clone());
    tokio::spawn(async move {
        let said = match bond::restore(&account, &label, &file, IMPORT_GAP).await {
            Ok(restored) => say::restored(&restored),
            Err(error) => say::failed(say::NOT_RESTORED, &error.to_string()),
        };
        state.end(&user, said);
        revs.send_modify(|revs| {
            revs.here += 1;
            revs.proton += 1;
        });
    });
    done()
}

/// Remove: the backup's file and its line in the list.
fn remove(inner: &Inner, name: &str) -> Ran {
    let file = match backup_named(inner, name) {
        Ok(file) => file,
        Err(words) => return refused(words),
    };
    let Some(data) = super::settings::data(inner) else { return refused("Cera keeps no backups here.") };
    if let Err(error) = bond::remove_backup(&data, &file) {
        return refused(say::failed(say::NOT_REMOVED, &error.to_string()));
    }
    touched(inner);
    done()
}

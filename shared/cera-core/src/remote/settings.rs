//! The Settings window's side of the core process (docs/design/mac.md, 3.6): the pages of `settings_page` as views,
//! and a change of one setting as the core does it.
//!
//! - **Views.** [`View::Settings`](cera_wire::views::View::Settings) holds every page: Cera's own settings from
//!   `settings.json`, each account's settings at Proton from the SDK's store (and the calendar's from what the core kept
//!   of Proton's, asked at most once in a few minutes: GNOME's Preferences reads the same on opening), the accounts and
//!   the AI agents' choices. It is read when it opens, when an account comes or goes, when a change is made, every
//!   [`LOOK_EVERY`] (a setting changed on another device) and, while content search downloads, every
//!   [`WHILE_INDEXING`] (its progress, as GNOME's row), never because the store rang. [`View::Preferences`](
//!   cera_wire::views::View::Preferences) is Cera's own settings alone, for what follows them outside the window; it
//!   reads a file and asks nothing.
//! - **A change** is kept by the core, on this computer or at Proton ([`change`]): one request for a Proton setting
//!   whose value differs, none for the value it has, and a refusal leaves the setting as it was and says why.
//! - **Sign Out** takes the account out of what is served first, so the views let go of it, then ends its session at
//!   Proton and takes its mail and keys off this computer (`OpenAccount::sign_out_alone`); an account Proton had
//!   signed out is only forgotten. Where it cannot be signed out the account is opened again and the words say why.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use cera_wire::messages::{Change, Outcome, Value};
use cera_wire::views::SettingsRow;
use tokio::sync::watch;

use super::commands::Ran;
use super::{Inner, Served};
use crate::account_names::{AccountNames, NameError, Tint};
use crate::commands::Platform;
use crate::core::OpenAccount;
use crate::mcp::accounts::AgentAccounts;
use crate::preferences::Preferences;
use crate::settings::ProtonSettings;
use crate::settings_page::{self, AccountInput, Inputs, LoginState, NewMailInput, names};
use crate::settings_rows::SettingId;

/// How often the Settings window's rows are read again while it is open, for a setting changed on another device. The
/// accounts' own settings are the store's; the calendar's are asked of Proton at most once in a few minutes
/// (`OpenAccount::calendar_settings`), never more often for this.
pub(super) const LOOK_EVERY: Duration = Duration::from_secs(30);

/// How often the Sync page is read again while a copy goes on.
const WHILE_COPYING: Duration = Duration::from_secs(3);
/// While an account's messages are being downloaded for content search, the page reads its progress from the store again
/// at GNOME's pace (no request), so "Downloading messages: 4,210 of 10,000" moves as it does there.
const WHILE_INDEXING: Duration = Duration::from_secs(2);

/// How long a sign-out waits for what holds the account to let go.
const SIGN_OUT_WAIT: Duration = Duration::from_secs(10);

/// What the page changes say to the views: which kind of thing moved, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Revs {
    /// Something of this computer's: a setting, a name, a choice of agents.
    pub(super) here: u64,
    /// A setting of Proton's was written: the accounts' settings are read again.
    pub(super) proton: u64,
}

/// Open at Login as the platform says it, and how it is switched.
pub trait LoginItem: Send + Sync {
    /// Whether it is on, in words, and whether turning it on is the person's in System Settings.
    fn state(&self) -> LoginState;
    /// Switches it, and says how it stands afterwards.
    fn set(&self, on: bool) -> LoginState;
}

pub(super) fn data(inner: &Inner) -> Option<std::path::PathBuf> {
    inner.serving.data.clone()
}

pub(super) fn preferences(inner: &Inner) -> Preferences {
    data(inner).map(|data| Preferences::load(&data.join(crate::preferences::FILE))).unwrap_or_default()
}

/// Cera's own settings, as the rows say them, with the time of day in the platform's clock.
fn hour_words(inner: &Inner, at: u8) -> String {
    if at == 24 {
        return "Midnight".to_owned();
    }
    let time = jiff::civil::DateTime::constant(2026, 1, 15, at as i8, 0, 0, 0);
    match time.to_zoned(jiff::tz::TimeZone::system()) {
        Ok(zoned) => (inner.serving.clock)(&zoned),
        Err(_) => format!("{at:02}:00"),
    }
}

/// What the store holds of an account that Settings shows beside its Proton settings: New Mail and its places, the
/// addresses, the plan. All of it from the store, asking Proton nothing.
#[derive(Default)]
struct Held {
    new_mail: Option<NewMailInput>,
    addresses: Vec<String>,
    plan: Option<crate::plan::Plan>,
    /// The calendars it may write to, for Default Calendar.
    calendars: Vec<(String, String)>,
    /// Its content search, from its store.
    content: Option<crate::content_search::ContentState>,
}

/// What each account's Proton settings were when last read, for a read that is not due again.
#[derive(Default)]
pub(super) struct Read {
    kept: HashMap<String, Option<ProtonSettings>>,
    held: HashMap<String, Held>,
    /// Copy Contacts To as the stores say it, with two accounts or more.
    sync: Option<crate::contacts::bond::page::SyncPage>,
    /// Serve to Other Apps and Contacts from the System, where the process keeps them; read on its own, as they ring.
    system: Option<settings_page::SystemPage>,
}

impl Read {
    /// Whether a first copy goes on, or the Sync page's act is under way: the page reads again every few seconds.
    fn copying(&self, inner: &Inner) -> bool {
        use crate::contacts::bond::page::State;
        inner.sync.going()
            || self.sync.as_ref().and_then(|sync| sync.between.as_ref()).is_some_and(|between| {
                between.followers.iter().any(|follower| matches!(&follower.state, State::On(on) if on.fraction.is_some()))
            })
    }

    /// Whether the Sync page is saying the last result ("Just Now"): it reads the stores again at the quick pace until
    /// the words are old, so they go when they are (else they stayed until the next act or the slow look).
    fn saying(&self) -> bool {
        self.sync.as_ref().is_some_and(|sync| sync.doing.said.is_some())
    }

    /// Whether an account's content search is downloading: its progress row reads again every two seconds.
    fn indexing(&self) -> bool {
        self.held.values().any(|held| held.content.as_ref().is_some_and(|content| content.phase == crate::content_search::Phase::Downloading))
    }

    /// Reads the content search's progress again, and nothing else (its store alone, no request).
    async fn progress(&mut self, served: &[Served]) {
        for served in served {
            let (Some(open), Some(held)) = (&served.open, self.held.get_mut(&served.account.user_id)) else { continue };
            held.content = open.content_search().await.ok();
        }
    }

    /// Reads the accounts' settings from the store, for `served` open accounts; those signed out have none.
    async fn again(&mut self, served: &[Served], inner: &Inner) {
        let mut kept = HashMap::new();
        let mut held = HashMap::new();
        for served in served {
            let Some(open) = &served.open else { continue };
            held.insert(served.account.user_id.clone(), Held::of(open).await);
            let read = match open.proton_settings().await {
                Ok(settings) => Some(settings),
                Err(error) => {
                    tracing::warn!(%error, "an account's settings could not be read");
                    None
                }
            };
            kept.insert(served.account.user_id.clone(), read);
        }
        self.kept = kept;
        self.held = held;
        self.sync = sync_page(served, inner).await;
    }
}

/// The Sync page's Copy Contacts To, read from the stores alone (no request).
async fn sync_page(served: &[Served], inner: &Inner) -> Option<crate::contacts::bond::page::SyncPage> {
    use crate::contacts::bond::{Options, page};
    let preferences = preferences(inner);
    let data = data(inner)?;
    let opened: Vec<page::Held<'_>> =
        served.iter().filter_map(|each| each.open.as_deref().map(|account| page::Held { account, label: each.label.as_str() })).collect();
    match page::read(&opened, preferences.save_contacts_in.as_deref(), &data, &Options::from_preferences(&preferences)).await {
        Ok(mut page) => {
            page.doing = inner.sync.doing(&data, &inner.serving.clock);
            Some(page)
        }
        Err(error) => {
            tracing::warn!(%error, "the Sync page's copies could not be read");
            None
        }
    }
}

impl Held {
    async fn of(open: &OpenAccount) -> Held {
        let choices = open.notification_choices().await;
        let places = open.places().await.map(|places| crate::notify::choosable(&places));
        let new_mail = match (choices, places) {
            (Ok(choices), Ok(places)) => Some(NewMailInput { choices, places }),
            (Ok(choices), Err(error)) => {
                tracing::warn!(%error, "an account's folders could not be read for New Mail");
                Some(NewMailInput { choices, places: Vec::new() })
            }
            (Err(error), _) => {
                tracing::warn!(%error, "an account's New Mail choice could not be read");
                None
            }
        };
        let addresses = open.address_signatures().await.map(|read| read.into_iter().map(|each| each.email).collect()).unwrap_or_default();
        // Default Calendar chooses among the calendars the person may write to: the list as last listed, from memory
        // or the store, and no request (a window reads the store only; the core's first look and the Calendar window
        // list the calendars). None listed yet: the row says it is not read.
        let calendars = open
            .listed_calendars()
            .await
            .ok()
            .flatten()
            .map(|calendars| calendars.into_iter().filter(|calendar| calendar.writable).map(|calendar| (calendar.id, calendar.name)).collect())
            .unwrap_or_default();
        Held { new_mail, addresses, plan: open.plan().await.ok(), calendars, content: open.content_search().await.ok() }
    }
}

/// The rows of the Settings window now (`proton`) or of Cera's own settings alone, from `read`.
pub(super) fn rows(inner: &Inner, proton: bool, read: &Read) -> Vec<SettingsRow> {
    let preferences = preferences(inner);
    let names = data(inner).map(|data| AccountNames::load(&data.join(crate::account_names::FILE))).unwrap_or_default();
    let agents = data(inner).map(|data| AgentAccounts::load(&data.join(crate::mcp::accounts::FILE))).unwrap_or_default();
    let served = Arc::clone(&inner.accounts.borrow());
    let accounts: Vec<AccountInput> = served
        .iter()
        .map(|served| AccountInput {
            key: served.account.user_id.clone(),
            label: served.label.clone(),
            name: names.name(&served.account.user_id).unwrap_or_default().to_owned(),
            tint: served.tint,
            address: crate::account_names::address_label(&served.account),
            signed_out: served.open.is_none(),
            proton: read.kept.get(&served.account.user_id).cloned().flatten(),
            agents_see: agents.sees(&served.account.user_id),
            new_mail: read.held.get(&served.account.user_id).and_then(|held| held.new_mail.clone()),
            addresses: read.held.get(&served.account.user_id).map(|held| held.addresses.clone()).unwrap_or_default(),
            plan: read.held.get(&served.account.user_id).and_then(|held| held.plan),
            calendars: read.held.get(&served.account.user_id).map(|held| held.calendars.clone()).unwrap_or_default(),
            content: read.held.get(&served.account.user_id).and_then(|held| held.content.clone()),
        })
        .collect();
    let login = inner.serving.login.as_ref().map(|login| login.state());
    let offer = !proton && login.is_some() && crate::login::offer_due(&preferences);
    let mut rows = settings_page::rows(&Inputs {
        platform: Platform::Mac,
        preferences: &preferences,
        login,
        accounts: &accounts,
        agents_connected: *inner.agents_connected.borrow(),
        proton,
        hour: &|at| hour_words(inner, at),
        agent_command: inner.serving.agent_command.as_deref(),
        sync: read.sync.as_ref(),
        system: read.system.as_ref(),
        meet: super::meet::offered(inner),
    });
    if offer {
        rows.push(settings_page::login_offer_row());
    }
    rows
}

/// Keeps the Settings window's rows current: read on opening, then when an account comes or goes, a change is made
/// or [`LOOK_EVERY`] passes.
pub(super) async fn keep(inner: std::sync::Weak<Inner>, sender: watch::Sender<Vec<SettingsRow>>, proton: bool) {
    let Some(first) = inner.upgrade() else { return };
    let mut accounts = first.accounts.subscribe();
    let mut revs = first.revs.subscribe();
    let mut agents = first.agents_connected.subscribe();
    // The computer's own stores ring as they change (a run's progress, the server started): read again on their own,
    // never with the accounts' Proton settings.
    let system = first.serving.system.clone();
    let mut system_told = system.as_ref().map(|system| system.told()).unwrap_or_default();
    drop(first);
    let mut look = after_one(LOOK_EVERY);
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // While a copy goes on or an act of the Sync page is under way, the page reads the stores again at this pace (no
    // request), as GNOME's does.
    let mut quick = after_one(WHILE_COPYING);
    quick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut progress = after_one(WHILE_INDEXING);
    progress.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut read = Read::default();
    let mut due = true;
    let mut system_due = true;
    // A setting of this computer's changed: Copy Contacts To follows the Main Contacts Account at once (stores only).
    let mut sync_due = false;
    let mut progress_due = false;
    loop {
        let Some(inner) = inner.upgrade() else { return };
        // Seen before the rows are read, never after: a change kept while they are read rings again below, where one
        // marked seen after the reading would wait for the next look (two changes in a row lost the second).
        let before = *revs.borrow_and_update();
        for told in &mut system_told {
            told.borrow_and_update();
        }
        if proton && due {
            let served = Arc::clone(&accounts.borrow_and_update());
            read.again(&served, &inner).await;
        } else if proton && sync_due {
            let served = Arc::clone(&accounts.borrow());
            read.sync = sync_page(&served, &inner).await;
        } else if proton && progress_due {
            let served = Arc::clone(&accounts.borrow());
            read.progress(&served).await;
        }
        sync_due = false;
        progress_due = false;
        if proton && (due || system_due)
            && let Some(system) = &system
        {
            let served = Arc::clone(&accounts.borrow());
            read.system = Some(system.page(&served).await);
        }
        due = false;
        system_due = false;
        let now = rows(&inner, proton, &read);
        sender.send_if_modified(|kept| {
            let moved = *kept != now;
            if moved {
                *kept = now;
            }
            moved
        });
        let going = proton && read.copying(&inner);
        let saying = proton && read.saying();
        let indexing = proton && read.indexing();
        drop(inner);
        let rang = async {
            if system_told.is_empty() {
                std::future::pending::<()>().await;
            }
            let changes: Vec<_> = system_told.iter_mut().map(|told| Box::pin(told.changed())).collect();
            let _ = futures::future::select_all(changes).await;
        };
        tokio::select! {
            _ = quick.tick(), if going || saying => {
                if going { due = true } else { sync_due = true }
            }
            _ = progress.tick(), if indexing => progress_due = true,
            changed = accounts.changed() => { if changed.is_err() { return } due = true }
            changed = revs.changed() => {
                if changed.is_err() { return }
                due = revs.borrow().proton != before.proton;
                sync_due = revs.borrow().here != before.here;
                system_due = true;
            }
            changed = agents.changed() => if changed.is_err() { return },
            () = rang => system_due = true,
            _ = look.tick() => due = true,
        }
    }
}

/// An interval whose first tick is one period away: tokio's first is at once, which read the page twice on opening.
fn after_one(period: Duration) -> tokio::time::Interval {
    tokio::time::interval_at(tokio::time::Instant::now() + period, period)
}

fn refused(words: impl Into<String>) -> Ran {
    Ran { outcome: Outcome::Refused { words: words.into() }, pending: Vec::new() }
}

fn done() -> Ran {
    Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: Vec::new() }
}

pub(super) fn touched(inner: &Inner, proton: bool) {
    inner.revs.send_modify(|revs| {
        revs.here += 1;
        if proton {
            revs.proton += 1;
        }
    });
}

/// Does one change of the Settings window. The caller holds the one-command-at-a-time lock.
pub(super) async fn change(inner: &Inner, change: Change) -> Ran {
    let Change { setting, account, value } = change;
    // A control of a Mail Rules form (`rules/<session>/<key>`, the slot's part in `account`).
    if let Some((session, key)) = crate::rules::parse(&setting) {
        return super::rules::change(inner, session, key, account.as_deref(), value).await;
    }
    if let Some(ran) = super::sync::change(inner, &setting).await {
        return ran;
    }
    match setting.as_str() {
        names::ACCOUNT_NAME => return name(inner, account.as_deref(), &value),
        names::ACCOUNT_TINT => return tint(inner, account.as_deref(), &value),
        names::SIGN_OUT => return sign_out(inner, account.as_deref(), false).await,
        names::REMOVE_ACCOUNT => return sign_out(inner, account.as_deref(), true).await,
        names::AGENT_SEES => return agent_sees(inner, account.as_deref(), &value),
        names::LOGIN_OFFER => return login_offer(inner, &value),
        names::SEARCH_PAUSE => return search_pause(inner, account.as_deref()).await,
        other if other == settings_page::system_settings::NEW_PASSWORD || other.starts_with("system-book:") || other.starts_with("system-calendar") => {
            return system(inner, other, account.as_deref(), &value).await;
        }
        other if other.starts_with(names::NEW_MAIL_PLACE) => return new_mail(inner, account.as_deref(), NewMailChange::Place(other), &value).await,
        _ => {}
    }
    let Some(id) = SettingId::parse(&setting) else {
        return refused(format!("Cera has no setting {setting}."));
    };
    if id == SettingId::OpenAtLogin {
        return open_at_login(inner, &value);
    }
    if id == SettingId::ForgetGoTo {
        return match crate::goto::learned::forget_everything(data(inner).as_deref()) {
            Ok(()) => done(),
            Err(error) => {
                tracing::warn!(%error, "Cera could not forget what Go To learned");
                refused("Cera could not forget what Go To learned.")
            }
        };
    }
    if id == SettingId::ServeToOtherApps {
        return system(inner, setting.as_str(), account.as_deref(), &value).await;
    }
    if id == SettingId::NewMailNotifies {
        return new_mail(inner, account.as_deref(), NewMailChange::Choice, &value).await;
    }
    if id == SettingId::SearchContent {
        return search_content(inner, account.as_deref(), &value).await;
    }
    if settings_page::is_proton(id) {
        return proton(inner, id, account.as_deref(), &value).await;
    }
    let Some(data) = data(inner) else { return refused("Cera keeps no settings here.") };
    let path = data.join(crate::preferences::FILE);
    let before = Preferences::load(&path);
    let after = match settings_page::set(&before, id, &value) {
        Ok(after) => after,
        Err(words) => return refused(words),
    };
    if after == before {
        return done();
    }
    if let Err(error) = after.save(&path) {
        tracing::warn!(%error, "Cera could not keep its settings");
        return refused("Cera could not keep that setting.");
    }
    follow(inner, &before, &after);
    touched(inner, false);
    done()
}

/// What a setting changed does beyond being kept (`settings_page::follow`).
fn follow(inner: &Inner, before: &Preferences, after: &Preferences) {
    let follow = settings_page::follow(before, after);
    if let Some(core) = inner.core() {
        if let Some(on) = follow.avatars {
            core.avatars().set_on(on);
        }
        if let Some(on) = follow.site_icons {
            core.site_icons().set_on(on);
        }
    }
    if let Some(on) = follow.agents
        && let Some(owner) = &inner.serving.asked
    {
        let _ = owner.send(super::Asked::AiAgents(on));
    }
    if let Some((reminders, invitations)) = follow.notifications
        && let Some(owner) = &inner.serving.asked
    {
        let _ = owner.send(super::Asked::Notifications { reminders, invitations });
    }
    if follow.menu_bar
        && let Some(owner) = &inner.serving.asked
    {
        let _ = owner.send(super::Asked::MenuBar);
    }
    if follow.go_to_key
        && let Some(owner) = &inner.serving.asked
    {
        let _ = owner.send(super::Asked::GoToKey);
    }
}

/// A change of the computer's own stores (`remote::system`): Serve to Other Apps and New Password…, an address book
/// synced into an account or no longer, its deletions allowed, a conflict's choice. Kept, then done in the
/// background; a run the person asked for goes whatever holds the background back.
async fn system(inner: &Inner, setting: &str, account: Option<&str>, value: &Value) -> Ran {
    use settings_page::system_settings as names;
    let Some(system) = inner.serving.system.clone() else { return refused("Cera keeps none of these here.") };
    if setting.starts_with("system-calendar") {
        return calendars(inner, &system, setting, account, value).await;
    }
    if setting == names::BOOKS_ASK {
        let Some(contacts) = &system.contacts else { return refused("Cera reads no address books here.") };
        contacts.ask().await;
        touched(inner, false);
        return done();
    }
    let Some(key) = account else { return refused("That is for one account.") };
    let open = match open(inner, key) {
        Ok(open) => open,
        Err(words) => return refused(words),
    };
    let Some(served) = inner.accounts.borrow().iter().find(|served| served.account.user_id == key).cloned() else {
        return refused("Cera has no such account.");
    };
    let done_or = |result: Result<(), String>| match result {
        Ok(()) => {
            touched(inner, false);
            done()
        }
        Err(problem) => refused(format!("Could not change it: {problem}")),
    };
    if setting == SettingId::ServeToOtherApps.key() {
        let Value::Switch(on) = value else { return refused("That is not a value this setting takes.") };
        return done_or(system.dav.set_on(open, &served.account, *on).await);
    }
    if setting == names::NEW_PASSWORD {
        return done_or(system.dav.new_password(open, &served.account).await.map(|_| ()));
    }
    let Some(contacts) = system.contacts.clone() else { return refused("Cera reads no address books here.") };
    if let Some(book) = setting.strip_prefix(names::BOOK_CHOOSE) {
        let name = match contacts.books().await {
            Ok(books) => books.into_iter().find(|each| each.id == book).map(|each| each.name),
            Err(why) => return refused(why),
        };
        let Some(name) = name else { return refused("That address book is no longer on this computer.") };
        // One account at a time: the account it went into before lets go of it first.
        let others: Vec<Arc<OpenAccount>> =
            inner.accounts.borrow().iter().filter(|each| each.account.user_id != key).filter_map(|each| each.open.clone()).collect();
        for other in others {
            if other.system_books().await.is_ok_and(|books| books.iter().any(|each| each.id == book))
                && let Err(problem) = contacts.choose(&other, book, &name, false).await
            {
                return refused(format!("Could not change it: {problem}"));
            }
        }
        return done_or(contacts.choose(&open, book, &name, true).await);
    }
    if let Some(book) = setting.strip_prefix(names::BOOK_STOP) {
        return done_or(contacts.choose(&open, book, "", false).await);
    }
    if let Some(book) = setting.strip_prefix(names::BOOK_DELETE) {
        contacts.allow_deletions(&open, book);
        return done();
    }
    if let Some(rest) = setting.strip_prefix(names::BOOK_RESOLVE) {
        let Some((book, uid)) = rest.split_once('|') else { return refused("Cera has no such choice.") };
        let take = match value {
            Value::Choice(key) if key == "system" => crate::contacts::Take::System,
            Value::Choice(key) if key == "proton" => crate::contacts::Take::Proton,
            _ => return done(),
        };
        return done_or(contacts.resolve(&open, book, uid, take).await);
    }
    refused(format!("Cera has no setting {setting}."))
}

/// A change of the system's calendars (`settings_page::calendar_settings`): the events mirror turned on or off for an
/// account or one of its calendars, a question it holds answered; a calendar of the system's synced into a Proton
/// calendar or no longer, its deletions allowed, a conflict's choice. Kept, then done in the background.
async fn calendars(inner: &Inner, system: &super::system::System, setting: &str, account: Option<&str>, value: &Value) -> Ran {
    use settings_page::calendar_settings as names;
    let ok = |result: Result<(), String>| match result {
        Ok(()) => {
            touched(inner, false);
            done()
        }
        Err(problem) => refused(format!("Could not change it: {problem}")),
    };
    if setting == names::ASK {
        let Some(runner) = &system.calendars else { return refused("Cera reads no calendars here.") };
        runner.ask().await;
        touched(inner, false);
        return done();
    }
    // A menu's item carries its account: `<account>|<calendar>|<Proton calendar>`.
    let (key, rest) = match setting.strip_prefix(names::CHOOSE) {
        Some(rest) => match rest.split_once('|') {
            Some((key, rest)) => (Some(key), Some(rest)),
            None => return refused("Cera has no such choice."),
        },
        None => (account, None),
    };
    let Some(key) = key else { return refused("That is for one account.") };
    let open = match open(inner, key) {
        Ok(open) => open,
        Err(words) => return refused(words),
    };
    if let Some(mirrors) = &system.mirrors {
        let look = |result: Result<(), crate::mail::MailError>| match result {
            Ok(()) => {
                mirrors.look(key);
                touched(inner, false);
                done()
            }
            Err(error) => refused(format!("Could not change it: {error}")),
        };
        if setting == names::MIRROR_ON {
            // Turning it on asks the person for the calendars, the first time; copied only once they allow it and the
            // Mac has calendars kept on it alone.
            let store = mirrors.calendar().store();
            if store.access().await == crate::system_contacts::Access::NotAsked {
                store.ask().await;
            }
            if let Some(why) = mirrors.calendar().unavailable().await {
                touched(inner, false);
                return refused(why);
            }
            let mut result = Ok(());
            for calendar in open.listed_calendars().await.ok().flatten().unwrap_or_default() {
                result = result.and(open.choose_system_calendar(&calendar.id, true).await);
            }
            return look(result);
        }
        if setting == names::MIRROR_OFF {
            let mut result = Ok(());
            for calendar in open.system_calendars().await.unwrap_or_default() {
                result = result.and(open.choose_system_calendar(&calendar, false).await);
            }
            return look(result);
        }
        if let Some(calendar) = setting.strip_prefix(names::MIRROR_CALENDAR) {
            let Value::Switch(on) = value else { return refused("That is not a value this setting takes.") };
            return look(open.choose_system_calendar(calendar, *on).await);
        }
        if let Some(copy) = setting.strip_prefix(names::MIRROR_REMOVE) {
            return ok(mirrors.allow(key, copy));
        }
    }
    let Some(runner) = system.calendars.clone() else { return refused("Cera reads no calendars here.") };
    if let Some(rest) = rest {
        let Some((source, calendar_id)) = rest.split_once('|') else { return refused("Cera has no such choice.") };
        let name = match runner.sources().await {
            Ok(sources) => sources.into_iter().find(|each| each.id == source).map(|each| each.name),
            Err(why) => return refused(why),
        };
        let Some(name) = name else { return refused("That calendar is no longer on this computer.") };
        // One account at a time: the account it went into before lets go of it first.
        let others: Vec<Arc<OpenAccount>> =
            inner.accounts.borrow().iter().filter(|each| each.account.user_id != key).filter_map(|each| each.open.clone()).collect();
        for other in others {
            if other.calendars_from_system().await.is_ok_and(|chosen| chosen.iter().any(|each| each.id == source))
                && let Err(problem) = runner.choose(&other, source, &name, None).await
            {
                return refused(format!("Could not change it: {problem}"));
            }
        }
        return ok(runner.choose(&open, source, &name, Some(calendar_id)).await);
    }
    if let Some(source) = setting.strip_prefix(names::STOP) {
        return ok(runner.choose(&open, source, "", None).await);
    }
    if let Some(source) = setting.strip_prefix(names::DELETE) {
        runner.allow_deletions(&open, source);
        return done();
    }
    if let Some(rest) = setting.strip_prefix(names::RESOLVE) {
        let Some((source, series)) = rest.split_once('|') else { return refused("Cera has no such choice.") };
        let take = match value {
            Value::Choice(key) if key == "system" => crate::calendar::from_system::Take::System,
            Value::Choice(key) if key == "proton" => crate::calendar::from_system::Take::Proton,
            _ => return done(),
        };
        return ok(runner.resolve(&open, source, series, take).await);
    }
    refused(format!("Cera has no setting {setting}."))
}

/// One of Proton's settings, written to the account at Proton.
async fn proton(inner: &Inner, id: SettingId, account: Option<&str>, value: &Value) -> Ran {
    let Some(setting) = settings_page::proton_setting(id, value) else { return refused("That is not a value this setting takes.") };
    let Some(key) = account else { return refused("A setting of Proton's is for one account.") };
    let open = match open(inner, key) {
        Ok(open) => open,
        Err(words) => return refused(words),
    };
    match open.set_proton(setting).await {
        Ok(_) => {
            touched(inner, true);
            done()
        }
        Err(error) => {
            open.note(&error);
            refused(format!("Proton did not take the change: {error}"))
        }
    }
}

/// What New Mail's change is: the account's choice, or one folder or label (the setting's name carries its ID).
enum NewMailChange<'a> {
    Choice,
    Place(&'a str),
}

/// An account's New Mail, kept in its store (never at Proton) and followed at once by its notifications.
/// Search Message Content for one account: a switch turns it on (the fill starts at its pace), a press or the switch
/// off turns it off and deletes the index (the window asked first, by the button's question).
async fn search_content(inner: &Inner, account: Option<&str>, value: &Value) -> Ran {
    let Some(key) = account else { return refused("Search Message Content is for one account.") };
    let on = match value {
        Value::Switch(on) => *on,
        Value::Press => false,
        _ => return refused("That is not a value Search Message Content takes."),
    };
    let open = match open(inner, key) {
        Ok(open) => open,
        Err(words) => return refused(words),
    };
    let now = match open.content_search().await {
        Ok(state) => state.on(),
        Err(error) => return refused(format!("Cera could not read Search Message Content: {error}")),
    };
    if now == on {
        return done();
    }
    if let Err(error) = open.set_content_search(on).await {
        return refused(format!("Search Message Content could not be changed: {error}"));
    }
    touched(inner, true);
    done()
}

/// Pause, or Resume where it is paused, the account's fill.
async fn search_pause(inner: &Inner, account: Option<&str>) -> Ran {
    let Some(key) = account else { return refused("Search Message Content is for one account.") };
    let open = match open(inner, key) {
        Ok(open) => open,
        Err(words) => return refused(words),
    };
    let state = match open.content_search().await {
        Ok(state) => state,
        Err(error) => return refused(format!("Cera could not read Search Message Content: {error}")),
    };
    let went = if state.phase == crate::content_search::Phase::Paused { open.resume_content_search().await } else { open.pause_content_search().await };
    if let Err(error) = went {
        return refused(format!("Search Message Content could not be changed: {error}"));
    }
    touched(inner, true);
    done()
}

async fn new_mail(inner: &Inner, account: Option<&str>, what: NewMailChange<'_>, value: &Value) -> Ran {
    let Some(key) = account else { return refused("New Mail is for one account.") };
    let open = match open(inner, key) {
        Ok(open) => open,
        Err(words) => return refused(words),
    };
    let before = match open.notification_choices().await {
        Ok(choices) => choices,
        Err(error) => return refused(format!("Cera could not read the New Mail choice: {error}")),
    };
    let mut after = before.clone();
    match (what, value) {
        (NewMailChange::Choice, Value::Choice(chosen)) => match crate::notify::NewMail::ALL.iter().find(|each| each.key() == chosen) {
            Some(choice) => after.new_mail = *choice,
            None => return refused(format!("New Mail has no choice {chosen}.")),
        },
        (NewMailChange::Place(setting), Value::Switch(on)) => {
            let Some(id) = setting.strip_prefix(names::NEW_MAIL_PLACE).and_then(|id| id.parse::<u64>().ok()) else {
                return refused("That is not a folder or label.");
            };
            if *on {
                after.chosen.insert(id);
            } else {
                after.chosen.remove(&id);
            }
        }
        _ => return refused("That is not a value New Mail takes."),
    }
    if after == before {
        return done();
    }
    if let Err(error) = open.set_notification_choices(&after).await {
        tracing::warn!(%error, "Cera could not keep New Mail");
        return refused("Cera could not keep that choice.");
    }
    if let Some(owner) = &inner.serving.asked {
        let _ = owner.send(super::Asked::NewMail(key.to_owned()));
    }
    // The rows read again at once: the folders' switches show or go with the choice.
    touched(inner, true);
    done()
}

fn open(inner: &Inner, key: &str) -> Result<Arc<OpenAccount>, String> {
    let accounts = inner.accounts.borrow();
    match accounts.iter().find(|served| served.account.user_id == key) {
        Some(served) => served.open.clone().ok_or_else(|| crate::tray::sign_in_words(&served.label)),
        None => Err("Cera has no such account.".to_owned()),
    }
}

/// Names the account, or takes its name away with an empty one.
fn name(inner: &Inner, account: Option<&str>, value: &Value) -> Ran {
    let (Some(key), Value::Text(text), Some(data)) = (account, value, data(inner)) else { return refused("A name is for one account.") };
    let path = data.join(crate::account_names::FILE);
    let mut kept = AccountNames::load(&path);
    if let Err(error) = kept.set_name(key, text) {
        return refused(match error {
            NameError::Taken => "Another account has that name".to_owned(),
            NameError::TooLong => format!("A name of at most {} characters", crate::account_names::LONGEST),
        });
    }
    if let Err(error) = kept.save(&path) {
        tracing::warn!(%error, "Cera could not keep the account's name");
        return refused("Cera could not keep that name.");
    }
    relabel(inner, &kept);
    touched(inner, false);
    done()
}

/// Gives the account a tint, or none.
fn tint(inner: &Inner, account: Option<&str>, value: &Value) -> Ran {
    let (Some(key), Value::Choice(chosen), Some(data)) = (account, value, data(inner)) else { return refused("A tint is for one account.") };
    let tint: Option<Tint> = if chosen.is_empty() {
        None
    } else {
        match serde_json::from_value(serde_json::Value::String(chosen.clone())) {
            Ok(tint) => Some(tint),
            Err(_) => return refused(format!("Cera has no tint {chosen}.")),
        }
    };
    let path = data.join(crate::account_names::FILE);
    let mut kept = AccountNames::load(&path);
    kept.set_tint(key, tint);
    if let Err(error) = kept.save(&path) {
        tracing::warn!(%error, "Cera could not keep the account's tint");
        return refused("Cera could not keep that tint.");
    }
    relabel(inner, &kept);
    touched(inner, false);
    done()
}

/// The accounts served with the labels and tints `names` give them, so every window follows at once.
fn relabel(inner: &Inner, names: &AccountNames) {
    inner.accounts.send_modify(|accounts| {
        let mut now = accounts.as_ref().clone();
        for served in &mut now {
            served.label = names.label(&served.account);
            served.tint = names.tint(&served.account.user_id);
        }
        *accounts = Arc::new(now);
    });
}

/// Whether an AI agent sees the account.
fn agent_sees(inner: &Inner, account: Option<&str>, value: &Value) -> Ran {
    let (Some(key), Value::Switch(seen), Some(data)) = (account, value, data(inner)) else { return refused("A choice of agents is for one account.") };
    let path = data.join(crate::mcp::accounts::FILE);
    let mut chosen = AgentAccounts::load(&path);
    chosen.set(key, *seen);
    if let Err(error) = chosen.save(&path) {
        tracing::warn!(%error, "Cera could not keep which accounts an AI agent sees");
        return refused("Cera could not keep that choice.");
    }
    touched(inner, false);
    done()
}

/// Open at Login, switched through the platform (`SMAppService`); the setting keeps what the platform says.
fn open_at_login(inner: &Inner, value: &Value) -> Ran {
    let (Value::Switch(on), Some(login), Some(data)) = (value, inner.serving.login.as_ref(), data(inner)) else {
        return refused("Cera cannot switch Open at Login here.");
    };
    let state = login.set(*on);
    let path = data.join(crate::preferences::FILE);
    let kept = Preferences::load(&path);
    if let Err(error) = (Preferences { open_at_login: state.on, ..kept }).save(&path) {
        tracing::warn!(%error, "Cera could not keep Open at Login");
    }
    touched(inner, false);
    if *on && !state.on {
        return refused(if state.approve_in_settings {
            "Open at Login needs your approval in System Settings, Login Items.".to_owned()
        } else {
            "Cera could not switch Open at Login on.".to_owned()
        });
    }
    done()
}

/// The answer to Open at Login's offer: spent whichever it is, and switched on if accepted.
fn login_offer(inner: &Inner, value: &Value) -> Ran {
    let (Value::Choice(answer), Some(data)) = (value, data(inner)) else { return refused("That is not an answer to the offer.") };
    let accepted = match answer.as_str() {
        "accept" => true,
        "decline" => false,
        _ => return refused("That is not an answer to the offer."),
    };
    let path = data.join(crate::preferences::FILE);
    let kept = Preferences::load(&path);
    let mut after = crate::login::answered(kept, accepted);
    if accepted && let Some(login) = &inner.serving.login {
        after.open_at_login = login.set(true).on;
    }
    if let Err(error) = after.save(&path) {
        tracing::warn!(%error, "Cera could not keep the answer to Open at Login's offer");
    }
    touched(inner, false);
    done()
}

/// Signs the account out, or (`forget`) takes one Proton had signed out off this computer.
async fn sign_out(inner: &Inner, account: Option<&str>, forget: bool) -> Ran {
    let Some(key) = account else { return refused("Sign Out is for one account.") };
    let Some(core) = inner.core() else { return refused("Cera cannot sign out while it is not open.") };
    // The account leaves what is served first, so the views and the background let go of it as they read again.
    let mut taken: Option<Served> = None;
    inner.accounts.send_modify(|accounts| {
        let mut now = accounts.as_ref().clone();
        if let Some(at) = now.iter().position(|served| served.account.user_id == key) {
            taken = Some(now.remove(at));
            *accounts = Arc::new(now);
        }
    });
    let Some(served) = taken else { return refused("Cera has no such account.") };
    let label = served.label.clone();
    let Served { account, open, tint, label: kept_label } = served;
    let result = match open {
        Some(open) if !forget => OpenAccount::sign_out_alone(open, SIGN_OUT_WAIT).await.map_err(|error| error.to_string()),
        Some(_) => Err("That account is signed in: sign it out instead.".to_owned()),
        None => core.forget_account(key).await.map_err(|error| error.to_string()),
    };
    match result {
        Ok(()) => {
            forget_account(inner, key);
            touched(inner, true);
            tracing::info!("an account was signed out");
            done()
        }
        Err(problem) => {
            // Nothing was signed out: the account comes back as it was kept.
            let reopened = core.open_account(key, false).await.ok().map(Arc::new);
            inner.accounts.send_modify(|accounts| {
                let mut now = accounts.as_ref().clone();
                now.push(Served { account, open: reopened, tint, label: kept_label });
                *accounts = Arc::new(now);
            });
            refused(format!("Cera could not sign out of {label}: {problem}"))
        }
    }
}

/// What Cera keeps of an account signed out: its name and tint, its place among the accounts an agent sees (signed in
/// again later, an agent does not see it until the person says so).
fn forget_account(inner: &Inner, key: &str) {
    let Some(data) = data(inner) else { return };
    let path = data.join(crate::account_names::FILE);
    let mut names = AccountNames::load(&path);
    names.forget(key);
    if let Err(error) = names.save(&path) {
        tracing::warn!(%error, "Cera could not forget the account's name");
    }
    let path = data.join(crate::mcp::accounts::FILE);
    let mut agents = AgentAccounts::load(&path);
    agents.forget(key);
    if let Err(error) = agents.save(&path) {
        tracing::warn!(%error, "Cera could not forget the account's place among those an AI agent sees");
    }
}

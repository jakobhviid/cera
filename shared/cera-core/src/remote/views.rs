//! The views the apps open, each read from the store once for every app that has it open (rule 5), and fed to each
//! subscription as a snapshot, then its changes, and a snapshot again where the app fell behind (rule 3). Nothing
//! here asks Proton: the accounts' standing is what the core already knows (`OpenAccount::notice`), the places are
//! the store's, read again when the store rings (rule 4).

use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use cera_wire::frame::Frame;
use cera_wire::hello::App;
use cera_wire::messages::{FromCore, ViewId};
use cera_wire::views::{AccountRow, Changes, Keyed, MenuRow, NoticeRow, PageRow, PlaceRow, Rows, SettingsRow, Standing, ViewChanges, changes};
use tokio::sync::{mpsc, watch};

use super::{Clock, Served};
use crate::places::{Kind, Place, Places};
use crate::states::{Notice, Window};

/// How often the accounts' standing is looked at, asking Proton nothing: a notice has no ring of its own.
pub(super) const STANDING_LOOK_EVERY: Duration = Duration::from_secs(2);

/// A view read once for every subscription to it: while one is open, its task keeps `current`.
pub(super) struct Shared<D> {
    pub(super) current: watch::Receiver<D>,
    task: tokio::task::AbortHandle,
}

impl<D> Drop for Shared<D> {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The views open, by kind; each goes with its last subscription.
#[derive(Default)]
pub(super) struct Views {
    accounts: Mutex<Weak<Shared<Vec<AccountState>>>>,
    places: Mutex<Weak<Shared<Vec<AccountPlaces>>>>,
    settings: Mutex<Weak<Shared<Vec<SettingsRow>>>>,
    preferences: Mutex<Weak<Shared<Vec<SettingsRow>>>>,
    pub(super) contacts: Mutex<Weak<Shared<Arc<super::contacts::Data>>>>,
}

pub(super) fn shared<D: Send + Sync + 'static>(
    kept: &Mutex<Weak<Shared<D>>>,
    first: D,
    run: impl FnOnce(watch::Sender<D>) -> tokio::task::JoinHandle<()>,
) -> Arc<Shared<D>> {
    let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(open) = kept.upgrade() {
        return open;
    }
    let (sender, current) = watch::channel(first);
    let task = run(sender).abort_handle();
    let open = Arc::new(Shared { current, task });
    *kept = Arc::downgrade(&open);
    open
}

impl Views {
    pub(super) fn accounts(&self, accounts: &watch::Sender<Arc<Vec<Served>>>) -> Arc<Shared<Vec<AccountState>>> {
        let accounts = accounts.subscribe();
        let first = standing(&accounts.borrow());
        shared(&self.accounts, first, move |sender| tokio::spawn(keep_accounts(accounts, sender)))
    }

    /// The Settings window's rows (`proton`), or Cera's own settings alone, read again as `settings::keep` says.
    pub(super) fn settings(&self, inner: &Arc<super::Inner>, proton: bool) -> Arc<Shared<Vec<SettingsRow>>> {
        let weak = Arc::downgrade(inner);
        let kept = if proton { &self.settings } else { &self.preferences };
        // Nothing until the rows are first read: a subscription waits for them rather than send none.
        shared(kept, Vec::new(), move |sender| tokio::spawn(super::settings::keep(weak, sender, proton)))
    }

    pub(super) fn places(&self, accounts: &watch::Sender<Arc<Vec<Served>>>) -> Arc<Shared<Vec<AccountPlaces>>> {
        let accounts = accounts.subscribe();
        // Nothing until the store is read: a subscription waits for the first reading rather than send an empty one.
        shared(&self.places, Vec::new(), move |sender| tokio::spawn(keep_places(accounts, sender)))
    }
}

/// An account as the accounts view holds it, before it is worded for an app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AccountState {
    key: String,
    label: String,
    /// What the sign-in calls it (`sign_in_page::shown_name`).
    name: String,
    address: Option<String>,
    tint: Option<&'static str>,
    /// None while signed out.
    open: Option<Option<Notice>>,
}

fn standing(served: &[Served]) -> Vec<AccountState> {
    served
        .iter()
        .map(|served| AccountState {
            key: served.account.user_id.clone(),
            label: served.label.clone(),
            name: crate::sign_in_page::shown_name(&served.account),
            address: served.account.address.clone(),
            tint: served.tint.map(crate::account_names::Tint::hex),
            open: served.open.as_ref().map(|open| open.notice()),
        })
        .collect()
}

async fn keep_accounts(mut accounts: watch::Receiver<Arc<Vec<Served>>>, sender: watch::Sender<Vec<AccountState>>) {
    let mut look = tokio::time::interval(STANDING_LOOK_EVERY);
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            changed = accounts.changed() => if changed.is_err() { return },
            _ = look.tick() => {}
        }
        let now = standing(&accounts.borrow_and_update());
        sender.send_if_modified(|kept| {
            let moved = *kept != now;
            if moved {
                *kept = now;
            }
            moved
        });
    }
}

/// The window an app's words are for.
fn window_of(app: App) -> Window {
    match app {
        App::Calendar => Window::Calendar,
        App::Contacts => Window::Contacts,
        App::Mail | App::Tool => Window::Mail,
    }
}

fn notice_kind(notice: Notice) -> &'static str {
    match notice {
        Notice::Offline => "offline",
        Notice::Stopped => "stopped",
        Notice::ProtonWaiting { .. } => "proton-waiting",
        Notice::Unavailable => "unavailable",
        Notice::VersionRefused => "version-refused",
        Notice::AutoReply => "auto-reply",
    }
}

/// The accounts' rows, worded for `app`.
pub(super) fn account_rows(accounts: &[AccountState], app: App, clock: &Clock) -> Vec<AccountRow> {
    let time = |unix: i64| {
        let at = jiff::Timestamp::from_second(unix).unwrap_or_default().to_zoned(jiff::tz::TimeZone::system());
        clock(&at)
    };
    accounts
        .iter()
        .map(|account| AccountRow {
            key: account.key.clone(),
            label: account.label.clone(),
            address: account.address.clone(),
            tint: account.tint.map(str::to_owned),
            standing: match account.open {
                Some(notice) => Standing::Open {
                    notice: notice.map(|notice| NoticeRow {
                        kind: notice_kind(notice).to_owned(),
                        words: notice.words(window_of(app), &time),
                        problem: notice.problem().map(str::to_owned),
                        offer: notice.offer().map(|offer| offer.label().to_owned()),
                        holds: notice.holds(),
                        rank: notice.rank(),
                    }),
                },
                None => Standing::SignedOut { words: crate::tray::sign_in_words(&account.label) },
            },
        })
        .collect()
}

/// The window-level pages (`View::Pages`), worded for `app`: the sign-in window's first page, naming the accounts
/// Proton signed out; the notice naming them while there are some; and the window's one notice, the most pressing of
/// the accounts' (DESIGN.md, "States", "One banner, said once"), while there is one, else an update Sparkle found,
/// with Update Cera… (`crate::updates`).
pub(super) fn page_rows(accounts: &[AccountState], update: Option<&crate::updates::Found>, app: App, clock: &Clock) -> Vec<PageRow> {
    let names: Vec<String> = accounts.iter().filter(|account| account.open.is_none()).map(|account| account.name.clone()).collect();
    let mut rows = vec![PageRow { key: "sign-in".to_owned(), page: crate::sign_in_page::start_page(&names) }];
    if let Some(page) = crate::sign_in_page::signed_out_page(&names) {
        rows.push(PageRow { key: "signed-out".to_owned(), page });
    }
    let notices = account_rows(accounts, app, clock).into_iter().filter_map(|row| match row.standing {
        Standing::Open { notice } => notice,
        Standing::SignedOut { .. } => None,
    });
    if let Some(notice) = notices.min_by_key(|notice| notice.rank) {
        let page = cera_wire::messages::Page { kind: Some(notice.kind), title: None, words: notice.words, offers: Vec::new() };
        rows.push(PageRow { key: "notice".to_owned(), page });
    } else if let Some(found) = update {
        let offers = vec![cera_wire::messages::Offer {
            title: crate::updates::UPDATE_TITLE.to_owned(),
            act: Some(crate::updates::CHECK_FOR_UPDATES.to_owned()),
            suggested: true,
            ..Default::default()
        }];
        let page = cera_wire::messages::Page { kind: Some("update".to_owned()), title: None, words: found.words(), offers };
        rows.push(PageRow { key: "notice".to_owned(), page });
    }
    if app == App::Mail {
        let page = cera_wire::messages::Page {
            kind: Some("no-message".to_owned()),
            title: Some(crate::reading::NONE_SELECTED.to_owned()),
            words: String::new(),
            offers: Vec::new(),
        };
        rows.push(PageRow { key: "no-message".to_owned(), page });
        // A draft of Drafts that another composer is writing (the pane says where, with the way to its window).
        let offers = vec![cera_wire::messages::Offer {
            title: crate::reading::SHOW_WINDOW.to_owned(),
            act: Some("show-window".to_owned()),
            suggested: true,
            ..Default::default()
        }];
        let page = cera_wire::messages::Page {
            kind: Some("draft-in-window".to_owned()),
            title: None,
            words: crate::reading::DRAFT_IN_WINDOW.to_owned(),
            offers,
        };
        rows.push(PageRow { key: "draft-in-window".to_owned(), page });
        let page = cera_wire::messages::Page {
            kind: Some("draft-in-reply".to_owned()),
            title: None,
            words: crate::reading::DRAFT_IN_REPLY.to_owned(),
            offers: Vec::new(),
        };
        rows.push(PageRow { key: "draft-in-reply".to_owned(), page });
    }
    rows
}

/// The menus of `app` (`View::Menus`), Sign In Again offered for each account Proton signed out.
pub(super) fn menu_rows(accounts: &[AccountState], app: App) -> Vec<MenuRow> {
    let signed_out: Vec<(String, String)> =
        accounts.iter().filter(|account| account.open.is_none()).map(|account| (account.key.clone(), account.label.clone())).collect();
    crate::mac_menus::menus(app, &signed_out)
}

/// An account's places as the places view holds them; none where they could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AccountPlaces {
    key: String,
    label: String,
    places: Option<Places>,
}

/// Keeps the places current from the store: read when an account comes or goes and when an account's store rings.
async fn keep_places(mut accounts: watch::Receiver<Arc<Vec<Served>>>, sender: watch::Sender<Vec<AccountPlaces>>) {
    // Changes in a burst (fifty messages marked read) are read once, a moment after (DESIGN.md, "The sidebar").
    const SETTLE: Duration = Duration::from_millis(50);
    loop {
        let served = Arc::clone(&accounts.borrow_and_update());
        let mut rings = Vec::new();
        for open in served.iter().filter_map(|served| served.open.as_ref()) {
            match open.watch_places().await {
                Ok(watch) => rings.push(watch),
                Err(error) => tracing::warn!(%error, "an account's places cannot be watched"),
            }
        }
        loop {
            let mut now = Vec::new();
            for served in served.iter() {
                let places = match &served.open {
                    Some(open) => match open.places().await {
                        Ok(places) => Some(places),
                        Err(error) => {
                            tracing::warn!(%error, "an account's places could not be read from the store");
                            None
                        }
                    },
                    None => None,
                };
                now.push(AccountPlaces { key: served.account.user_id.clone(), label: served.label.clone(), places });
            }
            sender.send_if_modified(|kept| {
                let moved = *kept != now;
                if moved {
                    *kept = now;
                }
                moved
            });
            let rung = async {
                if rings.is_empty() {
                    std::future::pending::<()>().await;
                }
                futures::future::select_all(rings.iter_mut().map(|ring| Box::pin(ring.next()))).await;
            };
            tokio::select! {
                changed = accounts.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    break;
                }
                () = rung => tokio::time::sleep(SETTLE).await,
            }
        }
    }
}

/// The sidebar's rows now, read from the stores of the accounts `served` (no request): what Go To's places are made
/// from as it opens.
pub(super) async fn places_now(served: &[Served]) -> Vec<PlaceRow> {
    let mut now = Vec::new();
    for served in served {
        let places = match &served.open {
            Some(open) => open.places().await.ok(),
            None => None,
        };
        now.push(AccountPlaces { key: served.account.user_id.clone(), label: served.label.clone(), places });
    }
    place_rows(&now)
}

fn kind_name(kind: Kind) -> &'static str {
    kind.slug()
}

/// The sidebar's rows (DESIGN.md, "The sidebar"): the places merged across accounts, each with one row per account
/// under it where there are two or more; then each account's section with its folders, nested, and its labels.
pub(super) fn place_rows(accounts: &[AccountPlaces]) -> Vec<PlaceRow> {
    let with: Vec<(&AccountPlaces, &Places)> = accounts.iter().filter_map(|account| Some((account, account.places.as_ref()?))).collect();
    let merged = crate::places::merged(&with.iter().map(|(_, places)| *places).collect::<Vec<_>>());
    let mut rows = Vec::new();
    for place in merged {
        let kind = kind_name(place.kind);
        let key = format!("all:{kind}");
        let name = place.kind.title().map_or_else(|| place.name.clone(), str::to_owned);
        let alone = match (with.len(), place.each.first()) {
            (1, Some(each)) => Some((with[each.account].0.key.clone(), each.id)),
            _ => None,
        };
        rows.push(PlaceRow {
            key: key.clone(),
            parent: None,
            kind: kind.to_owned(),
            name,
            count: place.count,
            account: alone.as_ref().map(|(account, _)| account.clone()),
            id: alone.map(|(_, id)| id),
            colour: None,
            ..PlaceRow::default()
        });
        if with.len() >= 2 {
            for each in &place.each {
                let account = with[each.account].0;
                rows.push(PlaceRow {
                    key: format!("{key}:{}", account.key),
                    parent: Some(key.clone()),
                    kind: kind.to_owned(),
                    name: account.label.clone(),
                    count: each.count,
                    account: Some(account.key.clone()),
                    id: Some(each.id),
                    colour: None,
                    ..PlaceRow::default()
                });
            }
        }
    }
    for (account, places) in with {
        let section = format!("account:{}", account.key);
        rows.push(PlaceRow {
            key: section.clone(),
            parent: None,
            kind: "account".to_owned(),
            name: account.label.clone(),
            // What a closed section shows: its folders' unread.
            count: places.folders.iter().map(unread_within).sum(),
            account: Some(account.key.clone()),
            id: None,
            colour: None,
            ..PlaceRow::default()
        });
        fn folders(rows: &mut Vec<PlaceRow>, account: &str, places: &Places, list: &[Place], root: Option<&Place>, parent: &str) {
            for folder in list {
                let key = format!("place:{account}:{}", folder.id);
                rows.push(PlaceRow {
                    key: key.clone(),
                    parent: Some(parent.to_owned()),
                    kind: kind_name(folder.kind).to_owned(),
                    name: folder.name.clone(),
                    count: folder.count,
                    account: Some(account.to_owned()),
                    id: Some(folder.id),
                    colour: places.folder_colour(folder, root.unwrap_or(folder)).map(str::to_owned),
                    ..PlaceRow::default()
                });
                folders(rows, account, places, &folder.children, Some(root.unwrap_or(folder)), &key);
            }
        }
        folders(&mut rows, &account.key, places, &places.folders, None, &section);
        for label in &places.labels {
            rows.push(PlaceRow {
                key: format!("place:{}:{}", account.key, label.id),
                parent: Some(section.clone()),
                kind: kind_name(label.kind).to_owned(),
                name: label.name.clone(),
                count: label.count,
                account: Some(account.key.clone()),
                id: Some(label.id),
                colour: label.color.clone(),
                ..PlaceRow::default()
            });
        }
    }
    rows
}

/// The rows Mail's sidebar draws (`View::Places`), in the order DESIGN.md, "The sidebar" gives: the merged places (no
/// heading), those the person hid folded under a More row at their end (it reads Less while open, and the hidden places
/// follow it), then the Pinned heading over the places pinned (the first nine numbered, the keys that go to them,
/// `favorites`), then each account's section (`place_rows`, which Go To reads too, lists every place whether shown or
/// not); and the Next event row at the foot where there is an event to name. The heading of Pinned is always in the list,
/// with a tooltip while nothing is pinned: a window draws it only then as the target of a drag, so a place can be
/// dragged into it. The Mac's words: Apple's US English.
pub(super) fn sidebar_rows(rows: Vec<PlaceRow>, favorites: &crate::favorites::Favorites, next: Option<&crate::tray::NextRow>) -> Vec<PlaceRow> {
    use crate::commands::Platform;
    let present: Vec<String> = rows.iter().filter(|row| crate::favorites::can_pin(&row.key)).map(|row| row.key.clone()).collect();
    let listed = favorites.listed(&present);
    let several = rows.iter().filter(|row| row.kind == "account").count() > 1;
    // The merged places, each with the account rows under it, apart from the accounts' own sections.
    let merged_at = rows.iter().position(|row| row.kind == "account" || !row.key.starts_with("all:")).unwrap_or(rows.len());
    let mut merged = rows;
    let accounts = merged.split_off(merged_at);
    let hidden_group = |row: &PlaceRow| favorites.is_hidden(&crate::favorites::merged_of(&row.key).unwrap_or_default());
    let (hidden, shown): (Vec<PlaceRow>, Vec<PlaceRow>) = merged.into_iter().partition(hidden_group);
    let mut out = shown;
    // The rows of the places' lists below (a pinned row repeats one of these or of the accounts').
    let lookup: Vec<PlaceRow> = out.iter().chain(&hidden).chain(&accounts).cloned().collect();
    if !hidden.is_empty() {
        let open = favorites.more_open();
        out.push(PlaceRow {
            key: crate::favorites::MORE.to_owned(),
            kind: crate::favorites::MORE.to_owned(),
            name: crate::favorites::more_title(open).to_owned(),
            open: Some(open),
            ..PlaceRow::default()
        });
        if open {
            out.extend(hidden);
        }
    }
    // (With no places at all, as in a held start, there is nothing to pin to, and no heading.)
    if !lookup.is_empty() {
        out.push(PlaceRow {
            key: crate::favorites::SECTION.to_owned(),
            kind: crate::favorites::SECTION.to_owned(),
            name: crate::place_menus::spelled(Platform::Mac, crate::favorites::TITLE),
            tip: listed.is_empty().then(|| crate::favorites::EMPTY_TIP.to_owned()),
            ..PlaceRow::default()
        });
    }
    for (at, key) in listed.iter().enumerate() {
        let Some(row) = lookup.iter().find(|row| row.key == *key) else { continue };
        // Which account's, where the name alone would not say: a folder "Receipts" of one of several accounts, or
        // an account's Inbox under the merged one.
        let whose = |account: &Option<String>| {
            let section = format!("account:{}", account.as_deref().unwrap_or_default());
            lookup.iter().find(|row| row.key == section).map(|row| row.name.clone())
        };
        let name = match (&row.parent, row.key.starts_with("all:")) {
            (Some(parent), true) => {
                let title = lookup.iter().find(|row| row.key == *parent).map_or_else(|| row.name.clone(), |parent| parent.name.clone());
                crate::finding::scope_name(&title, Some(&row.name))
            }
            (_, false) if several => crate::finding::scope_name(&row.name, whose(&row.account).as_deref()),
            _ => row.name.clone(),
        };
        out.push(PlaceRow {
            key: format!("{}{key}", crate::favorites::ROW),
            parent: Some(crate::favorites::SECTION.to_owned()),
            name,
            opens: Some(key.clone()),
            favorite: u8::try_from(at + 1).ok().filter(|number| usize::from(*number) <= crate::favorites::KEYED),
            ..row.clone()
        });
    }
    out.extend(accounts);
    if let Some(next) = next {
        out.push(PlaceRow {
            key: NEXT_EVENT.to_owned(),
            kind: NEXT_EVENT.to_owned(),
            name: format!("{}: {}", next.lead, next.event.title),
            detail: Some(format!(", {}", next.when)),
            spoken: Some(next.spoken()),
            tip: Some(next.tooltip()),
            route: Some(super::menu_bar::event_route(&next.event)),
            ..PlaceRow::default()
        });
    }
    out
}

/// The Next event row's key and kind.
pub(super) const NEXT_EVENT: &str = "next-event";

/// A folder's unread mail with its subfolders': a message is in one folder, so they add up.
fn unread_within(folder: &Place) -> u64 {
    folder.count + folder.children.iter().map(unread_within).sum::<u64>()
}

/// Feeds one subscription: the snapshot once `current` has something, then each change by key. Where the app is
/// behind (`out` full), the changes are let go and the snapshot is sent again once it has room, made from the rows
/// then, so a slow or stopped app costs one snapshot, never a backlog (rule 3).
pub(super) async fn feed<D, R>(
    view: ViewId,
    mut current: watch::Receiver<D>,
    rows: impl Fn(&D) -> Option<Vec<R>>,
    whole: fn(Vec<R>) -> Rows,
    changed: fn(Changes<R>) -> ViewChanges,
    out: mpsc::Sender<Frame>,
) where
    R: Keyed + PartialEq + Clone,
{
    let mut sent: Option<Vec<R>> = None;
    loop {
        let now = rows(&current.borrow_and_update());
        if let Some(now) = now {
            let frame = match &sent {
                None => Some(FromCore::Snapshot { view, rows: whole(now.clone()) }),
                Some(before) => changes(before, &now).map(|found| FromCore::Changes { view, changes: changed(found) }),
            };
            if let Some(message) = frame {
                let Ok(frame) = Frame::of(&message) else { return };
                match out.try_reserve() {
                    Ok(permit) => {
                        permit.send(frame);
                        sent = Some(now);
                    }
                    Err(mpsc::error::TrySendError::Full(())) => {
                        // Behind: wait for room, and send the rows as they are by then, whole.
                        let Ok(permit) = out.reserve().await else { return };
                        let Some(latest) = rows(&current.borrow_and_update()) else { continue };
                        let Ok(frame) = Frame::of(&FromCore::Snapshot { view, rows: whole(latest.clone()) }) else { return };
                        permit.send(frame);
                        sent = Some(latest);
                    }
                    Err(mpsc::error::TrySendError::Closed(())) => return,
                }
            }
        }
        if current.changed().await.is_err() {
            return;
        }
    }
}

/// Feeds the mailbox `mailbox` to one subscription, worded with the person's clock and settings.
pub(super) async fn subscribe_mailbox(inner: Arc<super::Inner>, view: ViewId, mailbox: Arc<super::mailbox::Mailbox>, out: mpsc::Sender<Frame>) {
    let clock = Arc::clone(&inner.serving.clock);
    let settings = inner.serving.data.as_ref().map(|data| data.join(crate::preferences::FILE));
    // The list is worded again when a setting changes (its density, hover buttons, swipes), as GNOME's follows them.
    let kept = inner.views.settings(&inner, false);
    let current = joined(mailbox.current.clone(), kept.current.clone());
    feed(
        view,
        current,
        move |(state, _)| {
            let preferences = settings.as_deref().map_or_else(crate::preferences::Preferences::default, crate::preferences::Preferences::load);
            super::mailbox::rows(state, &clock, &preferences)
        },
        Rows::Mailbox,
        ViewChanges::Mailbox,
        out,
    )
    .await;
    drop((mailbox, kept));
}

/// Feeds the conversation `conversation` to one subscription, worded with the person's clock and settings.
pub(super) async fn subscribe_conversation(
    inner: Arc<super::Inner>,
    view: ViewId,
    conversation: Arc<super::conversation::Conversation>,
    out: mpsc::Sender<Frame>,
) {
    let clock = Arc::clone(&inner.serving.clock);
    // Worded again when a setting changes (the text size, the order), as GNOME's pane follows them.
    let kept = inner.views.settings(&inner, false);
    let current = joined(conversation.current.clone(), kept.current.clone());
    feed(
        view,
        current,
        move |(state, _)| super::conversation::rows(state, &clock, &super::settings::preferences(&inner)),
        Rows::Conversation,
        ViewChanges::Conversation,
        out,
    )
    .await;
    drop((conversation, kept));
}

/// `a` and `b` as one, changing when either does, for as long as it is read.
pub(super) fn joined<A, B>(mut a: watch::Receiver<A>, mut b: watch::Receiver<B>) -> watch::Receiver<(A, B)>
where
    A: Clone + Send + Sync + 'static,
    B: Clone + Send + Sync + 'static,
{
    let (both, read) = watch::channel((a.borrow_and_update().clone(), b.borrow_and_update().clone()));
    tokio::spawn(async move {
        loop {
            tokio::select! {
                changed = a.changed() => if changed.is_err() { return },
                changed = b.changed() => if changed.is_err() { return },
                () = both.closed() => return,
            }
            both.send_replace((a.borrow_and_update().clone(), b.borrow_and_update().clone()));
        }
    });
    read
}

/// Feeds the view `what` to one subscription of `app`.
pub(super) async fn subscribe(inner: Arc<super::Inner>, view: ViewId, what: cera_wire::views::View, app: App, out: mpsc::Sender<Frame>) {
    match what {
        cera_wire::views::View::Accounts => {
            let open = inner.views.accounts(&inner.accounts);
            let clock = Arc::clone(&inner.serving.clock);
            let current = open.current.clone();
            feed(view, current, move |accounts| Some(account_rows(accounts, app, &clock)), Rows::Accounts, ViewChanges::Accounts, out).await;
            drop(open);
        }
        cera_wire::views::View::Pages => {
            let open = inner.views.accounts(&inner.accounts);
            let current = joined(open.current.clone(), inner.update.subscribe());
            let clock = Arc::clone(&inner.serving.clock);
            feed(view, current, move |(accounts, update)| Some(page_rows(accounts, update.as_ref(), app, &clock)), Rows::Pages, ViewChanges::Pages, out)
                .await;
            drop(open);
        }
        cera_wire::views::View::Frame => super::frame::subscribe(inner, view, app, out).await,
        cera_wire::views::View::Menus => {
            let open = inner.views.accounts(&inner.accounts);
            let current = open.current.clone();
            feed(view, current, move |accounts| Some(menu_rows(accounts, app)), Rows::Menus, ViewChanges::Menus, out).await;
            drop(open);
        }
        cera_wire::views::View::Settings => {
            let open = inner.views.settings(&inner, true);
            let current = open.current.clone();
            feed(view, current, |rows| (!rows.is_empty()).then(|| rows.clone()), Rows::Settings, ViewChanges::Settings, out).await;
            drop(open);
        }
        cera_wire::views::View::Rules { session, what, account, id } => super::rules::subscribe(inner, view, session, what, account, id, out).await,
        cera_wire::views::View::Preferences => {
            let open = inner.views.settings(&inner, false);
            let current = open.current.clone();
            feed(view, current, |rows| (!rows.is_empty()).then(|| rows.clone()), Rows::Preferences, ViewChanges::Preferences, out).await;
            drop(open);
        }
        cera_wire::views::View::ContactsSidebar => super::contacts::sidebar(inner, view, out).await,
        cera_wire::views::View::Contacts { place, find, order, style } => super::contacts::list(inner, view, place, find, order, style, out).await,
        cera_wire::views::View::Card { key } => super::contacts::card(inner, view, key, out).await,
        cera_wire::views::View::CalendarSidebar => super::calendar::sidebar(inner, view, out).await,
        cera_wire::views::View::CalendarPeriod { view: kind, date, mini, hour, month, font, first, lead } => {
            super::calendar::period(inner, view, super::calendar::Asked { view: kind, date, mini, hour, month, font, first, lead }, out).await;
        }
        cera_wire::views::View::CalendarSearch { find } => super::calendar::search(inner, view, find, out).await,
        cera_wire::views::View::SettingsSearch { find } => {
            // The catalog and the open accounts' labels: read again only as the accounts change.
            let served = inner.accounts.subscribe();
            let rows = move |served: &Arc<Vec<super::Served>>| {
                let accounts: Vec<(String, String)> =
                    served.iter().filter(|one| one.open.is_some()).map(|one| (one.account.user_id.clone(), one.label.clone())).collect();
                Some(crate::settings_rows::found_rows(&find, crate::commands::Platform::Mac, &accounts))
            };
            feed(view, served, rows, Rows::SettingsSearch, ViewChanges::SettingsSearch, out).await;
        }
        cera_wire::views::View::Meeting { meeting } => super::meeting::subscribe(inner, view, meeting, out).await,
        cera_wire::views::View::Mailbox { place } => {
            let mailbox = inner.mailboxes.open(&inner, &place);
            subscribe_mailbox(inner, view, mailbox, out).await;
        }
        cera_wire::views::View::MailSearch { query, scope } => {
            let mailbox = super::search::open_list(&inner, &query, scope.as_deref());
            subscribe_mailbox(inner, view, mailbox, out).await;
        }
        cera_wire::views::View::Conversation { key, whole } => {
            let conversation = inner.conversations.open(&inner, &key, whole);
            subscribe_conversation(inner, view, conversation, out).await;
        }
        cera_wire::views::View::Places => {
            let open = inner.views.places(&inner.accounts);
            let current = open.current.clone();
            // Before the store is first read there is nothing to send, unless no account is served at all.
            let served = inner.accounts.subscribe();
            // Favorites and the Next event row ride with the places: each is told again when either changes.
            let favorites = inner.favorites.subscribe();
            let next = inner.serving.next_event.clone().unwrap_or_else(|| {
                // No item to read from: a row that never changes, its sender kept as long as a view reads it.
                let (hold, never) = watch::channel(Arc::new(super::menu_bar::View::nothing()));
                tokio::spawn(async move { hold.closed().await });
                never
            });
            let current = joined(joined(current, favorites), next);
            feed(
                view,
                current,
                move |((accounts, favorites), next)| {
                    (!accounts.is_empty() || served.borrow().is_empty()).then(|| sidebar_rows(place_rows(accounts), favorites, next.next_row.as_ref()))
                },
                Rows::Places,
                ViewChanges::Places,
                out,
            )
            .await;
            drop(open);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(count: &u32) -> Option<Vec<PlaceRow>> {
        Some(vec![PlaceRow {
            key: "all:inbox".into(),
            parent: None,
            kind: "inbox".into(),
            name: "Inbox".into(),
            count: u64::from(*count),
            account: None,
            id: None,
            colour: None,
            ..PlaceRow::default()
        }])
    }

    fn count_of(frame: &Frame) -> (bool, u64) {
        match frame.message::<FromCore>().expect("a message") {
            FromCore::Snapshot { rows: Rows::Places(rows), .. } => (true, rows[0].count),
            FromCore::Changes { changes: ViewChanges::Places(changes), .. } => (false, changes.set[0].count),
            other => panic!("not the places: {other:?}"),
        }
    }

    #[tokio::test]
    async fn an_app_that_falls_behind_gets_the_snapshot_again_never_a_backlog() {
        let (sender, current) = watch::channel(1u32);
        let (out, mut read) = mpsc::channel(1);
        let task = tokio::spawn(feed(7, current, counts, Rows::Places, ViewChanges::Places, out));
        // The snapshot fills the app's one place; the changes after it find no room.
        tokio::time::sleep(Duration::from_millis(50)).await;
        for count in 2..=40 {
            sender.send_replace(count);
            tokio::task::yield_now().await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(count_of(&read.recv().await.expect("a frame")), (true, 1), "the first snapshot");
        assert_eq!(count_of(&read.recv().await.expect("a frame")), (true, 40), "then the rows as they are now, whole");
        // Caught up, changes again.
        sender.send_replace(41);
        assert_eq!(count_of(&read.recv().await.expect("a frame")), (false, 41));
        assert!(read.try_recv().is_err(), "nothing queued behind");
        task.abort();
    }

    fn place(id: u64, kind: Kind, name: &str, count: u64, children: Vec<Place>) -> Place {
        Place { id, name: name.into(), kind, color: Some("#aa0000".into()), count, children }
    }

    fn account(key: &str, label: &str, inbox: u64) -> AccountPlaces {
        let places = Places {
            system: vec![place(1, Kind::Inbox, "Inbox", inbox, vec![]), place(2, Kind::Sent, "All Sent", 0, vec![])],
            folders: vec![place(10, Kind::Folder, "Work", 1, vec![place(11, Kind::Folder, "Clients", 2, vec![])])],
            labels: vec![place(20, Kind::Label, "Later", 0, vec![])],
            ..Places::default()
        };
        AccountPlaces { key: key.into(), label: label.into(), places: Some(places) }
    }

    #[test]
    fn one_account_has_no_rows_under_its_places_and_two_have_one_each() {
        let one = place_rows(&[account("u1", "jane@example.com", 3)]);
        let keys: Vec<&str> = one.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["all:inbox", "all:sent", "account:u1", "place:u1:10", "place:u1:11", "place:u1:20"]);
        assert_eq!((one[0].account.as_deref(), one[0].id, one[0].count), (Some("u1"), Some(1), 3));
        assert_eq!(one[1].name, "Sent", "Cera's words, not Proton's stored All Sent");
        assert_eq!((one[2].kind.as_str(), one[2].count), ("account", 3), "a closed section's folders' unread");
        assert_eq!(one[4].parent.as_deref(), Some("place:u1:10"));
        assert_eq!(one[3].colour, None, "folder colours off: none drawn");
        assert_eq!(one[5].colour.as_deref(), Some("#aa0000"), "a label's dot");

        let two = place_rows(&[account("u1", "Work", 3), account("u2", "Private", 4)]);
        let inbox: Vec<(&str, &str, u64)> =
            two.iter().filter(|row| row.kind == "inbox").map(|row| (row.key.as_str(), row.name.as_str(), row.count)).collect();
        assert_eq!(inbox, [("all:inbox", "Inbox", 7), ("all:inbox:u1", "Work", 3), ("all:inbox:u2", "Private", 4)]);
        assert_eq!((two[0].account.clone(), two[0].id), (None, None), "merged over two: no one account's place");
    }

    /// DESIGN.md, "The sidebar": the merged places first with no heading, those hidden folded under More (Less while
    /// open) at their end, then Pinned (its heading always in the list, with a tooltip while none is pinned), then each
    /// account's section.
    #[test]
    fn the_macs_sidebar_is_the_places_then_more_then_pinned_then_the_accounts() {
        use crate::favorites::Favorites;
        let kinds = |rows: &[PlaceRow]| rows.iter().map(|row| row.kind.clone()).collect::<Vec<_>>();
        let rows = sidebar_rows(place_rows(&[account("u1", "Work", 3)]), &Favorites::default(), None);
        assert_eq!(kinds(&rows)[..3], ["inbox", "sent", "favorites"], "the places first, with no heading of their own");
        let heading = &rows[2];
        assert_eq!((heading.name.as_str(), heading.tip.as_deref()), ("Pinned", Some(crate::favorites::EMPTY_TIP)), "a tooltip while none is pinned");
        assert_eq!(rows[3].key, "account:u1", "then the account's section");
        assert!(sidebar_rows(Vec::new(), &Favorites::default(), None).is_empty(), "no places, no headings");

        // Sent hidden: More folds it; open, More reads Less and Sent follows it.
        let mut kept = Favorites::default();
        assert!(kept.hide("all:sent"));
        let closed = sidebar_rows(place_rows(&[account("u1", "Work", 3)]), &kept, None);
        assert_eq!(kinds(&closed)[..3], ["inbox", "more", "favorites"]);
        assert_eq!((closed[1].name.as_str(), closed[1].open), ("More", Some(false)));
        kept.set_more(true);
        let open = sidebar_rows(place_rows(&[account("u1", "Work", 3)]), &kept, None);
        assert_eq!(kinds(&open)[..4], ["inbox", "more", "sent", "favorites"]);
        assert_eq!((open[1].name.as_str(), open[1].open, open[2].parent.as_deref()), ("Less", Some(true), None), "flat, in place, at the top level");

        // Two accounts: a hidden place takes its account rows with it; an account's own Inbox pins under its name.
        let two = [account("u1", "Work", 3), account("u2", "Private", 4)];
        let mut kept = Favorites::default();
        kept.hide("all:sent");
        kept.pin("all:inbox:u2");
        kept.pin("place:u1:10");
        let rows = sidebar_rows(place_rows(&two), &kept, None);
        let keys: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(
            keys[..8],
            ["all:inbox", "all:inbox:u1", "all:inbox:u2", "more", "favorites", "favorite:all:inbox:u2", "favorite:place:u1:10", "account:u1"]
        );
        assert_eq!((rows[5].name.as_str(), rows[5].favorite, rows[5].opens.as_deref()), ("Inbox · Private", Some(1), Some("all:inbox:u2")));
        assert_eq!((rows[6].name.as_str(), rows[6].favorite), ("Work · Work", Some(2)));
        assert!(rows[4].tip.is_none(), "the heading has no hint once something is pinned");
    }
}

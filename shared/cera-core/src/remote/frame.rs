//! What an app's frame says outside its windows' content (`cera_wire::views::View::Frame`; DESIGN.md, "Refresh",
//! "States"; docs/design/mac-process-model.md, "The Dock"): whether "Updating…" shows, the count on the Dock tile, and
//! the date in Cera Calendar's. Every rule is decided here and drawn by the app.
//!
//! **Updating…** shows while a Refresh the person pressed runs, in every app at once (GNOME's indicators do the same),
//! and in the app whose own list or period is being asked of Proton afresh over what the store held, once that has
//! taken [`crate::states::UPDATING_AFTER`] (caching.md, step 4). Nothing here asks Proton for anything: the flag is
//! raised by the reads the person's own use already makes.
//!
//! **The badge** is the unread count the person's setting names (Settings, General: Dock Badge) on Cera Mail's tile,
//! and the invitations waiting on Cera Calendar's, both read from what the menu bar item already reads from the
//! stores. Cera Contacts has none. **The date** is today's day of the month and weekday in the person's zone, on Cera
//! Calendar's tile.

use std::sync::Arc;
use std::time::Duration;

use cera_wire::frame::Frame;
use cera_wire::hello::App;
use cera_wire::views::{FrameRow, Rows, ViewChanges};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use super::menu_bar;
use crate::states::UPDATING_AFTER;

/// The reads and the Refresh that say "Updating…", and who they are in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Counts {
    refreshing: bool,
    mail: u32,
    calendar: u32,
}

impl Counts {
    fn reads(self, app: App) -> u32 {
        match app {
            App::Mail => self.mail,
            App::Calendar => self.calendar,
            App::Contacts | App::Tool => 0,
        }
    }
}

/// What is being asked of Proton that the person waits on, for the apps' "Updating…".
pub(crate) struct Updating {
    counts: watch::Sender<Counts>,
}

impl Default for Updating {
    fn default() -> Self {
        Self::new()
    }
}

impl Updating {
    pub(crate) fn new() -> Self {
        Self { counts: watch::channel(Counts::default()).0 }
    }

    /// A Refresh is on its way until the returned guard is dropped.
    pub(crate) fn refreshing(self: &Arc<Self>) -> Refreshing {
        self.counts.send_if_modified(|counts| !std::mem::replace(&mut counts.refreshing, true));
        Refreshing(Arc::clone(self))
    }

    /// A read the person waits on, in `app`, is on its way until the returned guard is dropped.
    pub(crate) fn reading(self: &Arc<Self>, app: App) -> Reading {
        self.counts.send_modify(|counts| match app {
            App::Mail => counts.mail += 1,
            App::Calendar => counts.calendar += 1,
            App::Contacts | App::Tool => {}
        });
        Reading(Arc::clone(self), app)
    }

    /// Whether `app` shows "Updating…" now, and each time that changes: a Refresh at once, a read after
    /// [`UPDATING_AFTER`] if it has not ended.
    fn shown(&self, app: App) -> watch::Receiver<bool> {
        let mut counts = self.counts.subscribe();
        let (tell, shown) = watch::channel(false);
        tokio::spawn(async move {
            let mut since: Option<Instant> = None;
            loop {
                let now = *counts.borrow_and_update();
                let reading = now.reads(app) > 0;
                if !reading {
                    since = None;
                } else if since.is_none() {
                    since = Some(Instant::now());
                }
                let due = since.map(|since| since + UPDATING_AFTER);
                let on = now.refreshing || due.is_some_and(|due| Instant::now() >= due);
                tell.send_if_modified(|shown| std::mem::replace(shown, on) != on);
                let wait = if on || !reading { None } else { due };
                tokio::select! {
                    changed = counts.changed() => if changed.is_err() { return },
                    () = async {
                        match wait {
                            Some(due) => tokio::time::sleep_until(due).await,
                            None => std::future::pending().await,
                        }
                    } => {}
                    () = tell.closed() => return,
                }
            }
        });
        shown
    }
}

/// A Refresh's hold on "Updating…".
pub(crate) struct Refreshing(Arc<Updating>);

impl Drop for Refreshing {
    fn drop(&mut self) {
        self.0.counts.send_modify(|counts| counts.refreshing = false);
    }
}

/// A read's hold on "Updating…".
pub(crate) struct Reading(Arc<Updating>, App);

impl Drop for Reading {
    fn drop(&mut self) {
        let app = self.1;
        self.0.counts.send_modify(|counts| match app {
            App::Mail => counts.mail = counts.mail.saturating_sub(1),
            App::Calendar => counts.calendar = counts.calendar.saturating_sub(1),
            App::Contacts | App::Tool => {}
        });
    }
}

/// The badge's and the date's words for `app`, and whether "Updating…" shows.
pub(crate) fn rows(app: App, updating: bool, menu: &menu_bar::View, today: Option<jiff::civil::Date>, names: &cera_calendar::view::DateNames) -> Vec<FrameRow> {
    let mut rows = vec![FrameRow { key: "updating".to_owned(), on: updating, ..FrameRow::default() }];
    let (count, words) = match app {
        App::Mail => (menu.counted, unread_words(menu.counted)),
        App::Calendar => (menu.invitations, waiting_words(menu.invitations)),
        App::Contacts | App::Tool => (0, String::new()),
    };
    rows.push(if count == 0 {
        FrameRow { key: "badge".to_owned(), ..FrameRow::default() }
    } else {
        FrameRow { key: "badge".to_owned(), on: true, text: count.to_string(), words }
    });
    rows.push(match (app, today) {
        (App::Calendar, Some(today)) => FrameRow {
            key: "date".to_owned(),
            on: true,
            text: today.day().to_string(),
            words: names.short_weekdays[usize::from(today.weekday().to_monday_zero_offset().unsigned_abs())].clone(),
        },
        _ => FrameRow { key: "date".to_owned(), ..FrameRow::default() },
    });
    rows
}

/// What the Dock tile's count says aloud.
fn unread_words(count: u64) -> String {
    if count == 1 { "1 unread message".to_owned() } else { format!("{count} unread messages") }
}

/// What the Dock tile's count of invitations says aloud.
fn waiting_words(count: u64) -> String {
    if count == 1 { "1 invitation".to_owned() } else { format!("{count} invitations") }
}

/// Today in the person's zone.
fn today() -> jiff::civil::Date {
    jiff::Zoned::now().date()
}

/// Today, again when the day turns (and at least every five minutes, so a zone or clock changed under it is followed).
fn date_follow() -> watch::Receiver<jiff::civil::Date> {
    let (tell, date) = watch::channel(today());
    tokio::spawn(async move {
        loop {
            let now = jiff::Zoned::now();
            let to_midnight = now.date().tomorrow().ok().and_then(|next| next.to_zoned(now.time_zone().clone()).ok()).map_or(300, |midnight| (midnight.timestamp().as_second() - now.timestamp().as_second()).max(1).unsigned_abs() + 1);
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(to_midnight.min(300))) => {}
                () = tell.closed() => return,
            }
            tell.send_if_modified(|date| std::mem::replace(date, today()) != today());
        }
    });
    date
}

/// Feeds one app's frame view.
pub(super) async fn subscribe(inner: Arc<super::Inner>, view: cera_wire::messages::ViewId, app: App, out: mpsc::Sender<Frame>) {
    let shown = inner.updating.shown(app);
    let menu = inner.serving.next_event.clone().unwrap_or_else(|| {
        // No item to read from: a reading that never changes, its sender kept as long as a view reads it.
        let (hold, never) = watch::channel(Arc::new(menu_bar::View::nothing()));
        tokio::spawn(async move { hold.closed().await });
        never
    });
    let date = date_follow();
    let names = Arc::clone(&inner.serving.names);
    let current = super::views::joined(super::views::joined(shown, menu), date);
    super::views::feed(view, current, move |((updating, menu), date)| Some(rows(app, *updating, menu, Some(*date), &names)), Rows::Frame, ViewChanges::Frame, out).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> cera_calendar::view::DateNames {
        cera_calendar::view::DateNames::default()
    }

    fn menu(counted: u64, invitations: u64) -> menu_bar::View {
        menu_bar::View { counted, invitations, ..menu_bar::View::nothing() }
    }

    fn row<'a>(rows: &'a [FrameRow], key: &str) -> &'a FrameRow {
        rows.iter().find(|row| row.key == key).expect("a row")
    }

    #[test]
    fn mail_carries_the_unread_count_and_calendar_the_invitations_and_contacts_nothing() {
        let today = jiff::civil::date(2027, 1, 1);
        let mail = rows(App::Mail, false, &menu(12, 2), Some(today), &names());
        assert_eq!((row(&mail, "badge").on, row(&mail, "badge").text.as_str()), (true, "12"));
        assert_eq!(row(&mail, "badge").words, "12 unread messages");
        assert!(!row(&mail, "date").on, "Mail's tile has no date");
        let calendar = rows(App::Calendar, false, &menu(12, 2), Some(today), &names());
        assert_eq!((row(&calendar, "badge").text.as_str(), row(&calendar, "badge").words.as_str()), ("2", "2 invitations"));
        assert!(row(&calendar, "date").on);
        assert_eq!(row(&calendar, "date").text, "1");
        let contacts = rows(App::Contacts, false, &menu(12, 2), Some(today), &names());
        assert!(!row(&contacts, "badge").on && !row(&contacts, "date").on);
    }

    #[test]
    fn no_unread_mail_and_no_invitations_is_no_badge() {
        let rows = rows(App::Mail, false, &menu(0, 0), None, &names());
        assert!(!row(&rows, "badge").on);
        assert_eq!(row(&rows, "badge").text, "");
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_says_updating_after_a_second_and_a_refresh_at_once() {
        let updating = Arc::new(Updating::new());
        let mut mail = updating.shown(App::Mail);
        let mut contacts = updating.shown(App::Contacts);
        tokio::task::yield_now().await;
        assert!(!*mail.borrow_and_update());
        let read = updating.reading(App::Mail);
        tokio::time::sleep(UPDATING_AFTER / 2).await;
        assert!(!*mail.borrow_and_update(), "a quick read never flashes it");
        tokio::time::sleep(UPDATING_AFTER).await;
        assert!(*mail.borrow_and_update(), "a slow read shows it");
        assert!(!*contacts.borrow_and_update(), "Contacts reads nothing of its own");
        drop(read);
        tokio::task::yield_now().await;
        assert!(!*mail.borrow_and_update());
        let refresh = updating.refreshing();
        tokio::task::yield_now().await;
        assert!(*mail.borrow_and_update() && *contacts.borrow_and_update(), "a Refresh shows it in every app at once");
        drop(refresh);
        tokio::task::yield_now().await;
        assert!(!*mail.borrow_and_update() && !*contacts.borrow_and_update());
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_that_ends_inside_the_second_is_not_shown() {
        let updating = Arc::new(Updating::new());
        let mut calendar = updating.shown(App::Calendar);
        tokio::task::yield_now().await;
        let read = updating.reading(App::Calendar);
        tokio::time::sleep(UPDATING_AFTER / 2).await;
        drop(read);
        tokio::time::sleep(UPDATING_AFTER * 2).await;
        assert!(!*calendar.borrow_and_update());
    }
}

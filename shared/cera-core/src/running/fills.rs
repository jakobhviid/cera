//! The fills a start makes in the background, each for every open account, one account after another, paced, asking
//! only for what the store lacks (docs/design/caching.md): what GNOME's windows ran (`linux/cera`, `contacts`,
//! `calendar`, `content_search`, `avatars`, `site_icons`, `states`), for GNOME's app and the Mac's core process alike.
//! None asks anything while the request guard has stopped anything (`Guard::stops_made`); a platform says what else
//! holds them back (a metered connection, Power Saver) through `held_back`.

use std::sync::{Arc, Weak};

use jiff::civil::Weekday;
use jiff::tz::TimeZone;

use super::OneAtATime;
use crate::calendar::shown::Shown;
use crate::core::OpenAccount;
use crate::guard::Guard;

/// What a fill's caller says holds it back now, beside the request guard's stops.
pub type HeldBack = Arc<dyn Fn() -> bool + Send + Sync>;

/// The calendars the person shows, and whether the checks follow Proton's, read afresh at each pass.
pub type Wants = Arc<dyn Fn() -> (Shown, bool) + Send + Sync>;

/// Whether the guard has stopped anything, or `held_back` holds.
fn stopped(guard: &Guard, held_back: &HeldBack) -> bool {
    !guard.stops_made().is_empty() || held_back()
}

/// The accounts a fill goes through, held loosely: a fill takes each account (`Weak::upgrade`) only while it works on it,
/// so one waiting its turn behind another's long fill is no hold on it, and a Sign Out of it is never kept waiting.
/// Each account's work runs through its [`crate::work::Work`], which a Sign Out stops first.
pub fn loosely(accounts: Vec<Arc<OpenAccount>>) -> Vec<Weak<OpenAccount>> {
    accounts.iter().map(Arc::downgrade).collect()
}

/// Starts each account's content index fill that is on and not done (`OpenAccount::start_content_search`); a running
/// one runs on. Asks Proton nothing itself: the fill's own requests wait for the core's pace, which the platform holds
/// back while no window is in use (`content_search::ContentPace`).
pub async fn content_search(accounts: Vec<Arc<OpenAccount>>, guard: Arc<Guard>, held_back: HeldBack) {
    if stopped(&guard, &held_back) {
        return;
    }
    for open in loosely(accounts).iter().filter_map(Weak::upgrade) {
        if let Some(Err(error)) = open.work().run(open.start_content_search()).await {
            tracing::info!(%error, "an account's content index could not start");
        }
    }
}

/// Each account's pictures from Gravatar and Libravatar, one account after another, where they are on: how many were
/// kept, for the pictures shown to be drawn again. One fill at a time (`running`, below).
pub async fn avatars(accounts: Vec<Arc<OpenAccount>>, held_back: HeldBack, running: &OneAtATime) -> usize {
    if held_back() {
        return 0;
    }
    let Some(_running) = running.take() else { return 0 };
    let mut pictures = 0;
    for open in loosely(accounts) {
        let Some(open) = open.upgrade() else { continue };
        match open.work().run(open.fill_sender_avatars(crate::avatars::GAP)).await {
            Some(Ok(filled)) => pictures += filled.pictures,
            Some(Err(error)) => tracing::info!(%error, "an account's senders could not be read for their pictures"),
            None => {}
        }
    }
    pictures
}

/// One account's website icons, where they are on: how many were kept. Each account's fill on its own, so one that
/// is slow holds back no other's; the core keeps their requests one at a time.
pub async fn site_icons(open: Arc<OpenAccount>) -> usize {
    match open.work().run(open.fill_website_icons(crate::site_icons::GAP)).await {
        Some(Ok(filled)) => {
            tracing::info!(searched = filled.searched, icons = filled.icons, "website icons filled");
            filled.icons
        }
        Some(Err(error)) => {
            tracing::info!(%error, "an account's senders could not be read for their website icons");
            0
        }
        None => 0,
    }
}

/// Every contact's card the store lacks, one account after another, paced (`OpenAccount::fill_contact_cards`;
/// docs/design/caching.md, step 1); the rest left at the first failure (offline), for the next start.
pub async fn contact_cards(accounts: Vec<Arc<OpenAccount>>, guard: Arc<Guard>, held_back: HeldBack) {
    if stopped(&guard, &held_back) {
        return;
    }
    for open in loosely(accounts) {
        let Some(open) = open.upgrade() else { continue };
        match open.work().run(open.fill_contact_cards(crate::contacts::FILL_GAP)).await {
            None => {}
            Some(Ok(filled)) => tracing::info!(
                asked = filled.asked,
                kept = filled.kept,
                left = filled.left,
                pictures_asked = filled.pictures_asked,
                pictures_kept = filled.pictures,
                pictures_left = filled.pictures_left,
                "the contacts' cards filled"
            ),
            Some(Err(error)) => {
                tracing::info!(%error, "the contacts' cards could not be filled");
                return;
            }
        }
    }
}

/// Each account's auto-reply, read once for its notice (`OpenAccount::learn_auto_reply`).
pub async fn auto_replies(accounts: Vec<Arc<OpenAccount>>, guard: Arc<Guard>) {
    if !guard.stops_made().is_empty() {
        return;
    }
    for open in loosely(accounts).iter().filter_map(Weak::upgrade) {
        if let Some(Err(error)) = open.work().run(open.learn_auto_reply()).await {
            tracing::info!(%error, "an account's auto-reply could not be read");
        }
    }
}

/// The store's weeks around today and the invitations' half year for each account, one after another
/// (`OpenAccount::warm_calendar`; ARCHITECTURE.md, "Filled at start-up"), so the Calendar window opens on its events.
/// Whether every account's was made: the rest is left at the first failure (offline), and the fill does not follow.
pub async fn calendar_warm(accounts: &[Arc<OpenAccount>], shown: &Shown, everywhere: bool, week_start: Weekday, zone: &TimeZone) -> bool {
    for open in accounts {
        match open.work().run(open.warm_calendar(shown, everywhere, week_start, zone)).await {
            Some(Ok(read)) => tracing::info!(read, "the calendar's first look made ahead of its window"),
            Some(Err(error)) => {
                tracing::info!(%error, "the calendar's first look could not be made ahead of its window");
                return false;
            }
            // The account is being signed out: nothing more is made for it, and the fill does not follow.
            None => return false,
        }
    }
    true
}

/// Widens what the store holds of each account's shown calendars, paced (docs/design/caching.md, step 3): to three
/// months back and twelve ahead, then to every event each calendar has. One fill at a time; one asked for meanwhile
/// runs once the first is done (`running`). Each pass reads the person's choices afresh, so a calendar shown meanwhile
/// is in it; the rest is left at the first failure, or once held back.
pub async fn calendar(accounts: Vec<Arc<OpenAccount>>, guard: Arc<Guard>, held_back: HeldBack, wants: Wants, zone: TimeZone, running: &OneAtATime) {
    if !guard.stops_made().is_empty() {
        return;
    }
    let Some(_running) = running.take_or_again() else { return };
    let accounts = loosely(accounts);
    let held: Arc<dyn Fn() -> bool + Send + Sync> = {
        let guard = Arc::clone(&guard);
        Arc::new(move || stopped(&guard, &held_back))
    };
    loop {
        // Asked again from here on is a pass more.
        running.asked_again();
        let (shown, everywhere) = wants();
        for open in &accounts {
            if held() {
                break;
            }
            let Some(open) = open.upgrade() else { continue };
            match open.work().run(open.fill_calendar_range(&shown, everywhere, &zone, crate::calendar::FILL_PART_GAP, &*held)).await {
                Some(Ok(parts)) => tracing::info!(parts, "the calendar's weeks around today widened"),
                Some(Err(error)) => {
                    tracing::info!(%error, "the calendar's weeks could not be widened");
                    break;
                }
                None => continue,
            }
            match open.work().run(open.fill_calendar_whole(&shown, everywhere, &zone, crate::calendar::FILL_PART_GAP, &*held)).await {
                Some(Ok(asked)) => tracing::info!(asked, "the calendar filled whole"),
                Some(Err(error)) => {
                    tracing::info!(%error, "the calendar could not be filled whole");
                    break;
                }
                None => {}
            }
        }
        if !running.asked_again() {
            break;
        }
    }
}

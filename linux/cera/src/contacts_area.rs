//! The one contacts area on GNOME (`cera_core::contacts::area`; DESIGN.md, "Accounts"): settled as the accounts open
//! and close and as Save Contacts In changes, and the contacts bond's runner beside it, one task per follower. Every
//! window reads the area through the core's own reads (the person card, the names and pictures, the composer's
//! suggestions, Go To's people, the Contacts window), which leave a follower's copies out; settling rings each
//! account's contacts' watch, so they read again. Asks Proton nothing itself: the runner's requests are the bond's,
//! paced as it is (`tests/core/guard.rs`).

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use cera_core::contacts::area::{self, Runner};
use cera_core::contacts::bond;
use cera_core::core::OpenAccount;

use crate::tasks;

thread_local! {
    static ACCOUNTS: RefCell<Vec<Arc<OpenAccount>>> = const { RefCell::new(Vec::new()) };
    static RUNNER: RefCell<Option<Runner>> = const { RefCell::new(None) };
}

/// The accounts open now: the area is settled for them and the runner started again.
pub fn watch(accounts: Vec<Arc<OpenAccount>>) {
    let ids = |accounts: &[Arc<OpenAccount>]| accounts.iter().map(|account| account.user_id.clone()).collect::<Vec<_>>();
    if ACCOUNTS.with(|kept| ids(&kept.borrow()) == ids(&accounts)) {
        return;
    }
    ACCOUNTS.with(|kept| kept.replace(accounts));
    settle();
}

/// Save Contacts In changed: the runner follows the account chosen (a follower whose copies follow another waits).
pub fn save_in_changed() {
    settle();
}

/// A bond was made or left, or an option the runner reads changed: the area is settled again (a follower's copies hidden
/// or shown) and the runner started again, where the records left each follower.
pub fn bond_changed() {
    settle();
}

/// Stops the runner, for the Sync page to turn a follower off without a run copying to it meanwhile; [`bond_changed`]
/// starts it again.
pub fn stop_runner() {
    RUNNER.with(|runner| runner.take());
}

/// Which settle is the last asked for: an earlier one still under way gives way to it.
static ASKED: AtomicU64 = AtomicU64::new(0);
/// One settle at a time, so the last asked for is the last to set the accounts' area.
static SETTLING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Settles the area of the accounts open (the stores alone) and starts the runner for it, the last one stopped first.
fn settle() {
    RUNNER.with(|runner| runner.take());
    let accounts = ACCOUNTS.with(|kept| kept.borrow().clone());
    let save_in = crate::settings::get().save_contacts_in;
    let asked = ASKED.fetch_add(1, Ordering::SeqCst) + 1;
    tasks::run(
        async move {
            let _one = SETTLING.lock().await;
            if ASKED.load(Ordering::SeqCst) != asked {
                return None;
            }
            let area = area::settle(&accounts).await;
            let options: Arc<dyn Fn() -> bond::Options + Send + Sync> = Arc::new(|| bond::Options::from_preferences(&crate::settings::on_disk()));
            Some(Runner::start(&area, &accounts, save_in.as_deref(), options))
        },
        move |runner| {
            let Some(runner) = runner.filter(|_| ASKED.load(Ordering::SeqCst) == asked) else { return };
            if runner.running() > 0 {
                gtk::glib::g_info!("cera", "the contacts bond runs for {} following account(s)", runner.running());
            }
            RUNNER.with(|kept| kept.replace(Some(runner)));
        },
    );
}

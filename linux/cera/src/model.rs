//! The app's hold on the core: the core, opened once for the process, and each kept account, opened from its
//! session. The windows draw what the core says (ARCHITECTURE.md, "How state reaches the windows"); this keeps no
//! copy of anything but which accounts are open.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use cera_core::core::{Account, Core, OpenAccount, Server, SignedOut};
use gtk::glib;

use crate::tasks;

/// The name a window shows for an account: the display name Proton has for it, else its address.
pub fn shown_name(account: &Account) -> String {
    account.display_name.clone().filter(|name| !name.trim().is_empty()).unwrap_or_else(|| account.name.clone())
}

/// The account's label where accounts are told apart (rows of a merged list, the sidebar's sections): its primary
/// address, since one person's accounts often share a display name (DESIGN.md, "Accounts"); its name until Proton has
/// given the address.
pub fn label(account: &Account) -> String {
    account.address.clone().filter(|address| !address.trim().is_empty()).unwrap_or_else(|| account.name.clone())
}

/// What the window says of a kind of request the guard stopped for `account`.
fn stop_words(stop: &cera_core::guard::Stop, account: &str) -> String {
    let minutes = stop.cool_down.as_secs().div_ceil(60);
    format!(
        "{account}: Cera stopped asking Proton for {} for {minutes} min ({} requests in {} s, a bug in Cera)",
        stop.stopped.kind, stop.stopped.asked, stop.stopped.seconds
    )
}

/// A kept account, opened or not.
pub struct Kept {
    pub account: Account,
    /// The account opened from its session; none when it would not open (`problem` says why: Proton signed it out,
    /// the keyring is locked).
    pub open: Option<Arc<OpenAccount>>,
    pub problem: Option<String>,
}

/// What the windows are told when an account closes or is signed in: whether the Mail window is to show it too.
type Changed = Box<dyn Fn(bool)>;

pub struct Model {
    pub core: Arc<Core>,
    accounts: RefCell<Vec<Kept>>,
    /// Called when an account closes or is signed in while Cera runs, for the windows to show it.
    changed: RefCell<Option<Changed>>,
}

impl Model {
    /// Opens the core and every kept account, then gives the model on the main loop, or why it could not open.
    pub fn open(then: impl FnOnce(Result<Rc<Self>, String>) + 'static) {
        tasks::run(
            async {
                let paths = cera_linux::paths::paths().ok_or("Cera cannot find the home folder")?;
                let keyring = Arc::new(cera_linux::keyring::SecretService);
                let core = Core::open(&paths, keyring, Server::Proton).await.map_err(|error| error.to_string())?;
                let core = Arc::new(core);
                // Listening before the accounts open, so no sign-out between is missed.
                let signed_out = core.signed_out();
                let mut kept = Vec::new();
                for account in core.accounts().await.map_err(|error| error.to_string())? {
                    kept.push(open_one(&core, account, false).await);
                }
                Ok::<_, String>((core, kept, signed_out))
            },
            move |opened| {
                then(opened.map(|(core, kept, signed_out)| {
                    let model = Rc::new(Self { core, accounts: RefCell::new(kept), changed: RefCell::default() });
                    model.listen(signed_out);
                    model.listen_for_stops();
                    model
                }));
            },
        );
    }

    /// What to call when an account closes or is signed in while Cera runs, `true` when the Mail window is to show it
    /// too (a sign-in shows there by itself); replaces the one before.
    pub fn on_change(&self, changed: impl Fn(bool) + 'static) {
        self.changed.replace(Some(Box::new(changed)));
    }

    /// Follows the accounts Proton signs out while Cera runs (revoked from another device, the password changed),
    /// closing each, so the windows ask to sign in again at once rather than at the next start.
    fn listen(self: &Rc<Self>, mut signed_out: SignedOut) {
        let (sender, receiver) = async_channel::unbounded();
        tasks::runtime().spawn(async move {
            while sender.send(signed_out.next().await).await.is_ok() {}
        });
        let model = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Ok(user_id) = receiver.recv().await {
                let Some(model) = model.upgrade() else { break };
                model.closed(&user_id);
            }
        });
    }

    /// Says each kind of request the core's request guard stops, once, in the window in use (ARCHITECTURE.md, "The
    /// request guard"): a runaway in Cera, which the person may report.
    fn listen_for_stops(self: &Rc<Self>) {
        let mut stops = self.core.guard().stops();
        let (sender, receiver) = async_channel::unbounded();
        tasks::runtime().spawn(async move {
            loop {
                match stops.recv().await {
                    Ok(stop) => {
                        if sender.send(stop).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        let model = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Ok(stop) = receiver.recv().await {
                let Some(model) = model.upgrade() else { break };
                let account = model
                    .accounts
                    .borrow()
                    .iter()
                    .find(|kept| kept.account.user_id == stop.account)
                    .map_or_else(|| stop.account.clone(), |kept| label(&kept.account));
                crate::application::toast_in_front(&stop_words(&stop, &account));
            }
        });
    }

    fn closed(&self, user_id: &str) {
        let mut closed = false;
        for kept in self.accounts.borrow_mut().iter_mut() {
            if kept.account.user_id == user_id && kept.open.is_some() {
                kept.open = None;
                kept.problem = Some("Proton signed the account out".to_owned());
                closed = true;
            }
        }
        if closed && let Some(changed) = &*self.changed.borrow() {
            changed(true);
        }
    }

    /// The accounts opened, in the order the core keeps them.
    pub fn open_accounts(&self) -> Vec<(Account, Arc<OpenAccount>)> {
        self.accounts
            .borrow()
            .iter()
            .filter_map(|kept| kept.open.as_ref().map(|open| (kept.account.clone(), Arc::clone(open))))
            .collect()
    }

    /// The kept accounts that would not open, with why.
    pub fn closed_accounts(&self) -> Vec<(Account, String)> {
        self.accounts
            .borrow()
            .iter()
            .filter(|kept| kept.open.is_none())
            .map(|kept| (kept.account.clone(), kept.problem.clone().unwrap_or_default()))
            .collect()
    }

    /// Opens the account just signed in, and gives the model again once it is among the accounts.
    pub fn signed_in(self: &Rc<Self>, user_id: String, then: impl FnOnce() + 'static) {
        let core = Arc::clone(&self.core);
        let model = Rc::clone(self);
        tasks::run(
            async move {
                let account = core.accounts().await.ok()?.into_iter().find(|account| account.user_id == user_id)?;
                Some(open_one(&core, account, true).await)
            },
            move |kept| {
                if let Some(kept) = kept {
                    let mut accounts = model.accounts.borrow_mut();
                    accounts.retain(|known| known.account.user_id != kept.account.user_id);
                    accounts.push(kept);
                }
                then();
                // The other windows list the account too; the Mail window, which the sign-in was in, has by `then`.
                if let Some(changed) = &*model.changed.borrow() {
                    changed(false);
                }
            },
        );
    }
}

async fn open_one(core: &Core, account: Account, just_signed_in: bool) -> Kept {
    match core.open_account(&account.user_id, just_signed_in).await {
        Ok(open) => Kept { account, open: Some(Arc::new(open)), problem: None },
        Err(error) => Kept { account, open: None, problem: Some(error.to_string()) },
    }
}

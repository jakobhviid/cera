//! The app's hold on the core: the core, opened once for the process, and each kept account, opened from its
//! session. The windows draw what the core says (ARCHITECTURE.md, "How state reaches the windows"); this keeps no
//! copy of anything but which accounts are open.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use cera_core::core::{Account, Core, OpenAccount, Server};

use crate::tasks;

/// A kept account, opened or not.
pub struct Kept {
    pub account: Account,
    /// The account opened from its session; none when it would not open (`problem` says why: Proton signed it out,
    /// the keyring is locked).
    pub open: Option<Arc<OpenAccount>>,
    pub problem: Option<String>,
}

pub struct Model {
    pub core: Arc<Core>,
    accounts: RefCell<Vec<Kept>>,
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
                let mut kept = Vec::new();
                for account in core.accounts().await.map_err(|error| error.to_string())? {
                    kept.push(open_one(&core, account, false).await);
                }
                Ok::<_, String>((core, kept))
            },
            move |opened| {
                then(opened.map(|(core, kept)| Rc::new(Self { core, accounts: RefCell::new(kept) })));
            },
        );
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

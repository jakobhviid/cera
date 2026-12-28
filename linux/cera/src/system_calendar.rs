//! Events in the system calendar on GNOME (DESIGN.md, "Events in the system calendar"): each open account's mirror
//! (`cera_core::calendar::mirror`) runs as a task on the runtime, never on the main loop, writing to Evolution Data
//! Server through `cera_linux::eds`; the main loop hears what each pass did, keeps it for Preferences, and asks the
//! person, in a notification and in Preferences, before events leave a copy in a way the guards hold back.
//!
//! **Nothing here asks Proton.** The mirror reads the store the background poll and the windows keep current
//! (`tests/core/guard.rs`, `the_system_calendar_asks_proton_nothing`). An account signed out loses its copies
//! ([`signed_out`]); an account Cera no longer knows (signed out while Cera was not running) loses them at the next
//! start ([`start`]).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use cera_core::calendar::mirror::{self, Asking, Pass};
use cera_core::core::OpenAccount;
use cera_linux::eds::Eds;
use gtk::prelude::*;
use gtk::{gio, glib};

use crate::model::Model;
use crate::tasks;

/// How long an account's task waits after a pass failed to read the store, so a broken store does not spin.
const AFTER_A_FAILURE: Duration = Duration::from_secs(60);

/// What the main loop asks of an account's task.
enum Ask {
    /// The person agreed that `count` events of a copy go.
    Allow { key: String, count: usize },
    /// The choices changed in Preferences: a pass now, not at the store's ring.
    Look,
}

thread_local! {
    static FOLLOWED: RefCell<HashMap<String, tokio::sync::mpsc::UnboundedSender<Ask>>> = RefCell::default();
    /// Each account's last pass, for Preferences.
    static PASSES: RefCell<HashMap<String, Pass>> = RefCell::default();
    static TOLD: RefCell<Option<async_channel::Sender<(String, Pass)>>> = const { RefCell::new(None) };
    /// The questions posted as notifications, by their ID.
    static POSTED: RefCell<HashSet<String>> = RefCell::default();
    /// Told of each pass while Preferences shows the setting.
    static LISTENER: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
    static STRAYS_LOOKED: Cell<bool> = const { Cell::new(false) };
}

/// Evolution Data Server, one for every account.
pub fn system() -> Option<Arc<Eds>> {
    static SYSTEM: OnceLock<Option<Arc<Eds>>> = OnceLock::new();
    SYSTEM.get_or_init(|| cera_linux::paths::paths().map(|paths| Arc::new(Eds::new(&paths.data)))).clone()
}

/// Follows every open account's mirror; called once the core is open and again whenever its accounts change (a task
/// per account, started once). The first time, the copies of accounts Cera no longer knows are taken away.
pub fn start(model: &Rc<Model>) {
    let Some(system) = system() else { return };
    let told = TOLD.with(|kept| {
        if let Some(told) = kept.borrow().as_ref() {
            return told.clone();
        }
        let (told, heard) = async_channel::unbounded::<(String, Pass)>();
        glib::spawn_future_local(async move {
            while let Ok((user_id, pass)) = heard.recv().await {
                heard_pass(&user_id, pass);
            }
        });
        kept.borrow_mut().replace(told.clone());
        told
    });
    if !STRAYS_LOOKED.replace(true) {
        let mut known: Vec<String> = model.open_accounts().into_iter().map(|(account, _)| account.user_id).collect();
        known.extend(model.closed_accounts().into_iter().map(|(account, _)| account.user_id));
        let system = Arc::clone(&system);
        tasks::runtime().spawn(async move {
            match mirror::remove_strays(system.as_ref(), &known).await {
                Ok(0) => {}
                Ok(removed) => tracing::info!(removed, "copies of accounts no longer in Cera left the system's calendar"),
                // EDS not there: nothing of Cera's is in it either.
                Err(error) => tracing::debug!(%error, "the system's calendar was not looked at for strays"),
            }
        });
    }
    let open = model.open_accounts();
    FOLLOWED.with(|followed| {
        let mut followed = followed.borrow_mut();
        // An account gone (signed out, closed) stops: dropping its line ends its task.
        followed.retain(|user_id, _| open.iter().any(|(account, _)| account.user_id == *user_id));
        PASSES.with(|passes| passes.borrow_mut().retain(|user_id, _| followed.contains_key(user_id)));
        for (account, open) in &open {
            if followed.contains_key(&account.user_id) {
                continue;
            }
            let (asks, asked) = tokio::sync::mpsc::unbounded_channel();
            let system: Arc<dyn mirror::SystemCalendar> = system.clone();
            tasks::runtime().spawn(follow(Arc::clone(open), account.user_id.clone(), system, asked, told.clone()));
            followed.insert(account.user_id.clone(), asks);
        }
    });
}

/// One account's mirror, for as long as Cera runs with it open: a pass at the start, then at each ring of its store
/// once it has been quiet a moment, and at once after the person answers. A pass is never cut short by an answer: the
/// answer waits for it.
async fn follow(
    open: Arc<OpenAccount>,
    user_id: String,
    system: Arc<dyn mirror::SystemCalendar>,
    mut asked: tokio::sync::mpsc::UnboundedReceiver<Ask>,
    told: async_channel::Sender<(String, Pass)>,
) {
    let mut mirror = match open.system_mirror(system).await {
        Ok(mirror) => mirror,
        Err(error) => return tracing::warn!(%error, "the system's calendar cannot follow an account"),
    };
    loop {
        tokio::select! {
            () = mirror.wait() => {}
            ask = asked.recv() => match ask {
                None => return,
                Some(Ask::Allow { key, count }) => mirror.allow(&key, count),
                Some(Ask::Look) => {}
            },
        }
        match mirror.pass().await {
            Ok(pass) => {
                if told.send((user_id.clone(), pass)).await.is_err() {
                    return;
                }
            }
            Err(error) => {
                tracing::warn!(%error, "the system's calendar could not be brought in step");
                tokio::time::sleep(AFTER_A_FAILURE).await;
            }
        }
    }
}

fn question_id(user_id: &str, key: &str) -> String {
    format!("system-calendar/{user_id}/{key}")
}

/// What a pass did, on the main loop: kept for Preferences, and each new question posted (one withdrawn once it is
/// no longer asked).
fn heard_pass(user_id: &str, pass: Pass) {
    if let Some(app) = gio::Application::default() {
        let asked: HashSet<String> = pass.asking.iter().map(|asking| question_id(user_id, &asking.key)).collect();
        POSTED.with(|posted| {
            let mut posted = posted.borrow_mut();
            let prefix = format!("system-calendar/{user_id}/");
            let answered: Vec<String> = posted.iter().filter(|id| id.starts_with(&prefix) && !asked.contains(*id)).cloned().collect();
            for id in answered {
                app.withdraw_notification(&id);
                posted.remove(&id);
            }
            for asking in &pass.asking {
                let id = question_id(user_id, &asking.key);
                if posted.insert(id.clone()) {
                    let notice = gio::Notification::new("Remove Events from the System Calendar?");
                    notice.set_body(Some(&asking.words()));
                    notice.set_default_action("app.preferences");
                    app.send_notification(Some(&id), &notice);
                }
            }
        });
    }
    if !pass.backups.is_empty() {
        tracing::info!(backups = pass.backups.len(), "events backed up before they left the system's calendar");
    }
    PASSES.with(|passes| passes.borrow_mut().insert(user_id.to_owned(), pass));
    LISTENER.with(|listener| {
        if let Some(listener) = listener.borrow().as_ref() {
            listener();
        }
    });
}

/// The questions waiting for `user_id`'s account, from its last pass.
pub fn asking(user_id: &str) -> Vec<Asking> {
    PASSES.with(|passes| passes.borrow().get(user_id).map(|pass| pass.asking.clone()).unwrap_or_default())
}

/// Tells `listener` of each pass, while Preferences shows the setting; `None` stops.
pub fn listen(listener: Option<Box<dyn Fn()>>) {
    LISTENER.with(|kept| *kept.borrow_mut() = listener);
}

/// The person agreed that a question's events go: the account's next pass writes their backup, then takes them away.
pub fn allow(user_id: &str, asking: &Asking) {
    send(user_id, Ask::Allow { key: asking.key.clone(), count: asking.count });
}

/// The choices of `user_id`'s account changed: a pass now.
pub fn look(user_id: &str) {
    send(user_id, Ask::Look);
}

fn send(user_id: &str, ask: Ask) {
    FOLLOWED.with(|followed| {
        if let Some(asks) = followed.borrow().get(user_id) {
            let _ = asks.send(ask);
        }
    });
}

/// `user_id`'s account signed out: its copies leave the system's calendar (DESIGN.md: they go with its mail), and
/// its questions are withdrawn.
pub fn signed_out(user_id: &str) {
    FOLLOWED.with(|followed| followed.borrow_mut().remove(user_id));
    PASSES.with(|passes| passes.borrow_mut().remove(user_id));
    if let Some(app) = gio::Application::default() {
        let prefix = format!("system-calendar/{user_id}/");
        POSTED.with(|posted| {
            posted.borrow_mut().retain(|id| {
                let gone = id.starts_with(&prefix);
                if gone {
                    app.withdraw_notification(id);
                }
                !gone
            });
        });
    }
    let Some(system) = system() else { return };
    let user_id = user_id.to_owned();
    tasks::runtime().spawn(async move {
        match mirror::remove_copies(system.as_ref(), &user_id).await {
            Ok(0) => {}
            Ok(removed) => tracing::info!(removed, "a signed-out account's calendars left the system's calendar"),
            Err(error) => tracing::warn!(%error, "a signed-out account's calendars could not leave the system's calendar"),
        }
    });
}

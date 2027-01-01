//! Restarting every app as the new version once Sparkle has an update ready (docs/design/mac-process-model.md, 7,
//! "Restarting what was open"; ARCHITECTURE.md, "Restarting for an update"), by the rules Linux's window keeps
//! ([`crate::update_restart`]): at once where nothing is in flight, else once a message on its way has gone and no
//! event or contact is being edited in any app. Then the apps are asked to quit, each composer closing as its window
//! would and leaving its draft, and `restart.json` keeps the drafts and the apps that had a window shown; Sparkle
//! installs and opens the new core, which takes the file, opens those apps again and each composer on its draft
//! ([`super::Process::reopened`]). An app with no window shown is not opened again; a core that ran alone comes back
//! alone.
//!
//! Nothing here asks Proton: the drafts are saved as closing saves them, into the SDK's queue on disk.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cera_wire::hello::App;
use cera_wire::messages::Route;

use super::{Inner, Process};
use crate::update_restart::{Answer, Busy, DraftRef, FILE, Mode, Reopen};

/// How long the apps have to quit for a restart: as long as Quit Cera gives them.
pub const APPS_PATIENCE: Duration = Duration::from_secs(10);

/// How long each composer's draft has to reach the SDK's queue on disk as it closes for a restart (ARCHITECTURE.md:
/// at most eight seconds), and so how long the restart waits for the composers once the apps have gone.
pub const DRAFTS_PATIENCE: Duration = Duration::from_secs(8);

/// The drafts the composers leave as their apps quit for a restart.
#[derive(Default)]
pub(super) struct Closing {
    drafts: Mutex<Vec<DraftRef>>,
}

impl Closing {
    /// A composer closed for the restart and left `draft`.
    pub(super) fn left(&self, draft: DraftRef) {
        self.drafts.lock().unwrap_or_else(PoisonError::into_inner).push(draft);
    }

    fn drafts(&self) -> Vec<DraftRef> {
        self.drafts.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Inner {
    /// The app at `connection` said whether an event or a contact is being edited in it (gone: none is).
    pub(super) fn editing_of(&self, connection: u64, editing: bool) {
        let mut said = self.editing_said.lock().unwrap_or_else(PoisonError::into_inner);
        let before = said.get(&connection).copied().unwrap_or(false);
        if editing {
            said.insert(connection, true);
        } else {
            said.remove(&connection);
        }
        drop(said);
        if before != editing {
            self.busy_changed.notify_one();
        }
    }

    /// What holds a restart now: a message on its way (`sending::flights`, as GNOME's window holds it), an event or a
    /// contact being edited in any app.
    pub(super) fn busy(&self) -> Busy {
        let editing = self.editing_said.lock().unwrap_or_else(PoisonError::into_inner).values().any(|editing| *editing);
        Busy { sending: self.flying.in_flight(), editing }
    }

    /// The apps with a window shown, in their one order: those whose windows are in use or behind, and one that has
    /// not said yet (counted as in use, as the event loop's pace counts it).
    pub(super) fn shown_apps(&self) -> Vec<App> {
        let open: Vec<(u64, App)> = self.routes().open.iter().map(|(connection, app, _)| (*connection, *app)).collect();
        let said = self.windows_said.lock().unwrap_or_else(PoisonError::into_inner);
        [App::Mail, App::Calendar, App::Contacts]
            .into_iter()
            .filter(|app| {
                open.iter().any(|(connection, theirs)| {
                    theirs == app
                        && said.get(connection).copied().flatten().is_none_or(|windows| windows != crate::calendar::Windows::Closed)
                })
            })
            .collect()
    }

    /// The restart's drafts, while a restart closes the apps.
    pub(super) fn restart_closing(&self) -> Option<Arc<Closing>> {
        self.restarting.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Process {
    /// Sparkle found an update and has not installed it (none: it is gone, installed or skipped): every app's window
    /// says so, with Update Cera…, and so does the menu bar item.
    pub fn update_found(&self, found: Option<crate::updates::Found>) {
        if let Some(found) = &found {
            tracing::info!(update = %found.shown(), "an update was found: the apps and the menu bar item say so");
        }
        self.menu_bar.set_update(found.clone());
        self.service.inner.update.send_replace(found);
    }

    /// Sparkle has an update ready to install: restart now ([`Answer::Now`], then [`Process::prepare_restart`]), or
    /// once what is in flight is done ([`Answer::Waiting`], then [`Process::restart_changed`]).
    pub fn restart_asked(&mut self) -> Answer {
        let inner = &self.service.inner;
        let answer = self.update_restart.asked(inner.busy(), !inner.shown_apps().is_empty());
        tracing::info!(?answer, "an update is ready to install");
        answer
    }

    /// Whether a restart waits for what is in flight.
    pub fn restart_waiting(&self) -> bool {
        self.update_restart.is_waiting()
    }

    /// Resolves when what holds a restart may have changed (a message landed, an editor closed): then
    /// [`Process::restart_changed`] says whether it is time.
    pub fn busy_changed(&self) -> impl Future<Output = ()> + Send + 'static {
        let inner = Arc::clone(&self.service.inner);
        async move { inner.busy_changed.notified().await }
    }

    /// Where a restart waits and nothing holds it now, the mode it restarts in.
    pub fn restart_changed(&mut self) -> Option<Mode> {
        let inner = &self.service.inner;
        self.update_restart.changed(inner.busy(), !inner.shown_apps().is_empty())
    }

    /// Readies the restart: the apps with a window shown noted, every app asked to quit (each composer closing as its
    /// window would, its draft noted), and `restart.json` kept in the data folder for the new core
    /// ([`Process::reopened`]). Sparkle then installs, which ends this core.
    pub async fn prepare_restart(&self) -> Reopen {
        let inner = &self.service.inner;
        let apps = inner.shown_apps();
        let closing = Arc::new(Closing::default());
        *inner.restarting.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&closing));
        self.service.quit_apps(APPS_PATIENCE).await;
        let mut sessions = inner.sessions.subscribe();
        if tokio::time::timeout(DRAFTS_PATIENCE, sessions.wait_for(|open| *open == 0)).await.is_err() {
            tracing::warn!("a composer's draft did not close in time for the restart: it is kept as last saved");
        }
        *inner.restarting.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let now = jiff::Timestamp::now().as_second().max(0).cast_unsigned();
        let reopen = Reopen { apps, ..Reopen::new(now, closing.drafts()) };
        if let Err(error) = reopen.keep(&self.opening.paths.data.join(FILE)) {
            tracing::warn!(%error, "what to open again after the update could not be kept");
        }
        tracing::info!(apps = ?reopen.apps, drafts = reopen.drafts.len(), "ready to restart for the update");
        reopen
    }

    /// What the restart before this start kept (`restart.json`, taken once): each draft carried to Cera Mail, to open
    /// in a composer once it says hello, and the apps to open again, which the platform opens without bringing them
    /// forward. Nothing where this start is not a restart's.
    pub fn reopened(&self) -> Vec<App> {
        let now = jiff::Timestamp::now().as_second().max(0).cast_unsigned();
        let reopen = Reopen::take(&self.opening.paths.data.join(FILE), now);
        for draft in reopen.drafts {
            self.service.route(App::Mail, Route::OpenDraft { account: draft.user_id, id: draft.id });
        }
        if !reopen.apps.is_empty() {
            tracing::info!(apps = ?reopen.apps, "restarted for an update: the apps that were shown open again");
            // They open on their own: the first of them to connect is not a plain start.
            self.service.inner.restarted();
        }
        reopen.apps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drafts_left_are_kept_in_the_order_they_closed() {
        let closing = Closing::default();
        closing.left(DraftRef { user_id: "u1".into(), id: 3 });
        closing.left(DraftRef { user_id: "u2".into(), id: 4 });
        assert_eq!(closing.drafts().iter().map(|draft| draft.id).collect::<Vec<_>>(), [3, 4]);
    }

    #[test]
    fn an_app_is_shown_unless_it_said_its_windows_are_closed() {
        let inner = Inner::fresh(super::super::Serving::new(super::super::Identity::this(None), Arc::new(|_: &jiff::Zoned| String::new())));
        let (sender, _) = tokio::sync::mpsc::channel(1);
        {
            let mut routes = inner.routes();
            routes.open.push((1, App::Mail, sender.clone()));
            routes.open.push((2, App::Calendar, sender.clone()));
            routes.open.push((3, App::Contacts, sender));
        }
        let mut said = inner.windows_said.lock().unwrap_or_else(PoisonError::into_inner);
        said.insert(1, Some(crate::calendar::Windows::Behind));
        said.insert(2, Some(crate::calendar::Windows::Closed));
        said.insert(3, None);
        drop(said);
        assert_eq!(inner.shown_apps(), [App::Mail, App::Contacts], "behind is shown; not said yet counts as shown");
        assert_eq!(inner.busy(), Busy::NONE);
        inner.editing_of(3, true);
        assert!(inner.busy().editing);
        inner.editing_of(3, false);
        assert!(!inner.busy().is_busy());
    }
}

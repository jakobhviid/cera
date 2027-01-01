//! Which apps were open, and opening them again at a plain start (DESIGN.md, "Where the windows were is kept"; the same
//! `windows.json` `open` list GNOME keeps). On the Mac each of Mail, Calendar and Contacts is an app of its own, so the
//! windows that were open at Quit Cera are opened again by the core: when the person starts one app of them, the core
//! asks the platform to open the others that were open, without bringing them forward (as an update's restart opens
//! them, [`super::restart`]).
//!
//! What the core keeps: the apps with a window shown, each time an app says how its windows stand or goes. Quit Cera,
//! an update's restart and the system's power off hold the list as it was (the apps going is not the person closing
//! them); one app quit alone with ⌘Q leaves it. A plain start is the first app to connect with none connected and no
//! place carried to it (a notification's click, a menu bar row, a Spotlight result open only what they carry), after
//! no restart for an update (which opens its own apps); a login start opens none and leaves the list as it was. Nothing
//! here asks Proton anything: it reads and writes `windows.json` alone.

use std::sync::PoisonError;
use std::time::{Duration, Instant};

use cera_wire::hello::App;

use super::{Asked, Inner};
use crate::windows::Kind;

/// How long an app the core has asked the platform to open counts as open while it has not connected: a start takes a
/// moment, and the list must not lose it meanwhile.
pub(super) const EXPECTING: Duration = Duration::from_secs(30);

/// What the core knows of this run for opening apps again.
#[derive(Default)]
pub(super) struct Run {
    /// Something has made this start not a plain one: an update's restart opened the apps itself.
    pub(super) restarted: bool,
    /// The apps are going (Quit Cera, a restart, a power off): what they say or do as they go is not kept.
    pub(super) quitting: bool,
    /// The apps asked for and not yet connected.
    expecting: Vec<(App, Instant)>,
}

pub(super) fn kind_of(app: App) -> Option<Kind> {
    match app {
        App::Mail => Some(Kind::Mail),
        App::Calendar => Some(Kind::Calendar),
        App::Contacts => Some(Kind::Contacts),
        App::Tool => None,
    }
}

fn app_of(kind: Kind) -> Option<App> {
    match kind {
        Kind::Mail => Some(App::Mail),
        Kind::Calendar => Some(App::Calendar),
        Kind::Contacts => Some(App::Contacts),
        Kind::Viewer => None,
    }
}

impl Inner {
    fn run(&self) -> std::sync::MutexGuard<'_, Run> {
        self.run.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The apps are going: nothing they say or do from here is kept as where the windows were.
    pub(super) fn quitting(&self) {
        self.run().quitting = true;
    }

    /// An update's restart opens the apps itself: no start of this run is a plain one.
    pub(super) fn restarted(&self) {
        self.run().restarted = true;
    }

    /// `app` connected, `plain` when it was the first, with nothing carried to it. Its windows are kept as open; a plain
    /// start asks the platform to open the others that were open at the last quit, the ones not connected already.
    pub(super) fn connected_app(&self, app: App, plain: bool, connected: &[App]) {
        let Some(started) = kind_of(app) else { return };
        let also: Vec<App> = {
            let mut run = self.run();
            run.expecting.retain(|(expected, _)| *expected != app);
            let plain = plain && !std::mem::take(&mut run.restarted) && !run.quitting;
            if !plain {
                return;
            }
            let kept = super::kept::kept(self).map(|windows| windows.also_at_start(started)).unwrap_or_default();
            let also: Vec<App> = kept.into_iter().filter_map(app_of).filter(|other| !connected.contains(other)).collect();
            let now = Instant::now();
            run.expecting.extend(also.iter().map(|other| (*other, now)));
            also
        };
        if also.is_empty() {
            return;
        }
        tracing::info!(?also, "a plain start of {app:?}: the apps open when Cera quit open again");
        self.keep_open();
        if let Some(asked) = &self.serving.asked {
            let _ = asked.send(Asked::OpenApps(also));
        }
    }

    /// The apps with a window shown, and those asked for that are still on their way, kept as the windows open.
    pub(super) fn keep_open(&self) {
        let expecting: Vec<App> = {
            let mut run = self.run();
            if run.quitting {
                return;
            }
            run.expecting.retain(|(_, at)| at.elapsed() < EXPECTING);
            run.expecting.iter().map(|(app, _)| *app).collect()
        };
        let open: Vec<Kind> = self.shown_apps().into_iter().chain(expecting).filter_map(kind_of).collect();
        let Some(windows) = super::kept::kept(self) else { return };
        let mut wanted = open;
        wanted.sort();
        wanted.dedup();
        if windows.open() == wanted.as_slice() {
            return;
        }
        super::kept::keeping(self, |windows| windows.set_open_to(&wanted));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tokio::sync::mpsc;

    use super::*;
    use crate::remote::{Identity, Serving};
    use crate::windows::Windows;

    fn inner_in(folder: &std::path::Path) -> (Inner, mpsc::UnboundedReceiver<Asked>) {
        let (asking, asked) = mpsc::unbounded_channel();
        let serving = Serving { asked: Some(asking), data: Some(folder.to_owned()), ..Serving::new(Identity::this(None), Arc::new(|_: &jiff::Zoned| String::new())) };
        (Inner::fresh(serving), asked)
    }

    fn kept_open(folder: &std::path::Path) -> Vec<Kind> {
        Windows::load(&folder.join(crate::windows::FILE)).open().to_vec()
    }

    /// An app connects as `arrived` does it, and says its windows stand as they do.
    fn connect(inner: &Inner, connection: u64, app: App, carried: bool) {
        let (sender, _) = mpsc::channel(1);
        let connected: Vec<App> = inner.routes().open.iter().map(|(_, app, _)| *app).collect();
        inner.routes().open.push((connection, app, sender));
        inner.connected_app(app, connected.is_empty() && !carried, &connected);
        inner.windows_of(connection, Some(crate::calendar::Windows::InUse), true);
    }

    #[test]
    fn a_plain_start_opens_the_apps_that_were_open_and_keeps_them_open_while_they_come() {
        let folder = tempfile::tempdir().expect("folder");
        let (inner, mut asked) = inner_in(folder.path());
        // The last run quit with Mail and Calendar open (the list was kept as they said their windows stood).
        connect(&inner, 1, App::Mail, true);
        connect(&inner, 2, App::Calendar, true);
        assert_eq!(kept_open(folder.path()), [Kind::Mail, Kind::Calendar], "each app's windows are kept as they say");
        inner.quitting();
        for connection in [1, 2] {
            inner.routes().open.retain(|(id, ..)| *id != connection);
            inner.windows_of(connection, None, false);
        }
        assert_eq!(kept_open(folder.path()), [Kind::Mail, Kind::Calendar], "the apps going at Quit Cera are not the person closing them");

        // The next run: Contacts is started by the person.
        let (inner, mut asked_next) = inner_in(folder.path());
        connect(&inner, 1, App::Contacts, false);
        assert_eq!(asked_next.try_recv().ok(), Some(Asked::OpenApps(vec![App::Mail, App::Calendar])), "the others open, Contacts itself not twice");
        assert!(asked_next.try_recv().is_err(), "once");
        assert_eq!(kept_open(folder.path()), [Kind::Mail, Kind::Calendar, Kind::Contacts], "the apps on their way are not lost from the list");
        // They arrive: neither is a plain start.
        connect(&inner, 2, App::Mail, false);
        connect(&inner, 3, App::Calendar, false);
        assert!(asked_next.try_recv().is_err());
        assert!(asked.try_recv().is_err(), "the first run asked for nothing: nothing was kept before it");
    }

    #[test]
    fn a_place_carried_and_a_restart_open_only_what_they_carry() {
        let folder = tempfile::tempdir().expect("folder");
        let kept = folder.path().join(crate::windows::FILE);
        let mut windows = Windows::default();
        windows.set_open_to(&[Kind::Mail, Kind::Calendar, Kind::Contacts]);
        windows.save(&kept).expect("kept");

        // A notification's click carried a place to Mail: it opens Mail alone.
        let (inner, mut asked) = inner_in(folder.path());
        connect(&inner, 1, App::Mail, true);
        assert!(asked.try_recv().is_err(), "a place carried is not a plain start");

        // An update's restart opens its own apps: the first of them is not a plain start either.
        let mut windows = Windows::default();
        windows.set_open_to(&[Kind::Mail, Kind::Calendar, Kind::Contacts]);
        windows.save(&kept).expect("kept");
        let (inner, mut asked) = inner_in(folder.path());
        inner.restarted();
        connect(&inner, 1, App::Calendar, false);
        assert!(asked.try_recv().is_err());

    }

    /// A login start opens no window and leaves what was kept as it was (DESIGN.md, "Where the windows were is kept";
    /// D-0061): the next plain start, the person's first app of the run, opens the others open at the last quit.
    #[test]
    fn a_plain_start_after_a_login_start_opens_what_was_open_at_the_last_quit() {
        let folder = tempfile::tempdir().expect("folder");
        let mut windows = Windows::default();
        windows.set_open_to(&[Kind::Mail, Kind::Calendar]);
        windows.save(&folder.path().join(crate::windows::FILE)).expect("kept");
        // The core started at login, with no app: nothing of the list is touched (`Server::started_at_login`).
        let (inner, mut asked) = inner_in(folder.path());
        assert_eq!(kept_open(folder.path()), [Kind::Mail, Kind::Calendar], "a login start keeps the list");
        connect(&inner, 1, App::Mail, false);
        assert_eq!(asked.try_recv().ok(), Some(Asked::OpenApps(vec![App::Calendar])), "Calendar, open at the last quit, opens too");
    }

    #[test]
    fn one_app_quit_alone_is_not_opened_again_and_the_apps_of_an_app_already_running_are_not_asked() {
        let folder = tempfile::tempdir().expect("folder");
        let (inner, mut asked) = inner_in(folder.path());
        connect(&inner, 1, App::Mail, true);
        connect(&inner, 2, App::Calendar, false);
        // ⌘Q in Calendar alone.
        inner.routes().open.retain(|(id, ..)| *id != 2);
        inner.windows_of(2, None, false);
        assert_eq!(kept_open(folder.path()), [Kind::Mail]);
        assert!(asked.try_recv().is_err());
        // Mail is quit too (the last one), Contacts starts alone later: nothing else was open.
        inner.routes().open.retain(|(id, ..)| *id != 1);
        inner.windows_of(1, None, false);
        assert!(kept_open(folder.path()).is_empty());
        connect(&inner, 3, App::Contacts, false);
        assert!(asked.try_recv().is_err());
    }
}

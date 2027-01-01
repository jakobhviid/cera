//! Go To from anywhere on the Mac (DESIGN.md, "Go To from anywhere"; `crate::hotkey`): the key the person recorded in
//! Settings was pressed, and the core says which app shows Go To and how. Go To is the one list wherever it is opened, so
//! **the test of "What Go To is for, and its rules" holds here unchanged**: what it lists, what Enter does and what it
//! reads come from the same session as ⌘K's; only where it opens differs.
//!
//! - One of Cera's apps is in front: that window's own Go To, the thing in view first ([`Route::GoTo`] without `outside`),
//!   exactly as ⌘K does it.
//! - None is: Go To in a window of its own, nothing in view ([`Route::GoTo`] with `outside`, `Here::Outside`). An app that
//!   is running shows it over none of its windows; with no app running, the first app whose window was open at quit (Mail if none) is started for it
//!   alone (`Asked::OpenForGoTo`), and shows no window of its own.
//!
//! Nothing here asks Proton anything: what Go To lists is read from the stores (`GO_TO_FROM_ANYWHERE`).

use cera_wire::hello::App;
use cera_wire::messages::Route;

use super::Inner;

/// What the press came to, for the platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    /// Go To showed in an app already running.
    Shown(App),
    /// No app is running: this one is to be started for Go To alone (it shows it, and no window of its own).
    Start(App),
}

impl Inner {
    /// The key was pressed with `front` the Cera app in front (none: another app, or none of Cera's). The apps are the
    /// ones connected; the host of Go To's own window is the first of Mail, Calendar and Contacts that is.
    pub(super) fn go_to_anywhere(&self, front: Option<App>) -> Pressed {
        let connected: Vec<App> = self.routes().open.iter().map(|(_, app, _)| *app).collect();
        let kept = match front {
            Some(app) if connected.contains(&app) => Some(app),
            _ => None,
        };
        if let Some(app) = kept {
            self.deliver(app, Route::GoTo { outside: false });
            return Pressed::Shown(app);
        }
        if let Some(host) = [App::Mail, App::Calendar, App::Contacts].into_iter().find(|app| connected.contains(app)) {
            self.deliver(host, Route::GoTo { outside: true });
            return Pressed::Shown(host);
        }
        let host = self.launch_app();
        self.deliver(host, Route::GoTo { outside: true });
        Pressed::Start(host)
    }

    /// The app a start with no window asked for belongs to: the first of the windows open when Cera quit (Mail,
    /// Calendar, Contacts order), else Mail (DESIGN.md, "Where the windows were is kept"). A kept `launchWindow` (the
    /// setting Window at Launch, gone 2027-01-01) is ignored.
    fn launch_app(&self) -> App {
        let kept = self.serving.data.as_deref().map(|data| crate::windows::Windows::load(&data.join(crate::windows::FILE))).unwrap_or_default();
        match kept.at_start().first() {
            Some(crate::windows::Kind::Calendar) => App::Calendar,
            Some(crate::windows::Kind::Contacts) => App::Contacts,
            _ => App::Mail,
        }
    }
}

impl super::Process {
    /// The key Go To from Anywhere has was pressed, `front` the Cera app in front if one is: Go To shows (a route to the
    /// app), and an app not running is named for the platform to start for it.
    pub fn go_to_pressed(&self, front: Option<App>) -> Pressed {
        self.service.inner.go_to_anywhere(front)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tokio::sync::mpsc;

    use super::*;
    use crate::remote::{Identity, Serving};

    fn inner() -> Inner {
        Inner::fresh(Serving::new(Identity::this(None), Arc::new(|_: &jiff::Zoned| String::new())))
    }

    fn connect(inner: &Inner, app: App) -> mpsc::Receiver<cera_wire::frame::Frame> {
        let (sender, receiver) = mpsc::channel(8);
        let connection = inner.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        inner.routes().open.push((connection, app, sender));
        receiver
    }

    #[tokio::test]
    async fn an_app_in_front_shows_its_own_go_to_and_none_in_front_shows_go_to_alone_in_a_running_app() {
        let inner = inner();
        let mut mail = connect(&inner, App::Mail);
        let mut calendar = connect(&inner, App::Calendar);
        assert_eq!(inner.go_to_anywhere(Some(App::Calendar)), Pressed::Shown(App::Calendar));
        let told = tokio::time::timeout(std::time::Duration::from_secs(2), calendar.recv()).await;
        assert!(matches!(told, Ok(Some(_))), "the app in front is told");
        assert!(mail.try_recv().is_err());
        assert_eq!(inner.go_to_anywhere(None), Pressed::Shown(App::Mail), "nothing of Cera's in front: a window of its own in the first app running");
        let told = tokio::time::timeout(std::time::Duration::from_secs(2), mail.recv()).await;
        assert!(matches!(told, Ok(Some(_))), "the first app running is told");
        assert!(calendar.try_recv().is_err());
    }

    #[test]
    fn with_no_app_running_the_first_window_open_at_quit_is_started_and_told() {
        let folder = tempfile::tempdir().expect("folder");
        let (asking, _asked) = mpsc::unbounded_channel();
        let serving = Serving { asked: Some(asking), data: Some(folder.path().to_owned()), ..Serving::new(Identity::this(None), Arc::new(|_: &jiff::Zoned| String::new())) };
        let inner = Inner::fresh(serving);
        assert_eq!(inner.go_to_anywhere(None), Pressed::Start(App::Mail), "nothing kept: Mail");
        assert_eq!(inner.routes().waiting.len(), 1, "held for its hello: Go To in a window of its own, when it says hello");
        // A kept Window at Launch is ignored; the windows open at quit are what a start restores.
        std::fs::write(folder.path().join(crate::preferences::FILE), br#"{"launchWindow": "contacts"}"#).expect("kept");
        assert_eq!(inner.go_to_anywhere(None), Pressed::Start(App::Mail), "a kept launchWindow changes nothing");
        let mut windows = crate::windows::Windows::default();
        windows.set_open(crate::windows::Kind::Calendar, true);
        windows.save(&folder.path().join(crate::windows::FILE)).expect("kept");
        assert_eq!(inner.go_to_anywhere(Some(App::Contacts)), Pressed::Start(App::Calendar), "an app not connected is not in front for the core");
    }
}

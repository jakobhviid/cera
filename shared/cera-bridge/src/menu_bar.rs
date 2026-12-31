//! The menu bar item, as Swift draws it (docs/design/mac.md, 3.5): what `cera_core::remote::menu_bar` says now (the
//! rows, the icon's state, the tooltip, the next event's words), told to Swift as it changes, and a row chosen, which
//! the core routes to the app that acts and tells Swift which app to open. Swift decides nothing of it: every word,
//! row, order and destination is the core's.

use std::sync::{Arc, Mutex, PoisonError};

use cera_core::remote::menu_bar::{Act, Item, Kind, View, in_front};
use cera_core::tray::{Badge, Mark};
use cera_wire::hello::App;
use cera_wire::messages::Route;

use crate::AppKind;

/// The icon's state: which of `MenuBarIcon`, `…Unread`, `…SignIn` and `…Offline` is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MenuBadge {
    None,
    Unread,
    SignIn,
    Offline,
}

/// The mark a row carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MenuMark {
    /// An account to sign in again: a warning sign.
    Warning,
    /// Join Meeting: a camera.
    Camera,
}

/// One row of the menu.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum MenuRow {
    /// A row that does something; `key` is what to hand back to choose it.
    Action { key: String, title: String, mark: Option<MenuMark> },
    /// A grey line, saying what is.
    Note { title: String },
    Separator,
}

/// What the item says.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MenuBarView {
    /// In the menu bar; off (Settings, General: Show in Menu Bar), the item is not there and the core runs on.
    pub shown: bool,
    pub badge: MenuBadge,
    /// The next event beside the icon, where Show Next Event in Menu Bar is on and there is one.
    pub title: Option<String>,
    /// The status line: the item's tooltip and its accessibility label.
    pub tooltip: String,
    pub rows: Vec<MenuRow>,
}

/// What Swift does for a row chosen.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Chosen {
    /// Open `app` and bring it forward: the core has carried the row's place to it (held for its hello when it is not
    /// running yet).
    Open { app: AppKind },
    /// Open this address in the browser (Join Meeting).
    Link { url: String },
    /// Quit Cera, as the app menu's does.
    Quit,
    /// Update Cera…: Sparkle's window, showing the update found.
    Update,
    /// The row is gone (the menu changed under the click): nothing.
    Nothing,
}

/// Told when the item's words change, on one of the bridge's threads.
#[uniffi::export(with_foreign)]
pub trait MenuBarListener: Send + Sync {
    fn changed(&self, view: MenuBarView);
}

impl From<Badge> for MenuBadge {
    fn from(badge: Badge) -> Self {
        match badge {
            Badge::None => Self::None,
            Badge::Unread => Self::Unread,
            Badge::SignIn => Self::SignIn,
            Badge::Offline => Self::Offline,
        }
    }
}

impl From<Mark> for MenuMark {
    fn from(mark: Mark) -> Self {
        match mark {
            Mark::Warning => Self::Warning,
            Mark::Camera => Self::Camera,
        }
    }
}

impl From<&Item> for MenuRow {
    fn from(item: &Item) -> Self {
        match item.kind {
            Kind::Action => Self::Action { key: item.key.clone(), title: item.title.clone(), mark: item.mark.map(Into::into) },
            Kind::Note => Self::Note { title: item.title.clone() },
            Kind::Separator => Self::Separator,
        }
    }
}

impl From<&View> for MenuBarView {
    fn from(view: &View) -> Self {
        Self {
            shown: view.shown,
            badge: view.badge.into(),
            title: view.title.clone(),
            tooltip: view.tooltip.clone(),
            rows: view.items.iter().map(Into::into).collect(),
        }
    }
}

impl From<App> for AppKind {
    fn from(app: App) -> Self {
        match app {
            App::Calendar => Self::Calendar,
            App::Contacts => Self::Contacts,
            App::Mail | App::Tool => Self::Mail,
        }
    }
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the bridge keeps of the menu bar item between the core's saying and Swift's asking.
pub struct Menu {
    view: Mutex<Arc<View>>,
    listener: Mutex<Option<Arc<dyn MenuBarListener>>>,
    /// The app last in front, for the rows that go there (Settings…, an account to sign in again).
    front: Mutex<Option<App>>,
}

impl Menu {
    pub fn new(bare: View) -> Self {
        Self { view: Mutex::new(Arc::new(bare)), listener: Mutex::new(None), front: Mutex::new(None) }
    }

    pub fn view(&self) -> MenuBarView {
        MenuBarView::from(&**locked(&self.view))
    }

    pub fn listen(&self, listener: Arc<dyn MenuBarListener>) {
        *locked(&self.listener) = Some(listener);
    }

    /// The core said the item is now `view`: kept, and told to the listener.
    pub fn said(&self, view: Arc<View>) {
        let told = MenuBarView::from(&*view);
        *locked(&self.view) = view;
        let listener = locked(&self.listener).clone();
        if let Some(listener) = listener {
            listener.changed(told);
        }
    }

    pub fn in_front(&self, app: Option<App>) {
        *locked(&self.front) = app;
    }

    /// The row `key`: what is carried to an app (and which), and what Swift does.
    pub fn choose(&self, key: &str) -> (Chosen, Option<(App, Route)>) {
        let act = locked(&self.view).item(key).and_then(|item| item.act.clone());
        match act {
            None => (Chosen::Nothing, None),
            Some(Act::Open { app, route }) => (Chosen::Open { app: app.into() }, Some((app, route))),
            Some(Act::InFront(route)) => {
                let app = in_front(*locked(&self.front));
                (Chosen::Open { app: app.into() }, Some((app, route)))
            }
            // Only a web address: a meeting's link is the calendar's, from an event any invitee made.
            Some(Act::Link(url)) if url.starts_with("https://") || url.starts_with("http://") => (Chosen::Link { url }, None),
            Some(Act::Link(_)) => (Chosen::Nothing, None),
            Some(Act::Quit) => (Chosen::Quit, None),
            Some(Act::Update) => (Chosen::Update, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_core::preferences::Preferences;
    use cera_core::tray::Summary;

    fn clock(time: &jiff::Zoned) -> String {
        format!("{:02}:{:02}", time.hour(), time.minute())
    }

    fn menu(summary: &Summary) -> Menu {
        let now: jiff::Zoned = "2027-01-12T13:50:00[Europe/Copenhagen]".parse().expect("a time");
        Menu::new(View::of(summary, &Preferences::default(), &now, &clock))
    }

    #[test]
    fn settings_goes_to_the_app_last_in_front_and_mail_when_none_has_been() {
        let menu = menu(&Summary::default());
        let (chosen, carried) = menu.choose("settings");
        assert_eq!(chosen, Chosen::Open { app: AppKind::Mail });
        assert_eq!(carried, Some((App::Mail, Route::Settings)));
        menu.in_front(Some(App::Calendar));
        let (chosen, carried) = menu.choose("settings");
        assert_eq!(chosen, Chosen::Open { app: AppKind::Calendar });
        assert_eq!(carried, Some((App::Calendar, Route::Settings)));
    }

    #[test]
    fn an_app_row_opens_its_app_a_row_that_is_gone_does_nothing_and_quit_is_swifts_to_do() {
        let menu = menu(&Summary::default());
        assert_eq!(menu.choose("contacts"), (Chosen::Open { app: AppKind::Contacts }, Some((App::Contacts, Route::Present))));
        assert_eq!(menu.choose("message:u1:7"), (Chosen::Nothing, None));
        assert_eq!(menu.choose("quit"), (Chosen::Quit, None));
        assert!(matches!(menu.view().rows.first(), Some(MenuRow::Action { title, .. }) if title == "Mail"));
    }
}

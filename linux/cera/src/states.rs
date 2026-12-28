//! How every window draws its states (DESIGN.md, "States"): one banner for what is true of the window as a whole, one
//! status page for what a pane has nothing to show of, and one small indicator for "Updating…". What state a window
//! is in, and the words for it, are the core's (`cera_core::states`); this only draws them, so Mail, Calendar and
//! Contacts say the same things the same way, and the Mac can say them in its own look.
//!
//! Nothing here asks Proton anything: a banner reads `OpenAccount::notice`, which reads the SDK's network monitor and
//! what Proton last answered, and an indicator only shows that a read someone else started is slow.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::states::{Notice, Offer, Window, most_pressing};
use cera_core::views::live::Held;
use gtk::glib;

/// Where Cera's releases are, for Update.
const RELEASES: &str = "https://github.com/jakobhviid/cera/releases";

/// How often a window looks at its accounts' notices, asking Proton nothing.
const LOOK_EVERY: u32 = 2;

/// How long a read that shows what the store had takes before "Updating…" shows (caching.md, step 4).
pub const UPDATING_AFTER: Duration = Duration::from_secs(1);

/// How long after start each account's auto-reply is read for its notice, so the first looks go first.
pub const AUTO_REPLY_AFTER: Duration = Duration::from_secs(10);

/// Reads each open account's auto-reply once in the run, so its notice says when Proton is answering mail with one
/// (`OpenAccount::learn_auto_reply`: the web app's `GET mail/v4/settings`, once per account; nothing for an account
/// read already). Not while the request guard has stopped anything.
pub fn learn_auto_replies(model: &crate::model::Model) {
    if !model.core.guard().stops_made().is_empty() {
        return;
    }
    let accounts = model.open_accounts();
    crate::tasks::runtime().spawn(async move {
        for (_, open) in accounts {
            if let Err(error) = open.learn_auto_reply().await {
                tracing::info!(%error, "an account's auto-reply could not be read");
            }
        }
    });
}

/// A Unix second as the person's clock writes it ("14:05", or "2:05 PM" on a 12-hour clock).
pub fn clock(unix: i64) -> String {
    glib::DateTime::from_unix_local(unix).map(|time| crate::clock::clock_of(&time)).unwrap_or_default()
}

/// A status page: the place's icon, a plain title, and what to do or why, if there is a line to say.
pub fn page(icon: &str, title: &str, description: Option<&str>) -> adw::StatusPage {
    let page = adw::StatusPage::builder().icon_name(icon).title(title).build();
    page.set_description(description);
    page
}

/// `page` with a pill button that runs `action`, for the one thing to do there ("New Contact…" on an empty list).
pub fn with_button(page: &adw::StatusPage, label: &str, action: &str) {
    let button = gtk::Button::builder().label(label).action_name(action).halign(gtk::Align::Center).build();
    button.add_css_class("pill");
    button.add_css_class("suggested-action");
    page.set_child(Some(&button));
}

/// A page saying Cera is at work, with a spinner, for a list or a conversation that has waited past the moment
/// ([`crate::mail_window::spinner_unless_answered`]); never over a whole window.
pub fn waiting(title: &str) -> adw::StatusPage {
    adw::StatusPage::builder().title(title).paintable(&adw::SpinnerPaintable::new(None::<&gtk::Widget>)).build()
}

/// The page of a list with nothing on this computer yet while Proton cannot be asked: not "No Messages", which would
/// say what is not known.
pub fn held_page(held: Held) -> adw::StatusPage {
    let (title, description) = cera_core::states::nothing_yet(held);
    let icon = match held {
        Held::Offline => "network-offline-symbolic",
        Held::Stopped => "dialog-warning-symbolic",
    };
    page(icon, title, Some(description))
}

/// A banner over a window's content with `title` and, if `button` is given, a button.
pub fn banner(title: &str, button: Option<&str>) -> adw::Banner {
    let banner = adw::Banner::builder().title(title).revealed(false).build();
    if let Some(label) = button {
        banner.set_button_label(Some(label));
    }
    banner
}

/// Where a window's open accounts are found, as they are when asked.
type Accounts = Box<dyn Fn() -> Vec<Arc<OpenAccount>>>;

/// What hears each account's own notice.
type EachNotice = dyn Fn(Vec<Option<Notice>>);

/// The window-level banner: says the most pressing notice of the window's accounts and of what its panes hold, one at
/// a time, and nothing when there is none.
#[derive(Clone)]
pub struct NoticeBanner {
    banner: adw::Banner,
    window: Window,
    /// What the window's panes hold (a list that cannot ask for more), told by them.
    hold: Rc<Cell<Option<Notice>>>,
    /// What the banner says now.
    shown: Rc<Cell<Option<Notice>>>,
    accounts: Rc<RefCell<Accounts>>,
    /// Told each account's own notice at each look, for the sidebar to name the account with a problem.
    each: Rc<RefCell<Option<Box<EachNotice>>>>,
}

impl NoticeBanner {
    pub fn new(window: Window) -> Self {
        let banner = banner("", None);
        let this = Self {
            banner,
            window,
            hold: Rc::default(),
            shown: Rc::default(),
            accounts: Rc::new(RefCell::new(Box::new(Vec::new))),
            each: Rc::default(),
        };
        let weak = this.banner.downgrade();
        this.banner.connect_button_clicked(move |_| {
            if let Some(banner) = weak.upgrade() {
                update(&banner);
            }
        });
        this
    }

    pub fn widget(&self) -> &adw::Banner {
        &self.banner
    }

    /// What the banner says now, for a test.
    #[cfg(test)]
    pub fn shown(&self) -> Option<Notice> {
        self.shown.get()
    }

    /// Follows `accounts` (the window's open accounts, as they are when asked): looks at their notices every couple of
    /// seconds, for as long as the banner is in the window. Reading a notice asks Proton nothing.
    pub fn follow(&self, accounts: impl Fn() -> Vec<Arc<OpenAccount>> + 'static) {
        drop(self.accounts.replace(Box::new(accounts)));
        self.refresh();
        let (this, weak) = (self.clone(), self.banner.downgrade());
        glib::timeout_add_seconds_local(LOOK_EVERY, move || {
            if weak.upgrade().is_none() {
                return glib::ControlFlow::Break;
            }
            this.refresh();
            glib::ControlFlow::Continue
        });
    }

    /// `told` hears each account's own notice (in the accounts' order) at each look: the sidebar names the account
    /// with a problem ([`Notice::problem`]).
    pub fn each_account(&self, told: impl Fn(Vec<Option<Notice>>) + 'static) {
        self.each.replace(Some(Box::new(told)));
        self.refresh();
    }

    /// A pane tells what it holds ([`Held`] of a list): said with the account's notices, the most pressing first.
    pub fn hold(&self, held: Option<Held>) {
        self.hold.set(held.map(Notice::from));
        self.refresh();
    }

    /// Looks at the accounts' notices and the panes' hold now, and says the most pressing.
    pub fn refresh(&self) {
        let accounts = (self.accounts.borrow())();
        let each: Vec<Option<Notice>> = accounts.iter().map(|account| account.notice()).collect();
        if let Some(told) = &*self.each.borrow() {
            told(each.clone());
        }
        self.say(most_pressing(each.into_iter().flatten().chain(self.hold.get())));
    }

    /// Says `notice`, or nothing.
    pub fn say(&self, notice: Option<Notice>) {
        self.shown.set(notice);
        match notice {
            Some(notice) => {
                let words = notice.words(self.window, &clock);
                if self.banner.title().as_str() != words {
                    self.banner.set_title(&words);
                }
                self.banner.set_button_label(notice.offer().map(Offer::label));
                self.banner.set_revealed(true);
            }
            None => self.banner.set_revealed(false),
        }
    }
}

/// Update: Cera's releases, in the browser.
fn update(banner: &adw::Banner) {
    let parent = banner.root().and_downcast::<gtk::Window>();
    gtk::UriLauncher::new(RELEASES).launch(parent.as_ref(), gtk::gio::Cancellable::NONE, |_| {});
}

/// The small indicator in a pane's header: "Updating…" in a tooltip, shown only when what the pane shows from the
/// store is being asked of Proton afresh and the answer takes more than a second, gone when the store rings. Never for
/// a background fill, never a full-pane spinner: the content stays usable (docs/design/caching.md, step 4).
#[derive(Clone)]
pub struct Updating {
    spinner: adw::Spinner,
    /// How many reads the person waits on, and which spell of them the pending timeout belongs to.
    active: Rc<Cell<u32>>,
    spell: Rc<Cell<u64>>,
}

impl Updating {
    pub fn new() -> Self {
        let spinner = adw::Spinner::builder().visible(false).tooltip_text("Updating…").build();
        spinner.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label("Updating")]);
        Self { spinner, active: Rc::default(), spell: Rc::default() }
    }

    pub fn widget(&self) -> &adw::Spinner {
        &self.spinner
    }

    /// Whether it shows.
    #[cfg(test)]
    pub fn is_shown(&self) -> bool {
        self.spinner.is_visible()
    }

    /// A read the person waits on has begun, over what the pane already shows: the indicator comes after
    /// [`UPDATING_AFTER`] if it has not ended.
    pub fn begin(&self) {
        self.begin_after(UPDATING_AFTER);
    }

    /// As [`Self::begin`], after `wait`.
    pub fn begin_after(&self, wait: Duration) {
        let active = self.active.get() + 1;
        self.active.set(active);
        if active > 1 {
            return;
        }
        self.spell.set(self.spell.get() + 1);
        let (this, spell) = (self.clone(), self.spell.get());
        glib::timeout_add_local_once(wait, move || {
            if this.spell.get() == spell && this.active.get() > 0 {
                this.spinner.set_visible(true);
            }
        });
    }

    /// The read ended (the store rang): the indicator goes once none is left.
    pub fn end(&self) {
        let active = self.active.get().saturating_sub(1);
        self.active.set(active);
        if active == 0 {
            self.spell.set(self.spell.get() + 1);
            self.spinner.set_visible(false);
        }
    }

    /// Follows a state read, not a begin and an end: on while `asking`. For a list whose feed tells it.
    pub fn follow(&self, asking: bool) {
        let on = self.active.get() > 0;
        match (asking, on) {
            (true, false) => self.begin(),
            (false, true) => {
                self.active.set(1);
                self.end();
            }
            _ => {}
        }
    }
}

impl Default for Updating {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spin(wait: Duration) {
        let context = glib::MainContext::default();
        let until = std::time::Instant::now() + wait;
        while std::time::Instant::now() < until {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_banner_says_the_notice_in_the_windows_words_and_goes() {
        crate::gtk_test::run("the_banner_says_the_notice_in_the_windows_words_and_goes", || {
            let banner = NoticeBanner::new(Window::Calendar);
            assert!(!banner.widget().is_revealed());
            banner.say(Some(Notice::Offline));
            assert!(banner.widget().is_revealed());
            assert!(banner.widget().title().contains("Changes are sent when Cera is back online"));
            assert!(banner.widget().button_label().is_none_or(|label| label.is_empty()), "offline has no button");
            banner.say(Some(Notice::VersionRefused));
            assert_eq!(banner.widget().title().as_str(), "Proton no longer accepts this version of Cera");
            assert_eq!(banner.widget().button_label().as_deref(), Some("Update"));
            banner.say(Some(Notice::Unavailable));
            assert!(banner.widget().button_label().is_none_or(|label| label.is_empty()), "a button goes with the notice that had it");
            banner.say(None);
            assert!(!banner.widget().is_revealed());
            assert_eq!(banner.shown(), None);
        });
    }

    #[test]
    fn a_pane_that_holds_is_said_once_by_the_one_banner() {
        crate::gtk_test::run("a_pane_that_holds_is_said_once_by_the_one_banner", || {
            let banner = NoticeBanner::new(Window::Mail);
            banner.hold(Some(Held::Offline));
            assert!(banner.widget().title().starts_with("Offline: showing what this computer has. More loads"));
            banner.hold(Some(Held::Stopped));
            assert!(banner.widget().title().starts_with("Cera stopped asking Proton"));
            banner.hold(None);
            assert!(!banner.widget().is_revealed());
        });
    }

    #[test]
    fn updating_comes_only_when_the_read_is_slow_and_goes_when_it_ends() {
        crate::gtk_test::run("updating_comes_only_when_the_read_is_slow_and_goes_when_it_ends", || {
            let updating = Updating::new();
            assert_eq!(updating.widget().tooltip_text().as_deref(), Some("Updating…"));
            updating.begin_after(Duration::from_millis(120));
            spin(Duration::from_millis(40));
            assert!(!updating.is_shown(), "not within the moment");
            updating.end();
            spin(Duration::from_millis(200));
            assert!(!updating.is_shown(), "a read that ended in time never showed it");
            updating.begin_after(Duration::from_millis(60));
            spin(Duration::from_millis(200));
            assert!(updating.is_shown(), "a slow read shows it");
            updating.end();
            assert!(!updating.is_shown(), "gone when the store rings");
        });
    }

    #[test]
    fn a_list_that_follows_its_feed_shows_it_while_asking() {
        crate::gtk_test::run("a_list_that_follows_its_feed_shows_it_while_asking", || {
            let updating = Updating::new();
            updating.follow(true);
            updating.follow(true);
            spin(UPDATING_AFTER + Duration::from_millis(200));
            assert!(updating.is_shown());
            updating.follow(false);
            assert!(!updating.is_shown());
            updating.follow(false);
            assert!(!updating.is_shown(), "told twice, still off");
        });
    }

    #[test]
    fn a_list_with_nothing_yet_says_why_and_never_no_messages() {
        crate::gtk_test::run("a_list_with_nothing_yet_says_why_and_never_no_messages", || {
            assert_eq!(held_page(Held::Offline).title().as_str(), "Offline");
            assert_ne!(held_page(Held::Stopped).title().as_str(), "No Messages");
            assert!(page("mail-unread-symbolic", "No Messages", None).description().is_none_or(|text| text.is_empty()));
        });
    }
}

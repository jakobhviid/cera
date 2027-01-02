//! Preferences (DESIGN.md, "Settings and Preferences"): a window with a sidebar of pages beside them, as Vox Nubis's
//! and Verso's have it, in the order a person looks for them, with a little space between the groups
//! (`cera_core::settings_rows::Page::GROUPS`): Accounts (the accounts and Add Account… alone), General | Appearance
//! (Style, Colours and App Icon), Notifications | Mail (Reading and Composing), Calendar, Sync | Privacy and
//! Security | Shortcuts Outside Cera and AI Agents. Sync (`sync`) holds everything that moves data between places: the
//! main contacts account and Copy Contacts To, and the system calendar and contacts and the server for other apps.
//! A page with nothing to show is left out of the sidebar (`cera_core::settings_rows::Page::shown_on_linux`); in a
//! Flatpak, Appearance shows Style alone.
//! One at a time: asked again, the open one comes to the front. Opened from each window's main menu, Go To and
//! Ctrl+comma, and from the top bar's menu. It comes up over the window it was asked from and at that window's page
//! (Mail's from Mail, Calendar's from Calendar, Contacts' from Contacts, which is Sync), never
//! raising another window; asked from outside the windows, it is a window of its own at the first page. It is built
//! on the model's accounts ([`Host`]), so no Mail window needs to show for it.
//!
//! Proton's settings are each account's own, read from the SDK's store as the window opens and written to Proton
//! (`cera_core::settings`): with one account a row is the account's, saying it is saved in the Proton account; with
//! two or more it opens to one row per account, its second line saying each account's value ("On for Work, off for
//! Private"), so no row speaks as if there were one account.
//!
//! Every row Go To finds is named by its id in `cera_core::settings_rows`, which gives its title and meaning too, so
//! the two cannot drift apart. [`show_row`] opens the window at one: its page, scrolled to it, focused and lit for two
//! seconds; it never changes the setting.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use cera_core::actions::Pending;
use cera_core::core::{Account, OpenAccount};
use cera_core::notify::{Choices as NotifyChoices, NewMail};
use cera_core::hover::HoverAction;
use cera_core::preferences::{AfterMove, AskLinks, DefaultReply, Density, MarkRead, MessageBackgrounds, Preferences, UnreadCount, ZOOM_STEPS};
use cera_core::settings::{ProtonSetting, ProtonSettings, UNDO_SEND_CHOICES};
use cera_core::settings_rows::{
    CALENDARS, GO_TO, INVITATIONS, LINKS, MESSAGES, PROTON, Page, SENDER_PICTURES, SettingId, SettingRow, TIME_ZONE, VIEW,
    per_account,
};
use gtk::{gio, glib};

mod account;
mod agents;
mod appearance;
pub use appearance::apply_style;
mod blocked;
mod folders;
mod forms;
mod index;
mod rules;
mod shortcuts;
mod sync;
mod system;

use crate::mail_window::MailWindow;
use crate::model::Model;
use crate::{settings, tasks};

/// What Preferences works through, whichever window it was asked from: the model's accounts, and the windows that
/// follow a change. No Mail window is needed for it.
#[derive(Clone)]
pub struct Host {
    model: Rc<Model>,
}

impl Host {
    pub fn new(model: Rc<Model>) -> Self {
        Self { model }
    }

    /// The open accounts, in the core's order.
    pub fn opened(&self) -> Vec<(Account, Arc<OpenAccount>)> {
        self.model.open_accounts()
    }

    /// The kept accounts that would not open, with why.
    pub fn closed_accounts(&self) -> Vec<(Account, String)> {
        self.model.closed_accounts()
    }

    pub fn model(&self) -> Option<Rc<Model>> {
        Some(Rc::clone(&self.model))
    }

    /// A brief message in Preferences while it is open, else in the window in front.
    pub fn toast(&self, message: &str) {
        toast(self, message);
    }

    /// The account's sign-in, which is the Mail window's page: the Mail window shows for it.
    pub fn show_sign_in(&self, user_id: &str) {
        if let Some(app) = gio::Application::default() {
            app.activate_action("sign-in", Some(&user_id.to_variant()));
        }
    }

    /// Add Account…, which is done in the Mail window: it shows, at its sign-in page.
    pub fn add_account(&self) {
        if let Some(app) = gio::Application::default() {
            app.activate_action("mail", None);
        }
        if let Some(mail) = crate::application::mail() {
            let _ = WidgetExt::activate_action(mail.window(), "win.add-account", None);
        }
    }

    /// The Mail window shown (after Add Account… or [`Self::show_sign_in`], which are done in it).
    pub fn present(&self) {
        if let Some(app) = gio::Application::default() {
            app.activate_action("mail", None);
        }
    }

    /// Says so if Proton refused a change made here, once it answers (as the Mail window's triage does).
    fn hear(&self, pending: Vec<Pending>) {
        if pending.is_empty() {
            return;
        }
        let host = self.clone();
        tasks::run(
            async move {
                for done in pending {
                    if let Err(error) = done.done(PROTON_ANSWERS_WITHIN).await
                        && !matches!(error, cera_core::mail::MailError::Timeout(_))
                    {
                        return Some(error.to_string());
                    }
                }
                None
            },
            move |refused| {
                if let Some(problem) = refused {
                    host.toast(&format!("Proton did not take the change: {problem}"));
                }
            },
        );
    }

    /// Forgets what Go To and the pickers learned, on this computer and in each Mail window that holds it.
    fn forget_learned(&self) {
        crate::goto::Learned::open("goto.json").forget_all();
        crate::goto::Learned::open("pickers.json").forget_all();
        for mail in crate::application::mail_windows() {
            mail.forget_learned();
        }
    }

    /// The Mail window's list shown again from the start (Conversations changed), where the Mail window is open.
    fn reload(&self) {
        if let Some(mail) = crate::application::mail() {
            mail.reload();
        }
    }

    /// The Mail window's list read again (what it lists changed).
    fn relist(&self) {
        if let Some(mail) = crate::application::mail() {
            mail.relist();
        }
    }

    /// The conversation the Mail window shows opened again (what a message shows changed).
    fn reopen_conversation(&self) {
        if let Some(mail) = crate::application::mail() {
            mail.reopen_conversation();
        }
    }
}

/// How long a change made here is listened for, as the Mail window's triage listens.
const PROTON_ANSWERS_WITHIN: Duration = Duration::from_secs(120);

/// Where Preferences was asked from: the window it comes up over, and the page it opens at.
#[derive(Clone, Default)]
pub struct Asked {
    pub over: Option<gtk::Window>,
    pub page: Option<Page>,
}

/// One open account's settings at Proton, as the window shows them: its label, the account, and the values last read
/// or written.
struct Held {
    label: String,
    account: Arc<OpenAccount>,
    settings: RefCell<ProtonSettings>,
    /// The calendars the person may write to, by ID and name: where Default Calendar chooses among.
    calendars: Vec<(String, String)>,
    /// Which new mail notifies (Cera's own, kept in the account's store), and the folders and labels it may choose.
    choices: RefCell<NotifyChoices>,
    places: Vec<(u64, String)>,
}

impl Held {
    fn now(&self) -> ProtonSettings {
        self.settings.borrow().clone()
    }
}

/// The open accounts whose settings at Proton were read, in the core's order.
type Accounts = Rc<Vec<Held>>;

thread_local! {
    /// The window while it is open, and its parts that Go To reaches.
    static OPEN: RefCell<glib::WeakRef<adw::Window>> = RefCell::new(glib::WeakRef::new());
    static TOASTS: RefCell<glib::WeakRef<adw::ToastOverlay>> = RefCell::new(glib::WeakRef::new());
    static PAGES: RefCell<glib::WeakRef<gtk::ListBox>> = RefCell::new(glib::WeakRef::new());
    static STACK: RefCell<glib::WeakRef<gtk::Stack>> = RefCell::new(glib::WeakRef::new());
    /// The row lit last, and which lighting it was, so an older one's timers leave a newer one alone.
    static FOUND: RefCell<glib::WeakRef<gtk::Widget>> = RefCell::new(glib::WeakRef::new());
    static FOUND_COUNT: Cell<u64> = const { Cell::new(0) };
    /// The window is being made: its accounts' settings are being read.
    static OPENING: Cell<bool> = const { Cell::new(false) };
    /// What the open window works through.
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

/// A page's icon in the sidebar.
fn icon(page: Page) -> &'static str {
    match page {
        Page::Accounts => "system-users-symbolic",
        Page::General => "preferences-system-symbolic",
        Page::Mail => "mail-unread-symbolic",
        Page::Calendar => "x-office-calendar-symbolic",
        Page::Sync => "emblem-synchronizing-symbolic",
        Page::Notifications => "cera-preferences-notifications-symbolic",
        Page::Privacy => "cera-preferences-privacy-symbolic",
        Page::Appearance => "cera-preferences-appearance-symbolic",
        Page::Shortcuts => "cera-preferences-shortcuts-symbolic",
        Page::Agents => "applications-science-symbolic",
    }
}

/// A row Go To finds: titled from the catalog, its meaning under it, and named by its id, so [`show_row`] finds it.
fn searchable<W: IsA<adw::PreferencesRow> + IsA<gtk::Widget>>(row: W, id: SettingId) -> W {
    let setting = SettingRow::of(id);
    row.set_title(setting.title);
    row.set_widget_name(id.key());
    if let Some(action) = row.dynamic_cast_ref::<adw::ActionRow>() {
        action.set_subtitle(setting.meaning);
    }
    row
}

/// A brief message in Preferences while it is open, else in the window in front.
pub fn toast(_: &Host, message: &str) {
    match TOASTS.with_borrow(glib::WeakRef::upgrade) {
        Some(toasts) => toasts.add_toast(adw::Toast::new(message)),
        None => crate::application::toast_in_front(message),
    }
}

fn open_window() -> Option<adw::Window> {
    OPEN.with_borrow(glib::WeakRef::upgrade)
}

/// Opens Preferences on an account's own page over the Mail window (an account added again, said to be in Cera
/// already, shows it).
pub fn show_account(mail: &MailWindow, user_id: &str) {
    let user_id = user_id.to_owned();
    let asked = Asked { over: Some(mail.window().clone().upcast()), page: Some(Page::Accounts) };
    show_then(asked, move |host| {
        show_page(Page::Accounts);
        account::open(host, &user_id);
    });
}

/// Opens Preferences over the Mail window `mail` at Mail's page, or brings it to the front over it.
pub fn show(mail: &MailWindow) {
    show_then(Asked { over: Some(mail.window().clone().upcast()), page: Some(Page::Mail) }, |_| {});
}

/// Opens Preferences over the window it is asked from and at its page (`crate::application::asked_from`), or brings
/// it to the front over that window.
pub fn show_here() {
    show_then(crate::application::asked_from(), |_| {});
}

/// Opens Preferences, or brings it to the front over the window it was asked from, then calls `then`. Each open
/// account's settings at Proton are read from the store first (no request; a moment), so every row shows its value
/// from the start. The core's accounts are waited for if they are not open yet.
fn show_then(asked: Asked, then: impl FnOnce(&Host) + 'static) {
    if let Some(open) = open_window() {
        if let Some(over) = &asked.over {
            open.set_transient_for(Some(over));
        }
        open.present();
        if let Some(host) = HOST.with_borrow(Clone::clone) {
            then(&host);
        }
        return;
    }
    if OPENING.replace(true) {
        return;
    }
    crate::application::with_model(move |model| {
        let host = Host::new(model);
        let opened = host.opened();
        tasks::run(
            async move {
                let mut read = Vec::new();
                for (account, open) in opened {
                    let settings = open.proton_settings().await;
                    // Default Calendar chooses among the calendars the person may write to: the list as last listed,
                    // from memory or the store, and no request (a window reads the store only).
                    let calendars: Vec<(String, String)> = open
                        .listed_calendars()
                        .await
                        .ok()
                        .flatten()
                        .map(|calendars| calendars.into_iter().filter(|calendar| calendar.writable).map(|calendar| (calendar.id, calendar.name)).collect())
                        .unwrap_or_default();
                    // New mail's notifications, and the folders and labels they may follow: the store alone.
                    let choices = open.notification_choices().await.unwrap_or_default();
                    let places = open.places().await.map(|places| cera_core::notify::choosable(&places)).unwrap_or_default();
                    read.push((crate::model::label(&account), open, settings, calendars, choices, places));
                }
                read
            },
            move |read| {
                OPENING.set(false);
                let mut accounts = Vec::new();
                for (label, account, settings, calendars, choices, places) in read {
                    match settings {
                        Ok(settings) => {
                            accounts.push(Held { label, account, settings: RefCell::new(settings), calendars, choices: RefCell::new(choices), places });
                        }
                        Err(problem) => crate::application::toast_in_front(&format!("The settings of {label} could not be read: {problem}")),
                    }
                }
                build(&host, Rc::new(accounts), &asked);
                then(&host);
            },
        );
    });
}

/// The sidebar's list: a row for each page, in order, with a little space between the groups of pages (a separator
/// above the first page of each), as GNOME's Settings has.
fn sidebar_list(pages: &[Page]) -> gtk::ListBox {
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).css_classes(["navigation-sidebar"]).build();
    for page in pages {
        let content = gtk::Box::builder().spacing(12).build();
        content.append(&gtk::Image::from_icon_name(icon(*page)));
        content.append(&gtk::Label::builder().label(page.title()).xalign(0.0).build());
        list.append(&gtk::ListBoxRow::builder().child(&content).name(page.key()).build());
    }
    list.set_header_func(|row, before| {
        let starts = before.is_some() && Page::ALL.into_iter().find(|page| page.key() == row.widget_name()).is_some_and(Page::starts_group);
        row.set_header(starts.then(|| gtk::Separator::new(gtk::Orientation::Horizontal)).as_ref());
    });
    list
}

fn build(host: &Host, accounts: Accounts, asked: &Asked) {
    let pages: Vec<(Page, adw::PreferencesPage)> = Page::ALL
        .into_iter()
        .filter(|page| page.shown_on_linux())
        .map(|page| {
            let made = match page {
                Page::Accounts => account::page(host),
                Page::General => general_page(host),
                Page::Mail => mail_page(host, &accounts),
                Page::Calendar => calendar_page(host, &accounts),
                Page::Sync => sync::page(host, &accounts, host.closed_accounts().iter().map(|(account, _)| (account.user_id.clone(), crate::model::label(account))).collect()),
                Page::Notifications => notifications_page(host, &accounts),
                Page::Privacy => privacy_page(host, &accounts),
                Page::Appearance => appearance::page(),
                Page::Shortcuts => shortcuts::page(host),
                Page::Agents => agents::page(&accounts),
            };
            (page, made)
        })
        .collect();

    let list = sidebar_list(&pages.iter().map(|(page, _)| *page).collect::<Vec<_>>());
    let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
    for (page, made) in &pages {
        stack.add_titled(made, Some(page.key()), page.title());
    }

    let sidebar_toolbar = adw::ToolbarView::new();
    sidebar_toolbar.add_top_bar(&adw::HeaderBar::new());
    // The search field at the sidebar's top (D-0059): the pages give way to what it finds as the person types.
    let search = search_field(host);
    sidebar_toolbar.add_top_bar(&search.bar);
    search.stack.add_named(&gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).build(), Some(PAGES_SHOWN));
    search.stack.set_visible_child_name(PAGES_SHOWN);
    sidebar_toolbar.set_content(Some(&search.stack));
    let sidebar = adw::NavigationPage::builder().title("Preferences").child(&sidebar_toolbar).build();
    let content_toolbar = adw::ToolbarView::new();
    content_toolbar.add_top_bar(&adw::HeaderBar::new());
    content_toolbar.set_content(Some(&stack));
    let first = pages.first().map_or(Page::Mail, |(page, _)| *page);
    let content = adw::NavigationPage::builder().title(first.title()).child(&content_toolbar).build();
    let split = adw::NavigationSplitView::builder().sidebar(&sidebar).content(&content).min_sidebar_width(200.0).max_sidebar_width(260.0).build();
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&split));
    let preferences = adw::Window::builder()
        .title("Preferences")
        .default_width(860)
        .default_height(640)
        .width_request(360)
        .height_request(294)
        .content(&toasts)
        .build();
    // Over the window it was asked from, which stays where it is; asked from outside the windows (Go To from
    // anywhere, the top bar's menu), a window of its own. It outlives the window it came up over.
    if let Some(over) = asked.over.as_ref().filter(|over| over.is_visible()) {
        preferences.set_transient_for(Some(over));
    }
    // The app's own window, so its keys (Ctrl+W, Ctrl+Q) reach it.
    if let Some(app) = gio::Application::default().and_downcast::<gtk::Application>() {
        preferences.set_application(Some(&app));
    }
    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 560sp").expect("a condition"));
    narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
    preferences.add_breakpoint(narrow);
    // Escape closes it, as it closes a dialog.
    let escape = gtk::ShortcutController::new();
    escape.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("Escape"),
        Some(gtk::CallbackAction::new(|widget, _| {
            if let Some(preferences) = widget.downcast_ref::<adw::Window>() {
                preferences.close();
            }
            glib::Propagation::Stop
        })),
    ));
    preferences.add_controller(escape);
    // Ctrl+F: the search field, as GNOME Settings' (docs/shortcuts.md).
    let find = gtk::ShortcutController::new();
    find.set_scope(gtk::ShortcutScope::Managed);
    let entry = search.entry.clone();
    find.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("<Control>f"),
        Some(gtk::CallbackAction::new(move |_, _| {
            entry.grab_focus();
            glib::Propagation::Stop
        })),
    ));
    preferences.add_controller(find);

    list.connect_row_selected(glib::clone!(
        #[weak]
        stack,
        #[weak]
        content,
        #[weak]
        split,
        move |_, row| {
            let Some(row) = row else { return };
            let id = row.widget_name();
            stack.set_visible_child_name(&id);
            if let Some(title) = stack.child_by_name(&id).and_then(|page| stack.page(&page).title()) {
                content.set_title(&title);
            }
            split.set_show_content(true);
        }
    ));
    // Collapsed, the row already chosen opens its page again.
    list.connect_row_activated(glib::clone!(
        #[weak]
        split,
        move |_, _| split.set_show_content(true)
    ));
    // Opening, the content shows the asking window's page, else the first; collapsed, the sidebar shows first, as GNOME
    // Settings opens.
    let wanted = asked.page.map(Page::key);
    let mut at = 0;
    while let Some(row) = list.row_at_index(at) {
        if wanted.is_none_or(|key| row.widget_name() == key) {
            break;
        }
        at += 1;
    }
    if let Some(row) = list.row_at_index(at).or_else(|| list.row_at_index(0)) {
        list.select_row(Some(&row));
        split.set_show_content(false);
        gtk::prelude::GtkWindowExt::set_focus(&preferences, Some(&row));
    }
    OPEN.with_borrow_mut(|open| open.set(Some(&preferences)));
    HOST.with_borrow_mut(|kept| *kept = Some(host.clone()));
    preferences.connect_destroy(|_| HOST.with_borrow_mut(|kept| *kept = None));
    TOASTS.with_borrow_mut(|open| open.set(Some(&toasts)));
    PAGES.with_borrow_mut(|open| open.set(Some(&list)));
    STACK.with_borrow_mut(|open| open.set(Some(&stack)));
    preferences.present();
}

/// The name of the sidebar's pages in its stack; the results' and No Results' beside it.
const PAGES_SHOWN: &str = "pages";
const RESULTS_SHOWN: &str = "results";
const NONE_SHOWN: &str = "none";

/// The sidebar's search field and the stack it switches between the pages, the results and No Results.
struct Search {
    bar: gtk::Box,
    entry: gtk::SearchEntry,
    stack: gtk::Stack,
}

/// Settings' search field (DESIGN.md, "Settings and Preferences", D-0059): what it finds is the core's
/// (`cera_core::settings_rows::find`, the Mac's Settings draws the same), each result its page's icon, its title and where
/// it is; the first is selected as the results come, Return or a click opens it (its page, the row lit as Go To lights
/// it), Escape or an empty field brings the pages back.
fn search_field(host: &Host) -> Search {
    let entry = gtk::SearchEntry::builder().placeholder_text(cera_core::settings_rows::search_words::PLACEHOLDER_LINUX).hexpand(true).build();
    entry.update_property(&[gtk::accessible::Property::Label(cera_core::settings_rows::search_words::PLACEHOLDER_LINUX)]);
    let bar = gtk::Box::builder().margin_start(12).margin_end(12).margin_top(6).margin_bottom(6).build();
    bar.append(&entry);
    let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
    let results = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).css_classes(["navigation-sidebar"]).build();
    stack.add_named(&gtk::ScrolledWindow::builder().child(&results).hscrollbar_policy(gtk::PolicyType::Never).build(), Some(RESULTS_SHOWN));
    let none = crate::states::page("system-search-symbolic", cera_core::settings_rows::search_words::NO_RESULTS, None);
    none.add_css_class("compact");
    stack.add_named(&none, Some(NONE_SHOWN));
    let found: Rc<RefCell<Vec<cera_core::settings_rows::Found>>> = Rc::default();
    let accounts: Vec<(String, String)> = host.opened().iter().map(|(account, _)| (account.user_id.clone(), crate::model::label(account))).collect();
    entry.connect_search_changed(glib::clone!(
        #[weak]
        stack,
        #[weak]
        results,
        #[weak]
        none,
        #[strong]
        found,
        move |entry| {
            let typed = entry.text();
            while let Some(row) = results.row_at_index(0) {
                results.remove(&row);
            }
            let now = cera_core::settings_rows::find(&typed, cera_core::commands::Platform::Linux, &accounts);
            if typed.trim().is_empty() {
                stack.set_visible_child_name(PAGES_SHOWN);
            } else if now.is_empty() {
                none.set_description(Some(&cera_core::settings_rows::search_words::no_results_words(&typed)));
                stack.set_visible_child_name(NONE_SHOWN);
            } else {
                for one in &now {
                    results.append(&result_row(one));
                }
                results.select_row(results.row_at_index(0).as_ref());
                stack.set_visible_child_name(RESULTS_SHOWN);
            }
            *found.borrow_mut() = now;
        }
    ));
    results.connect_row_activated(glib::clone!(
        #[strong]
        found,
        move |_, row| {
            let chosen = usize::try_from(row.index()).ok().and_then(|at| found.borrow().get(at).cloned());
            if let Some(chosen) = chosen {
                open_found(&chosen);
            }
        }
    ));
    // Return in the field opens the result selected, the first as the results come.
    entry.connect_activate(glib::clone!(
        #[weak]
        results,
        move |_| {
            if let Some(row) = results.selected_row() {
                row.activate();
            }
        }
    ));
    // Down from the field goes to the results.
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        results,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            if key == gtk::gdk::Key::Down && results.is_mapped() {
                if let Some(row) = results.selected_row().or_else(|| results.row_at_index(0)) {
                    row.grab_focus();
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        }
    ));
    entry.add_controller(keys);
    // Escape with words in the field clears them, and the pages come back; in an empty field it closes the window.
    entry.connect_stop_search(|entry| {
        if entry.text().is_empty() {
            if let Some(window) = entry.root().and_downcast::<gtk::Window>() {
                window.close();
            }
        } else {
            entry.set_text("");
        }
    });
    Search { bar, entry, stack }
}

/// A result's row: its page's icon, its title and, for a setting, where it is in the dim text.
fn result_row(one: &cera_core::settings_rows::Found) -> gtk::ListBoxRow {
    let content = gtk::Box::builder().spacing(12).build();
    content.append(&gtk::Image::from_icon_name(icon(one.page)));
    let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    words.append(&gtk::Label::builder().label(&one.title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build());
    if !one.place.is_empty() {
        words.append(&gtk::Label::builder().label(&one.place).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["dim-label", "caption"]).build());
    }
    content.append(&words);
    let row = gtk::ListBoxRow::builder().child(&content).name(&one.key).build();
    let spoken = if one.place.is_empty() { one.title.clone() } else { format!("{}, {}", one.title, one.place) };
    row.update_property(&[gtk::accessible::Property::Label(&spoken)]);
    row
}

/// A result chosen: its page, and the setting's row brought into view and lit, as Go To opens a setting.
fn open_found(one: &cera_core::settings_rows::Found) {
    match &one.setting {
        Some((id, account)) => at_row(*id, account.as_deref()),
        None => show_page(one.page),
    }
}

/// Preferences on a page, the window open already.
fn show_page(page: Page) {
    let Some(list) = PAGES.with_borrow(glib::WeakRef::upgrade) else { return };
    let mut index = 0;
    while let Some(row) = list.row_at_index(index) {
        if row.widget_name() == page.key() {
            list.select_row(Some(&row));
            return;
        }
        index += 1;
    }
}

/// Preferences open at a setting's row, as Go To opens a setting found by name: its page, scrolled to it, focused,
/// and lit for two seconds, whether the window was open or not, over the window Go To was in. The setting is never
/// changed here.
pub fn show_row(id: SettingId, account: Option<String>) {
    let asked = Asked { page: Some(SettingRow::of(id).page), ..crate::application::asked_from() };
    show_then(asked, move |_| at_row(id, account.as_deref()));
}

/// The open window at `id`'s row, or, for a setting that is one account's own (`account`, its user id), at that
/// account's page.
fn at_row(id: SettingId, account: Option<&str>) {
    let page = SettingRow::of(id).page;
    show_page(page);
    if id == SettingId::BlockedSenders {
        // The account's own list: the account Go To's row names (else the first), its page with Blocked Senders over it.
        if let Some(host) = HOST.with_borrow(Clone::clone) {
            let opened = host.opened();
            if let Some((chosen, _)) = opened.iter().find(|(each, _)| Some(each.user_id.as_str()) == account).or(opened.first()) {
                account::open_blocked(&host, &chosen.user_id);
            }
        }
        return;
    }
    let Some(stack) = STACK.with_borrow(glib::WeakRef::upgrade) else { return };
    let Some(target) = stack.child_by_name(page.key()).and_then(|page| named(&page, id.key())) else { return };
    let Some(preferences) = open_window() else { return };
    // A page just shown, or a window just opened, is laid out a frame or two later: wait for it, a second at most.
    let frames = Cell::new(0);
    target.add_tick_callback(move |target, _| {
        frames.set(frames.get() + 1);
        if !(target.is_mapped() && target.height() > 0) && frames.get() < 60 {
            return glib::ControlFlow::Continue;
        }
        if let Some(expander) = target.downcast_ref::<adw::ExpanderRow>() {
            expander.set_expanded(true);
        }
        gtk::prelude::GtkWindowExt::set_focus(&preferences, Some(&focus_target(target)));
        scroll_into_view(target);
        highlight(target);
        glib::ControlFlow::Break
    });
}

/// The widget inside `parent` named `name` (a row named by `searchable`).
fn named(parent: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
    first_descendant(parent, &|widget| widget.widget_name() == name)
}

/// The first widget under `parent`, depth first, that `wanted` takes.
fn first_descendant(parent: &gtk::Widget, wanted: &dyn Fn(&gtk::Widget) -> bool) -> Option<gtk::Widget> {
    let mut child = parent.first_child();
    while let Some(current) = child {
        if wanted(&current) {
            return Some(current);
        }
        if let Some(found) = first_descendant(&current, wanted) {
            return Some(found);
        }
        child = current.next_sibling();
    }
    None
}

/// What takes the focus for a found row: the row itself where it is worked with the keys (a switch, a choice, an
/// expander), else its button (Forget…, which asks first).
fn focus_target(target: &gtk::Widget) -> gtk::Widget {
    if let Some(row) = target.downcast_ref::<gtk::ListBoxRow>()
        && !row.is_activatable()
        && !target.is::<adw::ExpanderRow>()
    {
        return first_descendant(target, &|widget| widget.is::<gtk::Button>()).unwrap_or_else(|| target.clone());
    }
    target.clone()
}

/// Scrolls the page so all of `target` shows, with a little room around it, or its top where it is taller than the
/// page. At once, without motion.
fn scroll_into_view(target: &gtk::Widget) {
    let Some(scrolled) = target.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>() else { return };
    let Some(viewport) = scrolled.child() else { return };
    let Some(bounds) = target.compute_bounds(&viewport) else { return };
    let adjustment = scrolled.vadjustment();
    let room = 24.0;
    let (top, bottom, page) = (f64::from(bounds.y()), f64::from(bounds.y() + bounds.height()), adjustment.page_size());
    let shift = if top < room || bottom - top > page - 2.0 * room {
        top - room
    } else if bottom > page - room {
        bottom - page + room
    } else {
        0.0
    };
    adjustment.set_value(adjustment.value() + shift);
}

/// Lights `target` in the accent colour for two seconds, then lets it fade (`setting-found` in the app's style). A
/// row lit before goes out at once.
fn highlight(target: &gtk::Widget) {
    if let Some(before) = FOUND.with_borrow(glib::WeakRef::upgrade) {
        before.remove_css_class("setting-found");
        before.remove_css_class("setting-found-fade");
    }
    let count = FOUND_COUNT.get() + 1;
    FOUND_COUNT.set(count);
    FOUND.with_borrow_mut(|found| found.set(Some(target)));
    target.add_css_class("setting-found-fade");
    target.add_css_class("setting-found");
    let weak = target.downgrade();
    glib::timeout_add_local_once(Duration::from_secs(2), move || {
        let Some(target) = weak.upgrade().filter(|_| FOUND_COUNT.get() == count) else { return };
        target.remove_css_class("setting-found");
        glib::timeout_add_local_once(Duration::from_millis(800), move || {
            if FOUND_COUNT.get() == count {
                target.remove_css_class("setting-found-fade");
            }
        });
    });
}

/// A switch for one of Cera's own settings: shows `get`'s value and keeps a change with `set`.
fn own_switch(id: SettingId, get: fn(&Preferences) -> bool, set: fn(&mut Preferences, bool)) -> adw::SwitchRow {
    let row = searchable(adw::SwitchRow::builder().active(get(&settings::get())).build(), id);
    row.connect_active_notify(move |row| {
        let on = row.is_active();
        settings::change(|kept| set(kept, on));
    });
    row
}

/// A choice for one of Cera's own settings, among `choices` (each with its words).
fn own_choice<T: Copy + PartialEq + 'static>(
    id: SettingId,
    choices: &'static [T],
    words: fn(T) -> &'static str,
    get: fn(&Preferences) -> T,
    set: fn(&mut Preferences, T),
) -> adw::ComboRow {
    let titles: Vec<&str> = choices.iter().map(|choice| words(*choice)).collect();
    let model = gtk::StringList::new(&titles);
    let current = choices.iter().position(|choice| *choice == get(&settings::get())).unwrap_or(0);
    let row = searchable(adw::ComboRow::builder().model(&model).selected(current as u32).build(), id);
    row.connect_selected_notify(move |row| {
        if let Some(choice) = choices.get(row.selected() as usize).copied() {
            settings::change(|kept| set(kept, choice));
        }
    });
    row
}

/// Open Meet Links In (`cera_core::meet`): the choices this build and this computer offer now, the core's words, the
/// one chosen being where a link goes now (the browser where the choice kept is not offered, the Meet app removed).
fn meet_links_row() -> adw::ComboRow {
    let choices = cera_core::meet::choices(&crate::meeting::offered());
    let titles: Vec<&str> = choices.iter().map(|(_, title)| title.as_str()).collect();
    let model = gtk::StringList::new(&titles);
    let now = cera_core::meet::chosen(&settings::get(), &crate::meeting::offered());
    let current = choices.iter().position(|(choice, _)| *choice == now).unwrap_or(0);
    let row = searchable(adw::ComboRow::builder().model(&model).selected(current as u32).build(), SettingId::MeetLinks);
    row.connect_selected_notify(move |row| {
        if let Some((choice, _)) = choices.get(row.selected() as usize) {
            let choice = *choice;
            settings::change(|kept| kept.meet_links = choice);
        }
    });
    row
}

/// Message Text Size, with the core's steps. An off-step value in an old hand-edited file stays visible rather than
/// silently changing when Preferences opens.
fn own_message_zoom() -> adw::ComboRow {
    let current = settings::get().message_zoom;
    let mut choices = ZOOM_STEPS.to_vec();
    if !choices.contains(&current) {
        choices.push(current);
        choices.sort_unstable();
    }
    let words: Vec<String> = choices.iter().map(|zoom| format!("{zoom}%")).collect();
    let model = gtk::StringList::new(&words.iter().map(String::as_str).collect::<Vec<_>>());
    let selected = choices.iter().position(|choice| *choice == current).unwrap_or(0) as u32;
    let row = searchable(
        adw::ComboRow::builder().model(&model).selected(selected).build(),
        SettingId::MessageZoom,
    );
    row.connect_selected_notify(move |row| {
        if let Some(choice) = choices.get(row.selected() as usize).copied() {
            settings::change(|kept| kept.message_zoom = choice);
        }
    });
    row
}

/// General: Open at Login, Run in Background, the top bar icon's Show in Top Bar, Unread Count and Colour Icon, Cera's
/// own (DESIGN.md, "The tray and the menu bar item"), and Proton Meet's Open Meet Links In, Echo Cancellation and Noise
/// Suppression.
fn general_page(host: &Host) -> adw::PreferencesPage {
    use cera_core::settings_rows::{BACKGROUND, TOP_BAR};
    let page = adw::PreferencesPage::new();
    let background = adw::PreferencesGroup::builder().title(BACKGROUND).build();
    background.add(&open_at_login_switch(host));
    background.add(&own_switch(SettingId::RunInBackground, |kept| kept.run_in_background, |kept, on| kept.run_in_background = on));
    page.add(&background);
    let top = adw::PreferencesGroup::builder()
        .title(TOP_BAR)
        .description("A click on the icon shows its menu. GNOME shows the icon with the AppIndicator extension; KDE Plasma in its system tray.")
        .build();
    let shown = own_switch(SettingId::ShowInTopBar, |kept| kept.show_in_top_bar, |kept, on| kept.show_in_top_bar = on);
    let count = own_choice(SettingId::UnreadCount, &UnreadCount::ALL, UnreadCount::title, |kept| kept.unread_count, |kept, choice| kept.unread_count = choice);
    let colour = own_switch(SettingId::TopBarColour, |kept| kept.top_bar_colour, |kept, on| kept.top_bar_colour = on);
    // Hidden, the icon's other choices have nothing to act on.
    for row in [count.upcast_ref::<gtk::Widget>(), colour.upcast_ref()] {
        row.set_sensitive(settings::get().show_in_top_bar);
    }
    shown.connect_active_notify({
        let (count, colour) = (count.clone(), colour.clone());
        move |row| {
            count.set_sensitive(row.is_active());
            colour.set_sensitive(row.is_active());
        }
    });
    top.add(&shown);
    top.add(&count);
    top.add(&colour);
    page.add(&top);
    let meet = adw::PreferencesGroup::builder().title(cera_core::settings_rows::PROTON_MEET).build();
    meet.add(&meet_links_row());
    // The microphone, as Vox Nubis's calls clean it, read as a meeting's call starts (DESIGN.md, "GNOME's Meet window").
    #[cfg(feature = "meet")]
    {
        meet.set_description(Some("Echo cancellation and noise suppression change from the next meeting"));
        meet.add(&own_switch(SettingId::MeetEchoCancellation, |kept| kept.meet_echo_cancellation, |kept, on| kept.meet_echo_cancellation = on));
        meet.add(&own_switch(SettingId::MeetNoiseSuppression, |kept| kept.meet_noise_suppression, |kept, on| kept.meet_noise_suppression = on));
    }
    page.add(&meet);
    // A Flatpak's search provider comes to GNOME turned off (Flatpak exports it with `DefaultDisabled`), and nothing in
    // the sandbox may turn it on: said here, where the person looks for what Cera does on the desktop.
    if cera_linux::portal::sandboxed() {
        page.add(
            &adw::PreferencesGroup::builder()
                .title("Search")
                .description("GNOME's search shows Cera's messages, events and contacts once Cera is turned on in Settings, Search.")
                .build(),
        );
    }
    page
}

/// Open at Login: the switch asks the desktop (an autostart entry, or the Background portal in a Flatpak) and keeps the
/// setting only if it was done; refused, it goes back with a word.
fn open_at_login_switch(host: &Host) -> adw::SwitchRow {
    let row = searchable(adw::SwitchRow::builder().active(settings::get().open_at_login).build(), SettingId::OpenAtLogin);
    let host = host.clone();
    row.connect_active_notify(move |row| {
        let on = row.is_active();
        if on == settings::get().open_at_login {
            return;
        }
        // The switch waits for the desktop's answer; refused, it goes back without asking again.
        row.set_sensitive(false);
        let (row, host) = (row.clone(), host.clone());
        crate::login::apply(on, move |result| {
            row.set_sensitive(true);
            match result {
                Ok(()) => settings::change(|kept| kept.open_at_login = on),
                Err(problem) => {
                    toast(&host, &problem);
                    row.set_active(!on);
                }
            }
        });
    });
    row
}

/// Mail: Reading and Composing, Cera's own settings first, then the accounts' at Proton.
fn mail_page(host: &Host, accounts: &Accounts) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let reading = adw::PreferencesGroup::builder().title(cera_core::settings_rows::READING).build();
    reading.add(&own_switch(SettingId::NewestFirst, |kept| kept.newest_first, |kept, on| kept.newest_first = on));
    reading.add(&own_choice(SettingId::AfterMove, &AfterMove::ALL, AfterMove::title, |kept| kept.after_move, |kept, choice| {
        kept.after_move = choice;
    }));
    reading.add(&own_choice(SettingId::MarkRead, &MarkRead::ALL, MarkRead::title, |kept| kept.mark_read, |kept, choice| {
        kept.mark_read = choice;
    }));
    reading.add(&own_choice(
        SettingId::MessageBackgrounds,
        &MessageBackgrounds::ALL,
        MessageBackgrounds::title,
        |kept| kept.message_backgrounds,
        |kept, choice| kept.message_backgrounds = choice,
    ));
    reading.add(&own_message_zoom());
    add_proton(&reading, host, accounts, SettingId::Conversations, Value::Switch(|now| now.conversations, ProtonSetting::Conversations));
    add_proton(&reading, host, accounts, SettingId::SenderImages, Value::Switch(|now| now.sender_images, ProtonSetting::SenderImages));
    page.add(&reading);
    let list = adw::PreferencesGroup::builder().title(cera_core::settings_rows::LIST).build();
    list.add(&own_choice(SettingId::ListDensity, &Density::ALL, Density::title, |kept| kept.list_density, |kept, choice| {
        kept.list_density = choice;
    }));
    let hover = own_switch(SettingId::HoverActions, |kept| kept.hover_actions, |kept, on| kept.hover_actions = on);
    list.add(&hover);
    page.add(&list);
    page.add(&hover_actions_group(&hover));
    let composing = adw::PreferencesGroup::builder().title(cera_core::settings_rows::COMPOSING).build();
    composing.add(&own_choice(SettingId::DefaultReply, &DefaultReply::ALL, DefaultReply::title, |kept| kept.default_reply, |kept, choice| {
        kept.default_reply = choice;
    }));
    composing.add(&own_switch(SettingId::ReplyInWindow, |kept| kept.reply_in_window, |kept, on| kept.reply_in_window = on));
    // On unless turned off: a reply and a forward begin with the From address's signature, as a new message does.
    composing.add(&own_switch(SettingId::SignatureInReplies, |kept| kept.signature_in_replies, |kept, on| kept.signature_in_replies = on));
    add_proton(&composing, host, accounts, SettingId::UndoSend, Value::Seconds(|now| now.undo_send_seconds, ProtonSetting::UndoSendSeconds));
    add_proton(&composing, host, accounts, SettingId::SignExternal, Value::Switch(|now| now.sign_external, ProtonSetting::SignExternal));
    add_proton(&composing, host, accounts, SettingId::AttachPublicKey, Value::Switch(|now| now.attach_public_key, ProtonSetting::AttachPublicKey));
    add_proton(
        &composing,
        host,
        accounts,
        SettingId::NewMessageFormat,
        Value::Pair(|now| now.plain_text, ProtonSetting::PlainText, ["Rich Text", "Plain Text"]),
    );
    page.add(&composing);
    page
}

/// The actions a row's hover buttons may be (DESIGN.md, "The list", Hover actions): a switch for each, the one order
/// they show in, up to three on at once. A fourth switch is insensitive until one is turned off, and says why; all are
/// insensitive while the Hover Actions switch above is off.
fn hover_actions_group(master: &adw::SwitchRow) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Hover Actions")
        .description("Up to three. They always show in this order, and only where they apply to the row.")
        .build();
    let rows: Rc<Vec<(HoverAction, adw::SwitchRow)>> = Rc::new(
        HoverAction::ALL
            .iter()
            .map(|action| {
                let row = adw::SwitchRow::builder().title(action.title()).active(settings::get().hover_choice.has(*action)).build();
                row.set_widget_name(&format!("hover-{action:?}").to_lowercase());
                (*action, row)
            })
            .collect(),
    );
    let refresh: Rc<dyn Fn()> = {
        let (rows, master) = (Rc::clone(&rows), master.downgrade());
        Rc::new(move || {
            let kept = settings::get();
            let on = master.upgrade().is_none_or(|master| master.is_active());
            for (_, row) in rows.iter() {
                let blocked = !row.is_active() && !kept.hover_choice.has_room();
                row.set_sensitive(on && !blocked);
                row.set_subtitle(if blocked { "Up to three" } else { "" });
            }
        })
    };
    for (action, row) in rows.iter() {
        let (action, refresh) = (*action, Rc::clone(&refresh));
        row.connect_active_notify(move |row| {
            let on = row.is_active();
            settings::change(|kept| kept.hover_choice = kept.hover_choice.with(action, on));
            if on && !settings::get().hover_choice.has(action) {
                row.set_active(false);
            }
            refresh();
        });
        group.add(row);
    }
    {
        let refresh = Rc::clone(&refresh);
        master.connect_active_notify(move |_| refresh());
    }
    refresh();
    group
}

/// Calendar: how the grids look (Proton's Week Starts On and Show Week Numbers, each account's own; Cera's own Days per
/// Week, Day Starts and Day Ends, Show Declined Events), the secondary time zone (Proton's), the calendar new events
/// go to (Proton's), what Proton does with invitations (Proton's), and Cera's own Show and Hide Calendars on Every
/// Device, off by default (the maintainer's decision, 2026-12-27).
fn calendar_page(host: &Host, accounts: &Accounts) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let view = adw::PreferencesGroup::builder().title(VIEW).build();
    if !accounts.is_empty() {
        add_proton(&view, host, accounts, SettingId::WeekStart, Value::Choice(week_starts, week_start_of));
    }
    view.add(&own_choice(SettingId::DaysPerWeek, &[7, 5], |days| if days == 5 { "5 Days" } else { "7 Days" }, |kept| kept.days_per_week, |kept, days| {
        kept.days_per_week = days;
    }));
    let hours = Hours::new();
    view.add(&hours.starts);
    view.add(&hours.ends);
    if !accounts.is_empty() {
        add_proton(&view, host, accounts, SettingId::WeekNumbers, Value::Switch(|now| now.week_numbers.unwrap_or(false), ProtonSetting::WeekNumbers));
    }
    view.add(&own_switch(SettingId::ShowDeclined, |kept| kept.show_declined, |kept, on| kept.show_declined = on));
    view.add(&own_switch(SettingId::ShowUpNext, |kept| kept.show_up_next, |kept, on| kept.show_up_next = on));
    page.add(&view);
    if !accounts.is_empty() {
        let time = adw::PreferencesGroup::builder().title(TIME_ZONE).build();
        add_proton(&time, host, accounts, SettingId::SecondaryZoneShown, Value::Switch(|now| now.secondary_zone_shown.unwrap_or(false), ProtonSetting::SecondaryZoneShown));
        add_proton(&time, host, accounts, SettingId::SecondaryZone, Value::Zone(|now| now.secondary_zone.clone(), ProtonSetting::SecondaryZone));
        page.add(&time);
    }
    let calendars = adw::PreferencesGroup::builder().title(CALENDARS).build();
    if !accounts.is_empty() {
        add_proton(&calendars, host, accounts, SettingId::DefaultCalendar, Value::Choice(default_calendars, ProtonSetting::DefaultCalendar));
    }
    calendars.add(&own_switch(SettingId::CalendarsOnEveryDevice, |kept| kept.calendars_on_every_device, |kept, on| {
        kept.calendars_on_every_device = on;
    }));
    page.add(&calendars);
    if !accounts.is_empty() {
        let invitations = adw::PreferencesGroup::builder().title(INVITATIONS).build();
        add_proton(&invitations, host, accounts, SettingId::InvitationsAutomatically, Value::Switch(|now| now.invitations_automatically.unwrap_or(false), ProtonSetting::InvitationsAutomatically));
        add_proton(&invitations, host, accounts, SettingId::MeetLinksAutomatically, Value::Switch(|now| now.meet_links_automatically.unwrap_or(false), ProtonSetting::MeetLinksAutomatically));
        page.add(&invitations);
    }
    page
}

/// Notifications (DESIGN.md, "Settings and Preferences"): which new mail notifies, each account's own (Inbox Only,
/// Inbox and Chosen Folders, None), and calendar reminders and invitations, for every account. GNOME Settings' own
/// switch for Cera still wins, and chooses what the lock screen shows; the page says so.
fn notifications_page(host: &Host, accounts: &Accounts) -> adw::PreferencesPage {
    use cera_core::settings_rows::{CALENDAR, MAIL};
    let page = adw::PreferencesPage::builder()
        .description("GNOME Settings, Notifications, can turn Cera’s notifications off altogether and chooses what the lock screen shows of them: by default, not their words.")
        .build();
    let group = adw::PreferencesGroup::builder().title(MAIL).build();
    for (at, held) in accounts.iter().enumerate() {
        let (row, chosen) = new_mail_rows(host, held, accounts.len() > 1);
        if at == 0 {
            searchable(row.clone(), SettingId::NewMailNotifies);
        } else {
            row.set_title(SettingRow::of(SettingId::NewMailNotifies).title);
        }
        if accounts.len() > 1 {
            row.set_subtitle(&held.label);
        }
        group.add(&row);
        group.add(&chosen);
    }
    if !accounts.is_empty() {
        page.add(&group);
    }
    let calendar = adw::PreferencesGroup::builder().title(CALENDAR).build();
    calendar.add(&own_switch(SettingId::RemindersNotify, |kept| kept.notify_reminders, |kept, on| kept.notify_reminders = on));
    calendar.add(&own_switch(SettingId::InvitationsNotify, |kept| kept.notify_invitations, |kept, on| kept.notify_invitations = on));
    page.add(&calendar);
    page
}

/// One account's New Mail row, and the folders and labels it may choose, shown while it is Inbox and Chosen Folders.
/// A change is kept in the account's store and followed at once.
/// A combo row's choices in full: the default cuts "Inbox and Chosen Folders" short, with room to spare. The list's
/// rows carry the checkmark the default gives the chosen one.
fn whole_words(list: bool) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&gtk::Label::builder().xalign(0.0).hexpand(true).build());
        if list {
            let check = gtk::Image::from_icon_name("object-select-symbolic");
            item.bind_property("selected", &check, "opacity").transform_to(|_, chosen: bool| Some(if chosen { 1.0 } else { 0.0 })).sync_create().build();
            row.append(&check);
        }
        item.set_child(Some(&row));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let label = item.child().and_then(|row| row.first_child()).and_downcast::<gtk::Label>();
        if let (Some(label), Some(text)) = (label, item.item().and_downcast::<gtk::StringObject>()) {
            label.set_label(&text.string());
        }
    });
    factory
}

fn new_mail_rows(host: &Host, held: &Held, several: bool) -> (adw::ComboRow, adw::ExpanderRow) {
    let titles: Vec<&str> = NewMail::ALL.iter().map(|choice| choice.title()).collect();
    let now = held.choices.borrow().clone();
    let selected = NewMail::ALL.iter().position(|choice| *choice == now.new_mail).unwrap_or(0) as u32;
    let row = adw::ComboRow::builder().model(&gtk::StringList::new(&titles)).selected(selected).factory(&whole_words(false)).list_factory(&whole_words(true)).build();
    let chosen = adw::ExpanderRow::builder()
        .title("Chosen Folders")
        .subtitle(if several { format!("New mail in these notifies too, for {}", held.label) } else { "New mail in these notifies too".to_owned() })
        .visible(now.new_mail == NewMail::InboxAndChosen)
        .build();
    let keep: Rc<dyn Fn(NotifyChoices)> = {
        let (host, account) = (host.clone(), Arc::clone(&held.account));
        Rc::new(move |choices: NotifyChoices| {
            let (host, account) = (host.clone(), Arc::clone(&account));
            tasks::run(
                {
                    let account = Arc::clone(&account);
                    let choices = choices.clone();
                    async move { account.set_notification_choices(&choices).await.map(|()| choices) }
                },
                move |kept| match kept {
                    Ok(choices) => {
                        if let Some(user_id) = host.opened().into_iter().find(|(_, open)| Arc::ptr_eq(open, &account)).map(|(kept, _)| kept.user_id) {
                            crate::notifications::choices_changed(&user_id, choices);
                        }
                    }
                    Err(error) => toast(&host, &format!("The notification settings were not kept: {error}")),
                },
            );
        })
    };
    if held.places.is_empty() {
        chosen.add_row(&adw::ActionRow::builder().title("No folders or labels yet").sensitive(false).build());
    }
    let shared = Rc::new(RefCell::new(now));
    for (id, name) in &held.places {
        let id = *id;
        let switch = adw::SwitchRow::builder().title(name).active(shared.borrow().chosen.contains(&id)).build();
        let (shared, keep) = (Rc::clone(&shared), Rc::clone(&keep));
        switch.connect_active_notify(move |switch| {
            let mut choices = shared.borrow_mut();
            if switch.is_active() {
                choices.chosen.insert(id);
            } else {
                choices.chosen.remove(&id);
            }
            keep(choices.clone());
        });
        chosen.add_row(&switch);
    }
    let showing = chosen.clone();
    row.connect_selected_notify(move |row| {
        let Some(choice) = NewMail::ALL.get(row.selected() as usize).copied() else { return };
        showing.set_visible(choice == NewMail::InboxAndChosen);
        if choice == NewMail::InboxAndChosen {
            showing.set_expanded(true);
        }
        let mut choices = shared.borrow_mut();
        choices.new_mail = choice;
        keep(choices.clone());
    });
    (row, chosen)
}

/// An hour of the day as a row says it: "08:00" or "8:00 AM", and for the end of the day, "Midnight" for 24.
fn hour_words(hour: u8) -> String {
    if hour == 24 {
        return "Midnight".to_owned();
    }
    let time = jiff::civil::Time::constant(hour as i8, 0, 0, 0);
    time.strftime(if crate::clock::twelve_hour() { "%-I:%M %p" } else { "%H:%M" }).to_string()
}

/// The hours Day Starts and Day Ends choose among, kept in step: one moved past the other takes the other with it.
struct Hours {
    starts: adw::ComboRow,
    ends: adw::ComboRow,
}

impl Hours {
    fn new() -> Self {
        let quiet = Rc::new(Cell::new(false));
        let starts = Self::row(SettingId::DayStarts, 0..=23);
        let ends = Self::row(SettingId::DayEnds, 1..=24);
        let show = {
            let (starts, ends, quiet) = (starts.clone(), ends.clone(), Rc::clone(&quiet));
            Rc::new(move || {
                let kept = settings::get();
                quiet.set(true);
                starts.set_selected(u32::from(kept.day_starts));
                ends.set_selected(u32::from(kept.day_ends) - 1);
                quiet.set(false);
            })
        };
        show();
        {
            let (show, quiet) = (Rc::clone(&show), Rc::clone(&quiet));
            starts.connect_selected_notify(move |row| {
                if !quiet.get() {
                    let hour = row.selected() as u8;
                    settings::change(|kept| {
                        kept.day_starts = hour;
                        kept.day_ends = kept.day_ends.max(hour + 1);
                    });
                    show();
                }
            });
        }
        ends.connect_selected_notify(move |row| {
            if !quiet.get() {
                let hour = row.selected() as u8 + 1;
                settings::change(|kept| {
                    kept.day_ends = hour;
                    kept.day_starts = kept.day_starts.min(hour - 1);
                });
                show();
            }
        });
        Self { starts, ends }
    }

    fn row(id: SettingId, hours: std::ops::RangeInclusive<u8>) -> adw::ComboRow {
        let words: Vec<String> = hours.map(hour_words).collect();
        let model = gtk::StringList::new(&words.iter().map(String::as_str).collect::<Vec<_>>());
        searchable(adw::ComboRow::builder().model(&model).build(), id)
    }
}

/// "Week starts on"'s choices: the system's own, or one of the days Proton keeps.
fn week_starts(now: &ProtonSettings, _: &[(String, String)]) -> Choices {
    use jiff::civil::Weekday;
    let key = |day: Option<Weekday>| match day {
        None => "system",
        Some(Weekday::Monday) => "monday",
        Some(Weekday::Saturday) => "saturday",
        _ => "sunday",
    };
    Choices::of(
        vec![
            ("system".to_owned(), "System Default".to_owned()),
            ("monday".to_owned(), "Monday".to_owned()),
            ("saturday".to_owned(), "Saturday".to_owned()),
            ("sunday".to_owned(), "Sunday".to_owned()),
        ],
        Some(key(now.week_start)),
    )
}

fn week_start_of(key: String) -> ProtonSetting {
    use jiff::civil::Weekday;
    ProtonSetting::WeekStart(match key.as_str() {
        "monday" => Some(Weekday::Monday),
        "saturday" => Some(Weekday::Saturday),
        "sunday" => Some(Weekday::Sunday),
        _ => None,
    })
}

/// Default Calendar's choices: the calendars the person may write to; where the account has chosen none, the one new
/// events go to now.
fn default_calendars(now: &ProtonSettings, calendars: &[(String, String)]) -> Choices {
    let current = now.default_calendar.as_deref().filter(|id| calendars.iter().any(|(own, _)| own == id)).or_else(|| calendars.first().map(|(id, _)| id.as_str()));
    Choices::of(calendars.to_vec(), current)
}

/// Privacy and Security: what a message loads (Proton's), content search, pictures from Gravatar and Libravatar, links,
/// Proton's usage diagnostics, and forgetting what Go To learned.
fn privacy_page(host: &Host, accounts: &Accounts) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    if !accounts.is_empty() {
        let messages = adw::PreferencesGroup::builder().title(MESSAGES).build();
        add_proton(&messages, host, accounts, SettingId::RemoteContent, Value::Switch(|now| now.remote_content, ProtonSetting::RemoteContent));
        add_proton(&messages, host, accounts, SettingId::EmbeddedImages, Value::Switch(|now| now.embedded_images, ProtonSetting::EmbeddedImages));
        add_proton(&messages, host, accounts, SettingId::BlockTrackers, Value::Switch(|now| now.block_trackers, ProtonSetting::BlockTrackers));
        page.add(&messages);
    }
    if let Some(content) = index::group(host, accounts) {
        page.add(&content);
    }
    // Off until turned on, its cost in its subtitle (`cera_core::avatars`).
    let pictures = adw::PreferencesGroup::builder().title(SENDER_PICTURES).build();
    let avatars = own_switch(SettingId::SenderAvatars, |kept| kept.sender_avatars, |kept, on| kept.sender_avatars = on);
    // Two sentences, ended as Search Message Content's are.
    avatars.set_subtitle(&format!("{}.", SettingRow::of(SettingId::SenderAvatars).meaning));
    pictures.add(&avatars);
    // On until turned off; what it asks in its subtitle (`cera_core::site_icons`).
    let icons = own_switch(SettingId::WebsiteIcons, |kept| kept.website_icons, |kept, on| kept.website_icons = on);
    icons.set_subtitle(&format!("{}.", SettingRow::of(SettingId::WebsiteIcons).meaning));
    pictures.add(&icons);
    page.add(&pictures);
    let links = adw::PreferencesGroup::builder().title(LINKS).build();
    links.add(&own_choice(SettingId::AskLinks, &AskLinks::ALL, AskLinks::title, |kept| kept.ask_links, |kept, choice| {
        kept.ask_links = choice;
    }));
    page.add(&links);
    if !accounts.is_empty() {
        let proton = adw::PreferencesGroup::builder().title(PROTON).build();
        add_proton(&proton, host, accounts, SettingId::UsageDiagnostics, Value::Switch(|now| now.usage_diagnostics, ProtonSetting::UsageDiagnostics));
        page.add(&proton);
    }
    page.add(&forget_group(host));
    page
}

/// What one of Proton's settings holds: a switch, Undo Send's seconds, or one of two choices named (the words for
/// off, then on).
#[derive(Clone, Copy)]
enum Value {
    Switch(fn(&ProtonSettings) -> bool, fn(bool) -> ProtonSetting),
    Seconds(fn(&ProtonSettings) -> u32, fn(u32) -> ProtonSetting),
    Pair(fn(&ProtonSettings) -> bool, fn(bool) -> ProtonSetting, [&'static str; 2]),
    /// One of several things named, which the account offers (its calendars, the zones): the choices now, and how a
    /// choice makes the change, by the key it was offered under.
    Choice(fn(&ProtonSettings, &[(String, String)]) -> Choices, fn(String) -> ProtonSetting),
    /// A time zone, chosen in the zone picker (`crate::zones`): the zone held now (this computer's before one is
    /// chosen, as Proton's apps take it), and how a choice makes the change.
    Zone(fn(&ProtonSettings) -> Option<String>, fn(String) -> ProtonSetting),
}

/// What a choice offers: each choice's key and words, and which holds now.
struct Choices {
    keys: Vec<String>,
    words: Vec<String>,
    current: usize,
}

impl Choices {
    /// `options` (key, words) with the one at `current` key; a current one not among them is added first.
    fn of(mut options: Vec<(String, String)>, current: Option<&str>) -> Self {
        if let Some(current) = current
            && !options.iter().any(|(key, _)| key == current)
        {
            options.insert(0, (current.to_owned(), current.to_owned()));
        }
        let at = current.and_then(|current| options.iter().position(|(key, _)| key == current)).unwrap_or(0);
        let (keys, words) = options.into_iter().unzip();
        Self { keys, words, current: at }
    }
}

impl Value {
    /// The value's words in a row's second line: "On", "Off", "10 Seconds".
    fn words(self, held: &Held) -> String {
        let settings = held.now();
        match self {
            Value::Switch(get, _) => (if get(&settings) { "On" } else { "Off" }).to_owned(),
            Value::Seconds(get, _) => seconds_words(get(&settings)),
            Value::Pair(get, _, words) => words[usize::from(get(&settings))].to_owned(),
            Value::Choice(choices, _) => {
                let choices = choices(&settings, &held.calendars);
                choices.words.get(choices.current).cloned().unwrap_or_default()
            }
            Value::Zone(get, _) => cera_core::zone_picker::label(&get(&settings).or_else(crate::zones::system_zone).unwrap_or_else(|| "UTC".to_owned()), jiff::Timestamp::now()),
        }
    }
}

fn seconds_words(seconds: u32) -> String {
    match seconds {
        0 => "Off".to_owned(),
        1 => "1 Second".to_owned(),
        seconds => format!("{seconds} Seconds"),
    }
}

/// Undo Send's choices for an account: Proton's apps' own, and the account's value where it holds another.
fn seconds_choices(now: u32) -> Vec<u32> {
    let mut choices = UNDO_SEND_CHOICES.to_vec();
    if !choices.contains(&now) {
        choices.push(now);
        choices.sort_unstable();
    }
    choices
}

/// Adds one of Proton's settings to `group`: with one account its row, saying it is saved in the Proton account; with
/// two or more a row that opens to one per account, its second line saying each account's value.
fn add_proton(group: &adw::PreferencesGroup, host: &Host, accounts: &Accounts, id: SettingId, value: Value) {
    let meaning = SettingRow::of(id).meaning;
    match accounts.as_slice() {
        [] => {}
        [_] => {
            let row = account_row(host, accounts, 0, value, Rc::new(|| {}));
            searchable(row.clone(), id);
            if let Some(action) = row.dynamic_cast_ref::<adw::ActionRow>() {
                action.set_subtitle(&format!("{meaning}\nSaved in your Proton account, the same on every device"));
            }
            group.add(&row);
        }
        _ => {
            let expander = searchable(adw::ExpanderRow::new(), id);
            let summary = {
                let (expander, accounts) = (expander.downgrade(), Rc::clone(accounts));
                Rc::new(move || {
                    let Some(expander) = expander.upgrade() else { return };
                    let each: Vec<(String, String)> =
                        accounts.iter().map(|held| (held.label.clone(), value.words(held))).collect();
                    expander.set_subtitle(&format!("{meaning}\n{}", glib::markup_escape_text(&per_account(&each))));
                })
            };
            summary();
            for at in 0..accounts.len() {
                let row = account_row(host, accounts, at, value, Rc::clone(&summary) as Rc<dyn Fn()>);
                row.set_title(&glib::markup_escape_text(&accounts[at].label));
                expander.add_row(&row);
            }
            group.add(&expander);
        }
    }
}

/// The row for one account's value of a Proton setting, its change written to Proton; `changed` is told once Proton
/// has it. Proton refusing it puts the row back as it was and says why.
fn account_row(host: &Host, accounts: &Accounts, at: usize, value: Value, changed: Rc<dyn Fn()>) -> adw::PreferencesRow {
    let held = &accounts[at];
    let quiet = Rc::new(Cell::new(false));
    match value {
        Value::Switch(get, make) => {
            let row = adw::SwitchRow::builder().active(get(&held.now())).build();
            let (host, accounts, quiet_now) = (host.clone(), Rc::clone(accounts), Rc::clone(&quiet));
            row.connect_active_notify(move |row| {
                if quiet_now.get() {
                    return;
                }
                let on = row.is_active();
                let (row, quiet) = (row.downgrade(), Rc::clone(&quiet_now));
                write(&host, &accounts, at, make(on), Rc::clone(&changed), move |now| {
                    if let Some(row) = row.upgrade() {
                        quiet.set(true);
                        row.set_active(get(now));
                        quiet.set(false);
                    }
                });
            });
            row.upcast()
        }
        Value::Seconds(get, make) => {
            let choices = seconds_choices(get(&held.now()));
            let words: Vec<String> = choices.iter().map(|seconds| seconds_words(*seconds)).collect();
            let model = gtk::StringList::new(&words.iter().map(String::as_str).collect::<Vec<_>>());
            let current = choices.iter().position(|seconds| *seconds == get(&held.now())).unwrap_or(0);
            let row = adw::ComboRow::builder().model(&model).selected(current as u32).build();
            let (host, accounts, quiet_now) = (host.clone(), Rc::clone(accounts), Rc::clone(&quiet));
            row.connect_selected_notify(move |row| {
                if quiet_now.get() {
                    return;
                }
                let Some(seconds) = choices.get(row.selected() as usize).copied() else { return };
                let (row, quiet, choices) = (row.downgrade(), Rc::clone(&quiet_now), choices.clone());
                write(&host, &accounts, at, make(seconds), Rc::clone(&changed), move |now| {
                    if let Some(row) = row.upgrade() {
                        quiet.set(true);
                        row.set_selected(choices.iter().position(|seconds| *seconds == get(now)).unwrap_or(0) as u32);
                        quiet.set(false);
                    }
                });
            });
            row.upcast()
        }
        Value::Choice(offer, make) => {
            let offered = offer(&held.now(), &held.calendars);
            let calendars = held.calendars.clone();
            let model = gtk::StringList::new(&offered.words.iter().map(String::as_str).collect::<Vec<_>>());
            let row = adw::ComboRow::builder().model(&model).selected(offered.current as u32).enable_search(offered.keys.len() > 12).build();
            row.set_expression(Some(&gtk::PropertyExpression::new(gtk::StringObject::static_type(), None::<&gtk::Expression>, "string")));
            let (host, accounts, quiet_now) = (host.clone(), Rc::clone(accounts), Rc::clone(&quiet));
            row.connect_selected_notify(move |row| {
                if quiet_now.get() {
                    return;
                }
                let Some(key) = offered.keys.get(row.selected() as usize).cloned() else { return };
                let (row, quiet, calendars) = (row.downgrade(), Rc::clone(&quiet_now), calendars.clone());
                write(&host, &accounts, at, make(key), Rc::clone(&changed), move |now| {
                    if let Some(row) = row.upgrade() {
                        quiet.set(true);
                        row.set_selected(offer(now, &calendars).current as u32);
                        quiet.set(false);
                    }
                });
            });
            row.upcast()
        }
        Value::Zone(get, make) => {
            let row = crate::zones::ZoneRow::new("", get(&held.now()).as_deref());
            let (host, accounts, shown) = (host.clone(), Rc::clone(accounts), row.downgrade());
            row.connect_chosen(move |zone| {
                let shown = shown.clone();
                write(&host, &accounts, at, make(zone.to_owned()), Rc::clone(&changed), move |now| {
                    if let Some(row) = shown.upgrade() {
                        row.set_zone(&get(now).or_else(crate::zones::system_zone).unwrap_or_else(|| "UTC".to_owned()));
                    }
                });
            });
            (*row).clone().upcast()
        }
        Value::Pair(get, make, words) => {
            let model = gtk::StringList::new(&words);
            let row = adw::ComboRow::builder().model(&model).selected(u32::from(get(&held.now()))).build();
            let (host, accounts, quiet_now) = (host.clone(), Rc::clone(accounts), Rc::clone(&quiet));
            row.connect_selected_notify(move |row| {
                if quiet_now.get() {
                    return;
                }
                let on = row.selected() == 1;
                let (row, quiet) = (row.downgrade(), Rc::clone(&quiet_now));
                write(&host, &accounts, at, make(on), Rc::clone(&changed), move |now| {
                    if let Some(row) = row.upgrade() {
                        quiet.set(true);
                        row.set_selected(u32::from(get(now)));
                        quiet.set(false);
                    }
                });
            });
            row.upcast()
        }
    }
}

/// Writes `setting` to the account at `at`'s Proton; once Proton has it, keeps its answer and lets the Mail window
/// follow it; refused, `put_back` shows the value Proton has and a toast says why.
fn write(host: &Host, accounts: &Accounts, at: usize, setting: ProtonSetting, changed: Rc<dyn Fn()>, put_back: impl FnOnce(&ProtonSettings) + 'static) {
    let account = Arc::clone(&accounts[at].account);
    let (host, accounts) = (host.clone(), Rc::clone(accounts));
    let sent = setting.clone();
    tasks::run(async move { account.set_proton(sent).await }, move |written| {
        let held = &accounts[at];
        match written {
            Ok(now) => {
                held.settings.replace(now);
                changed();
                follow(&host, &setting);
            }
            Err(problem) => {
                put_back(&held.now());
                let title = SettingRow::of(setting_id(&setting)).title;
                toast(&host, &format!("Proton did not change {title} for {}: {problem}", held.label));
            }
        }
    });
}

/// The catalog's id of a change.
fn setting_id(setting: &ProtonSetting) -> SettingId {
    match setting {
        ProtonSetting::Conversations(_) => SettingId::Conversations,
        ProtonSetting::SenderImages(_) => SettingId::SenderImages,
        ProtonSetting::UndoSendSeconds(_) => SettingId::UndoSend,
        ProtonSetting::SignExternal(_) => SettingId::SignExternal,
        ProtonSetting::AttachPublicKey(_) => SettingId::AttachPublicKey,
        ProtonSetting::PlainText(_) => SettingId::NewMessageFormat,
        ProtonSetting::RemoteContent(_) => SettingId::RemoteContent,
        ProtonSetting::EmbeddedImages(_) => SettingId::EmbeddedImages,
        ProtonSetting::BlockTrackers(_) => SettingId::BlockTrackers,
        ProtonSetting::UsageDiagnostics(_) => SettingId::UsageDiagnostics,
        ProtonSetting::WeekNumbers(_) => SettingId::WeekNumbers,
        ProtonSetting::WeekStart(_) => SettingId::WeekStart,
        ProtonSetting::DefaultCalendar(_) => SettingId::DefaultCalendar,
        ProtonSetting::SecondaryZoneShown(_) => SettingId::SecondaryZoneShown,
        ProtonSetting::SecondaryZone(_) => SettingId::SecondaryZone,
        ProtonSetting::InvitationsAutomatically(_) => SettingId::InvitationsAutomatically,
        ProtonSetting::MeetLinksAutomatically(_) => SettingId::MeetLinksAutomatically,
    }
}

/// What the Mail window shows follows a change at Proton at once: the lists in the other mode, the pictures drawn
/// again, the conversation shown loading what it now may. The rest (Undo Send, signing, the public key) applies the
/// next time it is used, read by the SDK from the store.
fn follow(host: &Host, setting: &ProtonSetting) {
    match setting {
        ProtonSetting::Conversations(_) => host.reload(),
        ProtonSetting::SenderImages(_) => {
            // Every picture shown is asked for again, the heads and the open conversation's as well as the list's.
            crate::pictures::refresh();
            host.relist();
        }
        ProtonSetting::RemoteContent(_) | ProtonSetting::EmbeddedImages(_) | ProtonSetting::BlockTrackers(_) => host.reopen_conversation(),
        ProtonSetting::WeekNumbers(_)
        | ProtonSetting::WeekStart(_)
        | ProtonSetting::DefaultCalendar(_)
        | ProtonSetting::SecondaryZoneShown(_)
        | ProtonSetting::SecondaryZone(_) => {
            if let Some(calendar) = crate::calendar::open_window() {
                calendar.relist();
            }
        }
        _ => {}
    }
}

/// Forget What Go To Has Learned: asks, then empties what Go To and Move to… and Label As… learned on this computer;
/// their lists show the first run's order again.
fn forget_group(host: &Host) -> adw::PreferencesGroup {
    let button = gtk::Button::builder().label(cera_core::goto::learned::FORGET_BUTTON).valign(gtk::Align::Center).css_classes(["destructive-action"]).build();
    let row = searchable(adw::ActionRow::new(), SettingId::ForgetGoTo);
    row.add_suffix(&button);
    row.set_activatable_widget(Some(&button));
    let window = host.clone();
    button.connect_clicked(move |button| {
        let dialog = adw::AlertDialog::new(
            Some(cera_core::goto::learned::FORGET_TITLE),
            Some(cera_core::goto::learned::FORGET_WORDS),
        );
        dialog.add_responses(&[("cancel", "_Cancel"), ("forget", "_Forget")]);
        dialog.set_response_appearance("forget", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let window = window.clone();
        dialog.connect_response(Some("forget"), move |_, _| {
            window.forget_learned();
            toast(&window, cera_core::goto::learned::FORGET_DONE);
        });
        dialog.present(Some(button));
    });
    let group = adw::PreferencesGroup::builder().title(GO_TO).build();
    group.add(&row);
    group
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(list: &gtk::ListBox) -> Vec<gtk::ListBoxRow> {
        let mut rows = Vec::new();
        let mut at = 0;
        while let Some(row) = list.row_at_index(at) {
            rows.push(row);
            at += 1;
        }
        rows
    }

    /// The sidebar lists the pages as a person looks for them, with a space above the first page of each group but the
    /// first (maintainer, 2026-12-29), and a page of each group's own icon.
    #[test]
    fn the_sidebar_lists_the_pages_in_their_order_with_a_space_between_the_groups() {
        crate::gtk_test::run("the_sidebar_lists_the_pages_in_their_order_with_a_space_between_the_groups", || {
            let list = sidebar_list(&Page::ALL);
            let rows = rows(&list);
            let keys: Vec<String> = rows.iter().map(|row| row.widget_name().to_string()).collect();
            assert_eq!(
                keys,
                ["accounts", "general", "appearance", "notifications", "mail", "calendar", "sync", "privacy", "shortcuts", "agents"]
            );
            // The header function runs as the list is laid out: ask it for each row as the list does.
            let window = gtk::Window::builder().child(&list).build();
            window.present();
            let ctx = glib::MainContext::default();
            for _ in 0..50 {
                while ctx.iteration(false) {}
            }
            let spaced: Vec<String> = rows.iter().filter(|row| row.header().is_some()).map(|row| row.widget_name().to_string()).collect();
            assert_eq!(spaced, ["appearance", "mail", "privacy", "shortcuts"]);
            window.destroy();
        });
    }
}

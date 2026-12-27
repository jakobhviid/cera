//! Preferences (DESIGN.md, "Settings and Preferences"): a window with a sidebar of pages beside them, as Vox Nubis's
//! and Verso's have it: Accounts (the accounts, Add Account…), Mail (Reading and Composing) and Privacy and Security.
//! A page with nothing built to show is left out of the sidebar (`cera_core::settings_rows::Page::shown_on_linux`).
//! One at a time: asked again, the open one comes to the front. Opened from the main menu, Go To and Ctrl+comma.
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
use cera_core::core::OpenAccount;
use cera_core::preferences::{AfterMove, AskLinks, DefaultReply, MarkRead, Preferences};
use cera_core::settings::{ProtonSetting, ProtonSettings, UNDO_SEND_CHOICES};
use cera_core::settings_rows::{CALENDARS, GO_TO, LINKS, MESSAGES, PROTON, Page, SettingId, SettingRow, VIEW, per_account};
use gtk::glib;

use crate::mail_window::MailWindow;
use crate::model::{label, shown_name};
use crate::{settings, tasks};

/// One open account's settings at Proton, as the window shows them: its label, the account, and the values last read
/// or written.
struct Held {
    label: String,
    account: Arc<OpenAccount>,
    settings: Cell<ProtonSettings>,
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
}

/// A page's icon in the sidebar.
fn icon(page: Page) -> &'static str {
    match page {
        Page::Accounts => "system-users-symbolic",
        Page::General => "preferences-system-symbolic",
        Page::Mail => "mail-unread-symbolic",
        Page::Calendar => "x-office-calendar-symbolic",
        Page::Notifications => "preferences-system-notifications-symbolic",
        Page::Privacy => "preferences-system-privacy-symbolic",
        Page::Appearance => "preferences-desktop-appearance-symbolic",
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

/// A brief message in Preferences while it is open, else in the Mail window.
pub fn toast(mail: &MailWindow, message: &str) {
    match TOASTS.with_borrow(glib::WeakRef::upgrade) {
        Some(toasts) => toasts.add_toast(adw::Toast::new(message)),
        None => mail.toast(message),
    }
}

fn open_window() -> Option<adw::Window> {
    OPEN.with_borrow(glib::WeakRef::upgrade)
}

/// Opens Preferences over the Mail window, or brings it to the front.
pub fn show(mail: &MailWindow) {
    show_then(mail, || {});
}

/// Opens Preferences, or brings it to the front, then calls `then`. Each open account's settings at Proton are read
/// from the store first (no request; a moment), so every row shows its value from the start.
fn show_then(mail: &MailWindow, then: impl FnOnce() + 'static) {
    if let Some(open) = open_window() {
        open.present();
        then();
        return;
    }
    if OPENING.replace(true) {
        return;
    }
    let opened = mail.opened();
    let mail = mail.clone();
    tasks::run(
        async move {
            let mut read = Vec::new();
            for (account, open) in opened {
                let settings = open.proton_settings().await;
                read.push((crate::model::label(&account), open, settings));
            }
            read
        },
        move |read| {
            OPENING.set(false);
            let mut accounts = Vec::new();
            for (label, account, settings) in read {
                match settings {
                    Ok(settings) => accounts.push(Held { label, account, settings: Cell::new(settings) }),
                    Err(problem) => mail.toast(&format!("The settings of {label} could not be read: {problem}")),
                }
            }
            build(&mail, Rc::new(accounts));
            then();
        },
    );
}

fn build(mail: &MailWindow, accounts: Accounts) {
    let pages: Vec<(Page, adw::PreferencesPage)> = Page::ALL
        .into_iter()
        .filter(|page| page.shown_on_linux())
        .map(|page| {
            let made = match page {
                Page::Accounts => accounts_page(mail),
                Page::Mail => mail_page(mail, &accounts),
                Page::Calendar => calendar_page(mail, &accounts),
                _ => privacy_page(mail, &accounts),
            };
            (page, made)
        })
        .collect();

    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).css_classes(["navigation-sidebar"]).build();
    let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
    for (page, made) in &pages {
        let content = gtk::Box::builder().spacing(12).build();
        content.append(&gtk::Image::from_icon_name(icon(*page)));
        content.append(&gtk::Label::builder().label(page.title()).xalign(0.0).build());
        list.append(&gtk::ListBoxRow::builder().child(&content).name(page.key()).build());
        stack.add_titled(made, Some(page.key()), page.title());
    }

    let sidebar_toolbar = adw::ToolbarView::new();
    sidebar_toolbar.add_top_bar(&adw::HeaderBar::new());
    sidebar_toolbar.set_content(Some(&gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).build()));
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
        .transient_for(mail.window())
        .destroy_with_parent(true)
        .content(&toasts)
        .build();
    // The app's own window, so its keys (Ctrl+W, Ctrl+Q) reach it.
    if let Some(app) = mail.window().application() {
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
    // Opening, the content shows the first page; collapsed, the sidebar shows first, as GNOME Settings opens.
    if let Some(row) = list.row_at_index(0) {
        list.select_row(Some(&row));
        split.set_show_content(false);
        gtk::prelude::GtkWindowExt::set_focus(&preferences, Some(&row));
    }
    OPEN.with_borrow_mut(|open| open.set(Some(&preferences)));
    TOASTS.with_borrow_mut(|open| open.set(Some(&toasts)));
    PAGES.with_borrow_mut(|open| open.set(Some(&list)));
    STACK.with_borrow_mut(|open| open.set(Some(&stack)));
    preferences.present();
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
/// and lit for two seconds, whether the window was open or not. The setting is never changed here.
pub fn show_row(mail: &MailWindow, id: SettingId) {
    show_then(mail, move || at_row(id));
}

/// The open window at `id`'s row.
fn at_row(id: SettingId) {
    let page = SettingRow::of(id).page;
    show_page(page);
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

/// Accounts: each account open with its address, and Add Account…; an account that must sign in again says so. The
/// rest of an account's page (its name, signatures, Sign Out…) comes later (ROADMAP.md).
fn accounts_page(mail: &MailWindow) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    for (account, _) in mail.opened() {
        let row = adw::ActionRow::builder().title(glib::markup_escape_text(&shown_name(&account))).subtitle(glib::markup_escape_text(&label(&account))).build();
        row.add_prefix(&gtk::Image::from_icon_name("avatar-default-symbolic"));
        group.add(&row);
    }
    for (account, _) in mail.closed_accounts() {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&shown_name(&account)))
            .subtitle(format!("{} · Must sign in again", glib::markup_escape_text(&label(&account))))
            .build();
        row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
        group.add(&row);
    }
    let add = adw::ButtonRow::builder().title("Add Account…").start_icon_name("list-add-symbolic").build();
    let window = mail.clone();
    add.connect_activated(move |_| {
        if let Some(open) = open_window() {
            open.close();
        }
        let _ = WidgetExt::activate_action(window.window(), "win.add-account", None);
        window.present();
    });
    group.add(&add);
    page.add(&group);
    page
}

/// Mail: Reading and Composing, Cera's own settings first, then the accounts' at Proton.
fn mail_page(mail: &MailWindow, accounts: &Accounts) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let reading = adw::PreferencesGroup::builder().title(cera_core::settings_rows::READING).build();
    reading.add(&own_switch(SettingId::NewestFirst, |kept| kept.newest_first, |kept, on| kept.newest_first = on));
    reading.add(&own_choice(SettingId::AfterMove, &AfterMove::ALL, AfterMove::title, |kept| kept.after_move, |kept, choice| {
        kept.after_move = choice;
    }));
    reading.add(&own_choice(SettingId::MarkRead, &MarkRead::ALL, MarkRead::title, |kept| kept.mark_read, |kept, choice| {
        kept.mark_read = choice;
    }));
    reading.add(&own_switch(SettingId::DarkBackgrounds, |kept| kept.dark_backgrounds, |kept, on| kept.dark_backgrounds = on));
    add_proton(&reading, mail, accounts, SettingId::Conversations, Value::Switch(|now| now.conversations, ProtonSetting::Conversations));
    add_proton(&reading, mail, accounts, SettingId::SenderImages, Value::Switch(|now| now.sender_images, ProtonSetting::SenderImages));
    page.add(&reading);
    let composing = adw::PreferencesGroup::builder().title(cera_core::settings_rows::COMPOSING).build();
    composing.add(&own_choice(SettingId::DefaultReply, &DefaultReply::ALL, DefaultReply::title, |kept| kept.default_reply, |kept, choice| {
        kept.default_reply = choice;
    }));
    composing.add(&own_switch(SettingId::ReplyInWindow, |kept| kept.reply_in_window, |kept, on| kept.reply_in_window = on));
    add_proton(&composing, mail, accounts, SettingId::UndoSend, Value::Seconds(|now| now.undo_send_seconds, ProtonSetting::UndoSendSeconds));
    add_proton(&composing, mail, accounts, SettingId::SignExternal, Value::Switch(|now| now.sign_external, ProtonSetting::SignExternal));
    add_proton(&composing, mail, accounts, SettingId::AttachPublicKey, Value::Switch(|now| now.attach_public_key, ProtonSetting::AttachPublicKey));
    add_proton(
        &composing,
        mail,
        accounts,
        SettingId::NewMessageFormat,
        Value::Pair(|now| now.plain_text, ProtonSetting::PlainText, ["Rich Text", "Plain Text"]),
    );
    page.add(&composing);
    page
}

/// Calendar: Proton's Show Week Numbers (each account's own), Cera's own Show Declined Events (off), and Cera's own
/// Show and Hide Calendars on Every Device, off by default (the maintainer's decision, 2026-12-27).
fn calendar_page(mail: &MailWindow, accounts: &Accounts) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let view = adw::PreferencesGroup::builder().title(VIEW).build();
    if !accounts.is_empty() {
        add_proton(&view, mail, accounts, SettingId::WeekNumbers, Value::Switch(|now| now.week_numbers.unwrap_or(false), ProtonSetting::WeekNumbers));
    }
    view.add(&own_switch(SettingId::ShowDeclined, |kept| kept.show_declined, |kept, on| kept.show_declined = on));
    page.add(&view);
    let calendars = adw::PreferencesGroup::builder().title(CALENDARS).build();
    calendars.add(&own_switch(SettingId::CalendarsOnEveryDevice, |kept| kept.calendars_on_every_device, |kept, on| {
        kept.calendars_on_every_device = on;
    }));
    page.add(&calendars);
    page
}

/// Privacy and Security: what a message loads (Proton's), links, Proton's usage diagnostics, and forgetting what Go To
/// learned.
fn privacy_page(mail: &MailWindow, accounts: &Accounts) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    if !accounts.is_empty() {
        let messages = adw::PreferencesGroup::builder().title(MESSAGES).build();
        add_proton(&messages, mail, accounts, SettingId::RemoteContent, Value::Switch(|now| now.remote_content, ProtonSetting::RemoteContent));
        add_proton(&messages, mail, accounts, SettingId::EmbeddedImages, Value::Switch(|now| now.embedded_images, ProtonSetting::EmbeddedImages));
        add_proton(&messages, mail, accounts, SettingId::BlockTrackers, Value::Switch(|now| now.block_trackers, ProtonSetting::BlockTrackers));
        page.add(&messages);
    }
    let links = adw::PreferencesGroup::builder().title(LINKS).build();
    links.add(&own_choice(SettingId::AskLinks, &AskLinks::ALL, AskLinks::title, |kept| kept.ask_links, |kept, choice| {
        kept.ask_links = choice;
    }));
    page.add(&links);
    if !accounts.is_empty() {
        let proton = adw::PreferencesGroup::builder().title(PROTON).build();
        add_proton(&proton, mail, accounts, SettingId::UsageDiagnostics, Value::Switch(|now| now.usage_diagnostics, ProtonSetting::UsageDiagnostics));
        page.add(&proton);
    }
    page.add(&forget_group(mail));
    page
}

/// What one of Proton's settings holds: a switch, Undo Send's seconds, or one of two choices named (the words for
/// off, then on).
#[derive(Clone, Copy)]
enum Value {
    Switch(fn(&ProtonSettings) -> bool, fn(bool) -> ProtonSetting),
    Seconds(fn(&ProtonSettings) -> u32, fn(u32) -> ProtonSetting),
    Pair(fn(&ProtonSettings) -> bool, fn(bool) -> ProtonSetting, [&'static str; 2]),
}

impl Value {
    /// The value's words in a row's second line: "On", "Off", "10 Seconds".
    fn words(self, settings: &ProtonSettings) -> String {
        match self {
            Value::Switch(get, _) => (if get(settings) { "On" } else { "Off" }).to_owned(),
            Value::Seconds(get, _) => seconds_words(get(settings)),
            Value::Pair(get, _, words) => words[usize::from(get(settings))].to_owned(),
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
fn add_proton(group: &adw::PreferencesGroup, mail: &MailWindow, accounts: &Accounts, id: SettingId, value: Value) {
    let meaning = SettingRow::of(id).meaning;
    match accounts.as_slice() {
        [] => {}
        [_] => {
            let row = account_row(mail, accounts, 0, value, Rc::new(|| {}));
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
                        accounts.iter().map(|held| (held.label.clone(), value.words(&held.settings.get()))).collect();
                    expander.set_subtitle(&format!("{meaning}\n{}", glib::markup_escape_text(&per_account(&each))));
                })
            };
            summary();
            for at in 0..accounts.len() {
                let row = account_row(mail, accounts, at, value, Rc::clone(&summary) as Rc<dyn Fn()>);
                row.set_title(&glib::markup_escape_text(&accounts[at].label));
                expander.add_row(&row);
            }
            group.add(&expander);
        }
    }
}

/// The row for one account's value of a Proton setting, its change written to Proton; `changed` is told once Proton
/// has it. Proton refusing it puts the row back as it was and says why.
fn account_row(mail: &MailWindow, accounts: &Accounts, at: usize, value: Value, changed: Rc<dyn Fn()>) -> adw::PreferencesRow {
    let held = &accounts[at];
    let quiet = Rc::new(Cell::new(false));
    match value {
        Value::Switch(get, make) => {
            let row = adw::SwitchRow::builder().active(get(&held.settings.get())).build();
            let (mail, accounts, quiet_now) = (mail.clone(), Rc::clone(accounts), Rc::clone(&quiet));
            row.connect_active_notify(move |row| {
                if quiet_now.get() {
                    return;
                }
                let on = row.is_active();
                let (row, quiet) = (row.downgrade(), Rc::clone(&quiet_now));
                write(&mail, &accounts, at, make(on), Rc::clone(&changed), move |now| {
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
            let choices = seconds_choices(get(&held.settings.get()));
            let words: Vec<String> = choices.iter().map(|seconds| seconds_words(*seconds)).collect();
            let model = gtk::StringList::new(&words.iter().map(String::as_str).collect::<Vec<_>>());
            let current = choices.iter().position(|seconds| *seconds == get(&held.settings.get())).unwrap_or(0);
            let row = adw::ComboRow::builder().model(&model).selected(current as u32).build();
            let (mail, accounts, quiet_now) = (mail.clone(), Rc::clone(accounts), Rc::clone(&quiet));
            row.connect_selected_notify(move |row| {
                if quiet_now.get() {
                    return;
                }
                let Some(seconds) = choices.get(row.selected() as usize).copied() else { return };
                let (row, quiet, choices) = (row.downgrade(), Rc::clone(&quiet_now), choices.clone());
                write(&mail, &accounts, at, make(seconds), Rc::clone(&changed), move |now| {
                    if let Some(row) = row.upgrade() {
                        quiet.set(true);
                        row.set_selected(choices.iter().position(|seconds| *seconds == get(now)).unwrap_or(0) as u32);
                        quiet.set(false);
                    }
                });
            });
            row.upcast()
        }
        Value::Pair(get, make, words) => {
            let model = gtk::StringList::new(&words);
            let row = adw::ComboRow::builder().model(&model).selected(u32::from(get(&held.settings.get()))).build();
            let (mail, accounts, quiet_now) = (mail.clone(), Rc::clone(accounts), Rc::clone(&quiet));
            row.connect_selected_notify(move |row| {
                if quiet_now.get() {
                    return;
                }
                let on = row.selected() == 1;
                let (row, quiet) = (row.downgrade(), Rc::clone(&quiet_now));
                write(&mail, &accounts, at, make(on), Rc::clone(&changed), move |now| {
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
fn write(mail: &MailWindow, accounts: &Accounts, at: usize, setting: ProtonSetting, changed: Rc<dyn Fn()>, put_back: impl FnOnce(&ProtonSettings) + 'static) {
    let account = Arc::clone(&accounts[at].account);
    let (mail, accounts) = (mail.clone(), Rc::clone(accounts));
    tasks::run(async move { account.set_proton(setting).await }, move |written| {
        let held = &accounts[at];
        match written {
            Ok(now) => {
                held.settings.set(now);
                changed();
                follow(&mail, setting);
            }
            Err(problem) => {
                put_back(&held.settings.get());
                let title = SettingRow::of(setting_id(setting)).title;
                toast(&mail, &format!("Proton did not change {title} for {}: {problem}", held.label));
            }
        }
    });
}

/// The catalog's id of a change.
fn setting_id(setting: ProtonSetting) -> SettingId {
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
    }
}

/// What the Mail window shows follows a change at Proton at once: the lists in the other mode, the pictures drawn
/// again, the conversation shown loading what it now may. The rest (Undo Send, signing, the public key) applies the
/// next time it is used, read by the SDK from the store.
fn follow(mail: &MailWindow, setting: ProtonSetting) {
    match setting {
        ProtonSetting::Conversations(_) => mail.reload(),
        ProtonSetting::SenderImages(_) => {
            crate::pictures::forget();
            mail.relist();
        }
        ProtonSetting::RemoteContent(_) | ProtonSetting::EmbeddedImages(_) | ProtonSetting::BlockTrackers(_) => mail.reopen_conversation(),
        ProtonSetting::WeekNumbers(_) => {
            if let Some(calendar) = crate::calendar::open_window() {
                calendar.relist();
            }
        }
        _ => {}
    }
}

/// Forget What Go To Has Learned: asks, then empties what Go To and Move to… and Label As… learned on this computer;
/// their lists show the first run's order again.
fn forget_group(mail: &MailWindow) -> adw::PreferencesGroup {
    let button = gtk::Button::builder().label("Forget…").valign(gtk::Align::Center).css_classes(["destructive-action"]).build();
    let row = searchable(adw::ActionRow::new(), SettingId::ForgetGoTo);
    row.add_suffix(&button);
    row.set_activatable_widget(Some(&button));
    let window = mail.clone();
    button.connect_clicked(move |button| {
        let dialog = adw::AlertDialog::new(
            Some("Forget What Go To Has Learned?"),
            Some("Go To, Move to… and Label As… list their rows as on the first run again. Nothing else is removed."),
        );
        dialog.add_responses(&[("cancel", "_Cancel"), ("forget", "_Forget")]);
        dialog.set_response_appearance("forget", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let window = window.clone();
        dialog.connect_response(Some("forget"), move |_, _| {
            window.forget_learned();
            toast(&window, "Go To has forgotten what it learned");
        });
        dialog.present(Some(button));
    });
    let group = adw::PreferencesGroup::builder().title(GO_TO).build();
    group.add(&row);
    group
}

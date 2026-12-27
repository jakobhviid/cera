//! Preferences (DESIGN.md, "Settings and Preferences"): a window with a sidebar of pages beside them, as Vox Nubis's
//! and Verso's have it: Accounts (the accounts, Add Account…), Mail (Reading and Composing) and Privacy and Security.
//! A page with nothing built to show is left out of the sidebar (`cera_core::settings_rows::Page::shown_on_linux`).
//! One at a time: asked again, the open one comes to the front. Opened from the main menu, Go To and Ctrl+comma.
//!
//! Every row Go To finds is named by its id in `cera_core::settings_rows`, which gives its title and meaning too, so
//! the two cannot drift apart. [`show_row`] opens the window at one: its page, scrolled to it, focused and lit for two
//! seconds; it never changes the setting.

use std::cell::RefCell;

use adw::prelude::*;
use cera_core::preferences::{AfterMove, AskLinks, DefaultReply, MarkRead, Preferences};
use cera_core::settings_rows::{GO_TO, LINKS, Page, SettingId, SettingRow};
use gtk::glib;

use crate::mail_window::MailWindow;
use crate::model::{label, shown_name};
use crate::settings;

thread_local! {
    /// The window while it is open, and its parts that Go To reaches.
    static OPEN: RefCell<glib::WeakRef<adw::Window>> = RefCell::new(glib::WeakRef::new());
    static TOASTS: RefCell<glib::WeakRef<adw::ToastOverlay>> = RefCell::new(glib::WeakRef::new());
    static PAGES: RefCell<glib::WeakRef<gtk::ListBox>> = RefCell::new(glib::WeakRef::new());
    static STACK: RefCell<glib::WeakRef<gtk::Stack>> = RefCell::new(glib::WeakRef::new());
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
    if let Some(open) = open_window() {
        open.present();
        return;
    }
    let pages: Vec<(Page, adw::PreferencesPage)> = Page::ALL
        .into_iter()
        .filter(|page| page.shown_on_linux())
        .map(|page| {
            let made = match page {
                Page::Accounts => accounts_page(mail),
                Page::Mail => mail_page(mail),
                _ => privacy_page(mail),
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

/// Mail: Reading and Composing.
fn mail_page(_mail: &MailWindow) -> adw::PreferencesPage {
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
    page.add(&reading);
    let composing = adw::PreferencesGroup::builder().title(cera_core::settings_rows::COMPOSING).build();
    composing.add(&own_choice(SettingId::DefaultReply, &DefaultReply::ALL, DefaultReply::title, |kept| kept.default_reply, |kept, choice| {
        kept.default_reply = choice;
    }));
    composing.add(&own_switch(SettingId::ReplyInWindow, |kept| kept.reply_in_window, |kept, on| kept.reply_in_window = on));
    page.add(&composing);
    page
}

/// Privacy and Security: links, and forgetting what Go To learned.
fn privacy_page(mail: &MailWindow) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let links = adw::PreferencesGroup::builder().title(LINKS).build();
    links.add(&own_choice(SettingId::AskLinks, &AskLinks::ALL, AskLinks::title, |kept| kept.ask_links, |kept, choice| {
        kept.ask_links = choice;
    }));
    page.add(&links);
    page.add(&forget_group(mail));
    page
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

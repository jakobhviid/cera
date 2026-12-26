//! The Mail window (DESIGN.md, "The Mail window"): the places, the list and the conversation in three columns, as
//! `AdwOverlaySplitView` (the places) around `AdwNavigationSplitView` (the list and the conversation); at most 1000sp
//! the places overlay, at most 700sp one pane shows at a time. Or the sign-in when no account is open.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::{Account, OpenAccount};
use gtk::{gio, glib};

use crate::conversation::{ConversationView, Opening};
use crate::message_list::MessageList;
use crate::model::{Model, label, shown_name};
use crate::sidebar::{Selected, Sidebar};
use crate::triage::{Undo, Verb};
use crate::{sign_in, tasks, triage};
use cera_core::places::Kind;
use cera_core::views::feed::FeedRow;

/// The open accounts the mail shows, in the core's order: a sidebar row's account is its place here.
type Opened = Vec<(Account, Arc<OpenAccount>)>;

/// The pane beside the sidebar, where a place's list goes.
#[derive(Clone)]
struct Content {
    toolbar: adw::ToolbarView,
    title: adw::WindowTitle,
    page: adw::NavigationPage,
}

/// The conversation's pane, with the menu of the triage commands that turn around (DESIGN.md, "The conversation").
#[derive(Clone)]
struct Reading {
    toolbar: adw::ToolbarView,
    title: adw::WindowTitle,
    page: adw::NavigationPage,
    menu: gio::Menu,
}

/// How folded the window is, as its breakpoints say: the places overlaying, and one pane at a time.
#[derive(Clone, Copy, Default)]
struct Folded {
    places: bool,
    panes: bool,
}

/// The window and what it shows; cloning it shares both.
#[derive(Clone)]
pub struct MailWindow {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    /// The list shown, kept so its feed stays open while it is; replacing it closes the old feed.
    list: Rc<RefCell<Option<MessageList>>>,
    /// The split views shown, which the window's breakpoints fold: the places around the rest, and the list beside
    /// the conversation.
    overlay: Rc<RefCell<Option<adw::OverlaySplitView>>>,
    split: Rc<RefCell<Option<adw::NavigationSplitView>>>,
    folded: Rc<Cell<Folded>>,
    reading: Rc<RefCell<Option<Reading>>>,
    /// The conversation shown, and what it was opened on (the account, the ID, whether a conversation), so the same
    /// row selected again (its look changed) does not open it anew.
    conversation: Rc<RefCell<Option<ConversationView>>>,
    showing: Rc<RefCell<Option<(usize, u64, bool)>>>,
    /// The model last shown, for the window's actions.
    model: Rc<RefCell<Option<Rc<Model>>>>,
    /// The accounts shown, and the pane their lists go in.
    opened: Rc<RefCell<Opened>>,
    content: Rc<RefCell<Option<Content>>>,
    /// The tasks following each account's places, ended when the mail is shown anew.
    following: Rc<RefCell<Vec<tokio::task::AbortHandle>>>,
    /// Counts the times the mail was shown, so what followed an older showing stops.
    shown: Rc<Cell<u64>>,
    /// What the list shown is (Spam, Trash, a folder), for what triage offers there.
    kind: Rc<Cell<Option<Kind>>>,
    /// What Ctrl+Z takes back, the last change last.
    undos: Rc<RefCell<Vec<Undo>>>,
    /// The toast offering Undo for the last move, dismissed once that is undone.
    undo_toast: Rc<RefCell<Option<adw::Toast>>>,
}

impl MailWindow {
    /// The window's widget name, by which a test finds it (GTK's inspector, accessibility tools).
    pub const NAME: &str = "cera-mail";

    pub fn new(app: &adw::Application) -> Self {
        let toasts = adw::ToastOverlay::new();
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Cera Mail")
            .default_width(1100)
            .default_height(760)
            .width_request(360)
            .height_request(294)
            .content(&toasts)
            .build();
        window.set_widget_name(Self::NAME);
        let this = Self {
            window,
            toasts,
            list: Rc::default(),
            overlay: Rc::default(),
            split: Rc::default(),
            folded: Rc::default(),
            reading: Rc::default(),
            conversation: Rc::default(),
            showing: Rc::default(),
            model: Rc::default(),
            opened: Rc::default(),
            content: Rc::default(),
            following: Rc::default(),
            shown: Rc::default(),
            kind: Rc::default(),
            undos: Rc::default(),
            undo_toast: Rc::default(),
        };
        let add_account = gio::ActionEntry::builder("add-account")
            .activate({
                let this = this.clone();
                move |_: &adw::ApplicationWindow, _, _| this.add_account()
            })
            .build();
        let about = gio::ActionEntry::builder("about")
            .activate(|window: &adw::ApplicationWindow, _, _| about(window))
            .build();
        this.window.add_action_entries([add_account, about]);
        this.add_triage(app);
        // Two breakpoints for the window's life, folding whichever split views are shown: ones added per showing
        // would pile up as the window shows the mail again. The window applies one at a time; leaving one unfolds,
        // and the next applied folds as it says.
        for (condition, folded) in
            [("max-width: 1000sp", Folded { places: true, panes: false }), ("max-width: 700sp", Folded { places: true, panes: true })]
        {
            let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::parse(condition).expect("a condition"));
            for (signal, now) in [("apply", folded), ("unapply", Folded::default())] {
                let this = this.clone();
                breakpoint.connect_local(signal, false, move |_| {
                    this.fold(now);
                    None
                });
            }
            this.window.add_breakpoint(breakpoint);
        }
        this.set_page(&waiting("Opening…"), None);
        this
    }

    fn fold(&self, folded: Folded) {
        self.folded.set(folded);
        if let Some(overlay) = &*self.overlay.borrow() {
            overlay.set_collapsed(folded.places);
        }
        if let Some(split) = &*self.split.borrow() {
            split.set_collapsed(folded.panes);
        }
    }

    /// The triage commands, by key (`docs/shortcuts.md`, "Mail list and triage"), header bar and menu.
    fn add_triage(&self, app: &adw::Application) {
        let verbs = [
            ("archive", Verb::Archive, &["<Control>e"][..]),
            ("trash", Verb::Trash, &["Delete", "BackSpace"][..]),
            ("spam", Verb::Spam, &["<Control>j"][..]),
            ("read", Verb::Read, &["<Control>u"][..]),
            ("star", Verb::Star, &["<Control>d"][..]),
            ("delete-forever", Verb::DeleteForever, &["<Shift>Delete"][..]),
        ];
        for (name, verb, keys) in verbs {
            let action = gio::SimpleAction::new(name, None);
            action.set_enabled(false);
            let this = self.clone();
            action.connect_activate(move |_, _| triage::run(&this, verb));
            self.window.add_action(&action);
            app.set_accels_for_action(&format!("win.{name}"), keys);
        }
        let steps = [
            ("next-message", true, false, "<Alt>Down"),
            ("previous-message", false, false, "<Alt>Up"),
            ("next-unread", true, true, "<Alt><Shift>Down"),
            ("previous-unread", false, true, "<Alt><Shift>Up"),
        ];
        for (name, forward, unread, key) in steps {
            let action = gio::SimpleAction::new(name, None);
            let this = self.clone();
            action.connect_activate(move |_, _| {
                this.with_list(|list| list.step(forward, unread));
            });
            self.window.add_action(&action);
            app.set_accels_for_action(&format!("win.{name}"), &[key]);
        }
        let undo = gio::SimpleAction::new("undo", None);
        let this = self.clone();
        undo.connect_activate(move |_, _| triage::undo(&this));
        self.window.add_action(&undo);
        app.set_accels_for_action("win.undo", &["<Control>z"]);
    }

    /// Runs `with` on the list shown, if one is.
    pub fn with_list<T>(&self, with: impl FnOnce(&MessageList) -> T) -> Option<T> {
        self.list.borrow().as_ref().map(with)
    }

    /// What the list shown is.
    pub fn kind(&self) -> Option<Kind> {
        self.kind.get()
    }

    pub fn push_undo(&self, undo: Undo) {
        if let Some(toast) = self.undo_toast.take() {
            toast.dismiss();
        }
        let mut undos = self.undos.borrow_mut();
        undos.push(undo);
        let over = undos.len().saturating_sub(triage::KEPT);
        undos.drain(..over);
    }

    pub fn pop_undo(&self) -> Option<Undo> {
        if let Some(toast) = self.undo_toast.take() {
            toast.dismiss();
        }
        self.undos.borrow_mut().pop()
    }

    /// A toast with Undo, which takes back the last change, as Ctrl+Z does.
    pub fn toast_with_undo(&self, text: &str) {
        let toast = adw::Toast::builder().title(text).button_label("Undo").action_name("win.undo").priority(adw::ToastPriority::High).build();
        self.toasts.add_toast(toast.clone());
        self.undo_toast.replace(Some(toast));
    }

    /// The selection changed: one row opens, several say so, none leaves the pane empty; the triage commands follow.
    fn chosen(&self, rows: &[FeedRow], accounts: &[(usize, Arc<OpenAccount>, u64, Option<String>)]) {
        self.triage_follows(rows);
        match rows {
            [] => self.clear_reading(),
            [one] => {
                if let Some((account, open, place, name)) = accounts.get(one.account) {
                    let opening = Opening { account: Arc::clone(open), place: *place, row: one.row.clone(), account_name: name.clone() };
                    self.open_conversation(*account, opening);
                }
            }
            several => self.show_several(several),
        }
    }

    /// The triage commands as the rows selected allow: enabled with a selection, the menu's words turned around.
    fn triage_follows(&self, rows: &[FeedRow]) {
        let some = !rows.is_empty();
        for name in ["archive", "trash", "spam", "read", "star"] {
            self.enable(name, some);
        }
        self.enable("delete-forever", some && triage::deletes_forever(self.kind()));
        if let Some(reading) = &*self.reading.borrow() {
            let [read, star, spam] = triage::menu_words(rows, self.kind());
            reading.menu.remove_all();
            let marks = gio::Menu::new();
            marks.append(Some(read), Some("win.read"));
            marks.append(Some(star), Some("win.star"));
            marks.append(Some(spam), Some("win.spam"));
            reading.menu.append_section(None, &marks);
            if triage::deletes_forever(self.kind()) {
                let delete = gio::Menu::new();
                delete.append(Some("Delete Forever…"), Some("win.delete-forever"));
                reading.menu.append_section(None, &delete);
            }
        }
    }

    fn enable(&self, name: &str, enabled: bool) {
        if let Some(action) = self.window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
            action.set_enabled(enabled);
        }
    }

    /// The pane for several rows selected (DESIGN.md, "The list"): how many, the header bar's commands for all.
    fn show_several(&self, rows: &[FeedRow]) {
        let Some(reading) = self.reading.borrow().clone() else { return };
        self.showing.replace(None);
        self.conversation.replace(None);
        let threads = rows.iter().all(|row| row.row.conversation);
        let title = format!("{} {} Selected", rows.len(), if threads { "Conversations" } else { "Messages" });
        reading.title.set_title("");
        reading.page.set_title(&title);
        let page = adw::StatusPage::builder().icon_name("mail-read-symbolic").title(&title).build();
        reading.toolbar.set_content(Some(&page));
    }

    pub fn present(&self) {
        self.window.present();
    }

    pub fn window(&self) -> &adw::ApplicationWindow {
        &self.window
    }

    pub fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::new(text));
    }

    /// What the model has: the sign-in while no account is open, the mail otherwise, with a banner naming any account
    /// that must sign in again.
    pub fn show(&self, model: Rc<Model>) {
        self.model.replace(Some(Rc::clone(&model)));
        self.stop_following();
        let open = model.open_accounts();
        let closed = model.closed_accounts();
        self.list.replace(None);
        if open.is_empty() {
            self.set_page(&sign_in::page(self, Rc::clone(&model), &closed), None);
            return;
        }
        self.opened.replace(open);
        let window = self.clone();
        let sidebar = Sidebar::new(move |selected| window.open_list(selected, true));
        self.set_split(&sidebar, self.signed_out_banner(&model, &closed));
        self.follow_places(sidebar);
    }

    /// Ends what followed the mail shown before.
    fn stop_following(&self) {
        self.shown.set(self.shown.get() + 1);
        for task in self.following.borrow_mut().drain(..) {
            task.abort();
        }
    }

    /// Shows each account's places in the sidebar, and again each time they or their counts change.
    fn follow_places(&self, sidebar: Sidebar) {
        let (ring, rings) = async_channel::unbounded::<()>();
        let accounts: Vec<Arc<OpenAccount>> = self.opened.borrow().iter().map(|(_, open)| Arc::clone(open)).collect();
        for account in &accounts {
            let (account, ring) = (Arc::clone(account), ring.clone());
            let task = tasks::runtime().spawn(async move {
                let Ok(mut watch) = account.watch_places().await else { return };
                loop {
                    watch.next().await;
                    if ring.send(()).await.is_err() {
                        break;
                    }
                }
            });
            self.following.borrow_mut().push(task.abort_handle());
        }
        let _ = ring.try_send(());
        let names: Vec<String> = self.opened.borrow().iter().map(|(account, _)| label(account)).collect();
        let (window, shown) = (self.clone(), self.shown.get());
        glib::spawn_future_local(async move {
            while rings.recv().await.is_ok() {
                // Changes in a burst make one reading.
                while rings.try_recv().is_ok() {}
                let accounts = accounts.clone();
                let read = tasks::runtime().spawn(async move {
                    let mut all = Vec::new();
                    for account in &accounts {
                        all.push(account.places().await.map_err(|error| error.to_string())?);
                    }
                    Ok::<_, String>(all)
                });
                let Ok(read) = read.await else { break };
                if window.shown.get() != shown {
                    break;
                }
                match read {
                    Ok(places) => {
                        let named: Vec<(String, cera_core::places::Places)> = names.iter().cloned().zip(places).collect();
                        if let Some(first) = sidebar.show(&named) {
                            window.open_list(&first, false);
                        }
                    }
                    Err(problem) => window.toast(&format!("The mailboxes could not be read: {problem}")),
                }
            }
        });
    }

    /// Opens a sidebar row's list in the pane beside it; when the person chose it, shows the pane on a narrow window.
    fn open_list(&self, selected: &Selected, chosen: bool) {
        let Some(content) = self.content.borrow().clone() else { return };
        let opened = self.opened.borrow();
        // Rows name their account only where accounts mix: a merged place.
        let merged = selected.places.len() > 1;
        let mut places = Vec::new();
        let mut names = Vec::new();
        for &(account, place) in &selected.places {
            let Some((kept, open)) = opened.get(account) else { continue };
            places.push((Arc::clone(open), place));
            names.push(merged.then(|| label(kept)));
        }
        drop(opened);
        self.kind.set(selected.kind);
        content.title.set_title(&selected.title);
        content.title.set_subtitle(selected.subtitle.as_deref().unwrap_or_default());
        content.page.set_title(&selected.title);
        let window = self.clone();
        let accounts: Vec<(usize, Arc<OpenAccount>, u64, Option<String>)> = selected
            .places
            .iter()
            .zip(&places)
            .zip(&names)
            .map(|((&(account, _), (open, place)), name)| (account, Arc::clone(open), *place, name.clone()))
            .collect();
        let list = MessageList::new(self, places, names, selected.recipients, move |rows| window.chosen(rows, &accounts));
        content.toolbar.set_content(Some(list.widget()));
        self.list.replace(Some(list));
        self.clear_reading();
        self.triage_follows(&[]);
        if chosen {
            if let Some(overlay) = &*self.overlay.borrow()
                && overlay.is_collapsed()
            {
                overlay.set_show_sidebar(false);
            }
            if let Some(split) = &*self.split.borrow() {
                split.set_show_content(false);
            }
        }
    }

    /// Shows a row's conversation (or message) in the pane beside the list, unless it shows already.
    fn open_conversation(&self, account: usize, opening: Opening) {
        let key = (account, opening.row.id, opening.row.conversation);
        if *self.showing.borrow() == Some(key) {
            return;
        }
        let Some(reading) = self.reading.borrow().clone() else { return };
        self.showing.replace(Some(key));
        let subject = if opening.row.subject.is_empty() { "(No Subject)".to_owned() } else { opening.row.subject.clone() };
        reading.title.set_title(&subject);
        reading.page.set_title(&subject);
        let view = ConversationView::new(self, opening);
        reading.toolbar.set_content(Some(view.widget()));
        self.conversation.replace(Some(view));
        if let Some(split) = &*self.split.borrow() {
            split.set_show_content(true);
        }
    }

    /// The conversation's pane with nothing in it.
    fn clear_reading(&self) {
        self.showing.replace(None);
        self.conversation.replace(None);
        if let Some(reading) = &*self.reading.borrow() {
            reading.title.set_title("");
            reading.page.set_title("Message");
            let empty = adw::StatusPage::builder().icon_name("mail-read-symbolic").title("No Message Selected").build();
            reading.toolbar.set_content(Some(&empty));
        }
    }

    /// The sign-in for one more account, from the mail, with the way back to it.
    fn add_account(&self) {
        let Some(model) = self.model.borrow().clone() else { return };
        if model.open_accounts().is_empty() {
            return;
        }
        let page = sign_in::page(self, Rc::clone(&model), &[]);
        self.set_page(&page, Some(model));
    }

    /// The banner over the messages naming the accounts that must sign in again; none when every account is open.
    fn signed_out_banner(&self, model: &Rc<Model>, closed: &[(Account, String)]) -> Option<adw::Banner> {
        let names: Vec<String> = closed.iter().map(|(account, _)| shown_name(account)).collect();
        if names.is_empty() {
            return None;
        }
        let banner = adw::Banner::builder()
            .title(format!("{} must sign in again", names.join(", ")))
            .button_label("Sign In…")
            .revealed(true)
            .build();
        let (window, model, closed) = (self.clone(), Rc::clone(model), closed.to_vec());
        banner.connect_button_clicked(move |_| {
            let page = sign_in::page(&window, Rc::clone(&model), &closed);
            window.set_page(&page, Some(Rc::clone(&model)));
        });
        Some(banner)
    }

    /// The core would not open: the window says why, and that nothing was changed.
    pub fn cannot_open(&self, problem: &str) {
        let page = adw::StatusPage::builder()
            .icon_name("dialog-warning-symbolic")
            .title("Cera Could Not Start")
            .description(problem)
            .build();
        self.set_page(&page, None);
    }

    /// One page filling the window, under a header bar of its own; with a back button to the mail when `back` is
    /// given (a sign-in begun from the mail).
    fn set_page(&self, page: &impl IsA<gtk::Widget>, back: Option<Rc<Model>>) {
        let toolbar = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        if let Some(model) = back {
            let button = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text("Back").build();
            let window = self.clone();
            button.connect_clicked(move |_| window.show(Rc::clone(&model)));
            header.pack_start(&button);
        }
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(page));
        self.stop_following();
        self.content.replace(None);
        self.reading.replace(None);
        self.conversation.replace(None);
        self.showing.replace(None);
        self.overlay.replace(None);
        self.split.replace(None);
        self.toasts.set_child(Some(&toolbar));
    }

    fn set_split(&self, places: &Sidebar, banner: Option<adw::Banner>) {
        let menu = gio::Menu::new();
        menu.append(Some("Add Account…"), Some("win.add-account"));
        let about = gio::Menu::new();
        about.append(Some("About Cera"), Some("win.about"));
        menu.append_section(None, &about);
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .menu_model(&menu)
            .primary(true)
            .tooltip_text("Main Menu")
            .build();
        let sidebar_header = adw::HeaderBar::new();
        sidebar_header.pack_end(&menu_button);
        let sidebar_header_title = adw::WindowTitle::new("Cera Mail", "");
        sidebar_header.set_title_widget(Some(&sidebar_header_title));
        let sidebar_toolbar = adw::ToolbarView::new();
        sidebar_toolbar.add_top_bar(&sidebar_header);
        sidebar_toolbar.set_content(Some(places.widget()));

        let title = adw::WindowTitle::new("", "");
        let content_header = adw::HeaderBar::builder().title_widget(&title).build();
        // The places, when they overlay.
        let show_places = gtk::ToggleButton::builder().icon_name("sidebar-show-symbolic").tooltip_text("Show Mailboxes").build();
        content_header.pack_start(&show_places);
        let content_toolbar = adw::ToolbarView::new();
        content_toolbar.add_top_bar(&content_header);
        if let Some(banner) = banner {
            content_toolbar.add_top_bar(&banner);
        }
        content_toolbar.set_content(Some(&waiting("Loading…")));
        let content = adw::NavigationPage::builder().title("Mail").tag("messages").child(&content_toolbar).build();
        self.content.replace(Some(Content { toolbar: content_toolbar, title, page: content.clone() }));

        let reading_title = adw::WindowTitle::new("", "");
        let reading_header = adw::HeaderBar::builder().title_widget(&reading_title).build();
        // The conversation's commands (DESIGN.md, "The conversation", on GNOME): Archive and Trash, the rest in the
        // menu. Reply, Move to, Label As and Snooze come with the composer and the pickers.
        for (icon, tip, action) in
            [("package-x-generic-symbolic", "Archive", "win.archive"), ("user-trash-symbolic", "Move to Trash", "win.trash")]
        {
            let button = gtk::Button::builder().icon_name(icon).tooltip_text(tip).action_name(action).build();
            reading_header.pack_start(&button);
        }
        let reading_menu = gio::Menu::new();
        let reading_menu_button = gtk::MenuButton::builder()
            .icon_name("view-more-symbolic")
            .menu_model(&reading_menu)
            .tooltip_text("Message Menu")
            .build();
        reading_header.pack_end(&reading_menu_button);
        let reading_toolbar = adw::ToolbarView::new();
        reading_toolbar.add_top_bar(&reading_header);
        let reading = adw::NavigationPage::builder().title("Message").tag("message").child(&reading_toolbar).build();
        self.reading.replace(Some(Reading { toolbar: reading_toolbar, title: reading_title, page: reading.clone(), menu: reading_menu }));
        self.clear_reading();

        let split = adw::NavigationSplitView::builder()
            .sidebar(&content)
            .content(&reading)
            .min_sidebar_width(320.0)
            .max_sidebar_width(480.0)
            .sidebar_width_fraction(0.4)
            .build();
        let overlay = adw::OverlaySplitView::builder()
            .sidebar(&sidebar_toolbar)
            .content(&split)
            .min_sidebar_width(220.0)
            .max_sidebar_width(300.0)
            .build();
        overlay.bind_property("show-sidebar", &show_places, "active").bidirectional().sync_create().build();
        overlay.bind_property("collapsed", &show_places, "visible").sync_create().build();
        self.overlay.replace(Some(overlay.clone()));
        // Back to the list on a narrow window lets the row go: tapping the same row again opens it again, as a selected
        // row tapped once more would not.
        {
            let this = self.clone();
            split.connect_show_content_notify(move |split| {
                if split.is_collapsed() && !split.shows_content() {
                    this.showing.replace(None);
                    if let Some(list) = &*this.list.borrow() {
                        list.unselect();
                    }
                }
            });
        }
        self.split.replace(Some(split));
        self.fold(self.folded.get());
        self.toasts.set_child(Some(&overlay));
    }
}

/// A page saying Cera is at work, with a spinner.
pub fn waiting(title: &str) -> adw::StatusPage {
    adw::StatusPage::builder().title(title).paintable(&adw::SpinnerPaintable::new(None::<&gtk::Widget>)).build()
}

/// About Cera, with the non-affiliation notice (DESIGN.md, principle 10).
fn about(window: &adw::ApplicationWindow) {
    let dialog = adw::AboutDialog::builder()
        .application_name("Cera")
        .application_icon(cera_linux::APP_ID)
        .developer_name("Jakob Hviid")
        .version(env!("CARGO_PKG_VERSION"))
        .comments(cera_core::NOTICE)
        .license_type(gtk::License::Agpl30Only)
        .build();
    dialog.present(Some(window));
}

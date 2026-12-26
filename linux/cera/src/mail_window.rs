//! The Mail window: the places beside the messages, as GNOME's split view (Vox Nubis's frame: a sidebar of 280 to 380
//! points that folds away below 640sp), or the sign-in when no account is open.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::{Account, OpenAccount};
use gtk::{gio, glib};

use crate::message_list::MessageList;
use crate::model::{Model, shown_name};
use crate::sidebar::{Selected, Sidebar};
use crate::{sign_in, tasks};

/// The open accounts the mail shows, in the core's order: a sidebar row's account is its place here.
type Opened = Vec<(Account, Arc<OpenAccount>)>;

/// The pane beside the sidebar, where a place's list goes.
#[derive(Clone)]
struct Content {
    toolbar: adw::ToolbarView,
    title: adw::WindowTitle,
    page: adw::NavigationPage,
}

/// The window and what it shows; cloning it shares both.
#[derive(Clone)]
pub struct MailWindow {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    /// The list shown, kept so its feed stays open while it is; replacing it closes the old feed.
    list: Rc<RefCell<Option<MessageList>>>,
    /// The split view shown, which the window's one breakpoint folds.
    split: Rc<RefCell<Option<adw::NavigationSplitView>>>,
    /// The model last shown, for the window's actions.
    model: Rc<RefCell<Option<Rc<Model>>>>,
    /// The accounts shown, and the pane their lists go in.
    opened: Rc<RefCell<Opened>>,
    content: Rc<RefCell<Option<Content>>>,
    /// The tasks following each account's places, ended when the mail is shown anew.
    following: Rc<RefCell<Vec<tokio::task::AbortHandle>>>,
    /// Counts the times the mail was shown, so what followed an older showing stops.
    shown: Rc<Cell<u64>>,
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
            split: Rc::default(),
            model: Rc::default(),
            opened: Rc::default(),
            content: Rc::default(),
            following: Rc::default(),
            shown: Rc::default(),
        };
        let add_account = gio::ActionEntry::builder("add-account")
            .activate({
                let this = this.clone();
                move |_: &adw::ApplicationWindow, _, _| this.add_account()
            })
            .build();
        this.window.add_action_entries([add_account]);
        // One breakpoint for the window's life, folding whichever split view is shown: one added per split would pile
        // up as the window shows the mail again.
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 640sp").expect("a condition"));
        for (signal, collapsed) in [("apply", true), ("unapply", false)] {
            let split = Rc::clone(&this.split);
            narrow.connect_local(signal, false, move |_| {
                if let Some(split) = &*split.borrow() {
                    split.set_collapsed(collapsed);
                }
                None
            });
        }
        this.window.add_breakpoint(narrow);
        this.set_page(&waiting("Opening…"), None);
        this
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
        let names: Vec<String> = self.opened.borrow().iter().map(|(account, _)| shown_name(account)).collect();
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
        let several = opened.len() > 1;
        let mut places = Vec::new();
        let mut names = Vec::new();
        for &(account, place) in &selected.places {
            let Some((kept, open)) = opened.get(account) else { continue };
            places.push((Arc::clone(open), place));
            names.push(several.then(|| shown_name(kept)));
        }
        drop(opened);
        let merged = selected.places.len() > 1;
        content.title.set_title(&selected.title);
        content.title.set_subtitle(if merged { "All Accounts" } else { "" });
        content.page.set_title(&selected.title);
        let list = MessageList::new(self, places, names, selected.recipients);
        content.toolbar.set_content(Some(list.widget()));
        self.list.replace(Some(list));
        if chosen && let Some(split) = &*self.split.borrow() {
            split.set_show_content(true);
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
        self.split.replace(None);
        self.toasts.set_child(Some(&toolbar));
    }

    fn set_split(&self, places: &Sidebar, banner: Option<adw::Banner>) {
        let menu = gio::Menu::new();
        menu.append(Some("Add Account…"), Some("win.add-account"));
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .menu_model(&menu)
            .primary(true)
            .tooltip_text("Main Menu")
            .build();
        let sidebar_header = adw::HeaderBar::new();
        sidebar_header.pack_end(&menu_button);
        let sidebar_toolbar = adw::ToolbarView::new();
        sidebar_toolbar.add_top_bar(&sidebar_header);
        sidebar_toolbar.set_content(Some(places.widget()));
        let sidebar = adw::NavigationPage::builder().title("Cera Mail").tag("places").child(&sidebar_toolbar).build();

        let title = adw::WindowTitle::new("", "");
        let content_header = adw::HeaderBar::builder().title_widget(&title).build();
        let content_toolbar = adw::ToolbarView::new();
        content_toolbar.add_top_bar(&content_header);
        if let Some(banner) = banner {
            content_toolbar.add_top_bar(&banner);
        }
        content_toolbar.set_content(Some(&waiting("Loading…")));
        let content = adw::NavigationPage::builder().title("Mail").tag("messages").child(&content_toolbar).build();
        self.content.replace(Some(Content { toolbar: content_toolbar, title, page: content.clone() }));

        let split = adw::NavigationSplitView::builder()
            .sidebar(&sidebar)
            .content(&content)
            .min_sidebar_width(280.0)
            .max_sidebar_width(380.0)
            .build();
        // The content first when folded, as a window opened on its inbox shows the messages.
        split.set_show_content(true);
        split.set_collapsed(self.window.current_breakpoint().is_some());
        self.split.replace(Some(split.clone()));
        self.toasts.set_child(Some(&split));
    }
}

/// A page saying Cera is at work, with a spinner.
pub fn waiting(title: &str) -> adw::StatusPage {
    adw::StatusPage::builder().title(title).paintable(&adw::SpinnerPaintable::new(None::<&gtk::Widget>)).build()
}

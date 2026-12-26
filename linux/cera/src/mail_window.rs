//! The Mail window: the places beside the messages, as GNOME's split view (Vox Nubis's frame: a sidebar of 280 to 380
//! points that folds away below 640sp), or the sign-in when no account is open.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::core::Account;
use gtk::gio;

use crate::message_list::MessageList;
use crate::model::{Model, shown_name};
use crate::sign_in;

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
        let this = Self { window, toasts, list: Rc::default(), split: Rc::default(), model: Rc::default() };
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
        let open = model.open_accounts();
        let closed = model.closed_accounts();
        if open.is_empty() {
            self.list.replace(None);
            self.set_page(&sign_in::page(self, Rc::clone(&model), &closed), None);
            return;
        }
        let list = MessageList::new(self, &open);
        self.set_split(&list, self.signed_out_banner(&model, &closed));
        self.list.replace(Some(list));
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
        self.split.replace(None);
        self.toasts.set_child(Some(&toolbar));
    }

    fn set_split(&self, list: &MessageList, banner: Option<adw::Banner>) {
        let places = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        places.add_css_class("navigation-sidebar");
        let inbox = gtk::Box::builder().spacing(12).margin_start(6).margin_end(6).margin_top(6).margin_bottom(6).build();
        inbox.append(&gtk::Image::from_icon_name("mail-unread-symbolic"));
        inbox.append(&gtk::Label::builder().label("Inbox").xalign(0.0).hexpand(true).build());
        places.append(&inbox);
        places.select_row(places.row_at_index(0).as_ref());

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
        sidebar_toolbar.set_content(Some(&gtk::ScrolledWindow::builder().child(&places).vexpand(true).build()));
        let sidebar = adw::NavigationPage::builder().title("Cera Mail").tag("places").child(&sidebar_toolbar).build();

        let content_toolbar = adw::ToolbarView::new();
        content_toolbar.add_top_bar(&adw::HeaderBar::new());
        if let Some(banner) = banner {
            content_toolbar.add_top_bar(&banner);
        }
        content_toolbar.set_content(Some(list.widget()));
        let content = adw::NavigationPage::builder().title("Inbox").tag("messages").child(&content_toolbar).build();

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

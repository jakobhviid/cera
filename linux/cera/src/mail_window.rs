//! The Mail window: the places beside the messages, as GNOME's split view (Vox Nubis's frame: a sidebar of 280 to 380
//! points that folds away below 640sp), or the sign-in when no account is open.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;

use crate::message_list::MessageList;
use crate::model::Model;
use crate::sign_in;

/// The window and what it shows; cloning it shares both.
#[derive(Clone)]
pub struct MailWindow {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    /// The list shown, kept so its feed stays open while it is; replacing it closes the old feed.
    list: Rc<RefCell<Option<MessageList>>>,
}

impl MailWindow {
    /// The window's widget name, by which the application finds it open.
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
        let this = Self { window, toasts, list: Rc::default() };
        this.set_page(&waiting("Opening…"));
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

    /// What the model has: the sign-in while no account is open, the mail otherwise.
    pub fn show(&self, model: Rc<Model>) {
        let open = model.open_accounts();
        if open.is_empty() {
            let closed = model.closed_accounts();
            self.list.replace(None);
            self.set_page(&sign_in::page(self, model, &closed));
            return;
        }
        let list = MessageList::new(self, &open);
        self.set_split(&list);
        self.list.replace(Some(list));
    }

    /// The core would not open: the window says why, and that nothing was changed.
    pub fn cannot_open(&self, problem: &str) {
        let page = adw::StatusPage::builder()
            .icon_name("dialog-warning-symbolic")
            .title("Cera Could Not Start")
            .description(problem)
            .build();
        self.set_page(&page);
    }

    /// One page filling the window, under a header bar of its own.
    fn set_page(&self, page: &impl IsA<gtk::Widget>) {
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(page));
        self.toasts.set_child(Some(&toolbar));
    }

    fn set_split(&self, list: &MessageList) {
        let places = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        places.add_css_class("navigation-sidebar");
        let inbox = gtk::Box::builder().spacing(12).margin_start(6).margin_end(6).margin_top(6).margin_bottom(6).build();
        inbox.append(&gtk::Image::from_icon_name("mail-unread-symbolic"));
        inbox.append(&gtk::Label::builder().label("Inbox").xalign(0.0).hexpand(true).build());
        places.append(&inbox);
        places.select_row(places.row_at_index(0).as_ref());

        let sidebar_toolbar = adw::ToolbarView::new();
        sidebar_toolbar.add_top_bar(&adw::HeaderBar::new());
        sidebar_toolbar.set_content(Some(&gtk::ScrolledWindow::builder().child(&places).vexpand(true).build()));
        let sidebar = adw::NavigationPage::builder().title("Cera Mail").tag("places").child(&sidebar_toolbar).build();

        let content_toolbar = adw::ToolbarView::new();
        content_toolbar.add_top_bar(&adw::HeaderBar::new());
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
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 640sp").expect("a condition"));
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        self.window.add_breakpoint(narrow);
        self.toasts.set_child(Some(&split));
    }
}

/// A page saying Cera is at work, with a spinner.
pub fn waiting(title: &str) -> adw::StatusPage {
    adw::StatusPage::builder().title(title).paintable(&adw::SpinnerPaintable::new(None::<&gtk::Widget>)).build()
}

//! A message in a window of its own (DESIGN.md, "The Mail window"; Open in New Window, Ctrl+O): the conversation as the
//! reading pane shows it, with Reply, Reply All and Forward, in a window that stays while the Mail window moves on.
//! There may be several. A viewer is a `MailWindow` with one conversation and no list, so the conversation, its
//! replies and its message tools are the very ones the pane has; what needs a list (the triage commands, Go To, search)
//! is not in it, and stays disabled. It reads the store as the pane does and asks Proton for nothing more.

use adw::prelude::*;
use cera_core::windows::Kind as WindowKind;
use gtk::gio;

use super::{MailWindow, show_default_reply};
use crate::conversation::{ConversationView, Opening};
use crate::model::Model;
use std::rc::Rc;

/// What a viewer's window does without a list: the commands whose acts are the list's.
const NEEDS_LIST: [&str; 5] = ["go-to", "search", "filter", "clear-filter", "undo"];

impl MailWindow {
    /// Whether this is a viewer rather than the Mail window.
    pub fn is_viewer(&self) -> bool {
        self.viewing.get()
    }

    /// Open in New Window: the conversation shown, in a window of its own.
    pub fn open_in_new_window(&self) {
        if self.is_viewer() {
            return;
        }
        let (Some(model), Some((_, opening))) = (self.model.borrow().clone(), self.opening.borrow().clone()) else { return };
        crate::application::open_viewer(model, opening);
    }

    /// A viewer for the conversation `opening` names, over the accounts `model` has open. None when the account is not
    /// open (signed out since the row was listed).
    pub fn viewer(app: &adw::Application, model: &Rc<Model>, opening: Opening) -> Option<Self> {
        let this = Self::made(app, WindowKind::Viewer);
        this.viewing.set(true);
        this.model.replace(Some(Rc::clone(model)));
        this.opened.replace(model.open_accounts());
        let at = this.account_index(&opening.account)?;
        for name in NEEDS_LIST {
            if let Some(action) = this.window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(false);
            }
        }
        let subject = if opening.row.subject.trim().is_empty() { "(No Subject)".to_owned() } else { opening.row.subject.clone() };
        this.window.set_title(Some(&subject));
        let key = (at, opening.row.id, opening.row.conversation);

        let title = adw::WindowTitle::new(&subject, "");
        let header = adw::HeaderBar::builder().title_widget(&title).build();
        let reply = adw::SplitButton::new();
        show_default_reply(&reply, crate::settings::get().default_reply);
        header.pack_start(&reply);
        header.pack_end(&this.menu_button());

        this.showing.replace(Some(key));
        this.opening.replace(Some((at, opening.clone())));
        let view = ConversationView::new(&this, opening, false);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(view.widget()));
        this.conversation.replace(Some(view));
        this.toasts.set_child(Some(&toolbar));
        for name in ["reply", "reply-all", "forward", "forward-as-attachment"] {
            this.enable(name, true);
        }
        for name in crate::message_tools::ACTIONS {
            this.enable(name, true);
        }
        this.zoom_actions_follow();
        Some(this)
    }

    /// The viewer's "…" menu: the answers, the message's own tools, and the text size.
    fn menu_button(&self) -> gtk::MenuButton {
        let menu = gio::Menu::new();
        let answer = gio::Menu::new();
        answer.append(Some("Reply"), Some("win.reply"));
        answer.append(Some("Reply All"), Some("win.reply-all"));
        answer.append(Some("Forward"), Some("win.forward"));
        answer.append(Some("Forward as Attachment"), Some("win.forward-as-attachment"));
        menu.append_section(None, &answer);
        menu.append_section(None, &crate::message_tools::menu_section());
        let zoom = gio::Menu::new();
        let item = gio::MenuItem::new(None, None);
        item.set_attribute_value("custom", Some(&"message-zoom".to_variant()));
        zoom.append_item(&item);
        menu.append_section(None, &zoom);
        let button = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text("Message Menu").build();
        let this = self.clone();
        button.set_create_popup_func(move |button| {
            let (row, _) = this.zoom_row();
            let popover = gtk::PopoverMenu::from_model(Some(&menu));
            popover.add_child(&row, "message-zoom");
            button.set_popover(Some(&popover));
        });
        button
    }

    /// The viewer's conversation read again as it now reads (Preferences changed its order or its colours).
    pub(super) fn reopen_viewer(&self) {
        let (Some((_, opening)), Some(toolbar)) = (self.opening.borrow().clone(), self.toasts.child().and_downcast::<adw::ToolbarView>()) else { return };
        let view = ConversationView::new(self, opening, true);
        toolbar.set_content(Some(view.widget()));
        self.conversation.replace(Some(view));
    }

    /// The key of the account a viewer's conversation is in.
    pub fn viewed_account(&self) -> Option<String> {
        if !self.is_viewer() {
            return None;
        }
        self.opening.borrow().as_ref().map(|(_, opening)| opening.account.user_id.clone())
    }
}

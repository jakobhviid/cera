//! A message in a window of its own (DESIGN.md, "The Mail window", "Viewer windows"; Open in New Window, Ctrl+O): the
//! conversation as the reading pane shows it, in a window that stays while the Mail window moves on. There may be
//! several. A viewer is a `MailWindow` with one conversation and no list, so the conversation, its replies, its message
//! tools and its triage are the very ones the pane has, acting on the one message the window shows; what needs a list
//! (the steps between messages, the filter) is not in it. It reads the store as the pane does and asks Proton for nothing
//! more: a triage act from it costs what the same act costs in the Mail window.

use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::actions::{Kept, moved_words};
use cera_core::core::OpenAccount;
use cera_core::threads::Stored;
use cera_core::views::feed::FeedRow;
use cera_core::windows::Kind as WindowKind;
use gtk::{gio, glib};

use super::finding::Acting;
use super::{MailWindow, show_default_reply};
use crate::conversation::{ConversationView, Opening};
use crate::model::Model;
use crate::tasks;

/// What a viewer's window does without a list or a Mail window's places: the steps between messages, the filter and the
/// order, another window of Mail.
pub(super) const NEEDS_LIST: [&str; 17] = [
    "filter",
    "clear-filter",
    "next-message",
    "previous-message",
    "next-unread",
    "previous-unread",
    "show-unread",
    "show-starred",
    "show-attachments",
    "show-to-me",
    "sort-date",
    "sort-sender",
    "sort-subject",
    "sort-size",
    "sort-unread",
    "open-in-window",
    "new-viewer-window",
];

/// What a viewer knows of its message beyond the conversation shown: the row its commands act on as the store has it
/// now, the folders it was in when the window opened, and the notice of where it has gone since.
#[derive(Clone)]
pub struct Viewed {
    /// The row the commands act on: the conversation (or the message) as it was listed, its marks as the store has them.
    row: FeedRow,
    /// The place of the account it was listed in, which a conversation's acts name; the folder it is in after a move.
    place: u64,
    /// The folders it was in when opened, once read; and the place and folder kind it was opened in, to go back to when
    /// it is put back.
    home: Option<Vec<Kept>>,
    origin: (u64, Option<cera_core::places::Kind>),
    /// The store has deleted it: nothing can be done to it, and the pane says so.
    gone: bool,
    /// "This conversation is now in Archive.", while it is.
    banner: adw::Banner,
    /// The "…" menu, refilled as the message's marks change.
    menu: gio::Menu,
}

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
        // Undo, Go To, search and New Message, which wait for an account to be open.
        this.account_actions();
        for name in NEEDS_LIST {
            this.enable(name, false);
        }
        let subject = if opening.row.subject.trim().is_empty() { "(No Subject)".to_owned() } else { opening.row.subject.clone() };
        this.window.set_title(Some(&subject));
        let key = (at, opening.row.id, opening.row.conversation);

        let title = adw::WindowTitle::new(&subject, "");
        let header = adw::HeaderBar::builder().title_widget(&title).build();
        let reply = adw::SplitButton::new();
        show_default_reply(&reply, crate::settings::get().default_reply);
        header.pack_start(&reply);
        // The commands the conversation's header has (DESIGN.md, "The conversation"), over this one message.
        for (icon, command, title, action) in [
            ("cera-archive-symbolic", "archive", "Archive", "win.archive"),
            ("user-trash-symbolic", "trash", "Move to Trash", "win.trash"),
            ("folder-symbolic", "move-to", "Move to…", "win.move-to"),
            ("cera-tag-symbolic", "label-as", "Label As…", "win.label-as"),
            ("alarm-symbolic", "snooze", "Snooze…", "win.snooze"),
        ] {
            let tip = crate::tooltips::mail(command, title);
            header.pack_start(&gtk::Button::builder().icon_name(icon).tooltip_text(tip).action_name(action).build());
        }
        let menu = gio::Menu::new();
        header.pack_end(&this.menu_button(&menu));

        this.showing.replace(Some(key));
        this.opening.replace(Some((at, opening.clone())));
        let banner = adw::Banner::builder().revealed(false).build();
        let row = FeedRow { account: at, row: opening.row.clone(), found: None };
        this.viewed.replace(Some(Viewed { row, place: opening.place, home: None, origin: (opening.place, None), gone: false, banner: banner.clone(), menu }));
        let view = ConversationView::new(&this, opening.clone(), false);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.add_top_bar(&banner);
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
        this.viewer_follows();
        this.read_viewed(&opening);
        {
            let closing = this.clone();
            this.window.connect_close_request(move |_| {
                closing.stop_following();
                // The conversation goes with the window, and its web views with it.
                drop(closing.conversation.take());
                glib::Propagation::Proceed
            });
        }
        Some(this)
    }

    /// The viewer's "…" menu: the message's commands as the Mail window's conversation menu has them, with the answers,
    /// the message's own tools, and the text size; refilled as the marks change ([`Self::viewer_follows`]).
    fn menu_button(&self, menu: &gio::Menu) -> gtk::MenuButton {
        let button = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text("Message Menu").build();
        let (this, menu) = (self.clone(), menu.clone());
        button.set_create_popup_func(move |button| {
            let (row, _) = this.zoom_row();
            let popover = gtk::PopoverMenu::from_model(Some(&menu));
            popover.add_child(&row, "message-zoom");
            button.set_popover(Some(&popover));
        });
        button
    }

    /// The message's own marks, folders and places, from the store: the folders it is in (to say where it went), where
    /// it was listed (the folder the commands read as "here"), the places for Move to… and Label As…, and then each
    /// change of the store. All reads of the store; none asks Proton.
    fn read_viewed(&self, opening: &Opening) {
        let (account, id, conversation, place) = (Arc::clone(&opening.account), opening.row.id, opening.row.conversation, opening.place);
        let window = self.clone();
        tasks::run(
            async move {
                let places = account.places().await.ok();
                let kind = if place == 0 { None } else { account.kind_of(place).await.ok().flatten() };
                let kept = account.kept_in(conversation, id).await.ok().flatten().unwrap_or_default();
                (places, kind, kept)
            },
            move |(places, kind, kept)| {
                if let Some(places) = places {
                    let mut all = window.places.borrow_mut();
                    all.resize(window.opened.borrow().len(), cera_core::places::Places::default());
                    if let Some(at) = window.viewed.borrow().as_ref().map(|viewed| viewed.row.account) {
                        all[at] = places;
                    }
                }
                // Not listed in a place (found by a search): in the folder the store says, if it says one.
                let kind = kind.or_else(|| kept.first().map(|first| first.kind));
                window.kind.set(kind);
                if let Some(viewed) = window.viewed.borrow_mut().as_mut() {
                    viewed.home = Some(kept);
                    viewed.origin.1 = kind;
                }
                window.viewer_follows();
            },
        );
        // Each change of the store, read again: the marks, the folders, a deletion.
        let (ring, rings) = async_channel::unbounded::<()>();
        let account = Arc::clone(&opening.account);
        let task = tasks::runtime().spawn(async move {
            let Ok(mut watch) = account.watch_threads().await else { return };
            while watch.next().await {
                if ring.send(()).await.is_err() {
                    break;
                }
            }
        });
        self.following.borrow_mut().push(task.abort_handle());
        let (window, account, id, conversation) = (self.clone(), Arc::clone(&opening.account), opening.row.id, opening.row.conversation);
        glib::spawn_future_local(async move {
            while rings.recv().await.is_ok() {
                while rings.try_recv().is_ok() {}
                let reading = Arc::clone(&account);
                let read = tasks::runtime().spawn(async move {
                    let stored = reading.stored_thread(id, conversation).await;
                    let kept = reading.kept_in(conversation, id).await;
                    (stored, kept)
                });
                let Ok((stored, kept)) = read.await else { break };
                window.viewed_changed(stored.ok(), kept.ok().flatten());
            }
        });
    }

    /// The store changed: the marks of the message as it stands, the folders it is in now (the notice says where it
    /// went), or that it was deleted. The commands follow.
    fn viewed_changed(&self, stored: Option<Stored>, kept: Option<Vec<Kept>>) {
        let conversation = self.opening.borrow().as_ref().is_some_and(|(_, opening)| opening.row.conversation);
        {
            let mut viewed = self.viewed.borrow_mut();
            let Some(viewed) = viewed.as_mut() else { return };
            match stored {
                Some(Stored::Gone) => viewed.gone = true,
                Some(Stored::Messages(rows)) if !rows.is_empty() => {
                    viewed.gone = false;
                    viewed.row.row.unread = rows.iter().any(|message| message.unread);
                    viewed.row.row.starred = rows.iter().any(|message| message.starred);
                }
                _ => {}
            }
            // Where it went is told only against where it was, which is read once the window has opened.
            if let (Some(kept), Some(home)) = (kept, viewed.home.clone()) {
                match moved_words(conversation, &home, &kept) {
                    Some(words) => {
                        viewed.banner.set_title(&words);
                        viewed.banner.set_revealed(true);
                        // What the commands read as "here", and the place a conversation's acts name, are where it is now.
                        if let Some(now) = kept.iter().find(|folder| !home.iter().any(|was| was.id == folder.id)) {
                            viewed.place = now.id;
                            self.kind.set(Some(now.kind));
                        }
                    }
                    None if viewed.banner.is_revealed() => {
                        // Put back (Undo, or another device): it is where it was opened.
                        viewed.banner.set_revealed(false);
                        viewed.place = viewed.origin.0;
                        self.kind.set(viewed.origin.1);
                    }
                    None => {}
                }
            }
        }
        self.viewer_follows();
    }

    /// The commands and the menu as the message stands.
    fn viewer_follows(&self) {
        let rows = self.viewed_rows();
        self.triage_follows(&rows);
        if let Some(menu) = self.viewed.borrow().as_ref().map(|viewed| viewed.menu.clone()) {
            self.fill_triage_menu(&menu, &rows, false);
        }
    }

    /// The one row a viewer's commands act on, none once the message is deleted.
    pub(super) fn viewed_rows(&self) -> Vec<FeedRow> {
        match &*self.viewed.borrow() {
            Some(viewed) if !viewed.gone => vec![viewed.row.clone()],
            _ => Vec::new(),
        }
    }

    /// The rows the triage commands act on in a viewer: its message, with the open accounts as the places a group is
    /// looked up in, the message's own place for its account.
    pub(super) fn viewer_acting(&self) -> Option<Acting> {
        let rows = self.viewed_rows();
        let viewed = self.viewed.borrow().clone()?;
        if rows.is_empty() {
            return None;
        }
        let places = self
            .opened
            .borrow()
            .iter()
            .enumerate()
            .map(|(at, (_, open))| (Arc::clone(open), if at == viewed.row.account { viewed.place } else { 0 }))
            .collect::<Vec<(Arc<OpenAccount>, u64)>>();
        Some((rows, Rc::new(places)))
    }

    /// The viewer's conversation read again as it now reads (Preferences changed its order or its colours).
    pub(super) fn reopen_viewer(&self) {
        let (Some((_, opening)), Some(toolbar)) = (self.opening.borrow().clone(), self.toasts.child().and_downcast::<adw::ToolbarView>()) else { return };
        // The same reading once its messages have shown: nothing more is marked read.
        let view = ConversationView::new(self, opening, self.conversation_was_read());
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

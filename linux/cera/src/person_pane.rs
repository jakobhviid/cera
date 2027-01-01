//! The person pane (DESIGN.md, "The person pane"; `cera_core::person_pane` holds its widths and words): the sender of
//! the conversation shown, beside it at the window's end at full height. Its top is the person's card
//! (`crate::person_card`), then, where the message's lock has been read, the key their mail is kept with (the lock's
//! words and the key's fingerprint, `cera_core::lock`), then the person's actions, the core's one list
//! (`cera_core::one_list::person_actions`) as the popover on their name holds it.
//!
//! It is an `AdwOverlaySplitView`'s sidebar at the end of the list and the conversation, closed until shown by Ctrl+Alt+I
//! or Go To, kept per window (`cera_core::windows::Layout`). It has a place only at 1400sp and wider, where four panes fit;
//! narrower, the popover serves. It reads the store only and asks Proton nothing: the key is what the message's lock read
//! already (`crate::lock`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::lock::MessageLock;
use cera_core::mail::MessageRow;
use cera_core::person_pane as words;

use crate::mail_window::MailWindow;
use crate::person_card::{Facts, Whom};
use crate::person_popover::{self, Host};

/// The person shown, and what is known of them.
struct Shown {
    whom: Whom,
    account: Arc<OpenAccount>,
    row: MessageRow,
    /// What the stores say, read when the pane shows (or the person changes while it does).
    facts: Option<Facts>,
    /// The lock of a message from them, as its head read it.
    lock: Option<MessageLock>,
    /// Recent Mail and Upcoming Events with them, read from the stores (`cera_core::person_lists`); none until read.
    lists: Option<cera_core::person_lists::Lists>,
}

/// The pane's widgets and what it shows, one per Mail window.
pub struct PersonPane {
    split: adw::OverlaySplitView,
    header: adw::HeaderBar,
    body: gtk::Box,
    shown: RefCell<Option<Shown>>,
    /// Reading the stores for a person: an answer for an earlier person is let go.
    serial: Cell<u32>,
    /// The window, not the person, shows or hides it.
    placing: Cell<bool>,
    /// The watch of the stores the two lists read: a change there reads them again (`crate::person_lists::follow`).
    following: RefCell<Option<tokio::task::AbortHandle>>,
}

impl PersonPane {
    pub fn new() -> Rc<Self> {
        let split = adw::OverlaySplitView::builder()
            .sidebar_position(gtk::PackType::End)
            .min_sidebar_width(f64::from(words::WIDTH) - 40.0)
            .max_sidebar_width(f64::from(words::WIDTH))
            .show_sidebar(false)
            .enable_show_gesture(false)
            .enable_hide_gesture(false)
            .build();
        let header = adw::HeaderBar::builder().title_widget(&adw::WindowTitle::new(words::HEADING, "")).show_end_title_buttons(true).show_start_title_buttons(false).build();
        let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_bottom(12).margin_start(6).margin_end(6).build();
        let scrolled = gtk::ScrolledWindow::builder().child(&body).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
        scrolled.update_property(&[gtk::accessible::Property::Label(words::HEADING)]);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&scrolled));
        toolbar.add_css_class("cera-pane");
        split.set_sidebar(Some(&toolbar));
        let pane = Rc::new(Self { split, header, body, shown: RefCell::new(None), serial: Cell::new(0), placing: Cell::new(false), following: RefCell::new(None) });
        pane.say_nothing();
        pane
    }

    /// The split, which the window puts in its content's place around the list and the conversation.
    pub fn split(&self) -> &adw::OverlaySplitView {
        &self.split
    }

    /// The pane's header, whose end holds the window's buttons while the pane is shown.
    pub fn header(&self) -> &adw::HeaderBar {
        &self.header
    }

    /// The pane is in sight.
    pub fn is_shown(&self) -> bool {
        self.split.shows_sidebar()
    }

    /// Whether the window, not the person, is changing it.
    pub fn is_placing(&self) -> bool {
        self.placing.get()
    }

    /// Shows or hides the split's sidebar, as the window places it.
    pub fn place(&self, shown: bool) {
        self.placing.set(true);
        self.split.set_show_sidebar(shown);
        self.placing.set(false);
        // A hidden pane reads nothing: the watch of the stores starts again when it is shown (`refresh`).
        if !shown && let Some(old) = self.following.take() {
            old.abort();
        }
    }

    /// Nothing is chosen: the pane says how to see someone here.
    pub fn clear(&self) {
        self.serial.set(self.serial.get() + 1);
        self.shown.replace(None);
        self.say_nothing();
    }

    fn say_nothing(&self) {
        if let Some(old) = self.following.take() {
            old.abort();
        }
        while let Some(child) = self.body.first_child() {
            self.body.remove(&child);
        }
        self.body.append(&adw::StatusPage::builder().title(words::NOTHING).css_classes(["compact"]).vexpand(true).build());
    }

    /// The sender of the conversation shown: `row` of `account` (called `account_name` when several are open).
    pub fn show_person(self: &Rc<Self>, window: &MailWindow, account: &Arc<OpenAccount>, account_name: Option<String>, row: &MessageRow) {
        let whom = Whom { name: row.from_name.clone(), address: row.from.clone(), user_id: Some(account.user_id.clone()), account_name };
        let same = self.shown.borrow().as_ref().is_some_and(|shown| shown.row.id == row.id && shown.whom.address == whom.address);
        if same {
            return;
        }
        self.shown.replace(Some(Shown { whom, account: Arc::clone(account), row: row.clone(), facts: None, lock: None, lists: None }));
        self.serial.set(self.serial.get() + 1);
        if self.is_shown() {
            self.refresh(window);
        }
    }

    /// The pane is shown, or the person changed while it was: the stores are read for them, then it is drawn.
    pub fn refresh(self: &Rc<Self>, window: &MailWindow) {
        let Some((whom, serial)) = self.shown.borrow().as_ref().map(|shown| (shown.whom.clone(), self.serial.get())) else {
            self.say_nothing();
            return;
        };
        // The lists follow the stores while this person is shown: mail that came, an event that arrived.
        let (weak, watched) = (Rc::downgrade(self), window.clone());
        let watch = crate::person_lists::follow(crate::person_lists::labelled(&window.opened()), move || {
            let Some(pane) = weak.upgrade() else { return false };
            pane.relist(&watched);
            true
        });
        if let Some(old) = self.following.replace(Some(watch)) {
            old.abort();
        }
        let (pane, window) = (Rc::clone(self), window.clone());
        let host = Host::Mail(Box::new(window.clone()));
        let again = whom.clone();
        // The two lists from every open account's store, drawn when they come (the card above them first).
        let (listing, listed) = (Rc::clone(self), window.clone());
        let address = whom.address.clone();
        crate::person_lists::read(vec![whom.address.clone()], move |lists| {
            if listing.serial.get() != serial {
                return;
            }
            if let Some(shown) = listing.shown.borrow_mut().as_mut()
                && shown.whom.address == address
            {
                shown.lists = Some(lists);
            }
            listing.draw(&listed);
        });
        person_popover::read_facts(&host, &whom, move |facts| {
            if pane.serial.get() != serial {
                return;
            }
            if let Some(shown) = pane.shown.borrow_mut().as_mut()
                && shown.whom.address == again.address
            {
                shown.facts = Some(facts);
            }
            pane.draw(&window);
        });
    }

    /// A store the lists read changed: they are read again and drawn only if they differ from what is shown.
    fn relist(self: &Rc<Self>, window: &MailWindow) {
        let Some((address, serial)) = self.shown.borrow().as_ref().map(|shown| (shown.whom.address.clone(), self.serial.get())) else { return };
        let (pane, window) = (Rc::clone(self), window.clone());
        let again = address.clone();
        crate::person_lists::read(vec![address], move |lists| {
            if pane.serial.get() != serial {
                return;
            }
            let changed = match pane.shown.borrow_mut().as_mut() {
                Some(shown) if shown.whom.address == again && shown.lists.as_ref() != Some(&lists) => {
                    shown.lists = Some(lists);
                    true
                }
                _ => false,
            };
            if changed {
                pane.draw(&window);
            }
        });
    }

    /// A message's lock was read (its head follows its body): kept for the person where it is theirs, and drawn if shown.
    pub fn show_lock(self: &Rc<Self>, window: &MailWindow, read: &MessageLock) {
        let theirs = self
            .shown
            .borrow()
            .as_ref()
            .is_some_and(|shown| cera_core::mail::canonical(&shown.whom.address) == cera_core::mail::canonical(&read.sender));
        if !theirs {
            return;
        }
        if let Some(shown) = self.shown.borrow_mut().as_mut() {
            shown.lock = Some(read.clone());
        }
        if self.is_shown() {
            self.draw(window);
        }
    }

    /// The pane's content from what is known: the card, the key, the actions.
    fn draw(self: &Rc<Self>, window: &MailWindow) {
        let shown = self.shown.borrow();
        let Some(shown) = shown.as_ref() else {
            self.say_nothing();
            return;
        };
        while let Some(child) = self.body.first_child() {
            self.body.remove(&child);
        }
        let facts = shown.facts.clone().unwrap_or_default();
        let card = crate::person_card::card(&shown.whom);
        card.fill(&facts);
        self.body.append(&card.widget);
        if let Some(lock) = &shown.lock {
            self.body.append(&key_section(lock));
        }
        let host = Host::Mail(Box::new(window.clone()));
        let (acting, whom, met) = (host, shown.whom.clone(), (Arc::clone(&shown.account), shown.row.clone()));
        // Recent Mail and Upcoming Events, the same lists as the contact card's (`crate::person_lists`); Show All Mail is
        // the person's Show Mail, as the popover has it.
        if let Some(lists) = &shown.lists {
            let show_all: Rc<dyn Fn()> = {
                let (host, whom, met, anchor) = (Host::Mail(Box::new(window.clone())), whom.clone(), met.clone(), self.body.downgrade());
                Rc::new(move || {
                    if let Some(anchor) = anchor.upgrade() {
                        person_popover::act_in(&host, anchor.upcast_ref(), "act:show-mail", &whom, Some(met.clone()));
                    }
                })
            };
            for section in lists.sections(true) {
                let widget = crate::person_lists::section(&section, Some(&show_all));
                widget.set_margin_start(6);
                widget.set_margin_end(6);
                self.body.append(&widget);
            }
        }
        let list = person_popover::actions(&shown.whom, facts.in_contacts(), {
            let (whom, anchor) = (whom, self.body.downgrade());
            move |id| {
                if let Some(anchor) = anchor.upgrade() {
                    person_popover::act_in(&acting, anchor.upcast_ref(), id, &whom, Some(met.clone()));
                }
            }
        });
        self.body.append(&list);
    }
}

/// The key section: the lock's words, what they mean, and the sender's key with its fingerprint, as the lock's popover
/// says them (without its Trust This Key, which stays on the lock).
fn key_section(read: &MessageLock) -> gtk::Widget {
    let said = read.popover();
    let section = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).margin_start(6).margin_end(6).build();
    section.append(&gtk::Label::builder().label(words::ENCRYPTION).xalign(0.0).css_classes(["caption-heading", "dimmed"]).build());
    section.append(&gtk::Label::builder().label(said.title.as_str()).wrap(true).xalign(0.0).build());
    if let Some(detail) = said.detail {
        section.append(&gtk::Label::builder().label(detail).wrap(true).xalign(0.0).css_classes(["dimmed", "caption"]).build());
    }
    if let Some((heading, fingerprint)) = &said.fingerprint {
        section.append(&gtk::Label::builder().label(*heading).xalign(0.0).margin_top(6).css_classes(["caption-heading", "dimmed"]).build());
        section.append(&gtk::Label::builder().label(fingerprint.as_str()).wrap(true).xalign(0.0).selectable(true).focusable(false).max_width_chars(30).css_classes(["monospace"]).build());
        if let Some(trusted) = said.trusted {
            section.append(&gtk::Label::builder().label(trusted).xalign(0.0).css_classes(["caption", "dimmed"]).build());
        }
    }
    section.upcast()
}

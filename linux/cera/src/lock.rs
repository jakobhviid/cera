//! The lock and the Proton badge in a message's head (DESIGN.md, "The conversation", "A message's head"): how the message
//! came here, in the core's words (`cera_core::lock`), with Proton's colours kept so a Proton user recognises them. The
//! lock's popover shows the sender's key fingerprint and, for a sender of PGP whose key is not yet pinned, Trust This Key,
//! which pins the key in the sender's contact; its toast has Undo.
//!
//! The lock is read once the message's body shows (the SDK builds it from the body's headers and a check of its
//! signature against the sender's keys): nothing is fetched for a message that is folded.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::lock::{Glyph, MessageLock, Tone};

use crate::mail_window::MailWindow;
use crate::tasks;

/// A message's lock button and badge, both hidden until [`Lock::follow`] has read them.
#[derive(Clone)]
pub struct Lock {
    pub button: gtk::MenuButton,
    /// "Proton", beside the sender, for verified mail from Proton.
    pub badge: gtk::Label,
    icon: gtk::Image,
    popover: gtk::Popover,
    /// Read once, for the first body shown (and again after a key is trusted).
    started: Rc<Cell<bool>>,
    shown: Rc<RefCell<Option<MessageLock>>>,
}

impl Lock {
    pub fn new() -> Self {
        let icon = gtk::Image::from_icon_name("channel-secure-symbolic");
        let popover = gtk::Popover::new();
        let button = gtk::MenuButton::builder().child(&icon).popover(&popover).valign(gtk::Align::Center).visible(false).build();
        button.add_css_class("flat");
        let badge = gtk::Label::builder()
            .label(cera_core::lock::PROTON_BADGE)
            .css_classes(["cera-chip", "caption"])
            .valign(gtk::Align::Center)
            .visible(false)
            .tooltip_text(cera_core::lock::PROTON_BADGE_SAID)
            .build();
        badge.update_property(&[gtk::accessible::Property::Label(cera_core::lock::PROTON_BADGE_SAID)]);
        Self { button, badge, icon, popover, started: Rc::default(), shown: Rc::default() }
    }

    /// Reads message `id`'s lock and badge, from the store and the SDK's check of the signature; the first call does,
    /// later ones do nothing.
    pub fn follow(&self, window: &MailWindow, account: &Arc<OpenAccount>, id: u64) {
        if self.started.replace(true) {
            return;
        }
        self.read(window, account, id);
    }

    fn read(&self, window: &MailWindow, account: &Arc<OpenAccount>, id: u64) {
        let (lock, window, held) = (self.clone(), window.clone(), Arc::clone(account));
        let asked = Arc::clone(account);
        tasks::run(async move { asked.message_lock(id).await }, move |read| {
            // A lock that cannot be read says nothing (the body's own notice says what is wrong), and is read again with
            // the next body shown.
            match read {
                Ok(read) => lock.show(&window, &held, id, &read),
                Err(_) => lock.started.set(false),
            }
        });
    }

    /// Puts `read` on the button, the badge and the popover.
    fn show(&self, window: &MailWindow, account: &Arc<OpenAccount>, id: u64, read: &MessageLock) {
        self.icon.set_icon_name(Some(match read.lock.glyph {
            Glyph::OpenPen | Glyph::OpenTick => "cera-lock-open-symbolic",
            Glyph::ClosedWarning | Glyph::OpenWarning => "dialog-warning-symbolic",
            Glyph::Closed | Glyph::ClosedTick | Glyph::ClosedPen => "channel-secure-symbolic",
        }));
        for class in ["success", "accent", "dimmed"] {
            self.icon.remove_css_class(class);
        }
        self.icon.add_css_class(match read.lock.tone {
            Tone::Green => "success",
            Tone::Blue => "accent",
            Tone::Plain => "dimmed",
        });
        let words = read.lock.words();
        self.button.set_tooltip_text(Some(&words));
        self.button.update_property(&[gtk::accessible::Property::Label(&read.spoken())]);
        self.badge.set_visible(read.proton_badge);
        self.popover.set_child(Some(&self.content(window, account, id, read)));
        self.shown.replace(Some(read.clone()));
        self.button.set_visible(true);
        window.person_lock(read);
    }

    /// The popover: the lock's words, what they mean, the sender's key and, where it is offered, Trust This Key.
    fn content(&self, window: &MailWindow, account: &Arc<OpenAccount>, id: u64, read: &MessageLock) -> gtk::Widget {
        let said = read.popover();
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).width_request(320).build();
        let title = gtk::Label::builder().label(said.title.as_str()).wrap(true).xalign(0.0).build();
        title.add_css_class("heading");
        column.append(&title);
        if let Some(detail) = said.detail {
            column.append(&gtk::Label::builder().label(detail).wrap(true).xalign(0.0).max_width_chars(40).css_classes(["dimmed"]).build());
        }
        if let Some((heading, fingerprint)) = &said.fingerprint {
            let key = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).build();
            key.append(&gtk::Label::builder().label(*heading).xalign(0.0).css_classes(["caption-heading", "dimmed"]).build());
            let print = gtk::Label::builder().label(fingerprint.as_str()).wrap(true).xalign(0.0).selectable(true).focusable(false).max_width_chars(30).css_classes(["monospace"]).build();
            key.append(&print);
            if let Some(trusted) = said.trusted {
                key.append(&gtk::Label::builder().label(trusted).xalign(0.0).css_classes(["caption", "dimmed"]).build());
            }
            column.append(&key);
        }
        if let Some(label) = said.trust {
            let trust = gtk::Button::builder().label(label).halign(gtk::Align::Start).build();
            trust.add_css_class("pill");
            let (lock, window, account, popover) = (self.clone(), window.clone(), Arc::clone(account), self.popover.downgrade());
            trust.connect_clicked(move |button| {
                button.set_sensitive(false);
                if let Some(popover) = popover.upgrade() {
                    popover.popdown();
                }
                lock.trust(&window, &account, id);
            });
            column.append(&trust);
        }
        column.upcast()
    }

    /// Trust This Key: the sender's key found and pinned in their contact; the toast says so and Undo takes it back.
    fn trust(&self, window: &MailWindow, account: &Arc<OpenAccount>, id: u64) {
        let (lock, window, held) = (self.clone(), window.clone(), Arc::clone(account));
        let asked = Arc::clone(account);
        window.toast(cera_core::lock::LOOKING);
        tasks::run(async move { asked.trust_sender_key(id).await }, move |trusted| match trusted {
            Ok(trusted) => {
                let (undo_window, undo_account, undo_lock, undone) = (window.clone(), Arc::clone(&held), lock.clone(), trusted.clone());
                window.toast_with(&cera_core::lock::trusted_words(&trusted.address), cera_core::lock::UNDO, move || {
                    let (window, account, lock, trusted) = (undo_window.clone(), Arc::clone(&undo_account), undo_lock.clone(), undone.clone());
                    let again = Arc::clone(&account);
                    tasks::run(async move { again.untrust_sender_key(&trusted).await }, move |taken| match taken {
                        Ok(()) => {
                            window.toast(cera_core::lock::UNTRUSTED);
                            lock.read(&window, &account, id);
                        }
                        Err(error) => window.toast(&format!("Could not take the key back: {error}")),
                    });
                });
                lock.read(&window, &held, id);
            }
            Err(error) => window.toast(&format!("Could not trust the key: {error}")),
        });
    }
}

impl Default for Lock {
    fn default() -> Self {
        Self::new()
    }
}

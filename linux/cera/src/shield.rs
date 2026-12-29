//! The shield in a message's head (DESIGN.md, "The conversation"): what Proton's protection did to the message, the
//! trackers blocked in its pictures and the links cleaned of tracking, with their number beside it, as Proton's web
//! app shows it (`PrivacyDropdown`). Its popover says it in Proton's words and lists them; with Block Email Trackers
//! off, it says so and offers the setting.
//!
//! What it shows is read from the store (`cera_core::privacy`), where the SDK writes it as the body opens, and followed
//! there while the button lives: nothing is asked of Proton.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::privacy::Privacy;
use gtk::glib;

use crate::tasks;

/// A message's shield: hidden until [`Shield::follow`] has read what the protection did.
#[derive(Clone)]
pub struct Shield {
    pub button: gtk::MenuButton,
    icon: gtk::Image,
    count: gtk::Label,
    popover: gtk::Popover,
    /// Started once, for the first body shown; stopped when the button goes.
    following: Rc<RefCell<Option<tokio::task::AbortHandle>>>,
}

impl Shield {
    pub fn new() -> Self {
        let icon = gtk::Image::from_icon_name(SHIELD);
        let count = gtk::Label::builder().visible(false).build();
        count.add_css_class("caption-heading");
        count.add_css_class("numeric");
        let inside = gtk::Box::builder().spacing(2).build();
        inside.append(&icon);
        inside.append(&count);
        let popover = gtk::Popover::new();
        let button = gtk::MenuButton::builder().child(&inside).popover(&popover).valign(gtk::Align::Center).visible(false).build();
        button.add_css_class("flat");
        let following: Rc<RefCell<Option<tokio::task::AbortHandle>>> = Rc::default();
        {
            let following = Rc::clone(&following);
            button.connect_destroy(move |_| {
                if let Some(task) = following.borrow_mut().take() {
                    task.abort();
                }
            });
        }
        Self { button, icon, count, popover, following }
    }

    /// Reads what the protection did to message `id` and follows the store for what it finds later (the tracker
    /// service writes as the body opens); the first call starts it, later ones do nothing.
    pub fn follow(&self, account: &Arc<OpenAccount>, id: u64) {
        if self.following.borrow().is_some() {
            return;
        }
        let (send, heard) = async_channel::bounded::<Privacy>(1);
        let user_id = account.user_id.clone();
        let account = Arc::clone(account);
        let task = tasks::runtime().spawn(async move {
            let Ok((first, mut changed)) = account.watch_privacy(id).await else { return };
            let mut last = first.clone();
            if send.send(first).await.is_err() {
                return;
            }
            while changed.next().await.is_some() {
                let Ok(now) = account.privacy(id).await else { continue };
                // The watch rings for every message's change: only this one's is told.
                if now != last {
                    last = now.clone();
                    if send.send(now).await.is_err() {
                        return;
                    }
                }
            }
        });
        self.following.replace(Some(task.abort_handle()));
        let shield = glib::WeakRef::new();
        shield.set(Some(&self.button));
        let (icon, count, popover) = (self.icon.downgrade(), self.count.downgrade(), self.popover.downgrade());
        glib::spawn_future_local(async move {
            while let Ok(privacy) = heard.recv().await {
                let (Some(button), Some(icon), Some(count), Some(popover)) = (shield.upgrade(), icon.upgrade(), count.upgrade(), popover.upgrade()) else {
                    return;
                };
                show(&button, &icon, &count, &popover, &privacy, &user_id);
            }
        });
    }

    /// Opens the popover (the "…" menu's and Go To's Show Trackers and Cleaned Links), when there is something to show.
    pub fn popup(&self) {
        if self.button.is_visible() {
            self.button.popup();
        }
    }
}

/// The shield while the protection is on, and while it is off.
const SHIELD: &str = "cera-shield-symbolic";
const SHIELD_OFF: &str = "cera-shield-off-symbolic";

/// Puts `privacy` on the button and in its popover.
fn show(button: &gtk::MenuButton, icon: &gtk::Image, count: &gtk::Label, popover: &gtk::Popover, privacy: &Privacy, user_id: &str) {
    icon.set_icon_name(Some(if privacy.protected { SHIELD } else { SHIELD_OFF }));
    let number = privacy.count();
    count.set_label(&if number > 99 { "99+".to_owned() } else { number.to_string() });
    count.set_visible(number > 0);
    let tooltip = privacy.title();
    button.set_tooltip_text(Some(&tooltip));
    button.update_property(&[gtk::accessible::Property::Label(&format!("Tracker protection: {tooltip}"))]);
    if privacy.protected && number > 0 {
        button.add_css_class("accent");
    } else {
        button.remove_css_class("accent");
    }
    popover.set_child(Some(&popover_content(privacy, popover, user_id)));
    button.set_visible(true);
}

/// The popover's content: the title and Proton's words, then the trackers and the links, each a row that unfolds to
/// list them; with the protection off, the way to Block Email Trackers in Preferences.
fn popover_content(privacy: &Privacy, popover: &gtk::Popover, user_id: &str) -> gtk::Widget {
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).width_request(320).build();
    let title = gtk::Label::builder().label(privacy.title()).wrap(true).xalign(0.0).build();
    title.add_css_class("heading");
    column.append(&title);
    if let Some(words) = privacy.description() {
        let words = gtk::Label::builder().label(words).wrap(true).xalign(0.0).max_width_chars(40).build();
        words.add_css_class("dimmed");
        column.append(&words);
    }
    if !privacy.protected {
        let turn_on = gtk::Button::builder().label("Block Email Trackers…").halign(gtk::Align::Start).build();
        turn_on.add_css_class("pill");
        let (popover, user_id) = (popover.downgrade(), user_id.to_owned());
        turn_on.connect_clicked(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            crate::preferences::show_row(cera_core::settings_rows::SettingId::BlockTrackers, Some(user_id.clone()));
        });
        column.append(&turn_on);
        return column.upcast();
    }
    if privacy.count() == 0 {
        return column.upcast();
    }
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.add_css_class("boxed-list");
    if !privacy.trackers.is_empty() {
        let row = adw::ExpanderRow::builder().title(privacy.trackers_words()).build();
        for tracker in &privacy.trackers {
            let found = adw::ActionRow::builder().title(glib::markup_escape_text(&tracker.name)).subtitle(glib::markup_escape_text(&tracker.addresses.join("\n"))).subtitle_selectable(true).build();
            row.add_row(&found);
        }
        list.append(&row);
    }
    if !privacy.links.is_empty() {
        let row = adw::ExpanderRow::builder().title(privacy.links_words()).build();
        for link in &privacy.links {
            let cleaned = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&link.cleaned))
                .subtitle(glib::markup_escape_text(&format!("Was {}", link.original)))
                .title_selectable(true)
                .subtitle_selectable(true)
                .build();
            let copy = gtk::Button::builder().icon_name("edit-copy-symbolic").valign(gtk::Align::Center).tooltip_text("Copy Cleaned Link").build();
            copy.add_css_class("flat");
            let address = link.cleaned.clone();
            copy.connect_clicked(move |button| button.clipboard().set_text(&address));
            cleaned.add_suffix(&copy);
            row.add_row(&cleaned);
        }
        list.append(&row);
    }
    column.append(&list);
    column.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_core::privacy::{CleanedLink, Tracker};

    /// The shield shows once read, its number the trackers and links together, filled while the protection is on.
    #[test]
    fn the_shield_shows_what_the_protection_did() {
        crate::gtk_test::run("the_shield_shows_what_the_protection_did", || {
            let shield = Shield::new();
            assert!(!shield.button.is_visible(), "hidden until read");
            let privacy = Privacy {
                protected: true,
                checked: true,
                trackers: vec![Tracker { name: "Mailchimp".into(), addresses: vec!["https://a.example/p.gif".into()] }],
                links: vec![CleanedLink { original: "https://b.example/?utm_source=x".into(), cleaned: "https://b.example/".into() }],
            };
            show(&shield.button, &shield.icon, &shield.count, &shield.popover, &privacy, "user");
            assert!(shield.button.is_visible());
            assert_eq!(shield.count.label(), "2");
            assert_eq!(shield.icon.icon_name().as_deref(), Some(SHIELD));
            assert_eq!(shield.button.tooltip_text().as_deref(), Some("We protected you from 2 trackers"));
            show(&shield.button, &shield.icon, &shield.count, &shield.popover, &Privacy::default(), "user");
            assert!(!shield.count.is_visible(), "no number at none");
            assert_eq!(shield.icon.icon_name().as_deref(), Some(SHIELD_OFF), "the protection off: the empty shield");
        });
    }
}

//! The card (DESIGN.md, "The Contacts window"): the picture, the name and organisation, the actions, then the
//! fields, each row with Copy and its own action (an address: New Message). Read-only in this part: Edit comes with the
//! window's editing. It is drawn from what the core read of the card (`cera_core::contacts::ContactCard`), so a card
//! is drawn again whenever the list is read again and the person's card changed.

use std::rc::Rc;

use adw::prelude::*;
use cera_core::contacts::{Birthday, ContactCard, ContactPicture, Entry};
use gtk::gdk;

/// What a row's buttons do with the address or number they hold.
pub struct Actions {
    pub copy: Rc<dyn Fn(&str)>,
    pub write_to: Rc<dyn Fn(&str)>,
}

/// The card's page: an empty state, or one card.
pub struct Card {
    stack: gtk::Stack,
    body: gtk::Box,
    status: adw::StatusPage,
    scrolled: gtk::ScrolledWindow,
}

impl Card {
    pub fn new() -> Self {
        let status = adw::StatusPage::builder().icon_name("avatar-default-symbolic").title("No Contact Selected").build();
        let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).margin_top(24).margin_bottom(24).build();
        let clamp = adw::Clamp::builder().maximum_size(520).tightening_threshold(400).margin_start(12).margin_end(12).child(&body).build();
        let scrolled = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&clamp).build();
        let stack = gtk::Stack::new();
        stack.add_named(&status, Some("none"));
        stack.add_named(&scrolled, Some("card"));
        Self { stack, body, status, scrolled }
    }

    pub fn widget(&self) -> &gtk::Stack {
        &self.stack
    }

    /// Nothing selected: `description` says what the list holds ("12 contacts").
    pub fn show_none(&self, description: &str) {
        self.status.set_description(Some(description));
        self.stack.set_visible_child_name("none");
    }

    /// The card of `entry` as the core read it (`card` is none while it is being read, which draws the name alone),
    /// with the groups its addresses are in and the picture the list had.
    pub fn show(&self, entry: &Entry, card: Option<&ContactCard>, groups: &[String], actions: &Actions) {
        while let Some(child) = self.body.first_child() {
            self.body.remove(&child);
        }
        self.stack.set_visible_child_name("card");
        let name = card.map(|card| card.name.clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| entry.title(cera_core::contacts::Style::FirstLast));
        let avatar = adw::Avatar::builder().size(96).text(&name).show_initials(true).halign(gtk::Align::Center).build();
        if let Some(texture) = card.and_then(|card| card.picture.as_ref()).and_then(texture_of) {
            avatar.set_custom_image(Some(&texture));
        }
        self.body.append(&avatar);
        let head = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).build();
        head.append(&gtk::Label::builder().label(&name).css_classes(["title-1"]).wrap(true).justify(gtk::Justification::Center).selectable(true).build());
        if let Some(organization) = card.and_then(|card| card.organizations.first()) {
            head.append(&gtk::Label::builder().label(organization).css_classes(["dimmed"]).wrap(true).justify(gtk::Justification::Center).build());
        }
        if let Some(whose) = &entry.whose {
            head.append(&gtk::Label::builder().label(whose).css_classes(["caption", "dimmed"]).build());
        }
        self.body.append(&head);

        // The card's own actions, which are the window's (`win.…`, the commands' places beside Go To).
        let buttons = adw::WrapBox::builder().child_spacing(8).line_spacing(8).align(0.5).justify_last_line(false).build();
        for (action, label, icon, suggested) in [
            ("win.new-message-to", "New Message", "mail-message-new-symbolic", true),
            ("win.show-mail-with", "Show Mail", "mail-unread-symbolic", false),
            ("win.copy-address", "Copy Address", "edit-copy-symbolic", false),
        ] {
            let content = adw::ButtonContent::builder().icon_name(icon).label(label).build();
            let button = gtk::Button::builder().child(&content).action_name(action).css_classes(if suggested { vec!["pill", "suggested-action"] } else { vec!["pill"] }).build();
            buttons.append(&button);
        }
        self.body.append(&buttons);

        let Some(card) = card else {
            // Read in a moment: the addresses the list knows are shown meanwhile.
            self.group("Email", entry.emails.iter().map(|address| address_row(address, actions)).collect());
            return;
        };
        self.group("Email", card.emails.iter().map(|address| address_row(address, actions)).collect());
        self.group("Phone", card.phones.iter().map(|number| copy_row(number, "Phone", actions)).collect());
        self.group("Address", card.addresses.iter().filter(|address| !address.is_empty()).map(|address| copy_row(&address.line(), "Address", actions)).collect());
        if let Some(birthday) = &card.birthday {
            self.group("Birthday", vec![plain_row(&birthday_text(birthday), "Birthday")]);
        }
        if !groups.is_empty() {
            self.group("Groups", groups.iter().map(|group| plain_row(group, "Group")).collect());
        }
        if !card.notes.is_empty() {
            let notes = gtk::Label::builder().label(card.notes.join("\n\n")).wrap(true).xalign(0.0).selectable(true).margin_top(8).margin_bottom(8).margin_start(12).margin_end(12).build();
            let frame = gtk::Box::builder().css_classes(["card"]).build();
            frame.append(&notes);
            self.heading("Notes");
            self.body.append(&frame);
        }
        let adjustment = self.scrolled.vadjustment();
        adjustment.set_value(0.0);
    }

    fn heading(&self, title: &str) {
        self.body.append(&gtk::Label::builder().label(title).xalign(0.0).css_classes(["heading"]).build());
    }

    fn group(&self, title: &str, rows: Vec<adw::ActionRow>) {
        if rows.is_empty() {
            return;
        }
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        list.update_property(&[gtk::accessible::Property::Label(title)]);
        for row in rows {
            list.append(&row);
        }
        self.body.append(&list);
    }
}

fn texture_of(picture: &ContactPicture) -> Option<gdk::Texture> {
    match picture {
        ContactPicture::Data { data, .. } => crate::pictures::texture_of(data),
        // A picture on the web is loaded through Proton's proxy only when the person lets it (a later part).
        ContactPicture::Remote(_) => None,
    }
}

fn plain_row(text: &str, kind: &str) -> adw::ActionRow {
    // The "property" look puts the value (the subtitle) large under its kind.
    adw::ActionRow::builder().title(kind).subtitle(glib_escape(text)).subtitle_selectable(true).css_classes(["property"]).build()
}

/// A row with a Copy button.
fn copy_row(text: &str, kind: &str, actions: &Actions) -> adw::ActionRow {
    let row = plain_row(text, kind);
    row.add_suffix(&button("edit-copy-symbolic", "Copy", text, Rc::clone(&actions.copy)));
    row
}

/// An address: Copy and New Message to it.
fn address_row(address: &str, actions: &Actions) -> adw::ActionRow {
    let row = plain_row(address, "Email");
    row.add_suffix(&button("edit-copy-symbolic", "Copy Address", address, Rc::clone(&actions.copy)));
    row.add_suffix(&button("mail-message-new-symbolic", "New Message", address, Rc::clone(&actions.write_to)));
    row
}

fn button(icon: &str, tooltip: &str, text: &str, run: Rc<dyn Fn(&str)>) -> gtk::Button {
    let button = gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).valign(gtk::Align::Center).css_classes(["flat"]).build();
    button.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    let text = text.to_owned();
    button.connect_clicked(move |_| run(&text));
    button
}

/// A row's title is markup in libadwaita: text from a card never is.
fn glib_escape(text: &str) -> String {
    gtk::glib::markup_escape_text(text).to_string()
}

const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// A birthday as words: "10 December 1815", or "10 December" when the year is not known.
fn birthday_text(birthday: &Birthday) -> String {
    match birthday {
        Birthday::Date { year, month, day } => {
            let month = MONTHS.get(usize::from(month.saturating_sub(1))).copied().unwrap_or("");
            match year {
                Some(year) => format!("{day} {month} {year}"),
                None => format!("{day} {month}"),
            }
        }
        Birthday::Text(text) => text.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_birthday_reads_as_words_with_or_without_its_year() {
        assert_eq!(birthday_text(&Birthday::Date { year: Some(1815), month: 12, day: 10 }), "10 December 1815");
        assert_eq!(birthday_text(&Birthday::Date { year: None, month: 1, day: 2 }), "2 January");
        assert_eq!(birthday_text(&Birthday::Text("circa 1900".to_owned())), "circa 1900");
    }
}

//! The person card (DESIGN.md, "One person popover everywhere"): the top of the person popover and of Go To's person
//! level, the same in both. A large picture, the name in full (the card's where the address is on one, `card_names`),
//! the job title and organisation under it when a card has them, then the address with its lock and a Proton badge
//! where mail to it is end to end encrypted, the account it is filed under, and the name the message or event gave when
//! it differs. Everything in it is read from the open accounts' stores (`cera_core::person_card`): nothing is asked of
//! Proton for a card, and the picture is the list's, by the same rules and from the same cache.

use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::mail::MessageRow;
use cera_core::person_card::PersonCard;

/// Whom a card is for.
#[derive(Clone, Debug, Default)]
pub struct Whom {
    /// The name the message or the event gave.
    pub name: String,
    pub address: String,
    /// The account the person was met in.
    pub user_id: Option<String>,
    /// That account's name, said when several are open.
    pub account_name: Option<String>,
}

/// What the stores say of the person, read once as the card opens.
#[derive(Clone, Default)]
pub struct Facts {
    pub card: PersonCard,
    /// The contact whose photo shows, with its account.
    pub photo: Option<(Arc<OpenAccount>, u64)>,
}

impl Facts {
    /// Whether the person is a contact in any open account.
    pub fn in_contacts(&self) -> bool {
        self.card.contact.is_some()
    }
}

/// Reads what the stores of `accounts` say of `address`, the account chosen in Save Contacts In first (`save_in`),
/// then the account `user_id` (where the person was met, as a name is chosen: `card_names`), then the rest in order.
/// Asks Proton nothing.
pub async fn read(accounts: Vec<Arc<OpenAccount>>, user_id: Option<String>, address: String) -> Facts {
    let mut accounts = accounts;
    let save_in = crate::settings::get().save_contacts_in;
    cera_core::save_in::lookup_order(&mut accounts, |account| account.user_id.as_str(), user_id.as_deref(), save_in.as_deref());
    let mut facts = Facts::default();
    let mut card: Option<PersonCard> = None;
    for account in accounts {
        let Ok(read) = account.person_card(&address).await else { continue };
        match &mut card {
            None => {
                if let Some(id) = read.contact {
                    facts.photo = Some((Arc::clone(&account), id));
                }
                card = Some(read);
            }
            // A card in a later account fills in what the first had not: a contact, a title, Proton's word.
            Some(kept) => {
                if kept.contact.is_none() && read.contact.is_some() {
                    facts.photo = read.contact.map(|id| (Arc::clone(&account), id));
                    kept.contact = read.contact;
                    kept.title = read.title.clone();
                    kept.organization = read.organization.clone();
                }
                kept.proton |= read.proton;
                kept.encrypted |= read.encrypted;
            }
        }
    }
    facts.card = card.unwrap_or_default();
    facts.card.latest = None;
    facts
}

/// Add to Contacts… on `met`, a message from `address` in its account: the new contact's form filled from the
/// signature in it as well (`cera_core::person_card`, the store's alone), or with the name and address only where it
/// holds none to take.
pub fn add_from_message(met: &(Arc<OpenAccount>, MessageRow), name: &str, address: &str, user_id: Option<&str>) {
    let (account, row, sender) = (Arc::clone(&met.0), met.1.clone(), address.to_owned());
    let (name, address, user_id) = (name.to_owned(), address.to_owned(), user_id.map(str::to_owned));
    crate::tasks::run(async move { account.signature_details(&row, &sender).await }, move |found| {
        let found = found.ok().flatten();
        crate::contacts::add_person_found(if name.contains('@') { "" } else { &name }, &address, user_id.as_deref(), found);
    });
}

/// A card's widgets, filled as the stores are read.
#[derive(Clone)]
pub struct Card {
    pub widget: gtk::Box,
    avatar: gtk::Overlay,
    title: gtk::Label,
    organization: gtk::Label,
    lock: gtk::Image,
    badge: gtk::Label,
    whom: Whom,
}

/// The card for `whom`, its name and address at once; [`Card::fill`] adds what the stores say.
pub fn card(whom: &Whom) -> Card {
    let widget = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_start(6).margin_end(6).margin_top(6).margin_bottom(6).build();
    widget.add_css_class("cera-person-card");
    let names = crate::card_names::get();
    let user_id = whom.user_id.as_deref();
    let (name, address) = (whom.name.as_str(), whom.address.as_str());
    let named = names.name(user_id, name, address);
    let shown = if named.is_empty() { address.to_owned() } else { named };

    let avatar = crate::pictures::avatar(64, crate::pictures::Ground::List);
    avatar.set_halign(gtk::Align::Center);
    avatar.set_margin_bottom(6);
    crate::pictures::initials(&avatar, &shown);
    widget.append(&avatar);
    // The name in full: wrapped, never cut.
    let full = |text: &str, classes: &[&str]| {
        gtk::Label::builder()
            .label(text)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .max_width_chars(32)
            .justify(gtk::Justification::Center)
            .halign(gtk::Align::Center)
            .css_classes(classes.iter().map(|class| (*class).to_owned()).collect::<Vec<_>>())
            .build()
    };
    widget.append(&full(&shown, &["title-4"]));
    let title = full("", &[]);
    title.set_visible(false);
    widget.append(&title);
    let organization = full("", &["dimmed"]);
    organization.set_visible(false);
    widget.append(&organization);

    // The address, with the lock and Proton's badge where mail to it is end to end encrypted.
    let line = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).margin_top(4).build();
    let lock = gtk::Image::builder().icon_name("channel-secure-symbolic").css_classes(["dimmed"]).visible(false).build();
    lock.set_tooltip_text(Some("End-to-end encrypted"));
    lock.update_property(&[gtk::accessible::Property::Label("End-to-end encrypted")]);
    line.append(&lock);
    if shown != address {
        line.append(&gtk::Label::builder().label(address).selectable(false).ellipsize(gtk::pango::EllipsizeMode::Middle).max_width_chars(36).css_classes(["dimmed"]).build());
    }
    let badge = gtk::Label::builder().label("Proton").css_classes(["cera-chip", "caption"]).valign(gtk::Align::Center).visible(false).build();
    badge.set_tooltip_text(Some("A Proton address"));
    line.append(&badge);
    widget.append(&line);
    if let Some(account) = &whom.account_name {
        widget.append(&full(account, &["dimmed", "caption"]));
    }
    if let Some(given) = names.given_aside(user_id, name, address) {
        widget.append(&full(&given_words(&given), &["dimmed", "caption"]));
    }
    Card { widget, avatar, title, organization, lock, badge, whom: whom.clone() }
}

/// What the card says of the name a message or an event gave, under the card's name.
pub fn given_words(given: &str) -> String {
    format!("Named \u{201c}{given}\u{201d} here")
}

impl Card {
    /// Puts in what the stores said: the title and organisation, the lock and badge, and the picture, which asks Proton
    /// nothing, by the rule that a window asks nothing (Go To's person card and the message viewer's popover alike):
    /// the contact's photo from the store, else what the lists and heads kept for the address
    /// ([`crate::pictures::held`]), else initials.
    pub fn fill(&self, facts: &Facts) {
        let said = |label: &gtk::Label, text: Option<&str>| {
            label.set_label(text.unwrap_or_default());
            label.set_visible(text.is_some_and(|text| !text.is_empty()));
        };
        said(&self.title, facts.card.title.as_deref());
        said(&self.organization, facts.card.organization.as_deref());
        self.lock.set_visible(facts.card.encrypted);
        self.badge.set_visible(facts.card.proton);
        crate::pictures::show_held(&self.avatar, &self.whom.address);
        if let Some((account, id)) = &facts.photo {
            let (account, id, avatar) = (Arc::clone(account), *id, self.avatar.downgrade());
            crate::tasks::run(async move { account.stored_contact_picture(id).await }, move |bytes| {
                let Some(avatar) = avatar.upgrade() else { return };
                if let Some(texture) = bytes.as_deref().and_then(crate::pictures::texture_of)
                    && let Some(inner) = avatar.child().and_downcast::<adw::Avatar>()
                {
                    inner.set_custom_image(Some(&texture));
                }
            });
        }
    }

    /// What the card says, line by line, for a test.
    #[cfg(test)]
    pub fn said(&self) -> Vec<String> {
        said_of(&self.widget)
    }
}

/// What a card's widget says, line by line (its lock as "🔒"), for a test.
#[cfg(test)]
pub fn said_of(card: &gtk::Box) -> Vec<String> {
    // Each widget's own visibility, not its parents' (a popover not shown yet).
    let mut said = Vec::new();
    let mut child = card.first_child();
    while let Some(widget) = child {
        if let Some(label) = widget.downcast_ref::<gtk::Label>() {
            if label.get_visible() {
                said.push(label.label().to_string());
            }
        } else if let Some(line) = widget.downcast_ref::<gtk::Box>() {
            let mut parts = Vec::new();
            let mut part = line.first_child();
            while let Some(one) = part {
                if one.get_visible() {
                    if let Some(label) = one.downcast_ref::<gtk::Label>() {
                        parts.push(label.label().to_string());
                    } else if one.is::<gtk::Image>() {
                        parts.push("🔒".to_owned());
                    }
                }
                part = one.next_sibling();
            }
            if !parts.is_empty() {
                said.push(parts.join(" "));
            }
        }
        child = widget.next_sibling();
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whom(name: &str, address: &str) -> Whom {
        Whom { name: name.to_owned(), address: address.to_owned(), user_id: Some("u".to_owned()), account_name: None }
    }

    /// The card says, in order: the name, the title and organisation when a card has them, the address with the lock and
    /// badge where mail to it is end to end encrypted, the account when several are open, and the name given aside.
    #[test]
    fn the_card_says_who_in_order() {
        crate::gtk_test::run("the_card_says_who_in_order", || {
            crate::card_names::set_for_test(cera_core::card_names::CardNames::default());
            let mut anna = whom("Anna Berg", "anna@example.com");
            anna.account_name = Some("Work".to_owned());
            let card = card(&anna);
            assert_eq!(card.said(), ["Anna Berg", "anna@example.com", "Work"]);
            let facts = Facts {
                card: PersonCard {
                    contact: Some(1),
                    title: Some("Senior Engineer".to_owned()),
                    organization: Some("Acme A/S, Research".to_owned()),
                    encrypted: true,
                    proton: true,
                    latest: None,
                },
                ..Facts::default()
            };
            card.fill(&facts);
            assert_eq!(card.said(), ["Anna Berg", "Senior Engineer", "Acme A/S, Research", "🔒 anna@example.com Proton", "Work"]);
            // A person who is no contact and has no Proton address: the name and address alone.
            let stranger = super::card(&whom("", "bob@example.org"));
            stranger.fill(&Facts::default());
            assert_eq!(stranger.said(), ["bob@example.org"]);
            // A card's name with the given name aside.
            let row = cera_core::contacts::ContactRow { id: 1, name: "Dr. Anna Berg".to_owned(), emails: vec!["anna@example.com".to_owned()] };
            crate::card_names::set_for_test(cera_core::card_names::CardNames::of([("u".to_owned(), vec![row])]));
            assert_eq!(super::card(&whom("Anna B.", "anna@example.com")).said(), ["Dr. Anna Berg", "anna@example.com", "Named \u{201c}Anna B.\u{201d} here"]);
            crate::card_names::set_for_test(cera_core::card_names::CardNames::default());
        });
    }
}

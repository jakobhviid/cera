//! Share a card as a QR code (DESIGN.md, "The Contacts window"; GNOME Contacts' Share as QR Code): the vCard a phone's
//! camera reads. A code holds a few kilobytes at most, so the card is written without its picture and, if that is still
//! too much, with less of itself, the most useful first: the name and addresses and numbers always stay. The encoding
//! into the code is the window's; this says what is written, from the fullest card to the barest.

use super::vcard::{self, Property};
use super::{Birthday, ContactCard};

/// The vCards a card can be shared as, the fullest first and the barest last. Each is vCard 3.0, which every phone's
/// camera reads. The first the code can hold is the one shown.
pub fn share_vcards(card: &ContactCard) -> Vec<String> {
    let mut levels = Vec::new();
    for (notes, addresses, birthday) in [(true, true, true), (false, true, true), (false, false, false)] {
        let text = write(card, notes, addresses, birthday, usize::MAX);
        if levels.last() != Some(&text) {
            levels.push(text);
        }
    }
    // The barest: the name, one address, one number.
    let bare = write(card, false, false, false, 1);
    if levels.last() != Some(&bare) {
        levels.push(bare);
    }
    levels
}

fn write(card: &ContactCard, notes: bool, addresses: bool, birthday: bool, most: usize) -> String {
    let mut lines = vec![Property::text(None, "FN", &card.name)];
    // N: the card's parts, else the name split into them.
    let parts = if card.name_parts.is_empty() { super::NameParts::split(&card.name) } else { card.name_parts.clone() };
    if !parts.is_empty() {
        lines.push(parts.property());
    }
    for title in card.titles.iter().take(most) {
        lines.push(Property::text(None, "TITLE", title));
    }
    for organization in card.organizations.iter().take(most) {
        lines.push(organization.property());
    }
    for email in card.emails.iter().take(most) {
        lines.push(Property::text(None, "EMAIL", email));
    }
    for phone in card.phones.iter().take(most) {
        lines.push(Property::text(None, "TEL", phone));
    }
    if addresses {
        for address in card.addresses.iter().filter(|address| !address.is_empty()) {
            lines.push(Property::parts(None, "ADR", &["", "", &address.street, &address.city, &address.region, &address.postal_code, &address.country]));
        }
    }
    if let (true, Some(birthday)) = (birthday, &card.birthday) {
        match birthday {
            Birthday::Date { year: Some(year), month, day } => lines.push(Property { value: format!("{year:04}-{month:02}-{day:02}"), ..Property::text(None, "BDAY", "") }),
            Birthday::Date { year: None, month, day } => lines.push(Property { value: format!("--{month:02}-{day:02}"), ..Property::text(None, "BDAY", "") }),
            Birthday::Text(_) => {}
        }
    }
    if notes {
        for note in &card.notes {
            lines.push(Property::text(None, "NOTE", note));
        }
    }
    // vCard 3.0 for the camera: the writer's header says 4.0.
    vcard::write(&lines).replacen("VERSION:4.0", "VERSION:3.0", 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contacts::PostalAddress;

    fn ada() -> ContactCard {
        ContactCard {
            name: "Ada Lovelace".to_owned(),
            emails: vec!["ada@example.com".to_owned(), "countess@example.com".to_owned()],
            phones: vec!["+44 1".to_owned()],
            addresses: vec![PostalAddress { street: "12 Square".to_owned(), city: "London".to_owned(), ..PostalAddress::default() }],
            birthday: Some(Birthday::Date { year: Some(1815), month: 12, day: 10 }),
            organizations: vec![super::super::Organization::named("Analytical Engines")],
            notes: vec!["Met at the lab".to_owned()],
            picture: Some(crate::contacts::ContactPicture::Data { mime: "image/jpeg".to_owned(), data: vec![0xFF, 0xD8, 0xFF] }),
            ..ContactCard::default()
        }
    }

    #[test]
    fn a_card_is_shared_without_its_picture_and_with_less_of_itself_each_step() {
        let levels = share_vcards(&ada());
        assert_eq!(levels.len(), 4);
        assert!(levels[0].starts_with("BEGIN:VCARD\r\nVERSION:3.0\r\n"), "{}", levels[0]);
        for level in &levels {
            assert!(!level.contains("PHOTO"), "{level}");
            assert!(level.contains("FN:Ada Lovelace") && level.contains("N:Lovelace;Ada;;;"), "{level}");
            assert!(level.contains("EMAIL:ada@example.com"), "{level}");
        }
        assert!(levels[0].contains("NOTE:Met at the lab") && levels[0].contains("ADR:;;12 Square;London;;;") && levels[0].contains("BDAY:1815-12-10"));
        assert!(!levels[1].contains("NOTE") && levels[1].contains("ADR"));
        assert!(!levels[2].contains("ADR") && !levels[2].contains("BDAY") && levels[2].contains("countess@example.com"));
        assert!(!levels[3].contains("countess@example.com") && levels[3].contains("TEL:+44 1"));
        assert!(levels.windows(2).all(|pair| pair[0].len() > pair[1].len()));
    }

    #[test]
    fn a_bare_card_is_one_level() {
        let card = ContactCard { name: "Bob".to_owned(), emails: vec!["bob@example.com".to_owned()], ..ContactCard::default() };
        assert_eq!(share_vcards(&card).len(), 1);
    }

    #[test]
    fn every_shared_card_is_a_complete_vcard_3() {
        for level in share_vcards(&ada()) {
            assert!(level.starts_with("BEGIN:VCARD\r\nVERSION:3.0\r\n"), "{level}");
            assert!(level.ends_with("\r\nEND:VCARD"), "{level}");
            assert!(!level.contains("VERSION:4.0"), "{level}");
        }
    }
}

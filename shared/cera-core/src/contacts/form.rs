//! A contact's form (DESIGN.md, "The Contacts window", editing): a card's fields as the text a form shows
//! ([`of`]), and what the form says now read back as fields ([`read_back`]): what was left as it was keeps its form,
//! the name's parts stand for what they were filled from, what is typed is trimmed and what is empty dropped, and
//! what is wrong is said in words. A window draws the form and types into it; it decides none of this (ROADMAP.md,
//! "What GNOME's windows still decide": the form read back).

pub use cera_wire::views::{AddressForm, ContactForm, OrganizationForm};

use super::fields::Organization;
use super::{Birthday, ContactFields, ContactPicture, NameParts, PostalAddress};

/// The form that shows `fields`: a name without its parts shows them split from the name shown, standing for none.
pub fn of(fields: &ContactFields) -> ContactForm {
    let shown = if fields.name_parts.is_empty() { NameParts::split(&fields.name) } else { fields.name_parts.clone() };
    let first = fields.organizations.first().cloned().unwrap_or_default();
    ContactForm {
        name: fields.name.clone(),
        prefix: shown.prefix.clone(),
        first: shown.first.clone(),
        middle: shown.middle.clone(),
        last: shown.last.clone(),
        suffix: shown.suffix.clone(),
        emails: fields.emails.clone(),
        phones: fields.phones.clone(),
        addresses: fields
            .addresses
            .iter()
            .filter(|address| !address.is_empty())
            .map(|address| AddressForm {
                street: address.street.clone(),
                postal_code: address.postal_code.clone(),
                city: address.city.clone(),
                region: address.region.clone(),
                country: address.country.clone(),
            })
            .collect(),
        birthday: fields.birthday.as_ref().map(Birthday::text).unwrap_or_default(),
        title: fields.titles.first().cloned().unwrap_or_default(),
        role: fields.roles.first().cloned().unwrap_or_default(),
        organization: first.name,
        department: first.department,
        more_organizations: fields.organizations.iter().skip(1).map(|organization| OrganizationForm { name: organization.name.clone(), department: organization.department.clone() }).collect(),
        notes: fields.notes.join("\n\n"),
        nicknames: fields.nicknames.clone(),
        websites: fields.websites.clone(),
        anniversary: fields.anniversary.as_ref().map(Birthday::text).unwrap_or_default(),
        gender: fields.gender.clone().unwrap_or_default(),
        languages: fields.languages.clone(),
        time_zones: fields.time_zones.clone(),
        picture: fields.picture.as_ref().map(ContactPicture::uri),
    }
}

fn trimmed(values: impl IntoIterator<Item = String>) -> Vec<String> {
    values.into_iter().map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()).collect()
}

/// What `form` says, as the fields of a contact that was `base` when the form was filled; or what is wrong with it, in
/// words.
pub fn read_back(form: &ContactForm, base: &ContactFields) -> Result<ContactFields, String> {
    // Notes the person did not touch stay as the card has them, several notes as several.
    let notes = if form.notes.trim() == base.notes.join("\n\n").trim() {
        base.notes.clone()
    } else if form.notes.trim().is_empty() {
        Vec::new()
    } else {
        vec![form.notes.trim().to_owned()]
    };
    // A birthday left as it was keeps its form (a date's year, words).
    let birthday = match &base.birthday {
        Some(kept) if kept.text() == form.birthday.trim() => Some(kept.clone()),
        _ => Birthday::parse(&form.birthday)?,
    };
    // An anniversary the same.
    let anniversary = match &base.anniversary {
        Some(kept) if kept.text() == form.anniversary.trim() => Some(kept.clone()),
        _ => Birthday::parse(&form.anniversary).map_err(|_| "the anniversary is not a day".to_owned())?,
    };
    // Parts left as filled give back what they stand for: none, for a card that had none.
    let typed = NameParts {
        prefix: form.prefix.trim().to_owned(),
        first: form.first.trim().to_owned(),
        middle: form.middle.trim().to_owned(),
        last: form.last.trim().to_owned(),
        suffix: form.suffix.trim().to_owned(),
    };
    let filled = if base.name_parts.is_empty() { NameParts::split(&base.name) } else { base.name_parts.clone() }.trimmed();
    let name_parts = if filled == typed { base.name_parts.clone() } else { typed };
    // The first of each work field is the form's; another client's second title or role stays.
    let first_and_rest = |typed: &str, kept: &[String]| trimmed(std::iter::once(typed.to_owned()).chain(kept.iter().skip(1).cloned()));
    let mut organizations = vec![Organization { name: form.organization.trim().to_owned(), department: form.department.trim().to_owned() }];
    organizations.extend(form.more_organizations.iter().map(|organization| Organization { name: organization.name.trim().to_owned(), department: organization.department.trim().to_owned() }));
    organizations.retain(|organization| !organization.is_empty());
    let gender = Some(form.gender.trim().to_owned()).filter(|gender| !gender.is_empty());
    let fields = ContactFields {
        name: form.name.trim().to_owned(),
        name_parts,
        emails: trimmed(form.emails.iter().cloned()),
        phones: trimmed(form.phones.iter().cloned()),
        addresses: form
            .addresses
            .iter()
            .map(|address| PostalAddress {
                street: address.street.clone(),
                postal_code: address.postal_code.clone(),
                city: address.city.clone(),
                region: address.region.clone(),
                country: address.country.clone(),
            })
            .filter(|address| !address.is_empty())
            .collect(),
        birthday,
        picture: form.picture.as_deref().and_then(|uri| url::Url::parse(uri).ok()).and_then(|url| ContactPicture::read(&url)),
        titles: first_and_rest(&form.title, &base.titles),
        roles: first_and_rest(&form.role, &base.roles),
        organizations,
        notes,
        nicknames: trimmed(form.nicknames.iter().cloned()),
        websites: trimmed(form.websites.iter().cloned()),
        anniversary,
        gender,
        languages: trimmed(form.languages.iter().cloned()),
        time_zones: trimmed(form.time_zones.iter().cloned()),
    };
    match fields.problem() {
        Some(problem) => Err(problem),
        None => Ok(fields),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> ContactFields {
        ContactFields {
            name: "Prof. Jane Doe, PhD".into(),
            emails: vec!["jane@example.org".into()],
            birthday: Some(Birthday::Date { year: Some(1815), month: 12, day: 10 }),
            notes: vec!["one".into(), "two".into()],
            titles: vec!["Professor".into(), "Reader".into()],
            organizations: vec![Organization { name: "Acme".into(), department: "R&D".into() }],
            ..ContactFields::default()
        }
    }

    #[test]
    fn a_form_not_touched_reads_back_as_the_card_it_was_filled_from() {
        let base = base();
        let form = of(&base);
        assert_eq!((form.prefix.as_str(), form.first.as_str(), form.last.as_str(), form.suffix.as_str()), ("Prof.", "Jane", "Doe", "PhD"));
        assert_eq!(read_back(&form, &base), Ok(base), "a name with no parts of its own gets none, notes stay several, a second title stays");
    }

    #[test]
    fn what_is_typed_is_trimmed_and_what_is_empty_is_dropped() {
        let base = base();
        let mut form = of(&base);
        form.emails = vec!["  jane@example.org ".into(), "   ".into(), "j@x.org".into()];
        form.last = "Smith".into();
        form.notes = "  new note ".into();
        form.birthday = "1815-12-10".into();
        form.gender = "  ".into();
        let fields = read_back(&form, &base).expect("fine");
        assert_eq!(fields.emails, ["jane@example.org", "j@x.org"]);
        assert_eq!(fields.name_parts.last, "Smith", "a part typed over is written");
        assert_eq!(fields.notes, ["new note"]);
        assert_eq!(fields.birthday, base.birthday, "left as it was: its form kept");
        assert_eq!(fields.gender, None);
    }

    #[test]
    fn what_is_wrong_is_said_in_words() {
        let base = base();
        let mut form = of(&base);
        form.birthday = "1815-13-10".into();
        assert!(read_back(&form, &base).is_err());
        let mut form = of(&base);
        form.emails.push("no-at-sign".into());
        assert_eq!(read_back(&form, &base), Err("no-at-sign is not an email address".into()));
        let mut form = of(&base);
        form.name = String::new();
        form.first = String::new();
        form.last = String::new();
        form.prefix = String::new();
        form.suffix = String::new();
        assert!(read_back(&form, &base).unwrap_err().starts_with("a contact needs a name"));
    }

    #[test]
    fn a_picture_goes_through_as_the_card_holds_it() {
        let picture = ContactPicture::Data { mime: "image/jpeg".into(), data: vec![1, 2, 3] };
        let base = ContactFields { name: "Anna".into(), picture: Some(picture.clone()), ..ContactFields::default() };
        let form = of(&base);
        assert!(form.picture.as_deref().is_some_and(|uri| uri.starts_with("data:image/jpeg;base64,")));
        assert_eq!(read_back(&form, &base).expect("fine").picture, Some(picture));
    }
}

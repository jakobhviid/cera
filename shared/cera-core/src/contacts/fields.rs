//! The fields of a card Cera reads from the card's own text rather than from Proton's SDK: the name's parts, the work
//! fields, and the rarer ones Proton's web app lists under "Other information" (`OTHER_INFORMATION_FIELDS`), with the
//! nickname. The SDK's reader (`InspectableContactDetails`) drops the nickname and joins an organisation's units into
//! its name with commas, so a department could not be told from the name; Cera reads each as written, so an edit
//! writes back what it read (ARCHITECTURE.md, "Using the SDK").

use mail_vcard::values::date_and_or_time::MaybeDateAndOrTime;

use super::vcard::Property;
use super::{Birthday, ContactCard, ContactPicture, NameParts};

/// An organisation and its department: vCard ORG, the organisation's name and then its units, which Proton's web app
/// keeps and shows after the name ("Name; Unit"). A department of several units is them joined with "; ", as the web
/// app shows them, and a semicolon typed in a department parts it into units again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Organization {
    pub name: String,
    pub department: String,
}

impl Organization {
    /// An organisation with no department.
    pub fn named(name: impl Into<String>) -> Self {
        Self { name: name.into(), department: String::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.name.trim().is_empty() && self.department.trim().is_empty()
    }

    /// The organisation on one line, its department after it: "University of Southern Denmark; Computer Science".
    pub fn line(&self) -> String {
        let trimmed = self.trimmed();
        [trimmed.name, trimmed.department].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("; ")
    }

    /// Each part trimmed, and the department's units trimmed and joined as they are shown.
    pub(crate) fn trimmed(&self) -> Self {
        Self { name: self.name.trim().to_owned(), department: self.units().join("; ") }
    }

    fn units(&self) -> Vec<&str> {
        self.department.split(';').map(str::trim).filter(|unit| !unit.is_empty()).collect()
    }

    /// The organisation an ORG property holds.
    pub(crate) fn of_property(property: &Property) -> Self {
        let parts = property.components();
        let name = parts.first().map(|name| name.trim().to_owned()).unwrap_or_default();
        let units: Vec<&str> = parts.iter().skip(1).map(|unit| unit.trim()).filter(|unit| !unit.is_empty()).collect();
        Self { name, department: units.join("; ") }
    }

    /// The ORG property for the organisation: its name, then each unit of its department.
    pub(crate) fn property(&self) -> Property {
        let name = self.name.trim();
        let mut parts = vec![name];
        parts.extend(self.units());
        Property::parts(None, "ORG", &parts)
    }
}

/// The properties named `name` in `properties`, preferred first (the lowest `PREF`), then as written.
pub(crate) fn preferred<'a>(properties: &'a [Property], name: &str) -> Vec<&'a Property> {
    let mut found: Vec<&Property> = properties.iter().filter(|property| property.name == name).collect();
    found.sort_by_key(|property| property.param("PREF").and_then(|pref| pref.parse::<u32>().ok()).unwrap_or(u32::MAX));
    found
}

/// A text property's value as shown: unescaped and trimmed.
pub(crate) fn text_of(property: &Property) -> String {
    property.unescaped().trim().to_owned()
}

/// A nickname as shown: a list of them ("Jim,Jimmie") with commas between.
pub(crate) fn nickname_of(property: &Property) -> String {
    property.components().join("; ").trim().to_owned()
}

/// A date property (ANNIVERSARY, BDAY) as a date or words, as Proton's SDK reads one.
pub(crate) fn date_of(property: &Property) -> Option<Birthday> {
    Birthday::read(MaybeDateAndOrTime::from(property.unescaped()))
}

/// The sex vCard's GENDER may give before its words (RFC 6350, 6.2.7), and the word Cera shows for it.
const SEXES: [(&str, &str); 5] = [("M", "Male"), ("F", "Female"), ("O", "Other"), ("N", "None"), ("U", "Unknown")];

/// A GENDER property as shown: its words as written ("M;Man" is "Man", Proton's web app edits only these), else the
/// sex it gives in a word ("F" is "Female").
pub(crate) fn gender_of(property: &Property) -> String {
    let parts = property.components();
    let words = parts.iter().skip(1).map(|part| part.trim()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("; ");
    if !words.is_empty() {
        return words;
    }
    let sex = parts.first().map(|sex| sex.trim()).unwrap_or_default();
    SEXES.iter().find(|(letter, _)| letter.eq_ignore_ascii_case(sex)).map_or_else(|| sex.to_owned(), |(_, word)| (*word).to_owned())
}

/// The GENDER property for `words`, as Proton's web app writes it: the sex `old` gave kept, and the words after it. A
/// gender with no sex given before, whose words are one of the sexes' ("Female"), gives that sex too, since Proton's
/// SDK (and so its other apps) reads a GENDER by its sex alone and would call one with none "none".
pub(crate) fn gender_property(words: &str, old: Option<&Property>) -> Property {
    let words = words.trim();
    let kept = old.and_then(|old| old.components().into_iter().next()).map(|sex| sex.trim().to_owned()).filter(|sex| !sex.is_empty());
    let sex = kept.or_else(|| SEXES.iter().find(|(_, word)| word.eq_ignore_ascii_case(words)).map(|(letter, _)| (*letter).to_owned()));
    Property::parts(None, "GENDER", &[sex.as_deref().unwrap_or_default(), words])
}

/// Reads into `card` the fields Cera takes from the card's own `properties` (all of its cards', in order).
pub(crate) fn read_into(card: &mut ContactCard, properties: &[Property]) {
    let texts = |name: &str, read: fn(&Property) -> String| {
        preferred(properties, name).into_iter().map(read).filter(|value| !value.is_empty()).collect::<Vec<_>>()
    };
    card.name_parts = preferred(properties, "N").first().map(|property| NameParts::of_property(property)).unwrap_or_default();
    card.nicknames = texts("NICKNAME", nickname_of);
    card.titles = texts("TITLE", text_of);
    card.roles = texts("ROLE", text_of);
    card.organizations =
        preferred(properties, "ORG").into_iter().map(Organization::of_property).filter(|organization| !organization.is_empty()).collect();
    card.websites = texts("URL", text_of);
    card.anniversary = preferred(properties, "ANNIVERSARY").into_iter().find_map(date_of);
    card.gender = preferred(properties, "GENDER").first().map(|property| gender_of(property)).filter(|gender| !gender.is_empty());
    card.languages = texts("LANG", text_of);
    card.time_zones = texts("TZ", text_of);
    card.logos = preferred(properties, "LOGO").into_iter().filter_map(ContactPicture::of_property).collect();
    card.members = texts("MEMBER", text_of);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contacts::vcard;

    fn read(lines: &str) -> ContactCard {
        let mut card = ContactCard::default();
        read_into(&mut card, &vcard::parse(&format!("BEGIN:VCARD\r\nVERSION:4.0\r\n{lines}END:VCARD")));
        card
    }

    #[test]
    fn every_field_is_read_as_written() {
        let card = read(
            "N:Doe;Jane;;Prof.;PhD\r\nNICKNAME:Janie,JD\r\nTITLE:Associate Professor\\, Head of Section\r\nROLE:Supervisor\r\n\
             ORG:University of Southern Denmark;Mærsk Mc-Kinney Møller Institute;SDU Software\r\nORG;PREF=1:Acme\r\n\
             URL;TYPE=work:https://example.com/jane\r\nANNIVERSARY:20100612\r\nGENDER:F\r\nLANG;PREF=1:da\r\nLANG:en\r\n\
             TZ:Europe/Copenhagen\r\nLOGO:https://example.com/logo.png\r\nMEMBER:urn:uuid:03a0e51f\r\n",
        );
        assert_eq!(card.name_parts.display(), "Prof. Jane Doe, PhD");
        assert_eq!(card.nicknames, ["Janie, JD"]);
        assert_eq!(card.titles, ["Associate Professor, Head of Section"]);
        assert_eq!(card.roles, ["Supervisor"]);
        assert_eq!(
            card.organizations,
            [
                Organization::named("Acme"),
                Organization { name: "University of Southern Denmark".to_owned(), department: "Mærsk Mc-Kinney Møller Institute; SDU Software".to_owned() },
            ],
            "the preferred first"
        );
        assert_eq!(card.websites, ["https://example.com/jane"]);
        assert_eq!(card.anniversary, Some(Birthday::Date { year: Some(2010), month: 6, day: 12 }));
        assert_eq!(card.gender.as_deref(), Some("Female"));
        assert_eq!(card.languages, ["da", "en"]);
        assert_eq!(card.time_zones, ["Europe/Copenhagen"]);
        assert_eq!(card.logos, [ContactPicture::Remote("https://example.com/logo.png".to_owned())]);
        assert_eq!(card.members, ["urn:uuid:03a0e51f"]);
    }

    #[test]
    fn a_card_without_them_has_none() {
        let card = read("FN:Ada\r\n");
        assert_eq!(card, ContactCard::default());
    }

    #[test]
    fn a_gender_shows_its_words_else_its_sex() {
        let gender = |value: &str| gender_of(&Property { value: value.to_owned(), ..Property::text(None, "GENDER", "") });
        assert_eq!(gender("M"), "Male");
        assert_eq!(gender("m;"), "Male");
        assert_eq!(gender("O;Non-binary"), "Non-binary");
        assert_eq!(gender(";Woman"), "Woman");
        assert_eq!(gender(""), "");
        let written = |words: &str, old: Option<&str>| {
            let old = old.map(|value| Property { value: value.to_owned(), ..Property::text(None, "GENDER", "") });
            gender_property(words, old.as_ref()).value
        };
        assert_eq!(written("Woman", Some("F")), "F;Woman", "the sex kept");
        assert_eq!(written("Female", None), "F;Female");
        assert_eq!(written("Non-binary", None), ";Non-binary");
    }

    #[test]
    fn an_organisation_keeps_its_units_as_a_department() {
        let organization = Organization { name: " SDU ".to_owned(), department: "Institute; ; Section ".to_owned() };
        assert_eq!(organization.property().value, "SDU;Institute;Section");
        assert_eq!(organization.trimmed(), Organization { name: "SDU".to_owned(), department: "Institute; Section".to_owned() });
        assert_eq!(Organization::of_property(&organization.property()), organization.trimmed());
        assert_eq!(Organization::named("A;B").property().value, "A\\;B", "a semicolon in the name is the name's");
        assert_eq!(organization.line(), "SDU; Institute; Section");
        assert_eq!(Organization { department: "Lab".to_owned(), ..Organization::default() }.line(), "Lab");
    }
}

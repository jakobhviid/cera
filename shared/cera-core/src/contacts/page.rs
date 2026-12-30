//! The card as a page (DESIGN.md, "The Contacts window"): its head, the lines of each section in the words GNOME
//! Contacts uses, the groups the contact is in and what offers joining one. Made from what the core read of the card
//! (`ContactCard`) and from the store alone; a window draws it and decides none of it (ROADMAP.md, "What GNOME's
//! windows still decide": the card's sections).

use super::{Birthday, ContactCard, ContactEncryption, ContactGroupRow, ContactPicture, Entry};
use crate::core::OpenAccount;

/// What a line is, for what a window offers on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// An address: Copy and New Message to it.
    Address,
    /// Text that can be copied.
    Copyable,
    /// Text that is only read.
    Plain,
    /// A website: Copy, and Open where `link` says what to open (`web_link`).
    Website { link: Option<String> },
    /// A logo held in the card: shown as a picture, its bytes.
    Logo { picture: Vec<u8> },
}

/// One line of a section: what it is ("Job Title") and its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub label: &'static str,
    pub value: String,
    pub kind: LineKind,
}

/// A section of the card, with its heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub title: &'static str,
    pub lines: Vec<Line>,
}

const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// A birthday as words: "10 December 1815", or "10 December" when the year is not known.
pub fn birthday_text(birthday: &Birthday) -> String {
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

/// The link a website opens: one with `http` or `https`, or one starting `www.` given `https`; none for anything else
/// (a `file:` or `javascript:` address is never opened from a card).
pub fn web_link(website: &str) -> Option<String> {
    let website = website.trim();
    let lower = website.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(website.to_owned());
    }
    (lower.starts_with("www.") && !website.contains(char::is_whitespace)).then(|| format!("https://{website}"))
}

fn line(label: &'static str, value: &str, kind: LineKind) -> Line {
    Line { label, value: value.to_owned(), kind }
}

/// The line under the name: the job title and the organisation ("Associate Professor, University of Southern
/// Denmark"); none when the card has neither.
pub fn subtitle(card: &ContactCard) -> Option<String> {
    let work = [card.titles.first().map(String::as_str), card.organizations.first().map(|organization| organization.name.as_str())]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    (!work.is_empty()).then_some(work)
}

/// The name the card shows: the card's, else the list's title of the contact.
pub fn shown_name(entry: &Entry, card: Option<&ContactCard>) -> String {
    card.map(|card| card.name.clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| entry.title(super::Style::FirstLast))
}

/// The Work section's lines: each job title, role, and organisation with its department.
fn work(card: &ContactCard) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    lines.extend(card.titles.iter().map(|title| line("Job Title", title, LineKind::Copyable)));
    lines.extend(card.roles.iter().map(|role| line("Role", role, LineKind::Copyable)));
    for organization in &card.organizations {
        if !organization.name.is_empty() {
            lines.push(line("Organisation", &organization.name, LineKind::Copyable));
        }
        if !organization.department.is_empty() {
            lines.push(line("Department", &organization.department, LineKind::Copyable));
        }
    }
    lines
}

/// The Other section's lines, in the form's order (Nickname, Website, Anniversary, Gender, Language, Time Zone), then
/// what is shown and never edited: a logo (one on the web by its address alone, never loaded) and a group's members.
fn other(card: &ContactCard) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    lines.extend(card.nicknames.iter().map(|nickname| line("Nickname", nickname, LineKind::Copyable)));
    lines.extend(card.websites.iter().map(|website| line("Website", website, LineKind::Website { link: web_link(website) })));
    lines.extend(card.anniversary.iter().map(|anniversary| line("Anniversary", &birthday_text(anniversary), LineKind::Plain)));
    lines.extend(card.gender.iter().map(|gender| line("Gender", gender, LineKind::Plain)));
    lines.extend(card.languages.iter().map(|language| line("Language", language, LineKind::Copyable)));
    lines.extend(card.time_zones.iter().map(|zone| line("Time Zone", zone, LineKind::Copyable)));
    for logo in &card.logos {
        lines.push(match logo {
            ContactPicture::Data { data, .. } => Line { label: "Logo", value: String::new(), kind: LineKind::Logo { picture: data.clone() } },
            ContactPicture::Remote(url) => line("Logo", url, LineKind::Copyable),
        });
    }
    lines.extend(card.members.iter().map(|member| line("Member", member, LineKind::Copyable)));
    lines
}

/// The card's sections that hold lines, in order: Email (the addresses the list knows until the card is read), then
/// from the card Phone, Address, Work, Birthday and Other. A section with no line is left out. Notes and Groups are
/// [`notes`] and [`groups`].
pub fn sections(entry: &Entry, card: Option<&ContactCard>) -> Vec<Section> {
    let emails = card.map_or(&entry.emails, |card| &card.emails);
    let mut sections = vec![Section { title: "Email", lines: emails.iter().map(|address| line("Email", address, LineKind::Address)).collect() }];
    if let Some(card) = card {
        sections.push(Section { title: "Phone", lines: card.phones.iter().map(|number| line("Phone", number, LineKind::Copyable)).collect() });
        sections.push(Section {
            title: "Address",
            lines: card.addresses.iter().filter(|address| !address.is_empty()).map(|address| line("Address", &address.line(), LineKind::Copyable)).collect(),
        });
        sections.push(Section { title: "Work", lines: work(card) });
        sections.push(Section {
            title: "Birthday",
            lines: card.birthday.iter().map(|birthday| line("Birthday", &birthday_text(birthday), LineKind::Plain)).collect(),
        });
        sections.push(Section { title: "Other", lines: other(card) });
    }
    sections.retain(|section| !section.lines.is_empty());
    sections
}

/// The Notes section's text: the notes joined by a blank line; none when there are none.
pub fn notes(card: &ContactCard) -> Option<String> {
    (!card.notes.is_empty()).then(|| card.notes.join("\n\n"))
}

/// What the card shows beside its own fields, all from the store: the groups of the contact's account and which of them
/// the contact is in, and the contact's encryption.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extras {
    /// The plan allows joining and leaving groups (Proton's web app: a paid Mail plan).
    pub paid: bool,
    pub all: Vec<ContactGroupRow>,
    /// The IDs of the groups any of the contact's addresses is in.
    pub joined: Vec<String>,
    /// Each address's keys and preferences, and whether the card is signed; none while the store lacks the whole card.
    pub encryption: Option<ContactEncryption>,
}

impl OpenAccount {
    /// What the card of contact `id` shows beside its fields, read from the store: no request.
    pub async fn card_extras(&self, id: u64) -> Extras {
        let all = self.contact_groups().await.unwrap_or_default();
        let paid = self.can_edit_contact_groups().await.unwrap_or(false);
        let mut joined: Vec<String> = Vec::new();
        for address in self.contact_addresses(id).await.unwrap_or_default() {
            for group in address.groups {
                if all.iter().any(|candidate| candidate.id == group) && !joined.contains(&group) {
                    joined.push(group);
                }
            }
        }
        let encryption = self.contact_encryption(id).await.ok().flatten();
        Extras { paid, all, joined, encryption }
    }
}

/// What the card says of the contact's groups, from the store: the groups the contact is in, each of which can be left,
/// and what it can join.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupsPart {
    /// The plan allows joining and leaving groups.
    pub paid: bool,
    pub joined: Vec<ContactGroupRow>,
    pub others: Vec<ContactGroupRow>,
    /// Why Add to Group is dimmed, where it is.
    pub reason: Option<&'static str>,
}

/// The groups of the card: `all` the account's groups, `joined` the IDs of those any of the contact's addresses is in.
/// None for a card with no group to show and a plan that could make one (nothing to say).
pub fn groups(paid: bool, all: &[ContactGroupRow], joined: &[String]) -> Option<GroupsPart> {
    let in_groups: Vec<ContactGroupRow> = joined.iter().filter_map(|id| all.iter().find(|group| group.id == *id).cloned()).collect();
    let others: Vec<ContactGroupRow> = all.iter().filter(|group| !joined.contains(&group.id)).cloned().collect();
    if in_groups.is_empty() && paid && all.is_empty() {
        return None;
    }
    let reason = if !paid {
        Some("Contact groups need a paid Proton plan")
    } else if others.is_empty() {
        Some("In every group of this account")
    } else {
        None
    };
    Some(GroupsPart { paid, joined: in_groups, others, reason })
}

#[cfg(test)]
mod tests {
    use super::super::{Organization, PostalAddress};
    use super::*;

    fn entry() -> Entry {
        Entry { user_id: "u".into(), id: 1, name: "Anna".into(), emails: vec!["anna@example.com".into()], whose: None }
    }

    #[test]
    fn a_birthday_reads_as_words_with_or_without_its_year() {
        assert_eq!(birthday_text(&Birthday::Date { year: Some(1815), month: 12, day: 10 }), "10 December 1815");
        assert_eq!(birthday_text(&Birthday::Date { year: None, month: 1, day: 2 }), "2 January");
        assert_eq!(birthday_text(&Birthday::Text("circa 1900".to_owned())), "circa 1900");
    }

    #[test]
    fn a_website_opens_only_on_the_web() {
        assert_eq!(web_link("https://example.com").as_deref(), Some("https://example.com"));
        assert_eq!(web_link("www.example.com").as_deref(), Some("https://www.example.com"));
        assert_eq!(web_link("javascript:alert(1)"), None);
        assert_eq!(web_link("file:///etc/passwd"), None);
        assert_eq!(web_link("www.a b"), None);
    }

    #[test]
    fn the_card_not_yet_read_shows_the_addresses_the_list_knows() {
        let found = sections(&entry(), None);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].title, found[0].lines[0].value.as_str()), ("Email", "anna@example.com"));
    }

    #[test]
    fn a_card_is_its_sections_in_order_and_none_that_are_empty() {
        let card = ContactCard {
            id: 1,
            name: "Anna".into(),
            emails: vec!["anna@proton.me".into()],
            phones: vec!["+45 12 34 56 78".into()],
            addresses: vec![PostalAddress::default(), PostalAddress { street: "Vej 1".into(), city: "Odense".into(), ..PostalAddress::default() }],
            titles: vec!["Professor".into()],
            organizations: vec![Organization::named("Analytical Engines")],
            birthday: Some(Birthday::Date { year: Some(1815), month: 12, day: 10 }),
            websites: vec!["www.example.com".into(), "ftp://x".into()],
            ..ContactCard::default()
        };
        let found = sections(&entry(), Some(&card));
        let titles: Vec<&str> = found.iter().map(|section| section.title).collect();
        assert_eq!(titles, ["Email", "Phone", "Address", "Work", "Birthday", "Other"]);
        assert_eq!(found[1].lines[0].value, "+45 12 34 56 78");
        assert_eq!(found[2].lines.len(), 1, "the empty address is left out");
        assert_eq!(found[2].lines[0].value, "Vej 1, Odense");
        let labels: Vec<&str> = found[3].lines.iter().map(|line| line.label).collect();
        assert_eq!(labels, ["Job Title", "Organisation"]);
        assert_eq!(found[5].lines[0].kind, LineKind::Website { link: Some("https://www.example.com".into()) });
        assert_eq!(found[5].lines[1].kind, LineKind::Website { link: None });
        assert_eq!(subtitle(&card).as_deref(), Some("Professor, Analytical Engines"));
        assert_eq!(notes(&card), None);
    }

    fn group(id: &str, name: &str) -> ContactGroupRow {
        ContactGroupRow { id: id.into(), name: name.into(), color: "#000000".into(), members: 0 }
    }

    #[test]
    fn the_groups_part_says_why_adding_is_dimmed() {
        assert_eq!(groups(true, &[], &[]), None, "a paid plan with no group: nothing to say");
        let free = groups(false, &[], &[]).expect("said");
        assert_eq!(free.reason, Some("Contact groups need a paid Proton plan"));
        let all = [group("a", "Family"), group("b", "Work")];
        let part = groups(true, &all, &["a".to_owned()]).expect("a part");
        assert_eq!((part.joined.len(), part.others.len(), part.reason), (1, 1, None));
        let every = groups(true, &all, &["a".to_owned(), "b".to_owned()]).expect("a part");
        assert_eq!(every.reason, Some("In every group of this account"));
    }
}

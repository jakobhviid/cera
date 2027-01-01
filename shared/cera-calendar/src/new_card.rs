//! The new event's card as the event it will make (DESIGN.md, "The new event's card"; the events plan's EV2a, the
//! maintainer's "work is first class in the new card", 2026-12-30): what the card adds to the sentence's reading
//! ([`crate::quick`]), and every word and order its lines and its default button say, so GNOME and the Mac show the
//! same card.
//!
//! The sentence reads people ("with Jane") and a Proton Meet link ("on Meet"). The card adds people picked from the
//! account's contacts in its People line, makes any of them optional by its row's menu, and adds or leaves out a Proton
//! Meet link by its line, so a meeting is made without typing a word of it and without another window. [`Added`] holds
//! what the card added; [`Added::people`] is everyone the event invites, the sentence's first in the order typed, then
//! the card's in the order added; [`meet`] is what the Meet line says; [`lines`] is the card's lines in their order.
//!
//! The card's default button names what Return does ([`add_words`]: "Add", "Add and Invite Jane", "Add and Invite 3
//! People"), its tooltip says the whole of it ([`add_said`]), so the screen says what Enter does (Go To's test) and
//! no question follows Return: the button already named who is told (the second review's question 3, decided by the
//! maintainer 2026-12-30).

use std::collections::BTreeSet;

use crate::quick::{Contact, Dismissed, Reading};

/// The card's lines, in the order it shows them (the second review's R2): what the event is, then who, then where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// When, with what it overlaps under it.
    When,
    /// How it repeats: only where the sentence read a repeat.
    Repeat,
    /// The people invited, a row each, and Add People.
    People,
    /// Its reminders: only where the sentence read some (else the calendar's own, said nowhere on the new card).
    Reminders,
    Calendar,
    /// Proton Meet, or Add Proton Meet Link.
    Meet,
    Place,
    Notes,
}

/// The card's lines for `reading`, in order: Repeat and Reminders only where the sentence read them.
pub fn lines(reading: &Reading) -> Vec<LineKind> {
    let mut lines = vec![LineKind::When];
    if reading.repeat.is_some() {
        lines.push(LineKind::Repeat);
    }
    lines.push(LineKind::People);
    if !reading.reminders.is_empty() {
        lines.push(LineKind::Reminders);
    }
    lines.extend([LineKind::Calendar, LineKind::Meet, LineKind::Place, LineKind::Notes]);
    lines
}

/// What a line filled from the sentence says at its end: the words were read, and its × takes the reading back.
pub const FROM_WORDS: &str = "from your words";
/// The tooltip of [`FROM_WORDS`]'s button.
pub const TAKE_BACK: &str = "Take back what was read: its words stay in the title";
/// The People line's add.
pub const ADD_PEOPLE: &str = "Add People";
/// The Meet line's add.
pub const ADD_MEET: &str = "Add Proton Meet Link";
/// The field's words while nothing is typed in it.
pub const HINT: &str = "Type what, when, where and with whom, in English or Danish: “Lunch with Anna Friday 12:30 at Café Noir”";
/// The title line's tooltip: it is what the event will be called.
pub const TITLE_SAID: &str = "The title it will save, read from what you typed";
/// The button that grows the card into everything about the event.
pub const MORE: &str = "More…";

/// Someone the event invites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub email: String,
    /// Optional rather than required (Proton's `ROLE=OPT-PARTICIPANT`).
    pub optional: bool,
    /// Read from the sentence ("with Jane"), rather than added in the card.
    pub from_words: bool,
}

impl Person {
    /// The name, else the address.
    pub fn shown(&self) -> &str {
        if self.name.trim().is_empty() { &self.email } else { &self.name }
    }

    /// The first name, as the button says it ("Add and Invite Jane"); the address where there is no name.
    pub fn first_name(&self) -> &str {
        self.name.split_whitespace().next().unwrap_or(&self.email)
    }

    /// The person's row: the name over the address, "Optional" first where so; the address alone has no second line.
    pub fn words(&self) -> (String, String) {
        let named = !self.name.trim().is_empty();
        let second = match (named, self.optional) {
            (true, true) => format!("Optional · {}", self.email),
            (true, false) => self.email.clone(),
            (false, true) => "Optional".to_owned(),
            (false, false) => String::new(),
        };
        (self.shown().to_owned(), second)
    }

    /// The row's menu: Make Optional or Make Required, then Remove.
    pub fn menu(&self) -> [(PersonAct, &'static str); 2] {
        [if self.optional { (PersonAct::Required, "Make Required") } else { (PersonAct::Optional, "Make Optional") }, (PersonAct::Remove, "Remove")]
    }
}

/// What a person's row's menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonAct {
    Optional,
    Required,
    Remove,
}

/// What the card adds to the sentence: people picked in its People line, those made optional, and its Meet line's
/// choice (`Some(true)` added, `Some(false)` left out, `None` as the sentence and Proton's setting say).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Added {
    people: Vec<Contact>,
    /// The optional, by address in lower case: the sentence's as well as the card's.
    optional: BTreeSet<String>,
    pub meet: Option<bool>,
}

impl Added {
    /// Everyone the event invites: the sentence's people in the order typed, then those added in the card in the order
    /// added, each once (by address, whatever its case).
    pub fn people(&self, reading: &Reading) -> Vec<Person> {
        let mut people: Vec<Person> = Vec::new();
        let words = reading.invitees.iter().map(|contact| (contact, true));
        let added = self.people.iter().map(|contact| (contact, false));
        for (contact, from_words) in words.chain(added) {
            if people.iter().any(|person| person.email.eq_ignore_ascii_case(&contact.email)) {
                continue;
            }
            people.push(Person {
                name: contact.name.clone(),
                email: contact.email.clone(),
                optional: self.optional.contains(&contact.email.to_lowercase()),
                from_words,
            });
        }
        people
    }

    /// Adds `contact`, unless the event invites them already (by the sentence or the card); whether it was added.
    pub fn add(&mut self, reading: &Reading, contact: Contact) -> bool {
        if contact.email.trim().is_empty() || self.people(reading).iter().any(|person| person.email.eq_ignore_ascii_case(&contact.email)) {
            return false;
        }
        self.people.push(contact);
        true
    }

    /// Takes `email` off the event: one added in the card goes, and for one the sentence read, what to take back from
    /// it (their name stays in the title, as any reading taken back).
    pub fn remove(&mut self, email: &str) -> Option<Dismissed> {
        self.optional.remove(&email.to_lowercase());
        let before = self.people.len();
        self.people.retain(|person| !person.email.eq_ignore_ascii_case(email));
        (self.people.len() == before).then(|| Dismissed::Person(email.to_lowercase()))
    }

    /// Makes `email` optional, or required again.
    pub fn set_optional(&mut self, email: &str, optional: bool) {
        if optional {
            self.optional.insert(email.to_lowercase());
        } else {
            self.optional.remove(&email.to_lowercase());
        }
    }

    /// Whether the card itself adds anything to the event: a person, or a Meet link.
    pub fn adds_anything(&self) -> bool {
        !self.people.is_empty() || self.meet == Some(true)
    }
}

/// What the Meet line says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meet {
    /// No link: "Add Proton Meet Link".
    None,
    /// A link is made with the event: asked for in the sentence (`from_words`) or by the line.
    Asked { from_words: bool },
    /// Proton's Add Proton Meet Links Automatically adds one, the event having its first invitees.
    Automatic,
}

impl Meet {
    /// The line's words: what it is, and under it what happens.
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Meet::None => (ADD_MEET, ""),
            Meet::Asked { .. } => ("Proton Meet", "A link is made as the event is added"),
            Meet::Automatic => ("Proton Meet", "Added as the event is made, as your Proton setting asks"),
        }
    }

    pub fn is_some(self) -> bool {
        self != Meet::None
    }
}

/// The Meet line for the event the card makes: words of the sentence ask for a link whatever the line said before;
/// the line's own choice next; else Proton's setting (`automatic`) where the event gets its first invitees and has no
/// meeting of another service in its `place` or `notes` (`conference::adds_meet_link`).
pub fn meet(reading: &Reading, added: &Added, automatic: bool, people: usize, place: &str, notes: &str) -> Meet {
    if reading.meet {
        return Meet::Asked { from_words: true };
    }
    match added.meet {
        Some(true) => Meet::Asked { from_words: false },
        Some(false) => Meet::None,
        None if automatic && crate::conference::adds_meet_link(None, place, notes, 0, people) => Meet::Automatic,
        None => Meet::None,
    }
}

/// The default button's words, what Return does: "Add", "Add and Invite Jane", "Add and Invite 3 People".
pub fn add_words(people: &[Person]) -> String {
    match people {
        [] => "Add".to_owned(),
        [one] => format!("Add and Invite {}", one.first_name()),
        many => format!("Add and Invite {} People", many.len()),
    }
}

/// What the default button does, in full (its tooltip, and what a screen reader hears after its words): nothing while
/// nothing is changed or read, else "Adds the event", "… with a Proton Meet link", "… and sends Jane Doe the
/// invitation", "… Jane Doe and John Smith …", "… Jane Doe and 2 others …".
pub fn add_said(changed: bool, people: &[Person], meet: Meet) -> String {
    if !changed {
        return "Nothing to add yet: type what, when, where and with whom".to_owned();
    }
    let adds = if meet.is_some() { "Adds the event with a Proton Meet link" } else { "Adds the event" };
    match people {
        [] => adds.to_owned(),
        [one] => format!("{adds} and sends {} the invitation", one.shown()),
        [one, two] => format!("{adds} and sends {} and {} the invitation", one.shown(), two.shown()),
        [one, rest @ ..] => format!("{adds} and sends {} and {} others the invitation", one.shown(), rest.len()),
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::{Weekday, date};

    use super::*;
    use crate::quick::{self, Directory, Settings};

    fn read(text: &str, dismissed: &[Dismissed]) -> Reading {
        let zone = jiff::tz::TimeZone::get("Europe/Copenhagen").expect("a zone");
        let now = date(2026, 12, 30).at(10, 0, 0, 0).to_zoned(zone).expect("a time");
        let directory = Directory::new(vec![
            Contact { name: "Jane Doe".into(), email: "jane@example.com".into() },
            Contact { name: "John Smith".into(), email: "john@example.com".into() },
        ]);
        quick::read(text, &Settings { now: &now, week_start: Weekday::Monday, twelve_hour: false, day_first: true, chosen: None, directory: &directory, dismissed })
    }

    fn contact(name: &str, email: &str) -> Contact {
        Contact { name: name.into(), email: email.into() }
    }

    /// The sentence's people first, then the card's, each once; one already invited is not added again.
    #[test]
    fn people_are_the_sentences_then_the_cards_each_once() {
        let reading = read("Design review with Jane tomorrow 13", &[]);
        let mut added = Added::default();
        assert!(added.add(&reading, contact("John Smith", "john@example.com")));
        assert!(!added.add(&reading, contact("Jane", "JANE@example.com")), "invited by the sentence already");
        assert!(!added.add(&reading, contact("John", "john@example.com")), "added already");
        assert!(!added.add(&reading, contact("", " ")), "no address");
        let people = added.people(&reading);
        let shown: Vec<(&str, bool)> = people.iter().map(|person| (person.shown(), person.from_words)).collect();
        assert_eq!(shown, [("Jane Doe", true), ("John Smith", false)]);
    }

    /// Removing a person the card added takes them off; one the sentence read is taken back as their chip was.
    #[test]
    fn removing_a_person_takes_back_what_the_sentence_read() {
        let reading = read("Design review with Jane tomorrow 13", &[]);
        let mut added = Added::default();
        added.add(&reading, contact("John Smith", "john@example.com"));
        added.set_optional("JOHN@example.com", true);
        assert_eq!(added.remove("john@example.com"), None, "the card's own: gone");
        assert!(added.people(&reading).iter().all(|person| person.email != "john@example.com"));
        let back = added.remove("Jane@Example.com").expect("the sentence's");
        assert_eq!(back, Dismissed::Person("jane@example.com".into()));
        let again = read("Design review with Jane tomorrow 13", &[back]);
        assert!(added.people(&again).is_empty(), "no one invited");
        assert_eq!(again.title, "Design review with Jane", "the name stays in the title");
    }

    /// A row's menu makes the person optional or required again, the sentence's as well as the card's.
    #[test]
    fn a_row_makes_its_person_optional() {
        let reading = read("Sync with Jane", &[]);
        let mut added = Added::default();
        let jane = &added.people(&reading)[0];
        assert_eq!(jane.words(), ("Jane Doe".to_owned(), "jane@example.com".to_owned()));
        assert_eq!(jane.menu().map(|(_, words)| words), ["Make Optional", "Remove"]);
        added.set_optional("jane@example.com", true);
        let jane = &added.people(&reading)[0];
        assert!(jane.optional);
        assert_eq!(jane.words().1, "Optional · jane@example.com");
        assert_eq!(jane.menu()[0], (PersonAct::Required, "Make Required"));
        let typed = Person { name: String::new(), email: "ann@example.org".into(), optional: false, from_words: false };
        assert_eq!(typed.words(), ("ann@example.org".to_owned(), String::new()), "an address alone, no second line");
    }

    /// The button names what Return does; its tooltip says it whole.
    #[test]
    fn the_button_names_what_return_does() {
        let person = |name: &str, email: &str| Person { name: name.into(), email: email.into(), optional: false, from_words: false };
        let (jane, john, ann) = (person("Jane Doe", "jane@example.com"), person("John Smith", "john@example.com"), person("", "ann@example.org"));
        assert_eq!(add_words(&[]), "Add");
        assert_eq!(add_words(std::slice::from_ref(&john)), "Add and Invite John");
        assert_eq!(add_words(std::slice::from_ref(&ann)), "Add and Invite ann@example.org");
        assert_eq!(add_words(&[jane.clone(), john.clone(), ann.clone()]), "Add and Invite 3 People");
        assert_eq!(add_said(false, &[], Meet::None), "Nothing to add yet: type what, when, where and with whom");
        assert_eq!(add_said(true, &[], Meet::None), "Adds the event");
        assert_eq!(add_said(true, std::slice::from_ref(&john), Meet::Asked { from_words: true }), "Adds the event with a Proton Meet link and sends John Smith the invitation");
        assert_eq!(add_said(true, &[jane.clone(), john.clone()], Meet::Automatic), "Adds the event with a Proton Meet link and sends Jane Doe and John Smith the invitation");
        assert_eq!(add_said(true, &[jane, john, ann], Meet::None), "Adds the event and sends Jane Doe and 2 others the invitation");
    }

    /// The sentence's words ask for a link whatever the line said; the line's choice next; Proton's setting last, only
    /// for an event given its first invitees with no meeting of another service in its place or notes.
    #[test]
    fn the_meet_line_follows_the_words_the_line_and_the_setting() {
        let mut added = Added::default();
        let plain = read("Sync tomorrow 13", &[]);
        assert_eq!(meet(&plain, &added, true, 0, "", ""), Meet::None, "no one invited: the setting adds none");
        assert_eq!(meet(&plain, &added, true, 1, "", ""), Meet::Automatic);
        assert_eq!(meet(&plain, &added, false, 1, "", ""), Meet::None);
        assert_eq!(meet(&plain, &added, true, 1, "https://zoom.us/j/123", ""), Meet::None, "another service's meeting");
        added.meet = Some(false);
        assert_eq!(meet(&plain, &added, true, 1, "", ""), Meet::None, "Don't Add");
        added.meet = Some(true);
        assert_eq!(meet(&plain, &added, false, 0, "", ""), Meet::Asked { from_words: false });
        assert!(added.adds_anything());
        added.meet = Some(false);
        let words = read("Sync tomorrow 13 on Meet", &[]);
        assert_eq!(meet(&words, &added, false, 0, "", ""), Meet::Asked { from_words: true }, "the words ask again");
        assert_eq!(Meet::Asked { from_words: true }.words(), ("Proton Meet", "A link is made as the event is added"));
        assert_eq!(Meet::None.words(), ("Add Proton Meet Link", ""));
    }

    /// The lines are always in one order; Repeat and Reminders only where the sentence read them.
    #[test]
    fn the_lines_keep_one_order() {
        use LineKind::*;
        assert_eq!(lines(&read("Lunch", &[])), [When, People, Calendar, Meet, Place, Notes]);
        assert_eq!(lines(&read("Gym every Tuesday 18 remind me 10 min before", &[])), [When, Repeat, People, Reminders, Calendar, Meet, Place, Notes]);
    }
}

/// Whether the sentence's last word is settled: nothing typed, or a space or punctuation after it. The people it names
/// are settled then (their busy times may be asked, DESIGN.md, "Busy Times"), never as a word is typed; the placeholder
/// follows a time at once then, else after a pause.
pub fn last_word_settled(text: &str) -> bool {
    text.is_empty() || text.ends_with(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ';' | '!' | '?'))
}

#[cfg(test)]
mod settled_tests {
    use super::last_word_settled;

    #[test]
    fn a_word_is_settled_by_what_follows_it() {
        assert!(last_word_settled(""));
        assert!(last_word_settled("Lunch with Anna "));
        assert!(last_word_settled("Lunch with anna@example.com,"));
        assert!(!last_word_settled("Lunch with Ann"));
    }
}

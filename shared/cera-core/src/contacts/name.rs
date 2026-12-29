//! A contact's name in its parts (vCard N) and the name shown (FN) made from them (DESIGN.md, "The Contacts window",
//! the name in parts). Proton's web app edits only the first and last names and keeps FN apart ("Display name"); Cera
//! edits all five parts, as the people it is made for use prefixes and degrees all the time, and makes the name shown
//! from them until the person types one of their own.

use super::vcard::Property;
use crate::initials::{AFTER_A_COMMA, SUFFIXES, TITLES, is_one_of};

/// A name in the parts a card keeps (vCard N, RFC 6350 6.2.2; the web app's `honorificPrefixes`, `givenNames`,
/// `additionalNames`, `familyNames` and `honorificSuffixes`). A part that holds several values in the card ("Prof.,Dr.")
/// is them joined with spaces, as Proton's SDK reads them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameParts {
    pub prefix: String,
    pub first: String,
    pub middle: String,
    pub last: String,
    pub suffix: String,
}

impl NameParts {
    /// Whether every part is empty, so a card needs no N for it.
    pub fn is_empty(&self) -> bool {
        self.parts().iter().all(|part| part.trim().is_empty())
    }

    fn parts(&self) -> [&str; 5] {
        [&self.prefix, &self.first, &self.middle, &self.last, &self.suffix]
    }

    /// The parts with each trimmed.
    pub fn trimmed(&self) -> Self {
        let trim = |part: &String| part.trim().to_owned();
        Self { prefix: trim(&self.prefix), first: trim(&self.first), middle: trim(&self.middle), last: trim(&self.last), suffix: trim(&self.suffix) }
    }

    /// The name shown made from the parts: the prefix, the first, middle and last names, then the suffix after a comma
    /// ("Prof. Jane Doe, PhD"). Proton's web app makes a new contact's name of the first and last names alone, as its
    /// form has no other parts.
    pub fn display(&self) -> String {
        let parts = self.trimmed();
        let join = |words: &[&str]| words.iter().filter(|word| !word.is_empty()).copied().collect::<Vec<_>>().join(" ");
        let name = join(&[&parts.first, &parts.middle, &parts.last]);
        let head = join(&[&parts.prefix, &name]);
        match (head.is_empty(), parts.suffix.is_empty()) {
            (_, true) => head,
            (true, false) => parts.suffix,
            (false, false) => format!("{head}, {}", parts.suffix),
        }
    }

    /// The parts of a name written whole, for a card that has only its name shown (FN) or a name pasted: titles before
    /// it are the prefix and degrees after it the suffix, by `cera_core::initials`' lists, so "Prof. Dr. Jane Doe, PhD"
    /// is "Prof. Dr.", "Jane", "Doe" and "PhD"; "Doe, Jane" is the last name first. The last word is the last name and
    /// the words between the first and the last are the middle names. What does not look like a person's name (an
    /// address, a word in brackets) gives no parts.
    pub fn split(name: &str) -> Self {
        let name = name.trim();
        if name.is_empty() || name.contains(['@', '(', ')', '[', ']', '{', '}', '<', '>', '"']) {
            return Self::default();
        }
        let mut words: Vec<&str> = name.split_whitespace().collect();
        let mut suffix: Vec<&str> = Vec::new();
        while let [.., before, last] = words.as_slice()
            && (is_one_of(last, &SUFFIXES) || (before.ends_with(',') && is_one_of(last, &AFTER_A_COMMA)))
        {
            if let Some(word) = words.pop() {
                suffix.insert(0, word);
            }
        }
        let mut prefix: Vec<&str> = Vec::new();
        while words.len() > 1 && is_one_of(words[0], &TITLES) {
            prefix.push(words.remove(0));
        }
        let rest = words.join(" ");
        let rest = rest.trim_end_matches(',');
        let bare = |text: &str| text.split_whitespace().map(|word| word.trim_end_matches(',')).filter(|word| !word.is_empty()).map(str::to_owned).collect::<Vec<_>>();
        let (mut first, mut middle, mut last) = (String::new(), String::new(), String::new());
        match rest.split_once(',') {
            // "Doe, Jane Mary": the last name first.
            Some((before, after)) if bare(before).len() == 1 && !bare(after).is_empty() => {
                last = bare(before).join(" ");
                let after = bare(after);
                first.clone_from(&after[0]);
                middle = after[1..].join(" ");
            }
            // "Jane Doe, FRSA": what follows the comma is the suffix.
            Some((before, after)) => {
                suffix.insert(0, after.trim());
                let words = bare(before);
                Self::name_of(&words, &mut first, &mut middle, &mut last);
            }
            None => Self::name_of(&bare(rest), &mut first, &mut middle, &mut last),
        }
        let suffix = suffix.join(" ");
        Self { prefix: prefix.join(" "), first, middle, last, suffix: suffix.trim().trim_end_matches(',').to_owned() }
    }

    /// The first, middle and last names of `words`: one word is a first name; the last word of more is the last name.
    fn name_of(words: &[String], first: &mut String, middle: &mut String, last: &mut String) {
        match words {
            [] => {}
            [only] => first.clone_from(only),
            [head, between @ .., tail] => {
                first.clone_from(head);
                *middle = between.join(" ");
                last.clone_from(tail);
            }
        }
    }

    /// The name shown once the parts change from `before` to `after`: made from `after` while the name shown is empty
    /// or reads as `before` makes it, so it follows the parts; none once the person has typed a name of their own,
    /// which is kept as typed.
    pub fn follow(shown: &str, before: &Self, after: &Self) -> Option<String> {
        let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        (shown.trim().is_empty() || words(shown) == words(&before.display())).then(|| after.display())
    }

    /// The parts an N property holds (family; given; additional; prefixes; suffixes), each part's values joined with
    /// spaces.
    pub(crate) fn of_property(property: &Property) -> Self {
        let parts = property.lists();
        let part = |at: usize| parts.get(at).map(|values| values.iter().map(|value| value.trim()).filter(|value| !value.is_empty()).collect::<Vec<_>>().join(" ")).unwrap_or_default();
        Self { last: part(0), first: part(1), middle: part(2), prefix: part(3), suffix: part(4) }
    }

    /// The N property for the parts, each part one value.
    pub(crate) fn property(&self) -> Property {
        let parts = self.trimmed();
        Property::parts(None, "N", &[&parts.last, &parts.first, &parts.middle, &parts.prefix, &parts.suffix])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(prefix: &str, first: &str, middle: &str, last: &str, suffix: &str) -> NameParts {
        NameParts { prefix: prefix.to_owned(), first: first.to_owned(), middle: middle.to_owned(), last: last.to_owned(), suffix: suffix.to_owned() }
    }

    #[test]
    fn the_name_shown_is_made_of_the_parts_with_the_suffix_after_a_comma() {
        assert_eq!(parts("Prof.", "Jane", "", "Doe", "PhD").display(), "Prof. Jane Doe, PhD");
        assert_eq!(parts("Prof. Dr.", " Jane ", "Mary", "Doe", "PhD, MD").display(), "Prof. Dr. Jane Mary Doe, PhD, MD");
        assert_eq!(parts("", "Jane", "", "", "").display(), "Jane");
        assert_eq!(parts("Dr.", "", "", "", "").display(), "Dr.");
        assert_eq!(parts("", "", "", "", "PhD").display(), "PhD");
        assert_eq!(NameParts::default().display(), "");
    }

    #[test]
    fn a_name_written_whole_is_split_into_its_parts() {
        assert_eq!(NameParts::split("Prof. Jane Doe, PhD"), parts("Prof.", "Jane", "", "Doe", "PhD"));
        assert_eq!(NameParts::split("Prof. Dr. Jane Mary Doe, PhD, MD"), parts("Prof. Dr.", "Jane", "Mary", "Doe", "PhD, MD"));
        assert_eq!(NameParts::split("Jakob Hviid, PhD"), parts("", "Jakob", "", "Hviid", "PhD"));
        assert_eq!(NameParts::split("John Smith Jr."), parts("", "John", "", "Smith", "Jr."));
        assert_eq!(NameParts::split("Jane Doe, MA"), parts("", "Jane", "", "Doe", "MA"));
        assert_eq!(NameParts::split("Jane Doe, FRSA"), parts("", "Jane", "", "Doe", "FRSA"), "what follows a comma after a whole name");
        assert_eq!(NameParts::split("Doe, Jane Mary"), parts("", "Jane", "Mary", "Doe", ""), "the last name first");
        assert_eq!(NameParts::split("Dr. Doe, Jane"), parts("Dr.", "Jane", "", "Doe", ""));
        assert_eq!(NameParts::split("Ada"), parts("", "Ada", "", "", ""));
        assert_eq!(NameParts::split("Dr. Who"), parts("Dr.", "Who", "", "", ""));
        assert_eq!(NameParts::split("Minh Do"), parts("", "Minh", "", "Do", ""), "a degree's letters that are a name");
        assert_eq!(NameParts::split("Ludwig van Beethoven"), parts("", "Ludwig", "van", "Beethoven", ""));
        assert_eq!(NameParts::split("PhD"), parts("", "PhD", "", "", ""), "a name that is only a degree is a name");
        for none in ["", "  ", "jane@example.com", "Jane Doe (Work)", "\"Jane\""] {
            assert_eq!(NameParts::split(none), NameParts::default(), "{none}");
        }
    }

    #[test]
    fn a_split_name_made_again_reads_as_it_was_written() {
        for name in ["Prof. Jane Doe, PhD", "Prof. Dr. Jane Mary Doe, PhD, MD", "Ada", "Jane Doe", "Dr. Who", "Åsa Ödegård"] {
            assert_eq!(NameParts::split(name).display(), name);
        }
    }

    #[test]
    fn the_name_shown_follows_the_parts_until_it_is_typed() {
        let before = parts("", "Jane", "", "Doe", "");
        let after = parts("Prof.", "Jane", "", "Doe", "PhD");
        assert_eq!(NameParts::follow("Jane Doe", &before, &after).as_deref(), Some("Prof. Jane Doe, PhD"));
        assert_eq!(NameParts::follow(" Jane  Doe ", &before, &after).as_deref(), Some("Prof. Jane Doe, PhD"), "spaces aside");
        assert_eq!(NameParts::follow("", &before, &after).as_deref(), Some("Prof. Jane Doe, PhD"), "nothing typed");
        assert_eq!(NameParts::follow("Janie", &before, &after), None, "a name of the person's own stays");
    }

    #[test]
    fn n_is_read_and_written_in_its_order() {
        let read = NameParts::of_property(&Property { value: "Doe;Jane;Mary,Ann;Prof.,Dr.;PhD\\, MD".to_owned(), ..Property::text(None, "N", "") });
        assert_eq!(read, parts("Prof. Dr.", "Jane", "Mary Ann", "Doe", "PhD, MD"));
        assert_eq!(parts("Prof.", "Jane", "", "Doe", "PhD, MD").property().value, "Doe;Jane;;Prof.;PhD\\, MD");
        let short = NameParts::of_property(&Property { value: "Doe;Jane".to_owned(), ..Property::text(None, "N", "") });
        assert_eq!(short, parts("", "Jane", "", "Doe", ""), "parts missing at the end are empty");
    }
}

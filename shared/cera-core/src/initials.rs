//! The initials an avatar shows for a person, one rule for every avatar (DESIGN.md, "Sender pictures"): the message
//! list, the message head, Contacts and the sidebar's accounts. A name as a mail gives it often carries more than the
//! name: "Jakob Hviid, PhD" drew "JP" in the message head (its last word) beside "JH" in the list (seen 2026-12-29).
//! [`avatar_name`] is the name the initials (and an avatar's colour, which the platform draws from the same text) are
//! taken from; [`initials`] is what is drawn from it, the first letter of its first word and of its last, as
//! libadwaita's avatar takes them.

/// What may follow a name after a comma, or end it: degrees, generational suffixes and post-nominal letters, compared
/// without dots and case. Only these go: what else follows a comma ("Doe, Jane") is part of the name. A contact's name
/// is split into its parts by the same lists (`cera_core::contacts::NameParts::split`).
pub(crate) const SUFFIXES: [&str; 42] = [
    "phd", "dphil", "md", "mbbs", "dds", "dmd", "dvm", "jd", "llm", "llb", "edd", "dsc", "mba", "msc", "mphil", "meng",
    "beng", "bsc", "mph", "rn", "np", "cpa", "cfa", "pmp", "esq", "jr", "sr", "ii", "iii", "iv", "ret", "retd", "obe",
    "mbe", "cbe", "kbe", "frcp", "frcs", "facs", "ceng", "bs", "pe",
];

/// Degrees that are names too ("Minh Do", "Jack Ma"): left out only after a comma ("Jane Doe, MA").
pub(crate) const AFTER_A_COMMA: [&str; 4] = ["do", "ma", "ba", "ms"];

/// Titles before a name, left out when a name follows them, one or several ("Prof. Dr.").
pub(crate) const TITLES: [&str; 13] =
    ["dr", "prof", "mr", "mrs", "ms", "mx", "rev", "professor", "doctor", "miss", "sir", "dame", "fr"];

/// The name an avatar takes its initials from: `name` without what is in brackets (`(Work)`, `[Bot]`, `<address>`),
/// without quotes around it, without the titles before it ("Dr.", "Prof. Dr.") and without the degrees and suffixes
/// after it, with or without a comma ("Jakob Hviid, PhD", "John Smith Jr."). A name that is nothing but those is kept
/// as it is.
pub fn avatar_name(name: &str) -> String {
    let bare = without_brackets(name);
    let bare = bare.trim().trim_matches(['"', '\'']).trim();
    let mut words: Vec<&str> = bare.split_whitespace().collect();
    // Suffixes at the end, each with its comma, and a comma left hanging after the name.
    while let [.., before, last] = words.as_slice()
        && (is_one_of(last, &SUFFIXES) || (before.ends_with(',') && is_one_of(last, &AFTER_A_COMMA)))
    {
        words.pop();
    }
    if let Some(last) = words.last_mut() {
        *last = last.trim_end_matches(',');
    }
    while words.len() > 1 && is_one_of(words[0], &TITLES) {
        words.remove(0);
    }
    // A title alone is no name: "Dr. PhD" is kept as it is.
    if let [only] = words.as_slice()
        && is_one_of(only, &TITLES)
    {
        words.clear();
    }
    let kept = words.join(" ");
    if kept.is_empty() { name.trim().to_owned() } else { kept }
}

/// The initials an avatar shows for `name`: the first letter of [`avatar_name`]'s first word and of its last, in
/// capitals ("JH" for "Jakob Hviid, PhD"); one letter for one word, none for no name. The name is composed first
/// (NFC), so a letter written with a combining accent keeps it ("E\u{301}mile" gives "É", as "Émile" does).
pub fn initials(name: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let name = avatar_name(name).nfc().collect::<String>().to_uppercase();
    let mut letters = String::new();
    letters.extend(name.chars().next());
    if let Some((_, last)) = name.rsplit_once(' ') {
        letters.extend(last.chars().next());
    }
    letters
}

/// Whether `word` (its dots and a trailing comma aside) is one of `list`.
pub(crate) fn is_one_of(word: &str, list: &[&str]) -> bool {
    let bare: String = word.chars().filter(|character| !matches!(character, '.' | ',')).collect::<String>().to_lowercase();
    !bare.is_empty() && list.contains(&bare.as_str())
}

/// `name` without what is in round, square, curly or angle brackets, the brackets with it.
fn without_brackets(name: &str) -> String {
    let mut kept = String::with_capacity(name.len());
    let mut depth = 0usize;
    for character in name.chars() {
        match character {
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth = depth.saturating_sub(1),
            _ if depth == 0 => kept.push(character),
            _ => {}
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_degree_after_a_comma_is_not_the_last_name() {
        assert_eq!(initials("Jakob Hviid, PhD"), "JH");
        assert_eq!(avatar_name("Jakob Hviid, PhD"), "Jakob Hviid");
        assert_eq!(initials("Jane Doe, M.D."), "JD");
        assert_eq!(initials("Jane Doe, PhD, MD"), "JD");
        assert_eq!(initials("John Smith, Jr."), "JS");
        assert_eq!(initials("John Smith Jr."), "JS");
        assert_eq!(initials("John Smith III"), "JS");
        assert_eq!(initials("Jane Doe MBA"), "JD");
        assert_eq!(initials("Jane Doe, MA"), "JD");
        // A degree's letters that are a name too stay a name without a comma.
        assert_eq!(initials("Minh Do"), "MD");
        assert_eq!(initials("Jack Ma"), "JM");
    }

    #[test]
    fn brackets_quotes_and_titles_go() {
        assert_eq!(initials("Jane Doe (Work)"), "JD");
        assert_eq!(initials("John Smith [Bot]"), "JS");
        assert_eq!(initials("\"Jane Doe\" <jane@example.com>"), "JD");
        assert_eq!(initials("Dr. Jane Doe"), "JD");
        assert_eq!(initials("Prof Jane Doe, PhD"), "JD");
        assert_eq!(initials("Prof. Dr. Jane Doe"), "JD", "every title before the name");
        assert_eq!(initials("Professor Jane Doe"), "JD");
    }

    #[test]
    fn the_rest_is_drawn_as_it_always_was() {
        assert_eq!(initials("Jane Doe"), "JD");
        assert_eq!(initials("Jane Mary Doe"), "JD");
        assert_eq!(initials("Proton"), "P");
        assert_eq!(initials("jane@example.com"), "J");
        assert_eq!(initials("Doe, Jane"), "DJ", "what follows a comma is part of the name unless it is a suffix");
        assert_eq!(initials("Åsa Ödegård"), "ÅÖ");
        assert_eq!(initials(""), "");
        // A name that is nothing but a title or a suffix is kept.
        assert_eq!(avatar_name("PhD"), "PhD");
        assert_eq!(avatar_name("Dr."), "Dr.");
        assert_eq!(avatar_name("(Work)"), "(Work)");
    }

    /// Initials handle empty and single names, Unicode, addresses, quotes, brackets and long names.
    #[test]
    fn initials_handle_empty_single_unicode_and_long_names() {
        assert_eq!(avatar_name(""), "");
        assert_eq!(avatar_name(" \t "), "");
        assert_eq!(initials(" \t "), "");
        assert_eq!(avatar_name("j"), "j");
        assert_eq!(initials("j"), "J");
        assert_eq!(avatar_name("😀"), "😀");
        assert_eq!(initials("Émile Example"), "ÉE");
        assert_eq!(avatar_name("E\u{301}mile Example"), "E\u{301}mile Example");
        assert_eq!(initials("李 例"), "李例");
        assert_eq!(avatar_name("jane@example.org"), "jane@example.org");
        assert_eq!(initials("jane@example.org"), "J");
        assert_eq!(avatar_name("'Jane Doe'"), "Jane Doe");
        assert_eq!(initials("Jane {Work} Doe"), "JD");
        assert_eq!(initials("Jane Mary Anne Elizabeth Catherine Doe"), "JD");
        assert_eq!(initials("E\u{301}mile Example"), "ÉE", "a combining accent kept, as the composed letter's");
        assert_eq!(avatar_name("Dr. PhD"), "Dr. PhD", "nothing but a title and a degree is kept as it is");
        assert_eq!(avatar_name("Dr. Jane Doe, PhD"), "Jane Doe");
    }
}

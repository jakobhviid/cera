//! New Contact from pasted text (DESIGN.md, "The Contacts window"; Cardhop's entry): "Anna Berg anna@example.com +45
//! 1234 5678 Acme", an email's signature, a few lines copied from a web page. The text is read into the fields of a
//! contact that the form shows before anything is saved, so every guess can be corrected; nothing here asks Proton
//! or the person.
//!
//! What is read: a name (the words before the first address, number or label, "Berg, Anna" turned round, the part of
//! "Anna Berg <anna@example.com>" before the angle), email addresses, phone numbers (digits with `+`, spaces, dashes and
//! brackets, six digits or more), a birthday after "born", "birthday", "bday" or "b.", a postal address (a line of a
//! postal code and a town, the line before it the street, the line after it a country), an organisation (the first
//! line of words that is nothing else, or the words after the data on the first line), a job title (a signature's line
//! between the name and the organisation), a website (a line that is a web address), and whatever is left as notes.
//! Titles and degrees around the name stay in it ("Prof. Jane Doe, PhD"), which the form splits into the name's parts.

use super::{Birthday, ContactFields, Organization, PostalAddress};

/// The words that name a kind of number or address, taken out of the line they label.
const LABELS: [&str; 17] =
    ["mobile", "mob", "cell", "phone", "tel", "telephone", "tlf", "mobil", "work", "home", "email", "e-mail", "mail", "fax", "office", "private", "direct"];

/// The words that introduce a birthday.
const BIRTHDAY_WORDS: [&str; 5] = ["born", "birthday", "bday", "b.", "birth"];

/// The contact `text` describes. Nothing in it that is a contact's gives fields with nothing in them, never an error.
pub fn parse_pasted(text: &str) -> ContactFields {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    let mut fields = ContactFields::default();
    let mut name_words: Vec<String> = Vec::new();
    // Lines that are nothing but words, which an address, the organisation or the notes may claim.
    let mut plain: Vec<Option<String>> = Vec::new();

    for (at, line) in lines.iter().enumerate() {
        let read = read_line(line);
        fields.emails.extend(read.emails);
        fields.phones.extend(read.phones);
        if read.birthday.is_some() {
            fields.birthday = read.birthday;
        }
        if at == 0 {
            // The first line leads with the name; what follows the data on it is the organisation.
            if read.has_data {
                name_words = read.before;
                if !read.after.is_empty() {
                    fields.organizations.push(Organization::named(read.after));
                }
                plain.push(None);
            } else {
                plain.push(Some(read.before.join(" ")));
            }
        } else if read.has_data {
            if !read.after.is_empty() && !read.before.is_empty() {
                // "Acme, Odense  +45 …": words either side of the data are notes, not guessed at.
                fields.notes.push(line.to_string());
            } else if let Some(words) = Some(read.before.join(" ")).filter(|words| !words.is_empty()).or(Some(read.after).filter(|words| !words.is_empty())) {
                if fields.organizations.is_empty() {
                    fields.organizations.push(Organization::named(words));
                } else {
                    fields.notes.push(words);
                }
            }
            plain.push(None);
        } else {
            plain.push(Some(line.to_string()));
        }
    }

    // The first line was only words: it is the name (more than one line) or the name and what follows it (one line,
    // "Anna Berg Acme" being too short to tell apart, all of it the name).
    if name_words.is_empty()
        && let Some(Some(first)) = plain.first_mut().map(Option::take)
    {
        let (name, comma_rest) = split_name(&first);
        name_words = name.split_whitespace().map(str::to_owned).collect();
        fields.organizations.extend(comma_rest.map(Organization::named));
    }
    fields.name = tidy_name(&name_words.join(" "));

    // Postal lines in the rest: a postal code and a town, the line before the street, the line after the country. A line
    // used is taken out (none).
    let mut at = 1;
    while at < plain.len() {
        // "1600 Pennsylvania Ave NW" above "Washington, DC 20500" is the street, not a postal line.
        let street_above_us_town = plain.get(at + 1).cloned().flatten().is_some_and(|next| us_town(&next).is_some());
        if !street_above_us_town
            && let Some((postal_code, city)) = plain[at].as_deref().and_then(postal_and_town)
        {
            let mut address = PostalAddress { postal_code, city, ..PostalAddress::default() };
            plain[at] = None;
            if at > 1
                && let Some(street) = plain[at - 1].take()
            {
                address.street = street;
            }
            let country = plain.get(at + 1).cloned().flatten().filter(|text| text.split_whitespace().count() <= 3 && !text.chars().any(|c| c.is_ascii_digit()));
            if let Some(country) = country {
                address.country = country;
                plain[at + 1] = None;
            }
            fields.addresses.push(address);
        }
        at += 1;
    }
    // The same on one line: "Vestergade 12, 5000 Odense C".
    for line in plain.iter_mut().skip(1) {
        let found = line.as_deref().and_then(|text| {
            let (street, rest) = text.rsplit_once(',')?;
            let (postal_code, city) = postal_and_town(rest.trim())?;
            Some((street.trim().to_owned(), postal_code, city))
        });
        if let Some((street, postal_code, city)) = found {
            fields.addresses.push(PostalAddress { street, postal_code, city, ..PostalAddress::default() });
            *line = None;
        }
    }
    // A line that is a web address is a website.
    for line in plain.iter_mut().skip(1) {
        if line.as_deref().is_some_and(is_web_address) {
            fields.websites.extend(line.take());
        }
    }
    // A signature's lines after the name are the job title, then the organisation ("Anna Berg", "Senior Engineer",
    // "Acme"): when the two lines right after the name are both words, the first is the title, the second the
    // organisation.
    let words = |line: &Option<String>| line.as_deref().is_some_and(|text| !text.chars().any(|c| c.is_ascii_digit()));
    if fields.organizations.is_empty() && plain.len() > 2 && words(&plain[1]) && words(&plain[2]) {
        fields.titles.extend(plain[1].take());
        fields.organizations.extend(plain[2].take().map(Organization::named));
    }
    for line in plain.into_iter().skip(1).flatten() {
        if fields.organizations.is_empty() && !line.chars().any(|c| c.is_ascii_digit()) {
            fields.organizations.push(Organization::named(line));
        } else {
            fields.notes.push(line);
        }
    }

    if fields.name.is_empty()
        && let Some(email) = fields.emails.first()
    {
        fields.name = name_from_address(email);
    }
    fields.emails.dedup();
    fields.phones.dedup();
    fields
}

/// What one line holds.
#[derive(Default)]
struct Line {
    emails: Vec<String>,
    phones: Vec<String>,
    birthday: Option<Birthday>,
    /// The words before the first address, number or label.
    before: Vec<String>,
    /// The words after the last of them.
    after: String,
    has_data: bool,
}

fn read_line(line: &str) -> Line {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut read = Line::default();
    let mut at = 0;
    let mut seen = false;
    let mut after: Vec<&str> = Vec::new();
    while at < tokens.len() {
        let token = tokens[at];
        let bare = token.trim_matches(|c: char| matches!(c, '<' | '>' | ',' | ';' | '(' | ')' | '"'));
        if let Some(email) = email_of(bare) {
            read.emails.push(email);
            seen = true;
            after.clear();
            // A name written "Anna Berg <anna@…>" ends at the angle.
            at += 1;
            continue;
        }
        let word = bare.trim_end_matches(':').to_lowercase();
        if BIRTHDAY_WORDS.contains(&word.as_str())
            && let Some((birthday, used)) = birthday_after(&tokens[at + 1..])
        {
            read.birthday = Some(birthday);
            seen = true;
            after.clear();
            at += 1 + used;
            continue;
        }
        if LABELS.contains(&word.as_str()) && (token.ends_with(':') || phone_run(&tokens[at + 1..]).is_some() || email_follows(&tokens[at + 1..])) {
            seen = true;
            at += 1;
            continue;
        }
        if let Some((phone, used)) = phone_run(&tokens[at..]) {
            read.phones.push(phone);
            seen = true;
            after.clear();
            at += used;
            continue;
        }
        if seen {
            after.push(token);
        } else {
            read.before.push(token.trim_matches('"').to_owned());
        }
        at += 1;
    }
    read.has_data = seen;
    read.after = after.join(" ").trim_matches(|c: char| matches!(c, ',' | ';' | '-' | '|' | '/')).trim().to_owned();
    read
}

/// The address in `token`, if it is one (an `@` with something either side and a dot after it).
fn email_of(token: &str) -> Option<String> {
    let token = token.strip_prefix("mailto:").unwrap_or(token).trim_end_matches(['.', ':']);
    let (local, domain) = token.split_once('@')?;
    let good = |text: &str| !text.is_empty() && !text.contains(['@', '<', '>', ' ']);
    (good(local) && good(domain) && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')).then(|| token.to_owned())
}

fn email_follows(tokens: &[&str]) -> bool {
    tokens.first().is_some_and(|token| email_of(token.trim_matches(|c: char| matches!(c, '<' | '>' | ',' | ';' | '('))).is_some())
}

/// A phone number at the start of `tokens`: how it is written and how many tokens it took. Six digits at least and no
/// more than fifteen (E.164's longest), in tokens of digits and `+ - . ( )` only.
fn phone_run(tokens: &[&str]) -> Option<(String, usize)> {
    let allowed = |token: &str| !token.is_empty() && token.chars().all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | '(' | ')'));
    let digits = |token: &str| token.chars().filter(char::is_ascii_digit).count();
    let mut used = 0;
    let mut total = 0;
    for token in tokens {
        let bare = token.trim_end_matches(',');
        if !allowed(bare) || digits(bare) == 0 || (used > 0 && bare.starts_with('+')) {
            break;
        }
        used += 1;
        total += digits(bare);
        if token.ends_with(',') {
            break;
        }
    }
    // A run that is more than fifteen digits was two numbers or something else: take what makes a number.
    while used > 0 && total > 15 {
        used -= 1;
        total -= digits(tokens[used]);
    }
    if used == 0 || !(6..=15).contains(&total) {
        return None;
    }
    // A date ("1985-03-04") is not a number; nor is a lone postal code (fewer digits than six, caught above).
    let text = tokens[..used].join(" ").trim_end_matches(',').to_owned();
    (!looks_like_date(&text)).then_some((text, used))
}

fn looks_like_date(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    matches!(parts.as_slice(), [year, month, day] if year.len() == 4 && month.len() == 2 && day.len() == 2 && parts.iter().all(|part| part.bytes().all(|b| b.is_ascii_digit())))
}

/// A birthday in the tokens after a word like "born", and how many tokens it took.
fn birthday_after(tokens: &[&str]) -> Option<(Birthday, usize)> {
    for used in (1..=3.min(tokens.len())).rev() {
        let typed = tokens[..used].join(" ");
        let typed = typed.trim_end_matches([',', ';']);
        if let Ok(Some(birthday @ Birthday::Date { .. })) = Birthday::parse(typed) {
            return Some((birthday, used));
        }
    }
    None
}

/// "5000 Odense C" as a postal code and a town: four or five digits, then words.
fn postal_and_town(line: &str) -> Option<(String, String)> {
    if let Some(found) = us_town(line) {
        return Some(found);
    }
    let (code, town) = line.split_once(' ')?;
    let digits = (code.len() == 4 || code.len() == 5) && code.bytes().all(|b| b.is_ascii_digit());
    let mut town = town.trim();
    let mut code = code.to_owned();
    // The Netherlands: four digits and two capital letters, "1012 AB Amsterdam".
    if code.len() == 4
        && let Some((letters, rest)) = town.split_once(' ')
        && letters.len() == 2
        && letters.bytes().all(|b| b.is_ascii_uppercase())
        && !rest.trim().is_empty()
    {
        code = format!("{code} {letters}");
        town = rest.trim();
    }
    // A town begins with a capital letter, which leaves out "2026 was a good year" and the like.
    (digits && town.chars().next().is_some_and(char::is_uppercase) && !town.chars().any(|c| c.is_ascii_digit()))
        .then(|| (code, town.to_owned()))
}

/// The United States' town line, "Washington, DC 20500": the town with its state, and the ZIP code.
fn us_town(line: &str) -> Option<(String, String)> {
    let (town, rest) = line.rsplit_once(',')?;
    let (state, zip) = rest.trim().split_once(' ')?;
    let zip_ok = zip.len() == 5 && zip.bytes().all(|b| b.is_ascii_digit())
        || zip.len() == 10 && zip.as_bytes()[5] == b'-' && zip.bytes().enumerate().all(|(at, b)| at == 5 || b.is_ascii_digit());
    let town = town.trim();
    (state.len() == 2 && state.bytes().all(|b| b.is_ascii_uppercase()) && zip_ok && town.chars().next().is_some_and(char::is_uppercase))
        .then(|| (zip.to_owned(), format!("{town}, {state}")))
}

/// "Berg, Anna" turned to "Anna Berg"; a comma after more than that (or after a two-word name) ends the name and the
/// rest is returned.
fn split_name(first: &str) -> (String, Option<String>) {
    // "Jane Doe, PhD, MD": degrees after the comma are the name's.
    let degrees = first.split_once(',').is_some_and(|(_, after)| {
        let words: Vec<&str> = after.split([',', ' ']).filter(|word| !word.is_empty()).collect();
        !words.is_empty()
            && words.iter().all(|word| {
                crate::initials::is_one_of(word, &crate::initials::SUFFIXES) || crate::initials::is_one_of(word, &crate::initials::AFTER_A_COMMA)
            })
    });
    if degrees {
        return (first.trim().trim_end_matches(',').to_owned(), None);
    }
    match first.split_once(',') {
        Some((before, after)) if !after.trim().is_empty() => {
            let (before, after) = (before.trim(), after.trim());
            if before.split_whitespace().count() == 1 && after.split_whitespace().count() <= 2 && !after.chars().any(|c| c.is_ascii_digit()) {
                (format!("{after} {before}"), None)
            } else {
                (before.to_owned(), Some(after.to_owned()))
            }
        }
        _ => (first.trim_end_matches(',').to_owned(), None),
    }
}

/// Whether `line` is a web address alone: `https://`, `http://` or `www.` and no spaces.
fn is_web_address(line: &str) -> bool {
    let lower = line.trim().to_ascii_lowercase();
    !lower.contains(char::is_whitespace) && ["https://", "http://", "www."].iter().any(|start| lower.starts_with(start) && lower.len() > start.len())
}

/// A name with the stray punctuation of a signature taken off.
fn tidy_name(name: &str) -> String {
    let (turned, _) = split_name(name);
    turned.trim_matches(|c: char| matches!(c, ',' | ';' | '-' | '|' | '"' | '<' | '>')).trim().to_owned()
}

/// A name guessed from an address, for a paste that is only an address: "anna.berg@example.com" is "Anna Berg".
fn name_from_address(address: &str) -> String {
    let local = address.split('@').next().unwrap_or_default();
    local
        .split(['.', '_', '-', '+'])
        .filter(|word| !word.is_empty() && !word.bytes().all(|b| b.is_ascii_digit()))
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_is_a_name_an_address_a_number_and_an_organisation() {
        let fields = parse_pasted("Anna Berg anna@example.com +45 1234 5678 Acme");
        assert_eq!(fields.name, "Anna Berg");
        assert_eq!(fields.emails, ["anna@example.com"]);
        assert_eq!(fields.phones, ["+45 1234 5678"]);
        assert_eq!(fields.organizations, [Organization::named("Acme")]);
        assert!(fields.notes.is_empty() && fields.addresses.is_empty());
    }

    #[test]
    fn an_address_in_angle_brackets_ends_the_name() {
        let fields = parse_pasted("Anna Berg <anna@example.com>");
        assert_eq!((fields.name.as_str(), fields.emails.as_slice()), ("Anna Berg", ["anna@example.com".to_owned()].as_slice()));
        let fields = parse_pasted("\"Berg, Anna\" <anna@example.com>");
        assert_eq!(fields.name, "Anna Berg");
    }

    #[test]
    fn several_lines_make_an_address_an_organisation_a_birthday_and_labelled_numbers() {
        let fields = parse_pasted(
            "Berg, Anna\nAcme A/S\nVestergade 12\n5000 Odense C\nDenmark\nmobile +45 12 34 56 78\nwork: 65 12 34 56\nanna@acme.dk\nborn 1985-03-04",
        );
        assert_eq!(fields.name, "Anna Berg");
        assert_eq!(fields.organizations, [Organization::named("Acme A/S")]);
        assert_eq!(
            fields.addresses,
            [PostalAddress {
                street: "Vestergade 12".to_owned(),
                postal_code: "5000".to_owned(),
                city: "Odense C".to_owned(),
                region: String::new(),
                country: "Denmark".to_owned()
            }]
        );
        assert_eq!(fields.phones, ["+45 12 34 56 78", "65 12 34 56"]);
        assert_eq!(fields.emails, ["anna@acme.dk"]);
        assert_eq!(fields.birthday, Some(Birthday::Date { year: Some(1985), month: 3, day: 4 }));
        assert!(fields.notes.is_empty(), "{:?}", fields.notes);
    }

    #[test]
    fn a_postal_code_and_a_date_are_not_numbers() {
        let fields = parse_pasted("Anna Berg\n5000 Odense\nanna@example.com 1985-03-04");
        assert!(fields.phones.is_empty(), "{:?}", fields.phones);
        assert_eq!(fields.addresses.len(), 1);
        assert_eq!(fields.addresses[0].city, "Odense");
    }

    #[test]
    fn an_address_on_one_line_is_split_and_what_fits_nowhere_is_a_note() {
        let fields = parse_pasted("Anna Berg\nanna@example.com\nVestergade 12, 5000 Odense C\nLikes cake 42 times");
        assert_eq!(fields.addresses[0].street, "Vestergade 12");
        assert_eq!(fields.addresses[0].postal_code, "5000");
        assert_eq!(fields.addresses[0].city, "Odense C");
        assert_eq!(fields.notes, ["Likes cake 42 times"]);
    }

    #[test]
    fn only_an_address_gives_a_name_guessed_from_it_and_nothing_gives_nothing() {
        assert_eq!(parse_pasted("anna.berg@example.com").name, "Anna Berg");
        assert_eq!(parse_pasted("anna@example.com").name, "Anna");
        let nothing = parse_pasted("   \n  ");
        assert_eq!(nothing, ContactFields::default());
        // Words alone are a name.
        assert_eq!(parse_pasted("Anna Berg").name, "Anna Berg");
    }

    #[test]
    fn a_signature_of_a_few_lines_is_read() {
        let fields = parse_pasted("Best regards,\nJohn Smith\nSenior Engineer\nTel: +1 (555) 123-4567\njohn@smith.example");
        // The sign-off is a guess too wide to make: the first line is the name, and the person edits it.
        assert_eq!(fields.phones, ["+1 (555) 123-4567"]);
        assert_eq!(fields.emails, ["john@smith.example"]);
    }

    #[test]
    fn a_signature_block_is_read_with_its_contact_details() {
        let fields = parse_pasted(
            "Anna Berg\nSenior Engineer\nAcme\n+45 12 34 56 78\nanna@example.com\nhttps://example.com",
        );
        assert_eq!(fields.name, "Anna Berg");
        assert_eq!(fields.phones, ["+45 12 34 56 78"]);
        assert_eq!(fields.emails, ["anna@example.com"]);
        assert_eq!(fields.organizations, [Organization::named("Acme")]);
        assert_eq!(fields.titles, ["Senior Engineer"]);
        assert_eq!(fields.websites, ["https://example.com"]);
        assert!(fields.notes.is_empty(), "{:?}", fields.notes);
    }

    #[test]
    fn titles_and_degrees_stay_in_the_name() {
        let fields = parse_pasted("Prof. Jane Doe, PhD\nAssociate Professor\nUniversity of Southern Denmark\njane@example.com");
        assert_eq!(fields.name, "Prof. Jane Doe, PhD");
        assert!(fields.organizations.iter().all(|organization| organization.name != "PhD"), "{:?}", fields.organizations);
        assert_eq!(fields.titles, ["Associate Professor"]);
        assert_eq!(fields.organizations, [Organization::named("University of Southern Denmark")]);
        assert_eq!(parse_pasted("Jakob Hviid, PhD jakob@example.com").name, "Jakob Hviid, PhD");
        assert_eq!(parse_pasted("Jane Doe, PhD, MD").name, "Jane Doe, PhD, MD");
        assert_eq!(parse_pasted("Berg, Anna").name, "Anna Berg", "a name turned round is still turned back");
    }

    #[test]
    fn danish_letters_in_a_name_are_kept() {
        let fields = parse_pasted("Ægir Ølsen å@example.com");
        assert_eq!(fields.name, "Ægir Ølsen");
        assert_eq!(fields.emails, ["å@example.com"]);
    }

    #[test]
    fn danish_address_with_country_is_read() {
        let fields = parse_pasted("Anna Berg\nVestergade 12\n5000 Odense C\nDenmark");
        assert_eq!(
            fields.addresses,
            [PostalAddress {
                street: "Vestergade 12".to_owned(),
                postal_code: "5000".to_owned(),
                city: "Odense C".to_owned(),
                region: String::new(),
                country: "Denmark".to_owned()
            }]
        );
    }

    #[test]
    fn danish_address_on_one_line_is_read() {
        let fields = parse_pasted("Anna Berg\nVestergade 12, 5000 Odense C");
        assert_eq!(fields.addresses.len(), 1);
        let address = &fields.addresses[0];
        assert_eq!(address.street, "Vestergade 12");
        assert_eq!(address.postal_code, "5000");
        assert_eq!(address.city, "Odense C");
    }

    #[test]
    fn danish_letters_in_town_names_are_read() {
        let aarhus = parse_pasted("Anna Berg\nVestergade 12\n8000 Århus C");
        assert_eq!(aarhus.addresses.len(), 1);
        assert_eq!(aarhus.addresses[0].postal_code, "8000");
        assert_eq!(aarhus.addresses[0].city, "Århus C");

        let copenhagen = parse_pasted("Anna Berg\nVestergade 12\n2100 København Ø");
        assert_eq!(copenhagen.addresses.len(), 1);
        assert_eq!(copenhagen.addresses[0].postal_code, "2100");
        assert_eq!(copenhagen.addresses[0].city, "København Ø");
    }

    #[test]
    fn german_address_is_read() {
        let fields = parse_pasted("Anna Berg\nHauptstraße 5\n10115 Berlin\nDeutschland");
        assert_eq!(fields.addresses.len(), 1);
        let address = &fields.addresses[0];
        assert_eq!(address.street, "Hauptstraße 5");
        assert_eq!(address.postal_code, "10115");
        assert_eq!(address.city, "Berlin");
        assert_eq!(address.country, "Deutschland");
    }

    #[test]
    fn two_addresses_in_one_block_are_read() {
        let fields = parse_pasted(
            "Anna Berg\nVestergade 12\n5000 Odense C\nDenmark\nHauptstraße 5\n10115 Berlin\nDeutschland",
        );
        assert_eq!(
            fields.addresses,
            [
                PostalAddress {
                    street: "Vestergade 12".to_owned(),
                    postal_code: "5000".to_owned(),
                    city: "Odense C".to_owned(),
                    region: String::new(),
                    country: "Denmark".to_owned()
                },
                PostalAddress {
                    street: "Hauptstraße 5".to_owned(),
                    postal_code: "10115".to_owned(),
                    city: "Berlin".to_owned(),
                    region: String::new(),
                    country: "Deutschland".to_owned()
                }
            ]
        );
    }

    #[test]
    fn a_lowercase_town_does_not_lose_contact_details() {
        let fields = parse_pasted("Anna Berg\n1234 abc\nanna@example.com\n+45 12 34 56 78");
        assert!(fields.addresses.is_empty(), "{:?}", fields.addresses);
        assert_eq!(fields.emails, ["anna@example.com"]);
        assert_eq!(fields.phones, ["+45 12 34 56 78"]);
    }

    #[test]
    fn a_year_followed_by_words_does_not_lose_contact_details() {
        let fields = parse_pasted("Anna Berg\n2026 was a good year\nanna@example.com\n+45 12 34 56 78");
        assert!(fields.addresses.is_empty(), "{:?}", fields.addresses);
        assert_eq!(fields.emails, ["anna@example.com"]);
        assert_eq!(fields.phones, ["+45 12 34 56 78"]);
    }

    #[test]
    fn phone_numbers_and_years_on_their_own_lines_are_not_addresses() {
        let fields = parse_pasted("Anna Berg\n+45 12 34 56 78\n2026");
        assert!(fields.addresses.is_empty());
        assert_eq!(fields.phones, ["+45 12 34 56 78"]);
    }

    #[test]
    fn uk_address_does_not_lose_contact_details() {
        let fields = parse_pasted(
            "Anna Berg\n10 Downing Street\nLondon SW1A 2AA\nanna@example.com\n+44 20 7946 0958",
        );
        assert_eq!(fields.emails, ["anna@example.com"]);
        assert_eq!(fields.phones, ["+44 20 7946 0958"]);
    }

    #[test]
    fn us_address_does_not_lose_contact_details() {
        let fields = parse_pasted(
            "Anna Berg\n1600 Pennsylvania Ave NW\nWashington, DC 20500\nanna@example.com\n+1 202 555 0123",
        );
        assert_eq!(fields.addresses.len(), 1, "{:?}", fields.addresses);
        let address = &fields.addresses[0];
        assert_eq!((address.street.as_str(), address.postal_code.as_str(), address.city.as_str()), ("1600 Pennsylvania Ave NW", "20500", "Washington, DC"));
        assert_eq!(fields.emails, ["anna@example.com"]);
        assert_eq!(fields.phones, ["+1 202 555 0123"]);
    }

    #[test]
    fn dutch_address_does_not_lose_contact_details() {
        let fields = parse_pasted("Anna Berg\n1012 AB Amsterdam\nanna@example.com\n+31 20 123 4567");
        assert_eq!(fields.addresses.len(), 1, "{:?}", fields.addresses);
        assert_eq!((fields.addresses[0].postal_code.as_str(), fields.addresses[0].city.as_str()), ("1012 AB", "Amsterdam"));
        assert_eq!(fields.emails, ["anna@example.com"]);
        assert_eq!(fields.phones, ["+31 20 123 4567"]);
    }
}

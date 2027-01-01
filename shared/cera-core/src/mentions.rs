//! @mentions in the composer's text (the maintainer, 2027-01-01, D-0065; DESIGN.md, "The composer", An @mention):
//! writing @ and a contact's name suggests the person, choosing one writes "@Anna Berg" in the text linked to them and
//! puts them in To, and Backspace takes a whole name back one word at a time. The rules are here, so GNOME and the Mac
//! do the same; a platform draws the list and edits its own text view.
//!
//! - **Which text is a mention:** a run of the text linked to `mailto:` an address whose words begin with "@"
//!   ([`mentioned`]). So the link to the person is the draft's own HTML (`<a href="mailto:anna@example.com">@Anna
//!   Berg</a>`), kept at Proton as any link is, read back when the draft opens, and sent as it is: every mail app shows
//!   it as a link that writes to the person. Outlook's and Gmail's mentions are the same kind of link, so theirs read
//!   as mentions too.
//! - **When the list opens** ([`typing`]): an "@" at a word's start (the line's start, after a space or an opening
//!   bracket or quote), followed by a letter, up to the caret; so "anna@example.com" never opens it and "@ " never
//!   does (Outlook's way to write "@" alone). The name may run over spaces, as a name does, four words at most.
//! - **Its rows** ([`choices`]): the people of every open account (the recipients' suggestions, read from the store,
//!   nothing asked of Proton), ranked by Go To's engine on what follows the "@", one row per address, at most
//!   [`ROWS`]; a row of someone already a recipient says where ("In Cc"), since Enter then adds nobody.
//! - **What Enter writes** ([`written`]): "@" and the contact's name (the address where it has none), linked.
//! - **Backspace** at a mention's end ([`shortened`]) takes its last word while it has two or more, the rest still
//!   linked to the person; with one word left it takes the whole mention.
//! - **To follows the mentions** ([`Added::follow`]): a person mentioned who is no recipient is put in To; the last
//!   mention of someone a mention put there taken out of the text takes them out of To again (Gmail's way; Outlook
//!   leaves them, which its own help warns of). Someone in To, Cc or Bcc before is never moved or taken out.

use crate::composer::{Block, Document, Inline};
use crate::recipients::typing::Completion;
use crate::recipients::{Address, Field, SuggestionKind};

/// The sign that begins a mention.
pub const SIGN: char = '@';

/// At most this many rows show in the list.
pub const ROWS: usize = 8;

/// A mention's name is at most this many words while it is typed, and this many characters.
const WORDS: usize = 4;
const LONGEST: usize = 48;

/// The mention being typed: where its "@" is in the text given to [`typing`] (a byte offset) and what follows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typing {
    pub at: usize,
    pub query: String,
}

/// The mention being typed at the end of `before`, the caret's line up to the caret, if one is: an "@" at a word's
/// start, a letter after it, and no more than a name after that. A platform asks only outside a link and a kept block,
/// with nothing selected, and in a rich draft (a plain-text draft has no links, so no mentions: Outlook's way too).
pub fn typing(before: &str) -> Option<Typing> {
    let at = before.rfind(SIGN)?;
    let opens = before[..at].chars().next_back().is_none_or(|c| c.is_whitespace() || "([{\"'“‘«".contains(c));
    let query = &before[at + SIGN.len_utf8()..];
    let first = query.chars().next()?;
    let words = query.split(' ').count();
    let fits = first.is_alphabetic()
        && query.chars().count() <= LONGEST
        && words <= WORDS
        && !query.contains("  ")
        && !query.contains(['\n', '\t', SIGN, ',', ';', '<', '>']);
    (opens && fits).then(|| Typing { at, query: query.to_owned() })
}

/// A row of the list: a person by one of their addresses, and the field they are in already, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub name: String,
    pub email: String,
    pub already: Option<Field>,
}

/// What a row says: the name (the address where there is none), the address under it, its kind dim at its end, a note
/// where Enter adds nobody ("In Cc"), and what a screen reader says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceWords {
    pub title: String,
    pub detail: Option<String>,
    pub kind: &'static str,
    pub note: Option<String>,
    pub spoken: String,
}

impl Choice {
    pub fn words(&self) -> ChoiceWords {
        let title = if self.name.trim().is_empty() { self.email.clone() } else { self.name.clone() };
        let detail = (!title.eq_ignore_ascii_case(&self.email)).then(|| self.email.clone());
        let note = self.already.map(|field| format!("In {}", field.name()));
        let spoken = [Some(title.as_str()), detail.as_deref(), note.as_deref(), Some("Person")].into_iter().flatten().collect::<Vec<_>>().join(", ");
        ChoiceWords { title, detail, kind: "Person", note, spoken }
    }

    /// The row as Go To's person row ([`crate::one_list::person_row`]), so a platform draws its picture and work line
    /// as every list of people does; Enter writes the mention, so it opens nothing ("›" is off).
    pub fn row(&self) -> crate::goto::Row {
        let mut row = crate::one_list::person_row(&self.name, Some(&self.email), None, None);
        row.opens = false;
        row
    }

    /// The person it writes to, for To.
    pub fn address(&self) -> Address {
        Address { name: self.name.clone(), email: self.email.clone() }
    }
}

/// The rows for `query` (what follows the "@"), from `completion` (the recipients' suggestions), each marked with the
/// field of `fields` that holds the address already.
pub fn choices(completion: &Completion, query: &str, fields: &[(Field, Vec<String>)]) -> Vec<Choice> {
    completion
        .people(query, ROWS)
        .into_iter()
        .filter_map(|suggestion| {
            let SuggestionKind::Person { email, .. } = &suggestion.kind else { return None };
            let already = fields.iter().find(|(_, held)| held.iter().any(|known| known.eq_ignore_ascii_case(email))).map(|(field, _)| *field);
            let name = if suggestion.name.eq_ignore_ascii_case(email) { String::new() } else { suggestion.name.clone() };
            Some(Choice { name, email: email.clone(), already })
        })
        .collect()
}

/// What choosing `choice` writes in the text: "@" and the name (the address where it has none), and the link it
/// carries, `mailto:` and the address.
pub fn written(choice: &Choice) -> (String, String) {
    let name = if choice.name.trim().is_empty() { choice.email.as_str() } else { choice.name.trim() };
    (format!("{SIGN}{name}"), format!("mailto:{}", choice.email))
}

/// The address a run of text mentions: its words begin with "@" and it is linked to `mailto:` an address. None for
/// every other run, a `mailto:` link written by hand too.
pub fn mentioned<'a>(text: &str, link: Option<&'a str>) -> Option<&'a str> {
    let address = link?.strip_prefix("mailto:")?;
    let address = address.split('?').next().unwrap_or(address);
    let named = text.trim_start().strip_prefix(SIGN)?;
    (named.chars().next().is_some_and(|c| !c.is_whitespace()) && crate::recipients::address(address).is_some()).then_some(address)
}

/// What Backspace at the end of the mention `text` leaves of it: the text without its last word and the spaces before
/// it, while it names two words or more ("@Anna Maria Berg" to "@Anna Maria"); none when one word is left, and the
/// whole mention goes. A word is what spaces part (simple matching: "Anne-Marie" is one).
pub fn shortened(text: &str) -> Option<&str> {
    let text = text.trim_end();
    let cut = text.rfind(char::is_whitespace)?;
    let kept = text[..cut].trim_end();
    (kept.len() > SIGN.len_utf8()).then_some(kept)
}

/// The people the text of `document` mentions, in order, each address once, named as the mention says (without its
/// "@"). Kept blocks (a quote, the signature) mention no one.
pub fn in_document(document: &Document) -> Vec<Address> {
    let mut found: Vec<Address> = Vec::new();
    fn content(inlines: &[Inline], found: &mut Vec<Address>) {
        for inline in inlines {
            if let Inline::Text(text) = inline
                && let Some(email) = mentioned(&text.text, text.link.as_deref())
                && !found.iter().any(|known| known.email.eq_ignore_ascii_case(email))
            {
                let name = text.text.trim().trim_start_matches(SIGN).to_owned();
                found.push(Address { name, email: email.to_owned() });
            }
        }
    }
    fn blocks(list: &[Block], found: &mut Vec<Address>) {
        for block in list {
            match block {
                Block::Paragraph(paragraph) => content(&paragraph.content, found),
                Block::List(list) => list.items.iter().for_each(|item| content(&item.content, found)),
                Block::Quote(quote) => blocks(&quote.blocks, found),
                Block::Kept(_) => {}
            }
        }
    }
    blocks(&document.normalized().blocks, &mut found);
    found
}

/// What a change of the mentions does to To ([`Added::follow`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// People to put in To.
    pub add: Vec<Address>,
    /// Addresses to take out of To.
    pub remove: Vec<String>,
}

impl Change {
    pub fn is_empty(&self) -> bool {
        self.add.is_empty() && self.remove.is_empty()
    }
}

/// The addresses a mention put in To, held by a composer while it is open (not saved with the draft: a draft opened
/// again keeps its recipients as they are, and removing a mention then takes no one out of To).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Added {
    addresses: Vec<String>,
}

impl Added {
    /// Follows a change of the text's mentions from `before` to `now` ([`in_document`]), `to` the addresses in To and
    /// `recipients` every address in To, Cc and Bcc: a person newly mentioned who is no recipient goes in To; a person
    /// no longer mentioned at all whom a mention put in To leaves it. A person taken out of To by hand is forgotten
    /// here, so their mention left in the text puts no one back.
    pub fn follow(&mut self, before: &[Address], now: &[Address], to: &[String], recipients: &[String]) -> Change {
        let has = |list: &[String], email: &str| list.iter().any(|known| known.eq_ignore_ascii_case(email));
        let mentions = |list: &[Address], email: &str| list.iter().any(|known| known.email.eq_ignore_ascii_case(email));
        self.addresses.retain(|email| has(to, email));
        let mut change = Change::default();
        for person in now {
            if !mentions(before, &person.email) && !has(recipients, &person.email) && !change.add.iter().any(|known| known.email.eq_ignore_ascii_case(&person.email)) {
                change.add.push(person.clone());
                self.addresses.push(person.email.clone());
            }
        }
        for person in before {
            if !mentions(now, &person.email) && has(&self.addresses, &person.email) {
                self.addresses.retain(|email| !email.eq_ignore_ascii_case(&person.email));
                change.remove.push(person.email.clone());
            }
        }
        change
    }

    /// Whether a mention put `email` in To.
    pub fn holds(&self, email: &str) -> bool {
        self.addresses.iter().any(|known| known.eq_ignore_ascii_case(email))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composer::{Paragraph, Text};
    use crate::recipients::Suggestion;

    fn person(name: &str, email: &str) -> Suggestion {
        Suggestion { key: email.to_owned(), name: name.to_owned(), kind: SuggestionKind::Person { email: email.to_owned(), proton: true } }
    }

    fn address(name: &str, email: &str) -> Address {
        Address { name: name.to_owned(), email: email.to_owned() }
    }

    #[test]
    fn an_at_sign_at_a_words_start_and_a_letter_begin_a_mention() {
        assert_eq!(typing("Thanks @an"), Some(Typing { at: 7, query: "an".to_owned() }));
        assert_eq!(typing("@Anna Be"), Some(Typing { at: 0, query: "Anna Be".to_owned() }), "a name runs over a space");
        assert_eq!(typing("(@bo"), Some(Typing { at: 1, query: "bo".to_owned() }), "after an opening bracket");
        assert_eq!(typing("Hej @Søren"), Some(Typing { at: 4, query: "Søren".to_owned() }));
        assert_eq!(typing("anna@example"), None, "an address being typed is no mention");
        assert_eq!(typing("Hi @"), None, "nothing after the sign yet");
        assert_eq!(typing("Hi @ anna"), None, "a space after the sign writes the sign alone, as in Outlook");
        assert_eq!(typing("at @5pm"), None, "a letter first");
        assert_eq!(typing("@Anna  "), None, "two spaces end a name");
        assert_eq!(typing("@Anna Maria de la Cruz"), None, "five words is no name being typed");
        assert_eq!(typing("@Anna, and"), None, "a comma ends it");
    }

    #[test]
    fn the_rows_are_people_ranked_as_go_to_ranks_and_say_who_is_a_recipient_already() {
        let completion = Completion::new(vec![
            person("Anna Berg", "anna@example.com"),
            person("Anders Lind", "anders@example.com"),
            person("Bo Lind", "bo@example.com"),
            Suggestion { key: "g".into(), name: "Annual party".into(), kind: SuggestionKind::Group { members: vec![address("Bo", "bo@example.com")] } },
        ]);
        let fields = [(Field::To, vec![]), (Field::Cc, vec!["ANNA@example.com".to_owned()]), (Field::Bcc, vec![])];
        let rows = choices(&completion, "an", &fields);
        let emails: Vec<&str> = rows.iter().map(|row| row.email.as_str()).collect();
        assert_eq!(emails, ["anna@example.com", "anders@example.com"], "people only, no group");
        assert_eq!(rows[0].already, Some(Field::Cc));
        let words = rows[0].words();
        assert_eq!((words.title.as_str(), words.detail.as_deref(), words.kind, words.note.as_deref()), ("Anna Berg", Some("anna@example.com"), "Person", Some("In Cc")));
        assert_eq!(words.spoken, "Anna Berg, anna@example.com, In Cc, Person");
        assert_eq!(rows[1].words().note, None, "Enter puts them in To: no note");
        assert!(choices(&completion, "lind", &fields).iter().all(|row| row.email != "anna@example.com"));
        let row = rows[1].row();
        assert_eq!((row.title.as_str(), row.opens), ("Anders Lind", false), "Go To's person row, opening nothing");
    }

    #[test]
    fn a_mention_is_at_and_the_name_linked_to_the_person() {
        let anna = Choice { name: "Anna Berg".into(), email: "anna@example.com".into(), already: None };
        assert_eq!(written(&anna), ("@Anna Berg".to_owned(), "mailto:anna@example.com".to_owned()));
        let nameless = Choice { name: String::new(), email: "bo@example.com".into(), already: None };
        assert_eq!(written(&nameless).0, "@bo@example.com");
        assert_eq!(mentioned("@Anna Berg", Some("mailto:anna@example.com")), Some("anna@example.com"));
        assert_eq!(mentioned("@Anna", Some("mailto:anna@example.com?subject=x")), Some("anna@example.com"));
        assert_eq!(mentioned("Anna Berg", Some("mailto:anna@example.com")), None, "a link written by hand");
        assert_eq!(mentioned("@Anna", Some("https://example.com")), None);
        assert_eq!(mentioned("@Anna", None), None);
        assert_eq!(mentioned("@ ", Some("mailto:anna@example.com")), None);
    }

    #[test]
    fn backspace_takes_a_name_back_one_word_at_a_time() {
        assert_eq!(shortened("@Anna Maria Berg"), Some("@Anna Maria"));
        assert_eq!(shortened("@Anna Maria"), Some("@Anna"));
        assert_eq!(shortened("@Anna"), None, "one word left: the whole mention goes");
        assert_eq!(shortened("@Anne-Marie Holm"), Some("@Anne-Marie"), "a hyphen keeps a word whole");
        assert_eq!(shortened("@Anna  Berg "), Some("@Anna"));
    }

    #[test]
    fn the_mentions_of_a_document_are_its_linked_at_names() {
        let linked = |words: &str, email: &str| Inline::Text(Text { text: words.into(), link: Some(format!("mailto:{email}")), ..Text::default() });
        let plain = |words: &str| Inline::Text(Text { text: words.into(), ..Text::default() });
        let document = Document {
            blocks: vec![
                Block::Paragraph(Paragraph { style: None, content: vec![plain("Hi "), linked("@Anna", "anna@example.com"), plain(" and "), linked("@Bo Lind", "bo@example.com")] }),
                Block::Paragraph(Paragraph { style: None, content: vec![linked("@Anna Berg", "anna@example.com"), plain(" "), linked("write to me", "me@example.com")] }),
            ],
        };
        assert_eq!(in_document(&document), [address("Anna", "anna@example.com"), address("Bo Lind", "bo@example.com")]);
        // Read back from the HTML it is sent as, the mention is the same.
        assert_eq!(in_document(&Document::from_html(&document.to_html())), in_document(&document));
    }

    #[test]
    fn to_follows_the_mentions() {
        let anna = address("Anna Berg", "anna@example.com");
        let bo = address("Bo", "bo@example.com");
        let mut added = Added::default();
        // Anna mentioned, no recipient: into To.
        let change = added.follow(&[], std::slice::from_ref(&anna), &[], &[]);
        assert_eq!(change, Change { add: vec![anna.clone()], remove: vec![] });
        let to = vec!["anna@example.com".to_owned()];
        // Bo mentioned, already in Cc: nobody added; Anna shortened to "@Anna": still mentioned, nothing changes.
        let short = address("Anna", "anna@example.com");
        let all = vec!["anna@example.com".to_owned(), "bo@example.com".to_owned()];
        assert!(added.follow(std::slice::from_ref(&anna), &[short.clone(), bo.clone()], &to, &all).is_empty());
        // Bo's mention gone: he stays in Cc, a mention did not put him there.
        assert!(added.follow(&[short.clone(), bo.clone()], std::slice::from_ref(&short), &to, &all).is_empty());
        // Anna's last mention gone: out of To, as a mention put her there.
        let change = added.follow(std::slice::from_ref(&short), &[], &to, &all);
        assert_eq!(change, Change { add: vec![], remove: vec!["anna@example.com".to_owned()] });
        // Undo brings the mention back: into To again.
        assert_eq!(added.follow(&[], std::slice::from_ref(&anna), &[], &[]).add, std::slice::from_ref(&anna));
        // Taken out of To by hand: forgotten, and the mention's removal takes no one out.
        assert!(added.follow(std::slice::from_ref(&anna), std::slice::from_ref(&anna), &[], &[]).is_empty());
        assert!(!added.holds("anna@example.com"));
        assert!(added.follow(std::slice::from_ref(&anna), &[], &[], &[]).is_empty());
        // Someone in To before the mention is never taken out by it.
        let mut added = Added::default();
        assert!(added.follow(&[], std::slice::from_ref(&anna), &to, &to).is_empty());
        assert!(added.follow(std::slice::from_ref(&anna), &[], &to, &to).is_empty());
    }
}

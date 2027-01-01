//! The text rules of an @mention (DESIGN.md, "The composer", An @mention), the part that needs no contact, no store and
//! no Proton: which text begins a mention, which run is one, what Backspace takes back and whether a space follows a
//! chosen one. `cera_core::mentions` re-exports them and adds the rest (the people offered, whom To follows), GNOME
//! reads them there, and the Mac's app reads them here through `cera-client` (a key press cannot wait for the core
//! process), so both platforms do the same by one rule.

/// The sign that begins a mention.
pub const SIGN: char = '@';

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

/// The address a run of text mentions, `valid` the test of an address: its words begin with "@" and it is linked to
/// `mailto:` an address. None for every other run, a `mailto:` link written by hand too.
pub fn mentioned_by<'a>(text: &str, link: Option<&'a str>, valid: impl Fn(&str) -> bool) -> Option<&'a str> {
    let address = link?.strip_prefix("mailto:")?;
    let address = address.split('?').next().unwrap_or(address);
    let named = text.trim_start().strip_prefix(SIGN)?;
    (named.chars().next().is_some_and(|c| !c.is_whitespace()) && valid(address)).then_some(address)
}

/// A plain test of an address for the app, which holds none of Proton's: one "@" with something either side, a dot in
/// the domain and no space. The core's own test (Proton's) decides what puts anyone in To; this only tells the app a
/// mention from other linked text under Backspace.
pub fn looks_like_an_address(address: &str) -> bool {
    let Some((local, domain)) = address.split_once('@') else { return false };
    !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.') && !address.contains(char::is_whitespace) && !domain.contains('@')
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

/// Whether a space is written after a chosen mention, `next` the character that follows the caret: none before a space
/// or a mark that ends a phrase.
pub fn space_follows(next: Option<char>) -> bool {
    next.is_none_or(|next| next != ' ' && !",.;:!?)]}".contains(next))
}

/// [`typing`] for an app that counts text in UTF-16 units, as a text view does: where the "@" is in `before` in those
/// units, and what follows it.
pub fn typing_units(before: &str) -> Option<(u32, String)> {
    let typing = typing(before)?;
    let at = u32::try_from(before[..typing.at].encode_utf16().count()).ok()?;
    Some((at, typing.query))
}

/// What Backspace at the end of the run `text` linked to `link` leaves of it, in UTF-16 units: how many of its units
/// stay (none: the whole mention goes), or None where the run is no mention and Backspace is the text's own.
pub fn kept_units(text: &str, link: Option<&str>) -> Option<u32> {
    mentioned_by(text, link, looks_like_an_address)?;
    let kept = shortened(text).map_or(0, |kept| kept.encode_utf16().count());
    u32::try_from(kept).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_text_view_counts_in_utf16_units() {
        // "😀" is two UTF-16 units, four bytes.
        assert_eq!(typing_units("😀 @Søren"), Some((3, "Søren".to_owned())));
        assert_eq!(typing_units("Hej @Søren"), Some((4, "Søren".to_owned())));
        assert_eq!(typing_units("no sign"), None);
    }

    #[test]
    fn backspace_takes_a_name_back_one_word_at_a_time() {
        assert_eq!(shortened("@Anna Maria Berg"), Some("@Anna Maria"));
        assert_eq!(shortened("@Anna Maria"), Some("@Anna"));
        assert_eq!(shortened("@Anna"), None, "one word left: the whole mention goes");
        assert_eq!(shortened("@Anne-Marie Holm"), Some("@Anne-Marie"), "a hyphen keeps a word whole");
        assert_eq!(shortened("@Anna  Berg "), Some("@Anna"));
        let link = Some("mailto:anna@example.com");
        assert_eq!(kept_units("@Anna Maria Berg", link), Some("@Anna Maria".len() as u32));
        assert_eq!(kept_units("@Anna", link), Some(0), "the whole mention goes");
        assert_eq!(kept_units("@Søren Øster", Some("mailto:s@example.com")), Some("@Søren".encode_utf16().count() as u32));
        assert_eq!(kept_units("Anna Berg", link), None, "a link written by hand is the text's own");
        assert_eq!(kept_units("@Anna", Some("https://example.com")), None);
        assert_eq!(kept_units("@Anna", None), None);
    }

    #[test]
    fn a_space_follows_a_mention_unless_a_space_or_a_mark_does() {
        assert!(space_follows(None));
        assert!(space_follows(Some('a')));
        assert!(space_follows(Some('\n')));
        assert!(!space_follows(Some(' ')));
        assert!(!space_follows(Some(',')));
        assert!(!space_follows(Some(')')));
    }

    #[test]
    fn a_plain_test_of_an_address() {
        assert!(looks_like_an_address("anna@example.com"));
        assert!(!looks_like_an_address("anna"));
        assert!(!looks_like_an_address("@example.com"));
        assert!(!looks_like_an_address("anna@example"));
        assert!(!looks_like_an_address("anna @example.com"));
        assert!(!looks_like_an_address("a@b@example.com"));
    }
}

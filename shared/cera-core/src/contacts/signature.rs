//! A sender's signature, taken from a message they wrote, for Add to Contacts… (DESIGN.md, "One person popover
//! everywhere"): the block of their own part that says who they are, read by New Contact's Paste Details
//! ([`super::parse_pasted`]) into the fields a form shows before anything is saved. All on this computer: the text is
//! the store's, and nothing in it is fetched.
//!
//! The signature is the last thing the sender wrote, never what they quote: the quoted part goes first (a
//! `<blockquote>`, a mail program's quote block, `>` lines, and everything from a reply's "On … wrote:" or a forward's
//! "Original Message" line on). Then, in order: the signature block a mail program marks as one (Proton's, Gmail's,
//! Thunderbird's, Outlook's), the lines after a `-- ` line, the lines after the last closing ("Best regards,", "Med
//! venlig hilsen"), or the last paragraph when it is short and opens with the sender's name.

use super::ContactFields;
use super::pasted::parse_pasted;

/// The most lines a signature is taken with; what follows is a disclaimer or a banner.
const LONGEST: usize = 10;
/// A line longer than this ends the signature: a disclaimer's sentence, not a line of a card.
const WIDEST: usize = 100;

/// The closing words a signature follows, lowercased; a line is a closing when it is one of them, alone or with a
/// comma and a name after ("Cheers, Anna").
const CLOSINGS: &[&str] = &[
    "best regards",
    "kind regards",
    "warm regards",
    "warmest regards",
    "many regards",
    "regards",
    "best",
    "best wishes",
    "all the best",
    "cheers",
    "thanks",
    "thank you",
    "many thanks",
    "thanks again",
    "sincerely",
    "yours sincerely",
    "yours faithfully",
    "yours truly",
    "yours",
    "take care",
    "br",
    "kr",
    "med venlig hilsen",
    "venlig hilsen",
    "de bedste hilsner",
    "bedste hilsner",
    "bedste hilsen",
    "mange hilsner",
    "hilsen",
    "mvh",
    "vh",
    "kh",
    "med vänliga hälsningar",
    "vänliga hälsningar",
    "hälsningar",
    "med vennlig hilsen",
    "vennlig hilsen",
    "mit freundlichen grüßen",
    "freundliche grüße",
    "viele grüße",
    "beste grüße",
    "liebe grüße",
    "gruß",
    "grüße",
    "cordialement",
    "bien à vous",
    "bien cordialement",
    "met vriendelijke groet",
    "groeten",
];

/// The lines that open a reply's or a forward's quoted part, lowercased: what follows them is someone else's.
fn opens_quote(line: &str) -> bool {
    let lower = line.trim().to_lowercase();
    let dashes = |text: &str| text.trim_matches(|c: char| c == '-' || c == '\u{2010}' || c == ' ').to_owned();
    if ["original message", "forwarded message", "oprindelig meddelelse", "videresendt meddelelse", "ursprüngliche nachricht"]
        .contains(&dashes(&lower).as_str())
    {
        return true;
    }
    // "On Mon, 1 Dec 2026 at 10:00, Anna <anna@…> wrote:", and its cousins in the languages Cera's people write.
    let wrote = [("on ", " wrote:"), ("den ", " skrev:"), ("d. ", " skrev:"), ("am ", " schrieb:"), ("le ", " a écrit :"), ("le ", " a écrit:"), ("op ", " schreef:")];
    if wrote.iter().any(|(start, end)| lower.starts_with(start) && lower.ends_with(end)) {
        return true;
    }
    // Outlook's line under the reply, and its header block: "From: Anna", then "Sent:" or "Date:".
    lower.len() >= 20 && lower.chars().all(|c| c == '_')
}

/// Whether `line` is one of a mail program's own, not the sender's ("Sent with Proton Mail secure email.").
fn program_line(line: &str) -> bool {
    let lower = line.trim().to_lowercase();
    ["sent with proton mail", "sent from my ", "sent from proton mail", "get outlook for", "sendt fra min ", "von meinem "].iter().any(|start| lower.starts_with(start))
}

/// Whether `line` is a closing, and the words after its comma ("Cheers, Anna" gives "Anna").
fn closing(line: &str) -> Option<String> {
    let lower = line.trim().to_lowercase();
    let (head, rest) = match lower.split_once(',') {
        Some((head, rest)) => (head.trim(), rest.trim()),
        None => (lower.trim_end_matches(['.', '!', '-', ' ']), ""),
    };
    if !CLOSINGS.contains(&head.trim_end_matches(['.', '!', ' '])) || rest.split_whitespace().count() > 3 {
        return None;
    }
    // The name after the comma as the sender wrote it, not lowercased.
    let original = line.trim().split_once(',').map(|(_, after)| after.trim().to_owned()).unwrap_or_default();
    Some(original)
}

/// The sender's own part of a plain text body: up to the first line that opens a quote, without `>` lines.
fn own_part(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut own = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if opens_quote(line) {
            break;
        }
        // A header block: "From: …" with "Sent:", "Date:" or "To:" just under it.
        let lower = line.trim().to_lowercase();
        if (lower.starts_with("from:") || lower.starts_with("fra:") || lower.starts_with("von:"))
            && lines.get(at + 1).is_some_and(|next| {
                let next = next.trim().to_lowercase();
                ["sent:", "date:", "to:", "sendt:", "dato:", "til:", "gesendet:", "an:"].iter().any(|label| next.starts_with(label))
            })
        {
            break;
        }
        if line.trim_start().starts_with('>') || program_line(line) {
            continue;
        }
        own.push(line.trim_end().to_owned());
    }
    while own.last().is_some_and(|line| line.trim().is_empty()) {
        own.pop();
    }
    own
}

/// The lines of a signature that begins at `lines`: up to [`LONGEST`] that are not empty, ending before a line too
/// long for a card or a second empty line together (a disclaimer set apart).
fn block(lines: &[String]) -> Vec<String> {
    let mut taken = Vec::new();
    let mut empty = 0;
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            empty += 1;
            if empty >= 2 && !taken.is_empty() {
                break;
            }
            continue;
        }
        empty = 0;
        if line.chars().count() > WIDEST || line.chars().all(|c| !c.is_alphanumeric()) {
            if taken.is_empty() {
                continue;
            }
            break;
        }
        taken.push(line.to_owned());
        if taken.len() == LONGEST {
            break;
        }
    }
    taken
}

/// Whether `line` opens with a word of `name` (a signature's first line is the name, "Anna" of "Anna Berg").
fn names(line: &str, name: &str) -> bool {
    let words: Vec<String> = name.split_whitespace().map(str::to_lowercase).filter(|word| word.chars().count() > 1).collect();
    let line = line.to_lowercase();
    !words.is_empty() && line.split(|c: char| !c.is_alphanumeric()).any(|word| words.iter().any(|name| name == word))
}

/// The signature of a plain text body, its lines, or none when there is nothing to take.
fn plain_signature(text: &str, name: &str) -> Option<Vec<String>> {
    let own = own_part(text);
    // The `-- ` line (RFC 3676's signature line, which some programs trim to "--").
    if let Some(at) = own.iter().rposition(|line| line == "-- " || line.trim() == "--") {
        let taken = block(&own[at + 1..]);
        return (!taken.is_empty()).then_some(taken);
    }
    // The last closing, its name after the comma the signature's first line.
    if let Some((at, after)) = own.iter().enumerate().rev().find_map(|(at, line)| closing(line).map(|after| (at, after))) {
        let mut taken = block(&own[at + 1..]);
        if !after.is_empty() {
            taken.insert(0, after);
        }
        return (!taken.is_empty()).then_some(taken);
    }
    // The last paragraph, short and opening with the sender's name.
    let start = own.iter().rposition(|line| line.trim().is_empty()).map_or(0, |at| at + 1);
    let last: Vec<String> = own[start..].iter().map(|line| line.trim().to_owned()).collect();
    let short = !last.is_empty() && last.len() <= 8 && last.iter().all(|line| line.chars().count() <= 60);
    (short && start > 0 && names(&last[0], name)).then_some(last)
}

/// The classes and IDs that mark a mail program's quote: what is inside is someone else's.
const QUOTE_MARKS: &[&str] = &["quote", "moz-cite-prefix", "divrplyfwdmsg", "appendonsend", "mail_attribution", "x_divrplyfwdmsg"];
/// The classes and IDs that mark the sender's signature block, by mail program.
const SIGNATURE_MARKS: &[&str] = &["protonmail_signature_block-user", "gmail_signature", "moz-signature", "signature"];

/// The signature of an HTML body, its lines: the block a mail program marks, or the plain text rules on what is left
/// once the quotes are out.
fn html_signature(html: &str, name: &str) -> Option<Vec<String>> {
    use kuchikiki::traits::TendrilSink as _;

    let document = kuchikiki::parse_html().one(html);
    let marks = |node: &kuchikiki::NodeRef, marks: &[&str]| -> bool {
        let Some(element) = node.as_element() else { return false };
        let attributes = element.attributes.borrow();
        let said = format!("{} {}", attributes.get("class").unwrap_or_default(), attributes.get("id").unwrap_or_default()).to_lowercase();
        said.split_whitespace().any(|word| marks.iter().any(|mark| if *mark == "quote" { word.contains(mark) } else { word == *mark }))
    };
    // Quotes out: a blockquote, a quote block, and in Outlook's way everything after the reply's line.
    let quoted: Vec<kuchikiki::NodeRef> = document
        .descendants()
        .filter(|node| node.as_element().is_some_and(|element| element.name.local.as_ref() == "blockquote") || marks(node, QUOTE_MARKS))
        .collect();
    for node in quoted {
        let mut after = node.following_siblings().collect::<Vec<_>>();
        let outlook = node.as_element().is_some_and(|element| {
            let attributes = element.attributes.borrow();
            ["divrplyfwdmsg", "appendonsend", "x_divrplyfwdmsg"].contains(&attributes.get("id").unwrap_or_default().to_lowercase().as_str())
        });
        node.detach();
        if outlook {
            after.drain(..).for_each(|sibling| sibling.detach());
        }
    }
    // Proton's own line ("Sent with Proton Mail secure email.") is no one's signature.
    let proton: Vec<kuchikiki::NodeRef> = document
        .descendants()
        .filter(|node| node.as_element().is_some_and(|element| element.attributes.borrow().get("class").unwrap_or_default().contains("protonmail_signature_block-proton")))
        .collect();
    proton.into_iter().for_each(|node| node.detach());

    let marked = document.descendants().find(|node| marks(node, SIGNATURE_MARKS));
    if let Some(marked) = marked {
        let text = crate::mcp::read::text_of_html(&marked.to_string());
        let lines: Vec<String> = text.lines().filter(|line| !program_line(line)).map(str::to_owned).collect();
        let taken = block(&lines);
        // A signature block may itself hold a closing ("Best, Anna"): the lines after it, as in plain text.
        if let Some(at) = taken.iter().position(|line| closing(line).is_some()) {
            let after = closing(&taken[at]).unwrap_or_default();
            let mut rest: Vec<String> = taken[at + 1..].to_vec();
            if !after.is_empty() {
                rest.insert(0, after);
            }
            if !rest.is_empty() {
                return Some(rest);
            }
        }
        if !taken.is_empty() {
            return Some(taken);
        }
    }
    plain_signature(&crate::mcp::read::text_of_html(&document.to_string()), name)
}

/// The signature of the message body `body` (HTML when `html`) from the sender `name`, its lines in the order written,
/// or none when it has none to take. Never what the sender quotes.
pub fn signature_of(body: &str, html: bool, name: &str) -> Option<String> {
    let lines = if html { html_signature(body, name)? } else { plain_signature(body, name)? };
    let lines: Vec<String> = lines.into_iter().filter(|line| !program_line(line)).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// What the sender `name` <`address`>'s signature in `body` says about them, for New Contact: the name and address
/// the message gave (the signature's name only when the message gave none), with the job titles, organisations,
/// numbers, websites and postal addresses Paste Details reads in the signature. None when the signature holds none of
/// those, so a form is filled from it only when it adds something.
pub fn signature_details(body: &str, html: bool, name: &str, address: &str) -> Option<ContactFields> {
    let mut text = signature_of(body, html, name)?;
    // Paste Details reads the first line as the name: a signature that opens with the title has the name put first.
    if !text.lines().next().is_some_and(|first| names(first, name)) && !name.trim().is_empty() {
        text = format!("{name}\n{text}");
    }
    let read = parse_pasted(&text);
    let given = name.trim();
    let named = if given.is_empty() || given.eq_ignore_ascii_case(address) { read.name.clone() } else { given.to_owned() };
    // Another address the signature gives is left out: it may be a colleague's, a desk's or an assistant's.
    let fields = ContactFields {
        name: named.clone(),
        name_parts: super::NameParts::split(&named),
        emails: vec![address.to_owned()],
        phones: read.phones,
        addresses: read.addresses,
        titles: read.titles,
        organizations: read.organizations,
        websites: read.websites,
        ..ContactFields::default()
    };
    let adds = !(fields.phones.is_empty() && fields.addresses.is_empty() && fields.titles.is_empty() && fields.organizations.is_empty() && fields.websites.is_empty());
    adds.then_some(fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn details(body: &str, html: bool) -> ContactFields {
        signature_details(body, html, "Anna Berg", "anna@acme.example").expect("a signature")
    }

    #[test]
    fn a_closing_s_lines_are_the_signature() {
        let body = "Hi Peter,\n\nThe drawings are attached. Call me if anything is unclear.\n\nBest regards,\nAnna Berg\nSenior Engineer\nAcme A/S\n+45 12 34 56 78\nwww.acme.example\n";
        let fields = details(body, false);
        assert_eq!(fields.name, "Anna Berg");
        assert_eq!(fields.emails, ["anna@acme.example"]);
        assert_eq!(fields.titles, ["Senior Engineer"]);
        assert_eq!(fields.organizations.iter().map(|org| org.name.as_str()).collect::<Vec<_>>(), ["Acme A/S"]);
        assert_eq!(fields.phones, ["+45 12 34 56 78"]);
        assert_eq!(fields.websites, ["www.acme.example"]);
    }

    #[test]
    fn the_dash_line_comes_before_a_closing() {
        let body = "Thanks, see you Monday.\n\n-- \nAnna Berg | Head of Sales\nAcme A/S\nVestergade 12, 5000 Odense C\nTel: +45 12 34 56 78\n";
        let text = signature_of(body, false, "Anna Berg").expect("a signature");
        assert!(text.starts_with("Anna Berg | Head of Sales"), "{text}");
        let fields = details(body, false);
        assert_eq!(fields.phones, ["+45 12 34 56 78"]);
        assert_eq!(fields.addresses.len(), 1);
        assert_eq!(fields.addresses[0].city, "Odense C");
    }

    #[test]
    fn a_reply_s_quote_is_not_the_sender_s() {
        // Anna answers in one line above Peter's message, whose signature is his.
        let body = "Yes, Tuesday works.\n\nOn Mon, 28 Dec 2026 at 10:00, Peter Holm <peter@holm.example> wrote:\n> Does Tuesday work?\n>\n> Kind regards,\n> Peter Holm\n> CTO, Holm ApS\n> +45 87 65 43 21\n";
        assert_eq!(signature_details(body, false, "Anna Berg", "anna@acme.example"), None);
        // An unmarked quote under "-----Original Message-----" is left as well.
        let outlook = "Fine by me.\n\n-----Original Message-----\nFrom: Peter Holm\nSent: 28 December 2026 10:00\n\nRegards,\nPeter Holm\n+45 87 65 43 21\n";
        assert_eq!(signature_details(outlook, false, "Anna Berg", "anna@acme.example"), None);
    }

    #[test]
    fn the_sender_s_signature_above_a_quote_is_taken() {
        let body = "Yes, Tuesday works.\n\nMed venlig hilsen\nAnna Berg\nProjektleder\nAcme A/S\nMobil: +45 12 34 56 78\n\nDen 28. dec. 2026 kl. 10.00 skrev Peter Holm <peter@holm.example>:\n> Kind regards,\n> Peter Holm\n> +45 87 65 43 21\n";
        let fields = details(body, false);
        assert_eq!(fields.titles, ["Projektleder"]);
        assert_eq!(fields.phones, ["+45 12 34 56 78"]);
    }

    #[test]
    fn a_short_last_paragraph_with_the_name_is_a_signature() {
        let body = "Hello,\n\nPlease find the invoice attached.\n\nAnna Berg\nAcme A/S\nhttps://acme.example\n\nSent with Proton Mail secure email.\n";
        let fields = details(body, false);
        assert_eq!(fields.websites, ["https://acme.example"]);
        // A body with no signature gives nothing to fill.
        assert_eq!(signature_details("Short note, nothing more.\n\nSee you there.", false, "Anna Berg", "anna@acme.example"), None);
    }

    #[test]
    fn proton_s_signature_block_is_the_signature_and_its_own_line_is_not() {
        let html = r#"<div style="font-family: Arial">See below.</div><div><br></div>
            <div class="protonmail_signature_block">
              <div class="protonmail_signature_block-user"><div>Anna Berg</div><div>Senior Engineer</div><div>Acme A/S</div><div>+45 12 34 56 78</div></div>
              <div class="protonmail_signature_block-proton">Sent with <a href="https://proton.me/mail/home">Proton Mail</a> secure email.</div>
            </div>
            <div class="protonmail_quote">On Monday, Peter Holm wrote:<br><blockquote class="protonmail_quote"><div>Peter Holm</div><div>CTO</div><div>+45 87 65 43 21</div></blockquote></div>"#;
        let text = signature_of(html, true, "Anna Berg").expect("a signature");
        assert_eq!(text, "Anna Berg\nSenior Engineer\nAcme A/S\n+45 12 34 56 78");
        let fields = details(html, true);
        assert_eq!(fields.titles, ["Senior Engineer"]);
        assert_eq!(fields.phones, ["+45 12 34 56 78"]);
    }

    #[test]
    fn gmail_s_quote_is_left_and_a_closing_found_in_what_remains() {
        let html = r#"<div dir="ltr">Works for me.<div><br></div><div>Cheers,</div><div>Anna Berg</div><div>Acme A/S | <a href="https://acme.example">acme.example</a></div><div>Phone: +45 12 34 56 78</div></div><br>
            <div class="gmail_quote"><div class="gmail_attr">On Mon, Peter Holm wrote:</div><blockquote class="gmail_quote">Regards,<br>Peter Holm<br>+45 87 65 43 21</blockquote></div>"#;
        let fields = details(html, true);
        assert_eq!(fields.phones, ["+45 12 34 56 78"]);
        assert!(!fields.phones.iter().any(|phone| phone.contains("87")), "Peter's number is his");
    }

    #[test]
    fn a_signature_that_opens_with_the_title_keeps_the_given_name() {
        let body = "See you then.\n\nKind regards,\nHead of Finance\nAcme A/S\n+45 12 34 56 78\n";
        let fields = details(body, false);
        assert_eq!(fields.name, "Anna Berg");
        assert_eq!(fields.titles, ["Head of Finance"]);
        // The name the message gave stays, whatever the signature calls them; with none given, the signature's.
        let unnamed = signature_details("Hi.\n\nBest,\nAnna Berg\nAcme A/S\n+45 12 34 56 78", false, "", "anna@acme.example").expect("a signature");
        assert_eq!(unnamed.name, "Anna Berg");
    }

    #[test]
    fn a_disclaimer_ends_the_signature() {
        let body = "Ok.\n\nRegards,\nAnna Berg\nAcme A/S\n+45 12 34 56 78\n\n\nThis e-mail and any attachments are confidential and intended solely for the addressee; if you have received it in error, please tell the sender and delete it.\n";
        let text = signature_of(body, false, "Anna Berg").expect("a signature");
        assert_eq!(text, "Anna Berg\nAcme A/S\n+45 12 34 56 78");
    }

    #[test]
    fn a_word_like_thanks_in_a_sentence_is_no_closing() {
        assert_eq!(closing("Thanks for the drawings, they look good"), None);
        assert_eq!(closing("Thanks!"), Some(String::new()));
        assert_eq!(closing("Cheers, Anna"), Some("Anna".to_owned()));
    }
}

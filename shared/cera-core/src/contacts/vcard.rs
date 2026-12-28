//! Just enough vCard for writing a contact as Proton's web app does (`packages/shared/lib/contacts/vcard.ts`,
//! `encrypt.ts`): properties read from the cards Proton keeps, kept as written unless Cera changes them, and written
//! back split into the cards Proton keeps.

/// One property, kept as written: its group (`ITEM1` in `ITEM1.EMAIL`), its name in capitals, its parameters (raw,
/// each with its leading `;`), and its value (raw, escaped as in the card).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Property {
    pub group: Option<String>,
    pub name: String,
    pub params: Vec<String>,
    pub value: String,
}

impl Property {
    pub fn text(group: Option<String>, name: &str, text: &str) -> Self {
        Self { group, name: name.to_owned(), params: Vec::new(), value: escape(text) }
    }

    /// A property whose value has parts (ORG, N, ADR), given one part: a semicolon in it is escaped too.
    pub fn part(group: Option<String>, name: &str, text: &str) -> Self {
        Self { group, name: name.to_owned(), params: Vec::new(), value: escape(text).replace(';', "\\;") }
    }

    /// A property whose value has `parts` (ADR), each part escaped, a semicolon in it too.
    pub fn parts(group: Option<String>, name: &str, parts: &[&str]) -> Self {
        let value = parts.iter().map(|part| escape(part).replace(';', "\\;")).collect::<Vec<_>>().join(";");
        Self { group, name: name.to_owned(), params: Vec::new(), value }
    }

    /// The value as text, unescaped.
    pub fn unescaped(&self) -> String {
        unescape(&self.value)
    }

    /// The value's parts (split at semicolons), each unescaped, a part's own list (split at commas) joined with
    /// `", "`, as Proton's SDK reads them.
    pub fn components(&self) -> Vec<String> {
        split(&self.value, ';')
            .into_iter()
            .map(|part| split(part, ',').into_iter().map(unescape).collect::<Vec<_>>().join(", "))
            .collect()
    }

    /// Sets the `PREF` parameter to `pref`, dropping any it had.
    pub fn with_pref(mut self, pref: usize) -> Self {
        self.params.retain(|param| !param.to_ascii_uppercase().starts_with("PREF="));
        self.params.push(format!("PREF={pref}"));
        self
    }
}

/// Text escaped for a vCard value (RFC 6350, 3.4): a semicolon is escaped only in a value with parts
/// ([`Property::part`]), and Proton's reader takes one elsewhere as it stands.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

/// `value` split at each `at` not escaped.
fn split(value: &str, at: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut escaped = false;
    for (index, c) in value.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == at {
            parts.push(&value[start..index]);
            start = index + c.len_utf8();
        }
    }
    parts.push(&value[start..]);
    parts
}

fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A card's lines with the folds undone: a line beginning with a space or a tab goes on the one before it.
fn unfolded(card: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in card.trim_start_matches('\u{feff}').split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        match (line.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ if line.is_empty() => {}
            _ => lines.push(line.to_owned()),
        }
    }
    lines
}

/// The properties of one card, leaving out its BEGIN, END and VERSION.
pub(crate) fn parse(card: &str) -> Vec<Property> {
    unfolded(card).iter().filter_map(|line| property(line)).collect()
}

/// One card of a file that holds several: its VERSION as written, and its properties.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Raw {
    pub version: String,
    pub properties: Vec<Property>,
}

/// The cards of a `.vcf` file, in order. Text outside a BEGIN and END is ignored; a card that is not closed by the end
/// of the file is kept as far as it goes.
pub(crate) fn cards(file: &str) -> Vec<Raw> {
    let mut found = Vec::new();
    let mut open: Option<Raw> = None;
    for line in unfolded(file) {
        let upper = line.trim().to_ascii_uppercase();
        if upper == "BEGIN:VCARD" {
            found.extend(open.take());
            open = Some(Raw { version: String::new(), properties: Vec::new() });
        } else if upper == "END:VCARD" {
            found.extend(open.take());
        } else if let Some(card) = open.as_mut() {
            if upper.starts_with("VERSION:") {
                card.version = line.trim()["VERSION:".len()..].trim().to_owned();
            } else if let Some(property) = property(&line) {
                card.properties.push(property);
            }
        }
    }
    found.extend(open);
    found
}

fn property(line: &str) -> Option<Property> {
    // The value begins at the first colon outside quotes; parameters are split at semicolons outside quotes.
    let mut quoted = false;
    let mut parts = Vec::new();
    let mut start = 0;
    let mut colon = None;
    for (at, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                parts.push(&line[start..at]);
                start = at + 1;
            }
            ':' if !quoted => {
                parts.push(&line[start..at]);
                colon = Some(at);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let value = line[colon + 1..].to_owned();
    let mut parts = parts.into_iter();
    let full_name = parts.next()?;
    let (group, name) = match full_name.rsplit_once('.') {
        Some((group, name)) => (Some(group.to_owned()), name),
        None => (None, full_name),
    };
    let name = name.to_ascii_uppercase();
    if matches!(name.as_str(), "BEGIN" | "END" | "VERSION") {
        return None;
    }
    Some(Property { group, name, params: parts.map(str::to_owned).collect(), value })
}

/// One card of `properties`, after `VERSION:4.0`, lines ending in CRLF and folded at 75 bytes.
pub(crate) fn write(properties: &[Property]) -> String {
    let mut out = String::from("BEGIN:VCARD\r\nVERSION:4.0\r\n");
    for property in properties {
        let mut line = String::new();
        if let Some(group) = &property.group {
            line.push_str(&group.to_ascii_uppercase());
            line.push('.');
        }
        line.push_str(&property.name);
        for param in &property.params {
            line.push(';');
            line.push_str(param);
        }
        line.push(':');
        line.push_str(&property.value);
        fold(&line, &mut out);
    }
    out.push_str("END:VCARD");
    out
}

/// Folds `line` into `out`. A fold never follows a space, since a signed card's signature is made with each line's
/// trailing spaces taken off (`remove_trailing_spaces`), which would lose that space.
fn fold(line: &str, out: &mut String) {
    let mut rest = line;
    let mut limit = 75;
    while rest.len() > limit {
        let mut at = limit;
        while !rest.is_char_boundary(at) || rest[..at].ends_with([' ', '\t']) {
            at -= 1;
        }
        if at == 0 {
            break;
        }
        out.push_str(&rest[..at]);
        out.push_str("\r\n ");
        rest = &rest[at..];
        // A folded line's leading space counts.
        limit = 74;
    }
    out.push_str(rest);
    out.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_reads_back_as_written() {
        let card = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ada\\, Countess\r\nITEM1.EMAIL;PREF=1;TYPE=\"home,x:y\":ada@example.com\r\nNOTE:a long note that goes on and on and on and on and on and on and on and on and on and on\r\nEND:VCARD";
        let properties = parse(card);
        assert_eq!(properties.len(), 3);
        assert_eq!(properties[0].unescaped(), "Ada, Countess");
        assert_eq!(properties[1].group.as_deref(), Some("ITEM1"));
        assert_eq!(properties[1].params, ["PREF=1", "TYPE=\"home,x:y\""]);
        assert_eq!(properties[1].value, "ada@example.com");
        let written = write(&properties);
        assert!(written.lines().all(|line| line.len() <= 75), "{written}");
        assert!(written.lines().all(|line| !line.trim_end_matches('\r').ends_with(' ')), "{written}");
        assert_eq!(parse(&written), properties);
    }

    #[test]
    fn a_file_of_cards_is_read_card_by_card() {
        let file = "\u{feff}junk\r\nBEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ada\r\nNOTE:one\r\n two\r\nEND:VCARD\r\n\r\nbegin:vcard\nversion:4.0\nFN:Bob\nEND:VCARD\nBEGIN:VCARD\nFN:Cut off";
        let read = cards(file);
        assert_eq!(read.len(), 3);
        assert_eq!((read[0].version.as_str(), read[1].version.as_str(), read[2].version.as_str()), ("3.0", "4.0", ""));
        assert_eq!(read[0].properties[1].unescaped(), "onetwo");
        assert_eq!(read[2].properties[0].unescaped(), "Cut off");
        assert!(cards("nothing here").is_empty());
    }

    #[test]
    fn text_is_escaped_and_unescaped() {
        let property = Property::text(None, "NOTE", "one; two, three\\four\nfive");
        assert_eq!(property.value, "one; two\\, three\\\\four\\nfive");
        assert_eq!(Property::part(None, "ORG", "A; B").value, "A\\; B");
        assert_eq!(property.unescaped(), "one; two, three\\four\nfive");
    }

    #[test]
    fn parts_are_split_where_not_escaped() {
        let property = Property::parts(None, "ADR", &["", "", "Main St 1, floor 2", "Odense; C", "", "5000", "Denmark"]);
        assert_eq!(property.value, ";;Main St 1\\, floor 2;Odense\\; C;;5000;Denmark");
        assert_eq!(property.components(), ["", "", "Main St 1, floor 2", "Odense; C", "", "5000", "Denmark"]);
        let listed = Property { value: "PO 1;;Road 2,Back house;A\\\\;;;".to_owned(), ..property };
        assert_eq!(listed.components(), ["PO 1", "", "Road 2, Back house", "A\\", "", "", ""]);
    }

    #[test]
    fn many_bytes_fold_on_a_character() {
        let property = Property::text(None, "NOTE", &"æøå ".repeat(40));
        let written = write(std::slice::from_ref(&property));
        assert_eq!(parse(&written), [property]);
    }
}

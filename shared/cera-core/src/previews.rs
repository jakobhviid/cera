//! The preview line of a Relaxed row (DESIGN.md, "The list"; the maintainer, 2027-01-01, D-0021): one line of the
//! message's text where the store holds its body, filled in when the body arrives.
//!
//! **Nothing here asks Proton, ever.** A body is read only where `raw_message_body` holds it (the SDK's own store, the
//! same read the content search's index is made from, `StashMessageDataProvider::get_body`); a message whose body is
//! not there has no line, and is looked at again when the store's body table changes (the SDK's prefetch of a list's
//! first page and of new mail, and the content search's fill, put the bodies there). A conversation's line is its
//! newest message's.
//!
//! The words are the core's, so GNOME and the Mac show the same: [`line`] makes one of a body, [`Previews`] keeps them
//! for a list's rows.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use mail_common::MailUserContext;
use mail_common::search::StashMessageDataProvider;
use mail_search::MessageDataProvider as _;
use mail_stash::stash::WatcherHandle;
use sqlite_watcher::watcher::TableObserver;

use crate::core::OpenAccount;
use crate::mail::{MailError, MessageRow, sdk};

/// The most characters a line keeps: a row draws one line of its width, ellipsized, so a long tail is never read.
pub const LONGEST: usize = 200;

/// The store's table of decrypted bodies, which a watch on it rings for.
const BODIES: &str = "raw_message_body";

/// How many rows are read from the store at once.
const CHUNK: usize = 100;

/// The line of a message's `body` (HTML if `html`), or none where it says nothing: its text with the markup, the
/// quoted lines of an earlier message, invisible padding and the runs of white space taken out, at most [`LONGEST`]
/// characters.
pub fn line(body: &str, html: bool) -> Option<String> {
    let text = if html { text_of_html(body) } else { text_of_plain(body) };
    let mut line = String::new();
    let mut words = text.split_whitespace();
    for word in words.by_ref() {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
        if line.chars().count() >= LONGEST {
            break;
        }
    }
    if line.chars().count() > LONGEST {
        line = line.chars().take(LONGEST).collect();
    }
    (!line.is_empty()).then_some(line)
}

/// Characters that draw nothing, which bulk mail pads its preheader with.
fn invisible(letter: char) -> bool {
    matches!(letter, '\u{00ad}' | '\u{034f}' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}')
}

fn text_of_plain(body: &str) -> String {
    body.lines()
        .map(str::trim)
        // A quoted line belongs to an earlier message, and a rule of dashes says nothing.
        .filter(|line| !line.starts_with('>') && !(line.len() > 2 && line.chars().all(|letter| matches!(letter, '-' | '_' | '=' | '*'))))
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|letter| !invisible(*letter))
        .collect()
}

/// The elements whose content is not the message's words.
const HIDDEN: [&str; 6] = ["head", "style", "script", "title", "blockquote", "template"];

/// The elements that end a line of text, so two neighbours' words are not run together.
const BREAKS: [&str; 17] =
    ["br", "p", "div", "li", "ul", "ol", "tr", "td", "th", "table", "h1", "h2", "h3", "h4", "h5", "h6", "hr"];

fn text_of_html(body: &str) -> String {
    let mut out = String::new();
    let mut hidden: Vec<&str> = Vec::new();
    let mut rest = body;
    while let Some(at) = rest.find(['<', '&']) {
        if hidden.is_empty() {
            out.push_str(&rest[..at]);
        }
        rest = &rest[at..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.split_once("-->").map_or("", |(_, after)| after);
        } else if let Some(after) = rest.strip_prefix('<') {
            let (tag, after) = after.split_once('>').unwrap_or((after, ""));
            rest = after;
            let closing = tag.starts_with('/');
            let name = tag
                .trim_start_matches('/')
                .split(|letter: char| letter.is_whitespace() || letter == '/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if let Some(kind) = HIDDEN.iter().find(|hide| **hide == name) {
                if closing {
                    if let Some(open) = hidden.iter().rposition(|open| open == kind) {
                        hidden.truncate(open);
                    }
                } else if !tag.ends_with('/') {
                    if matches!(*kind, "script" | "style") {
                        // Its content is code, which may hold a '<': skipped to its end tag.
                        let end = format!("</{kind}");
                        let at = rest.to_ascii_lowercase().find(&end).unwrap_or(rest.len());
                        rest = rest[at..].split_once('>').map_or("", |(_, after)| after);
                    } else {
                        hidden.push(kind);
                    }
                }
            }
            if hidden.is_empty() && BREAKS.contains(&name.as_str()) {
                out.push(' ');
            }
        } else {
            // A reference: named or numbered, ended by a semicolon within a few characters; else just an ampersand.
            let end = rest.char_indices().take(10).find(|(_, letter)| *letter == ';').map(|(at, _)| at);
            match end.and_then(|end| Some((end, entity(&rest[1..end])?))) {
                Some((end, decoded)) => {
                    if hidden.is_empty() {
                        out.push(decoded);
                    }
                    rest = &rest[end + 1..];
                }
                None => {
                    if hidden.is_empty() {
                        out.push('&');
                    }
                    rest = &rest[1..];
                }
            }
        }
    }
    if hidden.is_empty() {
        out.push_str(rest);
    }
    out.chars().map(|letter| if letter == '\u{a0}' { ' ' } else { letter }).filter(|letter| !invisible(*letter)).collect()
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "zwnj" | "zwj" | "shy" => '\u{200b}',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "hellip" => '\u{2026}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201c}',
        "rdquo" => '\u{201d}',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)?
        }
    })
}

/// The lines of a list's rows, kept between its reads. A row's line is its message's, found again when the row's time
/// moves (a new message in the conversation).
#[derive(Default)]
pub struct Previews {
    /// A row (its account's place in the list, its ID, whether a conversation) with the time it had when its line was
    /// read: the line, or none where the store held no body then.
    read: HashMap<(usize, u64, bool), (u64, Option<String>)>,
}

impl Previews {
    /// The line of `row` of the account at `account`, if the store held its body when it was last read.
    pub fn line(&self, account: usize, row: &MessageRow) -> Option<&str> {
        match self.read.get(&(account, row.id, row.conversation)) {
            Some((time, Some(line))) if *time == row.time => Some(line),
            _ => None,
        }
    }

    /// Reads the lines of `rows` (each with its account's place in `contexts`) that were not read at their time, and,
    /// with `again`, those the store held no body of when they were: **from the store only**. Returns whether any
    /// line is new or different.
    pub async fn fill(&mut self, contexts: &[Option<Arc<MailUserContext>>], rows: &[(usize, &MessageRow)], again: bool) -> bool {
        let mut changed = false;
        let mut wanted: Vec<Vec<&MessageRow>> = vec![Vec::new(); contexts.len()];
        for (account, row) in rows {
            let known = self.read.get(&(*account, row.id, row.conversation));
            let due = match known {
                Some((time, line)) => *time != row.time || (again && line.is_none()),
                None => true,
            };
            if due && let Some(wanted) = wanted.get_mut(*account) {
                wanted.push(row);
            }
        }
        for (account, rows) in wanted.into_iter().enumerate() {
            let Some(context) = contexts.get(account).and_then(Option::as_ref) else { continue };
            for chunk in rows.chunks(CHUNK) {
                let lines = match read(context, chunk).await {
                    Ok(lines) => lines,
                    Err(error) => {
                        tracing::info!(%error, "previews could not be read from the store");
                        continue;
                    }
                };
                for (row, line) in chunk.iter().zip(lines) {
                    // What was drawn before is the old line at this time, else none.
                    let drawn = self.line(account, row).map(str::to_owned);
                    changed |= drawn != line;
                    self.read.insert((account, row.id, row.conversation), (row.time, line));
                }
            }
        }
        changed
    }

    /// Forgets the rows not in `rows`, so a long-open list keeps only what it shows.
    pub fn keep(&mut self, rows: &[(usize, &MessageRow)]) {
        if self.read.len() <= rows.len() * 2 + CHUNK {
            return;
        }
        let shown: BTreeSet<(usize, u64, bool)> = rows.iter().map(|(account, row)| (*account, row.id, row.conversation)).collect();
        self.read.retain(|key, _| shown.contains(key));
    }
}

/// The line of each of `rows`, in order, read from the store: a message's own body, a conversation's newest message's.
async fn read(context: &Arc<MailUserContext>, rows: &[&MessageRow]) -> Result<Vec<Option<String>>, MailError> {
    let tether = context.user_stash().connection();
    // A conversation's newest message: one read for all of them, "conversation:message" to come back as one column.
    let conversations: Vec<String> = rows.iter().filter(|row| row.conversation).map(|row| row.id.to_string()).collect();
    let mut newest: HashMap<u64, u64> = HashMap::new();
    if !conversations.is_empty() {
        let listed = conversations.join(",");
        let query = format!(
            "SELECT messages.local_conversation_id || ':' || messages.local_id AS value FROM messages \
             WHERE messages.local_conversation_id IN ({listed}) AND messages.deleted = 0 \
             AND messages.time = (SELECT MAX(later.time) FROM messages AS later \
                                  WHERE later.local_conversation_id = messages.local_conversation_id AND later.deleted = 0) \
             ORDER BY messages.local_id"
        );
        let pairs: Vec<String> = tether.query_values(query, Vec::new()).await.map_err(sdk)?;
        for pair in pairs {
            if let Some((conversation, message)) = pair.split_once(':')
                && let (Ok(conversation), Ok(message)) = (conversation.parse(), message.parse())
            {
                newest.insert(conversation, message);
            }
        }
    }
    let message_of = |row: &MessageRow| if row.conversation { newest.get(&row.id).copied() } else { Some(row.id) };
    let targets: Vec<u64> = rows.iter().filter_map(|row| message_of(row)).collect();
    let mut held: BTreeSet<u64> = BTreeSet::new();
    if !targets.is_empty() {
        let listed = targets.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        let query = format!("SELECT message_id AS value FROM raw_message_body WHERE message_id IN ({listed})");
        let found: Vec<i64> = tether.query_values(query, Vec::new()).await.map_err(sdk)?;
        held.extend(found.into_iter().map(i64::unsigned_abs));
    }
    let provider = StashMessageDataProvider::new(context.user_stash().clone());
    let mut lines = Vec::with_capacity(rows.len());
    for row in rows {
        let line = match message_of(row).filter(|message| held.contains(message)) {
            Some(message) => match provider.get_body(message).await {
                Ok(Some((body, html))) => line(&body, html),
                Ok(None) => None,
                Err(error) => {
                    tracing::info!(%error, "a stored body could not be read for a preview");
                    None
                }
            },
            None => None,
        };
        lines.push(line);
    }
    Ok(lines)
}

impl OpenAccount {
    /// A watch on the store's bodies: rings after each one stored, changed or dropped (the SDK's prefetch, the content
    /// search's fill, a message opened), so a list reads the lines it lacks again. Dropping it stops it. Asks nothing.
    pub async fn watch_bodies(&self) -> Result<WatcherHandle, MailError> {
        watch_bodies(self.context()).await
    }
}

/// [`OpenAccount::watch_bodies`] of a context.
pub async fn watch_bodies(context: &Arc<MailUserContext>) -> Result<WatcherHandle, MailError> {
    context
        .user_stash()
        .subscribe_to(|sender| {
            let ring = move || {
                // A watch whose list went away has no one to tell.
                let _ = sender.send(());
            };
            Box::new(BodiesTable { ring: Box::new(ring) }) as Box<dyn TableObserver>
        })
        .await
        .map_err(sdk)
}

struct BodiesTable {
    ring: Box<dyn Fn() + Send + Sync>,
}

impl TableObserver for BodiesTable {
    fn tables(&self) -> Vec<String> {
        vec![BODIES.to_owned()]
    }

    fn on_tables_changed(&self, _: &BTreeSet<String>) {
        (self.ring)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_body_is_its_words_on_one_line() {
        let body = "Hi Anna,\n\n  the plan   for Monday is\nready.\n> an older line\n-----\nBest";
        assert_eq!(line(body, false).as_deref(), Some("Hi Anna, the plan for Monday is ready. Best"));
    }

    #[test]
    fn an_html_body_loses_its_markup_its_style_and_its_quote() {
        let body = "<html><head><title>T</title><style>p { color: red }</style></head><body><p>Hello&nbsp;<b>there</b> &amp; welcome</p>\
                    <div>Second &lt;line&gt; &#8211; &#x2014;</div><blockquote>older words</blockquote><!-- a comment --><script>var x = 1 < 2;</script>Last</body></html>";
        assert_eq!(line(body, true).as_deref(), Some("Hello there & welcome Second <line> \u{2013} \u{2014} Last"));
    }

    #[test]
    fn invisible_padding_and_an_empty_body_give_no_line() {
        assert_eq!(line("<div>&zwnj;&nbsp;\u{200c}\u{a0} </div>", true), None);
        assert_eq!(line("  \n > quoted\n", false), None);
        assert_eq!(line("", true), None);
    }

    #[test]
    fn a_long_body_is_cut_to_the_longest_line() {
        let body = "word ".repeat(200);
        let line = line(&body, false).expect("a line");
        assert!(line.chars().count() <= LONGEST, "{}", line.chars().count());
        assert!(line.starts_with("word word"));
        let one = "é".repeat(500);
        assert_eq!(super::line(&one, false).map(|line| line.chars().count()), Some(LONGEST));
    }

    #[test]
    fn an_ampersand_that_is_no_reference_stays() {
        assert_eq!(line("<p>AT&T and R&D; ok &nosuch; done</p>", true).as_deref(), Some("AT&T and R&D; ok &nosuch; done"));
    }
}

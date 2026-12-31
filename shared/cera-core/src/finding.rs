//! Finding mail with the search field (DESIGN.md, "Search"; Vox Nubis's `docs/palette.md`, "Message mode"): what a
//! search asks for (its words and tokens, over every mailbox or in one place), what the field suggests while one
//! types (the search itself, people and tokens, the messages already on this computer, and Proton's matches below them
//! once typing rests), and when Proton is asked.
//!
//! The suggestions are Go To's rows ([`crate::goto::Row`]) and follow its rules (DESIGN.md, "What Go To is for, and its
//! rules"). **The test:** from what is on the screen, can the person tell exactly what Enter will do, without
//! remembering anything done earlier in the list? So each row says what Enter does: the first, highlighted from the
//! start, "Search Mail for “budget”" with where it searches under it, lists every result, as Return in the field always
//! has (rule 11); a token's row ("From: Anna Berg", kind Filter) adds the token to the field in place of the words
//! that found it; a message's row opens that message. What is searched on this computer is gathered as the
//! suggestions open (rule 7) and ordered only by what is typed; Proton's matches come later and are only ever
//! appended, so nothing moves under the highlight.
//!
//! **Asking Proton** ([`Pacer`]): two letters at least (or a token), once typing rests for [`REST`], one question per
//! pause, each numbered; an answer to an older question is dropped, an answer already had is not asked for again, and a
//! question not answered within [`ANSWER_WAIT`] is given up and said so. A pause asks each account searched once
//! ([`OpenAccount::ask_proton`], one page, nothing kept); Return lists the results through the SDK's search
//! ([`OpenAccount::open_search`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use jiff::civil::Date;
use jiff::{ToSpan as _, Zoned};
use mail_api::services::proton::ProtonMail as _;
use mail_api::services::proton::requests::GetMessagesOptions;
use mail_api::services::proton::response_data::MessageMetadata;
use mail_common::MailScroller;
use mail_common::datatypes::{SearchOptions, SystemLabelId as _};
use mail_common::models::{MailSettings, Message};
use mail_core_api::services::proton::LabelId;
use mail_core_common::datatypes::LocalLabelId;
use mail_core_common::models::{Label, ModelExtension as _, ModelIdExtension as _};
use mail_stash::orm::Model as _;
use mail_stash::rusqlite::ToSql;
use quickpick::{Candidate, Entry, Kind as EntryKind, Pattern};

use crate::card_names::CardNames;
use crate::core::OpenAccount;
use crate::goto::{Row, RowKind};
use crate::mail::{MailError, MessageRow, canonical, row, sdk};
use crate::pickers::fold_name;
use crate::places::{Kind, Place, Places};
use crate::problem::Problem;

/// How long typing must rest before Proton is asked (Vox Nubis's message mode).
pub const REST: Duration = Duration::from_millis(250);
/// How long typing rests before the content index is searched (Search Message Content on), shorter than Proton's
/// [`REST`]: a word in many messages takes the index a while.
pub const CONTENT_REST: Duration = Duration::from_millis(120);
/// How long a question to Proton may take before it is given up.
pub const ANSWER_WAIT: Duration = Duration::from_secs(10);
/// How many of Proton's matches a pause asks for, per account.
pub const PROTON_PAGE: usize = 10;
/// How many of the newest messages on this computer the suggestions search, per account.
pub const GATHERED: usize = 2000;
/// How many of this computer's matches the list Return shows has, per account, best first
/// ([`OpenAccount::found_here`]): read from the store at once, beside Proton's pages.
pub const LISTED_HERE: usize = 250;
/// At most this many rows of each kind are suggested.
const PEOPLE_SHOWN: usize = 5;
pub const MESSAGES_SHOWN: usize = 8;
const RECIPIENTS_SHOWN: usize = 3;
const PLACES_SHOWN: usize = 3;

/// A token in the search field, said as its chip and its row say it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Token {
    /// Mail from this address (Proton's `From`).
    From { name: String, address: String },
    /// Mail to this address in To (Proton's `To`).
    To { name: String, address: String },
    /// Mail whose subject has these words (Proton's `Subject`).
    Subject(String),
    /// Mail in one folder, by its name, in each account that has one so named.
    Folder { name: String },
    /// Mail with one label, by its name, in each account that has one so named.
    Label { name: String },
    /// Mail with attachments.
    Attachments,
    /// Mail of a period.
    Date(Period),
    /// One account's mail alone, when several are open: its Proton user ID and its label.
    Account { user_id: String, name: String },
}

impl Token {
    /// What the chip and the row say: "From: Anna Berg", "With Attachments", "Date: This Week", "Account: Work".
    pub fn words(&self) -> String {
        match self {
            Token::From { name, address } => format!("From: {}", if name.trim().is_empty() { address } else { name }),
            Token::To { name, address } => format!("To: {}", if name.trim().is_empty() { address } else { name }),
            Token::Subject(words) => format!("Subject: {words}"),
            Token::Folder { name } => format!("Folder: {name}"),
            Token::Label { name } => format!("Label: {name}"),
            Token::Attachments => "With Attachments".to_owned(),
            Token::Date(period) => format!("Date: {}", period.name()),
            Token::Account { name, .. } => format!("Account: {name}"),
        }
    }

    /// The same in every run: `from:anna@example.org`, `attachments`, `date:this-week`, `account:<user id>`.
    pub fn id(&self) -> String {
        match self {
            Token::From { address, .. } => format!("from:{}", address.to_lowercase()),
            Token::To { address, .. } => format!("to:{}", address.to_lowercase()),
            Token::Subject(words) => format!("subject:{}", Pattern::new(words).key()),
            Token::Folder { name } => format!("folder:{}", fold_name(name)),
            Token::Label { name } => format!("label:{}", fold_name(name)),
            Token::Attachments => "attachments".to_owned(),
            Token::Date(period) => format!("date:{}", period.id()),
            Token::Account { user_id, .. } => format!("account:{user_id}"),
        }
    }

    /// Tokens of one kind replace each other: one sender, one period, one account, and one place, a folder or a
    /// label (the SDK searches one place at a time).
    fn same_kind(&self, other: &Token) -> bool {
        let place = |token: &Token| matches!(token, Token::Folder { .. } | Token::Label { .. });
        (place(self) && place(other)) || std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// The name of the place a Folder or Label token names.
    pub fn place_name(&self) -> Option<&str> {
        match self {
            Token::Folder { name } | Token::Label { name } => Some(name),
            _ => None,
        }
    }

    /// Whether the token names the place to search, a folder or a label.
    pub fn is_place(&self) -> bool {
        matches!(self, Token::Folder { .. } | Token::Label { .. })
    }
}

/// A period a Date token names, read in the person's time zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Period {
    Today,
    Yesterday,
    /// Since Monday.
    ThisWeek,
    /// Monday to Sunday of the week before.
    LastWeek,
    ThisMonth,
    LastMonth,
    ThisYear,
    /// A whole earlier year, typed as its number.
    Year(i16),
}

impl Period {
    /// The periods offered by name, in this order.
    const NAMED: [Period; 7] =
        [Period::Today, Period::Yesterday, Period::ThisWeek, Period::LastWeek, Period::ThisMonth, Period::LastMonth, Period::ThisYear];

    pub fn name(self) -> String {
        match self {
            Period::Today => "Today".into(),
            Period::Yesterday => "Yesterday".into(),
            Period::ThisWeek => "This Week".into(),
            Period::LastWeek => "Last Week".into(),
            Period::ThisMonth => "This Month".into(),
            Period::LastMonth => "Last Month".into(),
            Period::ThisYear => "This Year".into(),
            Period::Year(year) => year.to_string(),
        }
    }

    /// The same in every run: `today`, `this-week`, a year's number.
    pub fn id(self) -> String {
        match self {
            Period::Year(year) => year.to_string(),
            other => other.name().to_lowercase().replace(' ', "-"),
        }
    }

    /// The period of an id [`Period::id`] gave; none for another.
    pub fn of_id(id: &str) -> Option<Period> {
        Period::NAMED.into_iter().find(|period| period.id() == id).or_else(|| id.parse::<i16>().ok().map(Period::Year))
    }

    /// The first and last day of the period, as of `now`; the last is today for a period still going on.
    pub fn days(self, now: &Zoned) -> (Date, Date) {
        let today = now.date();
        let monday = today.checked_sub(i64::from(today.weekday().to_monday_zero_offset()).days()).unwrap_or(today);
        let first_of_month = today.first_of_month();
        let day_before = |date: Date| date.yesterday().unwrap_or(date);
        match self {
            Period::Today => (today, today),
            Period::Yesterday => (day_before(today), day_before(today)),
            Period::ThisWeek => (monday, today),
            Period::LastWeek => (monday.checked_sub(7.days()).unwrap_or(monday), day_before(monday)),
            Period::ThisMonth => (first_of_month, today),
            Period::LastMonth => {
                let last = day_before(first_of_month);
                (last.first_of_month(), last)
            }
            Period::ThisYear => (today.first_of_year(), today),
            Period::Year(year) => {
                let first = Date::new(year, 1, 1).unwrap_or(today);
                (first, first.last_of_year())
            }
        }
    }

    /// The period as Proton's `Begin` and `End`: seconds since the Unix epoch, from its first day's start to its last
    /// day's end in `now`'s zone; no end for a period still going on.
    pub fn span(self, now: &Zoned) -> (u64, Option<u64>) {
        let (first, last) = self.days(now);
        let zone = now.time_zone();
        let start = |date: Date| date.to_zoned(zone.clone()).map(|day| day.timestamp().as_second()).unwrap_or_default();
        let begin = u64::try_from(start(first)).unwrap_or_default();
        let end = (last != now.date())
            .then(|| last.tomorrow().ok().map(start))
            .flatten()
            .map(|next| u64::try_from(next - 1).unwrap_or_default());
        (begin, end)
    }

    /// What the period was read as, under its row (rule 8): "27 December", "Since Monday 21 December",
    /// "14 to 20 December", "1 January to 31 December 2025".
    pub fn read(self, now: &Zoned) -> String {
        let (first, last) = self.days(now);
        let day = |date: Date| format!("{} {}", date.day(), month(date.month()));
        let year = |date: Date| if date.year() == now.date().year() { day(date) } else { format!("{} {}", day(date), date.year()) };
        if first == last {
            return year(first);
        }
        if last == now.date() {
            return match self {
                Period::ThisWeek => format!("Since {} {}", weekday(first), year(first)),
                _ => format!("Since {}", year(first)),
            };
        }
        if first.month() == last.month() && first.year() == last.year() {
            return format!("{} to {}", first.day(), year(last));
        }
        if first.year() == last.year() && first.year() != now.date().year() {
            return format!("{} to {} {}", day(first), day(last), last.year());
        }
        format!("{} to {}", year(first), year(last))
    }
}

fn month(number: i8) -> &'static str {
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    MONTHS[usize::try_from(number - 1).unwrap_or_default().min(11)]
}

fn weekday(date: Date) -> &'static str {
    const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    DAYS[usize::from(date.weekday().to_monday_zero_offset().unsigned_abs())]
}

/// What the search field asks for: its words and its tokens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub words: String,
    pub tokens: Vec<Token>,
}

impl Query {
    pub fn new(words: impl Into<String>) -> Self {
        Query { words: words.into(), tokens: Vec::new() }
    }

    /// The words, trimmed.
    pub fn text(&self) -> &str {
        self.words.trim()
    }

    /// Nothing typed and no token.
    pub fn is_empty(&self) -> bool {
        self.text().is_empty() && self.tokens.is_empty()
    }

    /// Whether Proton is asked: two letters (or digits) at least, or a token that narrows the mail (an account, a folder or a label
    /// alone does not: it would list the whole of it).
    pub fn searchable(&self) -> bool {
        self.text().chars().filter(|letter| letter.is_alphanumeric()).count() >= 2
            || self.tokens.iter().any(|token| !matches!(token, Token::Account { .. }) && !token.is_place())
    }

    /// The same for the same question: the words folded, then the tokens' IDs in order.
    pub fn key(&self) -> String {
        let mut ids: Vec<String> = self.tokens.iter().map(Token::id).collect();
        ids.sort();
        format!("{}|{}", Pattern::new(self.text()).key(), ids.join(","))
    }

    /// With `token` added (a token of its kind replaced) and the words that found it gone.
    pub fn with(&self, token: Token) -> Query {
        let mut tokens: Vec<Token> = self.tokens.iter().filter(|known| !known.same_kind(&token)).cloned().collect();
        tokens.push(token);
        Query { words: String::new(), tokens }
    }

    /// With the last token taken off: Backspace at the field's start.
    pub fn without_last(&self) -> Query {
        let mut tokens = self.tokens.clone();
        tokens.pop();
        Query { words: self.words.clone(), tokens }
    }

    /// The one account searched, by its Proton user ID, when an Account token says.
    pub fn account(&self) -> Option<&str> {
        self.tokens.iter().find_map(|token| match token {
            Token::Account { user_id, .. } => Some(user_id.as_str()),
            _ => None,
        })
    }

    /// Whether this computer's content index is searched for it too (Search Message Content on,
    /// [`OpenAccount::found_here`]): words of two letters or more, the tokens keeping what it finds.
    pub fn searches_index(&self, _now: &Zoned) -> bool {
        self.text().trim().chars().count() >= 2
    }

    /// The question as the SDK's search and Proton take it, as of `now`.
    pub fn options(&self, now: &Zoned) -> SearchOptions {
        let mut options = SearchOptions { keywords: (!self.text().is_empty()).then(|| self.text().to_owned()), ..SearchOptions::default() };
        for token in &self.tokens {
            match token {
                Token::From { address, .. } => options.from = Some(address.clone()),
                Token::To { address, .. } => options.to = Some(address.clone()),
                Token::Subject(words) => options.subject = Some(words.clone()),
                Token::Attachments => options.attachments = Some(true),
                Token::Date(period) => {
                    let (begin, end) = period.span(now);
                    options.begin = Some(begin);
                    options.end = end;
                }
                Token::Account { .. } | Token::Folder { .. } | Token::Label { .. } => {}
            }
        }
        options
    }

    /// Whether a message on this computer answers the tokens (the words are matched apart, [`suggestions`]).
    pub fn keeps(&self, found: &Found, now: &Zoned) -> bool {
        self.tokens.iter().all(|token| match token {
            Token::From { address, .. } => found.row.from.eq_ignore_ascii_case(address),
            Token::To { address, .. } => found.row.recipients.iter().any(|to| *to == canonical(address)),
            Token::Subject(words) => {
                let subject = fold_name(&found.row.subject);
                words.split_whitespace().all(|word| subject.contains(&fold_name(word)))
            }
            Token::Attachments => found.row.attachments,
            Token::Date(period) => {
                let (begin, end) = period.span(now);
                found.row.time >= begin && end.is_none_or(|end| found.row.time <= end)
            }
            // The messages gathered are those of the place already.
            Token::Account { .. } | Token::Folder { .. } | Token::Label { .. } => true,
        })
    }

    /// The question in words, for a title or a row's second line: "“budget” · From: Anna Berg".
    pub fn describe(&self) -> String {
        let words = (!self.text().is_empty()).then(|| format!("“{}”", self.text()));
        words.into_iter().chain(self.tokens.iter().map(Token::words)).collect::<Vec<_>>().join(" · ")
    }
}

/// The field's placeholder: "Search Mail", and "Add words" beside chips.
pub fn placeholder(query: &Query) -> &'static str {
    if query.tokens.is_empty() { cera_wire::search::PLACEHOLDER } else { cera_wire::search::ADD_WORDS }
}

/// What a chip's × says: "Remove From: Anna Berg".
pub fn remove_words(token: &Token) -> String {
    format!("Remove {}", token.words())
}

/// A message suggestion's second line with its time, as the list words it, after who sent it (`sender`, named as the
/// row names them) and before whose account it is: the account's name may be long and is cut first.
pub fn with_time(detail: &str, sender: &str, time: &str) -> String {
    match detail.strip_prefix(sender) {
        Some(rest) => format!("{sender} · {time}{rest}"),
        None => format!("{detail} · {time}"),
    }
}

/// What the line under the suggestions says once Proton has answered a pause: why it gave nothing where it failed,
/// "No messages found" where no message row shows at all, else nothing.
pub fn said_after(failed: Option<Said>, any_message: bool) -> Option<Said> {
    failed.or((!any_message).then_some(Said::NoneFound))
}

/// Why no account's Proton answered a pause, where none did (the first's reason, or with no account asked, no
/// answer); none where any answered.
pub fn none_answered<T>(answers: &[(usize, Result<T, Said>)]) -> Option<Said> {
    if answers.iter().any(|(_, answer)| answer.is_ok()) {
        return None;
    }
    Some(answers.iter().find_map(|(_, answer)| answer.as_ref().err().copied()).unwrap_or(Said::NoAnswer))
}

/// The title of a list of search results.
pub const RESULTS_TITLE: &str = "Search";
/// What a screen reader hears for the scope's switch over the results.
pub const SCOPE_LABEL: &str = "Search in";
/// The tooltip of the switch's All Mailboxes.
pub const SCOPE_ALL_TIP: &str = "Search every mailbox";
/// What No Results offers when the scope was narrow.
pub const SEARCH_ALL_MAILBOXES: &str = "Search All Mailboxes";
/// Go To's message mode, opened from Calendar and Contacts: its title and what it says before anything is typed.
pub const MESSAGE_MODE_TITLE: &str = cera_wire::search::MESSAGE_MODE_TITLE;
pub const MESSAGE_MODE_WORDS: &str = cera_wire::search::MESSAGE_MODE_WORDS;

/// The tooltip of the switch's place: "Search Receipts alone".
pub fn scope_place_tip(title: &str) -> String {
    format!("Search {title} alone")
}

impl Query {
    /// A Folder or Label token names the place searched: the search has no scope to switch, and a place chosen in the
    /// sidebar leaves it (DESIGN.md, "Search").
    pub fn names_place(&self) -> bool {
        self.tokens.iter().any(Token::is_place)
    }

    /// The subtitle over the results: the question, and where unless a token says where ("“budget” in All Mailboxes").
    pub fn subtitle(&self, scope: &Scope) -> String {
        if self.names_place() { self.describe() } else { format!("{} in {}", self.describe(), scope.words()) }
    }
}

/// Where a search looks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// Every mailbox, as the account's All Mail setting says (Spam and Trash left out unless it includes them).
    #[default]
    All,
    /// The place the list showed, by its sidebar key and title.
    Place { key: String, title: String },
}

/// What a merged place's subtitle says when it is every open account's ("All Accounts").
pub const ALL_ACCOUNTS: &str = "All Accounts";

/// A place's name as the search scope says it, in the switch over the results and in the subtitle: the place's own
/// title ("Inbox", the merged Inbox of the top sidebar row), and for one account's place among several open accounts
/// the account after it ("Receipts · Work"). `whose` is the sidebar row's subtitle.
pub fn scope_name(title: &str, whose: Option<&str>) -> String {
    match whose.filter(|whose| !whose.is_empty() && *whose != ALL_ACCOUNTS) {
        Some(account) => format!("{title} · {account}"),
        None => title.to_owned(),
    }
}

impl Scope {
    /// Where, in words: "All Mailboxes", "Inbox".
    pub fn words(&self) -> &str {
        match self {
            Scope::All => "All Mailboxes",
            Scope::Place { title, .. } => title,
        }
    }
}

/// A message found, on this computer or by Proton: its row (its ID the store's, 0 for one Proton found that the store
/// has not got), and its Proton ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub row: MessageRow,
    pub remote: Option<String>,
}

/// What the suggestions search on this computer, per account, gathered as they open: the newest messages of the scope
/// ([`GATHERED`] at most) and the people, contacts first, then the senders of those messages.
#[derive(Clone, Debug, Default)]
pub struct Gathered {
    pub messages: Vec<Found>,
    pub people: Vec<(String, String)>,
}

/// What a suggestion's Enter does, by its row's ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Lists every result: Return in the field.
    Search,
    /// Adds the token to the field.
    Token(Token),
    /// Opens the message: its account's place among those searched, and its row.
    Message { account: usize, row: MessageRow },
    /// Opens the message Proton found, which the store has not got yet: its account, its Proton ID, and its row as
    /// Proton described it (its ID 0).
    Remote { account: usize, remote: String, row: MessageRow },
}

/// The suggestions for a query, in order, each row with what its Enter does.
#[derive(Clone, Debug, Default)]
pub struct Suggested {
    pub rows: Vec<(Row, Pick)>,
    /// The Proton IDs of the messages shown from this computer, so Proton's same message is not shown twice.
    remotes: Vec<(usize, String)>,
    /// The cards' names that name each message's sender, and each account's user ID by its place in the sources, for
    /// the rows appended later.
    names: Arc<CardNames>,
    user_ids: Vec<String>,
    /// The time zone a message's day is said in (UTC before any is given).
    zone: Option<jiff::tz::TimeZone>,
}

impl Suggested {
    /// Proton's matches for account `account`, appended below what shows (never between), the messages already shown
    /// left out: by their store ID, or their Proton ID.
    pub fn append(&mut self, account: usize, found: &[Found], name: Option<&str>) -> Vec<(Row, Pick)> {
        let shown = |candidate: &Found| {
            self.rows.iter().any(|(_, pick)| match pick {
                Pick::Message { account: at, row } => *at == account && candidate.row.id != 0 && row.id == candidate.row.id,
                Pick::Remote { account: at, remote, .. } => *at == account && candidate.remote.as_ref() == Some(remote),
                _ => false,
            }) || self.remotes.iter().any(|(at, remote)| *at == account && candidate.remote.as_ref() == Some(remote))
        };
        let user_id = self.user_ids.get(account).map(String::as_str);
        let zone = self.zone.clone().unwrap_or(jiff::tz::TimeZone::UTC);
        let late: Vec<(Row, Pick)> = found
            .iter()
            .filter(|candidate| !shown(candidate))
            .map(|candidate| message_row(account, candidate, name, &self.names, user_id, &zone))
            .collect();
        self.rows.extend(late.iter().cloned());
        late
    }
}

impl Suggested {
    fn note_remote(&mut self, account: usize, remote: Option<&String>) {
        if let Some(remote) = remote {
            self.remotes.push((account, remote.clone()));
        }
    }
}

/// The row for message `found` of account `account` (`user_id`): its subject, who sent it (by the card's name where
/// their address is on one of `names`' cards), its day in `zone` (so two of one subject from one sender, a receipt or a
/// newsletter, are told apart: DESIGN.md, "One list, everywhere"), and with several accounts whose it is, under it.
fn message_row(account: usize, found: &Found, name: Option<&str>, names: &CardNames, user_id: Option<&str>, zone: &jiff::tz::TimeZone) -> (Row, Pick) {
    let row = &found.row;
    let subject = if row.subject.trim().is_empty() { "(No Subject)".to_owned() } else { row.subject.clone() };
    let sender = names.senders(user_id, row);
    let sender = if sender.is_empty() { row.from.clone() } else { sender };
    let day = i64::try_from(row.time).ok().and_then(|time| jiff::Timestamp::from_second(time).ok()).map(|at| at.to_zoned(zone.clone()).strftime("%-d %b %Y").to_string());
    let detail = [Some(sender), day, name.map(str::to_owned)].into_iter().flatten().filter(|said| !said.is_empty()).collect::<Vec<_>>().join(" · ");
    let (id, pick) = match (&found.remote, row.id) {
        (Some(remote), 0) => {
            (format!("remote:{account}:{remote}"), Pick::Remote { account, remote: remote.clone(), row: row.clone() })
        }
        (_, id) => (format!("message:{account}:{id}"), Pick::Message { account, row: row.clone() }),
    };
    (Row::new(id, RowKind::Message, subject).detail(Some(detail)), pick)
}

/// Everything the suggestions need besides the query: what was gathered per account (in the order of the accounts
/// searched), the accounts' names (with several open) for Account tokens, and where Return would search.
pub struct Sources<'a> {
    pub gathered: &'a [Gathered],
    /// Each account's Proton user ID and label, in the same order; Account tokens only with two or more.
    pub accounts: &'a [(String, String)],
    /// Each account's places, in the same order, for the Folder and Label tokens.
    pub places: &'a [Places],
    pub scope: &'a Scope,
    /// The open accounts' cards' names, which name the messages' senders (`crate::card_names`).
    pub names: &'a Arc<CardNames>,
}

/// Where one account searches a query: the place its scope names (none for every mailbox), or the place its Folder or
/// Label token names, or nowhere when the account has no place of that name (it is left out of the search).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Searched {
    In(Option<u64>),
    Nowhere,
}

/// Where an account with `places` is searched for `query`, `scoped` being the place its scope names. A Folder or Label
/// token's name is read as the sidebar does, without case, across the account's places of that kind.
pub fn searched(query: &Query, places: &Places, scoped: Option<u64>) -> Searched {
    let Some(token) = query.tokens.iter().find(|token| token.is_place()) else { return Searched::In(scoped) };
    let found = match token {
        Token::Folder { name } => folder_named(places, name),
        Token::Label { name } => places.labels.iter().find(|place| fold_name(&place.name) == fold_name(name)).map(|place| place.id),
        _ => None,
    };
    found.map_or(Searched::Nowhere, |id| Searched::In(Some(id)))
}

/// The system folders a Folder token offers and a search can look in.
const SEARCHABLE: [Kind; 7] = [Kind::Inbox, Kind::Drafts, Kind::Sent, Kind::Archive, Kind::Spam, Kind::Trash, Kind::Starred];

fn folder_named(places: &Places, name: &str) -> Option<u64> {
    fn walk(folders: &[Place], name: &str) -> Option<u64> {
        folders.iter().find_map(|folder| (fold_name(&folder.name) == name).then_some(folder.id).or_else(|| walk(&folder.children, name)))
    }
    let name = fold_name(name);
    places
        .system
        .iter()
        .find(|place| SEARCHABLE.contains(&place.kind) && fold_name(&place.name) == name)
        .map(|place| place.id)
        .or_else(|| walk(&places.folders, &name))
}

/// Each name once across the accounts, by its folded form, in the order first met: the folders (system ones that a
/// search can look in first, then the person's, inside ones by their own name) and the labels.
fn place_names(places: &[Places]) -> (Vec<String>, Vec<String>) {
    fn walk(folders: &[Place], names: &mut Vec<String>) {
        for folder in folders {
            names.push(folder.name.clone());
            walk(&folder.children, names);
        }
    }
    let once = |names: Vec<String>| {
        let mut seen: Vec<String> = Vec::new();
        names.into_iter().filter(|name| !seen.contains(&fold_name(name)) && { seen.push(fold_name(name)); true }).collect::<Vec<_>>()
    };
    let mut folders = Vec::new();
    let mut labels = Vec::new();
    for account in places {
        folders.extend(account.system.iter().filter(|place| SEARCHABLE.contains(&place.kind)).map(|place| place.name.clone()));
        walk(&account.folders, &mut folders);
        labels.extend(account.labels.iter().map(|place| place.name.clone()));
    }
    (once(folders), once(labels))
}

/// The suggestions for `query` as of `now`, in fixed sections: the search itself; then, for the words typed, the
/// people as From tokens, With Attachments, the dates and the accounts; then the messages on this computer that
/// match, best match first and then newest. Proton's matches are appended later ([`Suggested::append`]).
pub fn suggestions(query: &Query, sources: &Sources<'_>, now: &Zoned) -> Suggested {
    let mut suggested = Suggested {
        names: Arc::clone(sources.names),
        user_ids: sources.accounts.iter().map(|(user_id, _)| user_id.clone()).collect(),
        zone: Some(now.time_zone().clone()),
        ..Suggested::default()
    };
    if query.is_empty() {
        return suggested;
    }
    let pattern = Pattern::new(query.text());
    // The search: what Return in the field does, first, so it is highlighted from the start (rules 7 and 11).
    let title = if query.text().is_empty() { "Search Mail".to_owned() } else { format!("Search Mail for “{}”", query.text()) };
    let tokens = query.tokens.iter().map(Token::words).collect::<Vec<_>>();
    let detail = tokens.into_iter().chain([format!("in {}", sources.scope.words())]).collect::<Vec<_>>().join(" · ");
    suggested.rows.push((Row::new("search:", RowKind::Search, title).detail(Some(detail)), Pick::Search));

    if !pattern.is_empty() {
        for (token, detail) in tokens_for(&pattern, query, sources, now) {
            let row = Row::new(format!("token:{}", token.id()), RowKind::Filter, token.words()).detail(detail);
            suggested.rows.push((row, Pick::Token(token)));
        }
    }

    // The messages on this computer: every word must match the subject, the sender's name or address.
    let several = sources.accounts.len() > 1;
    let mut matched: Vec<(u8, u64, usize, &Found)> = Vec::new();
    for (account, gathered) in sources.gathered.iter().enumerate() {
        if query.account().is_some_and(|only| sources.accounts.get(account).is_none_or(|(user_id, _)| user_id != only)) {
            continue;
        }
        for found in &gathered.messages {
            if !query.keeps(found, now) {
                continue;
            }
            let tier = if pattern.is_empty() {
                Some(0)
            } else {
                // Found by the sender's name as the message gives it, by the card's name, or by the address.
                let user_id = sources.accounts.get(account).map(|(user_id, _)| user_id.as_str());
                let entry = Entry::new(found.row.id.to_string(), EntryKind::Place, found.row.subject.clone())
                    .other_title(found.row.from_name.clone())
                    .aliases([found.row.from.clone(), sources.names.senders(user_id, &found.row)]);
                pattern.matches(&Candidate::new(entry)).map(|matched| matched.tier.rank())
            };
            if let Some(tier) = tier {
                matched.push((tier, found.row.time, account, found));
            }
        }
    }
    matched.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)).then(a.3.row.id.cmp(&b.3.row.id)));
    for (_, _, account, found) in matched.into_iter().take(MESSAGES_SHOWN) {
        let name = several.then(|| sources.accounts[account].1.as_str());
        let user_id = sources.accounts.get(account).map(|(user_id, _)| user_id.as_str());
        suggested.rows.push(message_row(account, found, name, sources.names, user_id, now.time_zone()));
        suggested.note_remote(account, found.remote.as_ref());
    }
    suggested
}

/// The tokens the words typed find, each with what it was read as: people (at most [`PEOPLE_SHOWN`], best match
/// first, each once by address), With Attachments, the dates (a year typed as its number), the accounts. A token the
/// query has already is not offered again.
fn tokens_for(pattern: &Pattern, query: &Query, sources: &Sources<'_>, now: &Zoned) -> Vec<(Token, Option<String>)> {
    let has = |token: &Token| query.tokens.contains(token);
    let rank = |entry: Entry| pattern.matches(&Candidate::new(entry)).map(|matched| matched.tier.rank());
    let mut found: Vec<(u8, usize, Token, Option<String>)> = Vec::new();

    let mut people: Vec<(u8, usize, Token, Option<String>)> = Vec::new();
    let everyone = each_once(sources.gathered.iter().flat_map(|gathered| gathered.people.iter().cloned()).collect());
    let mut recipients: Vec<(u8, usize, Token, Option<String>)> = Vec::new();
    for (order, (name, address)) in everyone.into_iter().enumerate() {
        let token = Token::From { name: name.clone(), address: address.clone() };
        let entry = Entry::new(token.id(), EntryKind::Place, token.words()).aliases([address.clone()]);
        if !has(&token)
            && let Some(tier) = rank(entry)
        {
            people.push((tier, order, token, Some(address.clone())));
        }
        // The same person as who the mail went to.
        let token = Token::To { name, address: address.clone() };
        let entry = Entry::new(token.id(), EntryKind::Place, token.words()).aliases([address.clone()]);
        if !has(&token)
            && let Some(tier) = rank(entry)
        {
            recipients.push((tier, order, token, Some(address)));
        }
    }
    people.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    found.extend(people.into_iter().take(PEOPLE_SHOWN));
    recipients.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    found.extend(recipients.into_iter().take(RECIPIENTS_SHOWN));

    // The words as the subject's: the row says what they were read as.
    let words = query.text();
    if words.chars().filter(|letter| letter.is_alphanumeric()).count() >= 2 && !query.tokens.iter().any(|token| matches!(token, Token::Subject(_))) {
        found.push((0, 0, Token::Subject(words.to_owned()), Some("In the subject".to_owned())));
    }

    let base = found.len();
    let mut others: Vec<(u8, usize, Token, Option<String>)> = Vec::new();
    let attachments = Entry::new("attachments", EntryKind::Place, Token::Attachments.words())
        .aliases(["attachment", "attached", "files", "has attachment"]);
    if !has(&Token::Attachments)
        && let Some(tier) = rank(attachments)
    {
        others.push((tier, base, Token::Attachments, None));
    }
    let mut periods: Vec<Period> = Period::NAMED.to_vec();
    let this_year = now.date().year();
    if let Ok(year) = query.text().parse::<i16>()
        && (1991..this_year).contains(&year)
    {
        periods.push(Period::Year(year));
    }
    for (order, period) in periods.into_iter().enumerate() {
        let token = Token::Date(period);
        if has(&token) {
            continue;
        }
        let entry = Entry::new(token.id(), EntryKind::Place, token.words()).aliases(["date", "when", "sent"]);
        if let Some(tier) = rank(entry) {
            others.push((tier, base + 1 + order, token, Some(period.read(now))));
        }
    }
    // The places: the folders and the labels the words name, each once across the accounts, one place at a time.
    let (folders, labels) = place_names(sources.places);
    let mut named = |names: Vec<String>, shown: usize, make: fn(String) -> Token, aliases: [&'static str; 1], at: usize| {
        let mut rows: Vec<(u8, usize, Token, Option<String>)> = Vec::new();
        for (order, name) in names.into_iter().enumerate() {
            let token = make(name);
            if has(&token) {
                continue;
            }
            if let Some(tier) = rank(Entry::new(token.id(), EntryKind::Place, token.words()).aliases(aliases)) {
                rows.push((tier, at + order, token, None));
            }
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        others.extend(rows.into_iter().take(shown));
    };
    named(folders, PLACES_SHOWN, |name| Token::Folder { name }, ["folder"], base + 10);
    named(labels, PLACES_SHOWN, |name| Token::Label { name }, ["label"], base + 100);
    if sources.accounts.len() > 1 {
        for (order, (user_id, name)) in sources.accounts.iter().enumerate() {
            let token = Token::Account { user_id: user_id.clone(), name: name.clone() };
            if has(&token) {
                continue;
            }
            if let Some(tier) = rank(Entry::new(token.id(), EntryKind::Place, token.words()).aliases(["account", "mailbox"])) {
                others.push((tier, base + 20 + order, token, None));
            }
        }
    }
    others.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    found.extend(others);
    found.into_iter().map(|(_, _, token, detail)| (token, detail)).collect()
}

/// When to ask Proton as one types, and what it answered (Vox Nubis's message mode): two letters at least or a token
/// ([`Query::searchable`]); once typing rests for [`REST`]; one question per pause, each numbered, an answer to an
/// older number dropped; an answer had already is given again rather than asked for. `A` is the answer kept.
#[derive(Debug)]
pub struct Pacer<A> {
    number: u64,
    /// The question the field asks now, by its key.
    wanted: Option<String>,
    /// When the field last changed to a question not answered yet.
    typed_at: Option<Instant>,
    /// The question out, by its number and key.
    asking: Option<(u64, String)>,
    /// Answers had, newest last, at most [`Pacer::KEPT`].
    answers: Vec<(String, A)>,
}

impl<A> Default for Pacer<A> {
    fn default() -> Self {
        Pacer { number: 0, wanted: None, typed_at: None, asking: None, answers: Vec::new() }
    }
}

/// What the field's change means for Proton.
#[derive(Debug, PartialEq, Eq)]
pub enum Pace<A> {
    /// Too little typed: nothing is asked.
    Short,
    /// Ask once typing has rested this long ([`Pacer::due`]).
    Rest(Duration),
    /// The question is out already: its answer comes.
    Asking,
    /// Answered already: this.
    Known(A),
}

impl<A: Clone> Pacer<A> {
    const KEPT: usize = 16;

    /// The field says `query` at `now`.
    pub fn typed(&mut self, query: &Query, now: Instant) -> Pace<A> {
        if !query.searchable() {
            self.wanted = None;
            self.typed_at = None;
            return Pace::Short;
        }
        let key = query.key();
        self.wanted = Some(key.clone());
        if let Some((_, answer)) = self.answers.iter().find(|(known, _)| *known == key) {
            self.typed_at = None;
            return Pace::Known(answer.clone());
        }
        if self.asking.as_ref().is_some_and(|(_, asked)| *asked == key) {
            self.typed_at = None;
            return Pace::Asking;
        }
        self.typed_at = Some(now);
        Pace::Rest(REST)
    }

    /// The wait is over at `now`: the number of the question to ask now, if the field has rested since it last
    /// changed and still asks something not asked. At most one per pause.
    pub fn due(&mut self, now: Instant) -> Option<u64> {
        let since = self.typed_at?;
        if now.saturating_duration_since(since) < REST {
            return None;
        }
        let key = self.wanted.clone()?;
        self.typed_at = None;
        self.number += 1;
        self.asking = Some((self.number, key));
        Some(self.number)
    }

    /// Return lists the results: nothing more is asked for this text, nor waited for.
    pub fn listed(&mut self) {
        self.typed_at = None;
    }

    /// Whether a question for what the field asks now is out.
    pub fn asking(&self) -> bool {
        self.asking.as_ref().is_some_and(|(_, key)| Some(key) == self.wanted.as_ref())
    }

    /// Question `number` was answered with `answer`: kept, and given back when it answers what the field asks now; an
    /// answer to an older question than the one out is dropped.
    pub fn answered(&mut self, number: u64, answer: A) -> Option<A> {
        let key = match &self.asking {
            Some((asked, key)) if *asked == number => key.clone(),
            _ => return None,
        };
        self.asking = None;
        self.answers.retain(|(known, _)| *known != key);
        self.answers.push((key.clone(), answer.clone()));
        if self.answers.len() > Self::KEPT {
            self.answers.remove(0);
        }
        (self.wanted.as_ref() == Some(&key)).then_some(answer)
    }

    /// Question `number` got no answer (Proton failed, or did not answer in time): nothing is kept, so the next pause
    /// asks again. Whether it was the question for what the field asks now.
    pub fn failed(&mut self, number: u64) -> bool {
        match &self.asking {
            Some((asked, key)) if *asked == number => {
                let current = self.wanted.as_ref() == Some(key);
                self.asking = None;
                current
            }
            _ => false,
        }
    }
}

/// The line under the suggestions, saying what is awaited or why nothing is (DESIGN.md, "States"; Vox Nubis's
/// message mode).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// Fewer than two letters.
    TypeMore,
    Searching,
    /// Proton answered, and nothing was found anywhere.
    NoneFound,
    Offline,
    /// Proton failed or did not answer in time.
    NoAnswer,
}

impl Said {
    pub fn words(self) -> &'static str {
        match self {
            Said::TypeMore => "Type two letters to search Proton",
            Said::Searching => "Searching Proton…",
            Said::NoneFound => "No messages found",
            Said::Offline => "Not connected: only mail on this computer is searched",
            Said::NoAnswer => "Proton did not answer: only mail on this computer is searched",
        }
    }
}

/// What Proton's search covers without the local index of bodies, said over the results (DESIGN.md, "Search"):
/// subjects, senders and recipients, never what a message says (Proton's web app's own search guide).
pub const CONTENT_NOTE: &str = "Proton searches subjects, senders and recipients, not what messages say.";

/// The note with Search Message Content on for an account searched, for words alone (docs/design/caching.md, step
/// 5): the list has the content index's matches and Proton's, newest first, each saying where it was found
/// ([`Query::searches_index`]).
pub const CONTENT_NOTE_ON: &str = "Searching message content on this computer, and subjects, senders and recipients at Proton.";

impl OpenAccount {
    /// The local ID of the place a search covers: `place`, or the account's All Mail as its setting has it (Almost All
    /// Mail by default, without Spam and Trash).
    ///
    /// Not the SDK's `MailScroller::search`, which finds that label with `expect` and panics while the store lacks
    /// it (ARCHITECTURE.md, "Using the SDK"): an error here instead.
    pub(crate) async fn search_label(&self, place: Option<u64>) -> Result<LocalLabelId, MailError> {
        if let Some(place) = place {
            return Ok(LocalLabelId::from(place));
        }
        let tether = self.context().user_stash().connection();
        let all = MailSettings::get_or_default(&tether).await.all_mail();
        Label::remote_id_counterpart(all, &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk("the account's All Mail is not in the store yet".into()))
    }

    /// Proton's search for `query` (as of `now`) over every mailbox or in `place`, as the SDK pages it. One search
    /// per account at a time: the SDK keeps a search's results in one table, which the next search clears
    /// (ARCHITECTURE.md, "Using the SDK"), so a window holds one search list and the suggestions ask Proton apart
    /// ([`OpenAccount::ask_proton`]). With `proton_only`, Proton's search alone (`third_party/patches/0021`): the list
    /// Return shows asks the content index itself ([`OpenAccount::found_here`]), so the SDK's never fetches a match
    /// one by one; without it, the SDK's own search, the index's matches first.
    pub(crate) async fn search_scroller(
        &self,
        query: &Query,
        place: Option<u64>,
        page: usize,
        now: &Zoned,
        proton_only: bool,
    ) -> Result<(MailScroller<Message>, mail_common::MailScrollerHandle<Message>), MailError> {
        let label = self.search_label(place).await?;
        let options = SearchOptions { proton_only, ..query.options(now) };
        MailScroller::search_in(Arc::downgrade(self.context()), options, label, page, None).await.map_err(sdk)
    }

    /// This computer's matches for `query` (as of `now`) over every mailbox or in `place`, `count` at most, best first:
    /// what the account's content index finds for the words, kept to the tokens. The store alone, no request; none for
    /// fewer than two letters or with content search off.
    pub async fn found_here(&self, query: &Query, place: Option<u64>, count: usize, now: &Zoned) -> Result<Vec<Found>, MailError> {
        let words = query.text().trim();
        if words.chars().count() < 2 {
            return Ok(Vec::new());
        }
        let label = self.search_label(place).await?;
        self.content_matches_where(words, Some(label.as_u64()), count, |found| query.keeps(found, now)).await
    }

    /// What the suggestions search on this computer for the scope (`place`, or every mailbox): the newest messages,
    /// [`GATHERED`] at most, and the people, the contacts first, then those messages' senders. From the store: no
    /// request.
    pub async fn gather(&self, place: Option<u64>) -> Result<Gathered, MailError> {
        let label = self.search_label(place).await?;
        let tether = self.context().user_stash().connection();
        let query = "JOIN message_labels ON messages.local_id = message_labels.local_message_id \
                     WHERE message_labels.local_label_id = ? AND messages.deleted = 0 ORDER BY messages.time DESC LIMIT ?";
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(label), Box::new(GATHERED as i64)];
        let messages: Vec<Found> = Message::find(query, params, &tether)
            .await
            .map_err(sdk)?
            .into_iter()
            .map(|message| {
                let remote = message.remote_id.as_ref().map(ToString::to_string);
                Found { row: row(message), remote }
            })
            .collect();
        let mut people: Vec<(String, String)> = Vec::new();
        for contact in self.contacts().await? {
            people.extend(contact.emails.into_iter().map(|email| (contact.name.clone(), email)));
        }
        for found in &messages {
            if !found.row.from.is_empty() && !found.row.draft {
                people.push((found.row.from_name.clone(), found.row.from.clone()));
            }
        }
        Ok(Gathered { messages, people: each_once(people) })
    }

    /// One page of Proton's matches for `query` (as of `now`) over every mailbox or in `place`, newest first: one
    /// request, nothing kept in the store, given up after `wait`. Offline, [`Problem::Offline`] with no request.
    pub async fn ask_proton(&self, query: &Query, place: Option<u64>, count: usize, wait: Duration, now: &Zoned) -> Result<Vec<Found>, MailError> {
        if self.context().network_monitor_service().is_os_offline() {
            return Err(MailError::Proton(Problem::Offline));
        }
        let label = {
            let tether = self.context().user_stash().connection();
            match place {
                Some(place) => Label::local_id_counterpart(LocalLabelId::from(place), &tether)
                    .await
                    .map_err(sdk)?
                    .ok_or_else(|| MailError::Sdk("the place has no Proton ID".into()))?,
                None => MailSettings::get_or_default(&tether).await.all_mail(),
            }
        };
        let options = query.options(now);
        let asked = GetMessagesOptions {
            label_id: Some(vec![label]),
            keyword: options.keywords,
            from: options.from,
            to: options.to,
            subject: options.subject,
            attachments: options.attachments,
            begin: options.begin,
            end: options.end,
            page_size: count as u64,
            desc: Some(true),
            ..GetMessagesOptions::default()
        };
        let answer = tokio::time::timeout(wait, self.context().session().get_messages(asked))
            .await
            .map_err(|_| MailError::Timeout(wait))?
            .map_err(sdk)?;
        let tether = self.context().user_stash().connection();
        let mut found = Vec::new();
        for metadata in answer.messages {
            let stored = Message::find_by_remote_id(metadata.id.clone(), &tether).await.map_err(sdk)?;
            let remote = metadata.id.to_string();
            let row = match stored {
                Some(message) => row(message),
                None => metadata_row(&metadata),
            };
            found.push(Found { row, remote: Some(remote) });
        }
        Ok(found)
    }

    /// The message Proton found as `remote` (its Proton ID), from the store, or fetched into it (one request) when the
    /// store has not got it: what Enter on Proton's match opens.
    pub async fn found_message(&self, remote: &str) -> Result<MessageRow, MailError> {
        let id = Message::find_or_fetch_by_remote_id(self.context(), remote.into()).await.map_err(sdk)?;
        let tether = self.context().user_stash().connection();
        let message = Message::find_by_id(id, &tether).await.map_err(sdk)?.ok_or_else(|| MailError::Sdk("the message is gone".into()))?;
        Ok(row(message))
    }
}

/// Each person once by address (case aside), in the order first met, with the first name given for it: a sender's
/// own copy of what they sent may carry no name where others' copies do, and a contact Proton saved on its own is
/// named by its address.
fn each_once(people: Vec<(String, String)>) -> Vec<(String, String)> {
    let nameless = |name: &str, address: &str| name.trim().is_empty() || name.trim().eq_ignore_ascii_case(address);
    let mut once: Vec<(String, String)> = Vec::new();
    for (name, address) in people {
        let name = if nameless(&name, &address) { String::new() } else { name };
        match once.iter_mut().find(|(_, known)| known.eq_ignore_ascii_case(&address)) {
            Some((known_name, _)) if known_name.is_empty() => *known_name = name,
            Some(_) => {}
            None => once.push((name, address)),
        }
    }
    once
}

/// A message Proton found that the store has not got, as a row: its ID 0 until it is fetched.
fn metadata_row(metadata: &MessageMetadata) -> MessageRow {
    let names = |list: &[mail_api::services::proton::response_data::MessageRecipient]| {
        list.iter()
            .map(|recipient| {
                let name = recipient.name.as_clear_text_str().trim();
                if name.is_empty() { recipient.address.as_clear_text_str().to_owned() } else { name.to_owned() }
            })
            .collect::<Vec<_>>()
    };
    let mut to = names(&metadata.to_list);
    to.extend(names(&metadata.cc_list));
    to.dedup();
    let mut recipients: Vec<String> =
        metadata.to_list.iter().chain(&metadata.cc_list).map(|recipient| crate::mail::canonical(recipient.address.as_clear_text_str())).collect();
    recipients.dedup();
    MessageRow {
        trashed: false,
        recipients,
        id: 0,
        conversation: false,
        from: metadata.sender.address.as_clear_text_str().to_owned(),
        from_name: metadata.sender.name.as_clear_text_str().trim().to_owned(),
        to: to.join(", "),
        subject: metadata.subject.clone(),
        time: metadata.time,
        unread: metadata.unread,
        messages: 1,
        starred: metadata.label_ids.contains(&LabelId::starred()),
        attachments: metadata.num_attachments > 0,
        size: metadata.size,
        draft: metadata.label_ids.iter().any(|label| *label == LabelId::all_drafts() || *label == LabelId::drafts()),
        // A search's rows come from Proton's metadata, which names no labels.
        labels: Vec::new(),
        senders: vec![crate::mail::MessagePerson {
            name: metadata.sender.name.as_clear_text_str().trim().to_owned(),
            address: metadata.sender.address.as_clear_text_str().trim().to_owned(),
        }],
        addressees: metadata
            .to_list
            .iter()
            .chain(&metadata.cc_list)
            .map(|recipient| crate::mail::MessagePerson {
                name: recipient.name.as_clear_text_str().trim().to_owned(),
                address: recipient.address.as_clear_text_str().trim().to_owned(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scope's name: the merged Inbox is "Inbox", one account's place among several carries the account.
    #[test]
    fn a_scope_names_the_place_and_whose_it_is() {
        assert_eq!(scope_name("Inbox", Some(ALL_ACCOUNTS)), "Inbox");
        assert_eq!(scope_name("Inbox", None), "Inbox");
        assert_eq!(scope_name("Receipts", Some("Work")), "Receipts · Work");
    }

    /// The field's and the results' words, one rule for GNOME's window and the Mac's.
    #[test]
    fn the_fields_and_the_results_words_are_the_cores() {
        let anna = Token::From { name: "Anna".into(), address: "anna@example.org".into() };
        assert_eq!(placeholder(&Query::new("budget")), "Search Mail");
        assert_eq!(placeholder(&Query::new("budget").with(anna.clone())), "Add words");
        assert_eq!(remove_words(&anna), format!("Remove {}", anna.words()));
        assert_eq!(with_time("Anna · Work", "Anna", "09:12"), "Anna · 09:12 · Work", "the account's name last, cut first");
        assert_eq!(with_time("Someone", "Anna", "09:12"), "Someone · 09:12");
        assert_eq!(scope_place_tip("Receipts"), "Search Receipts alone");
        let budget = Query::new("budget");
        assert_eq!(budget.subtitle(&Scope::All), "“budget” in All Mailboxes");
        let archived = Query { words: "budget".into(), tokens: vec![Token::Folder { name: "Archive".into() }] };
        assert!(archived.names_place() && !budget.names_place());
        assert_eq!(archived.subtitle(&Scope::All), archived.describe(), "a folder's token says where itself");
    }

    /// The line under the suggestions once Proton answered: why where it failed, "No messages found" with no message
    /// shown, else nothing; and why none answered only where none did.
    #[test]
    fn the_line_after_proton_says_why_or_that_nothing_was_found() {
        assert_eq!(said_after(Some(Said::Offline), true), Some(Said::Offline));
        assert_eq!(said_after(None, false), Some(Said::NoneFound));
        assert_eq!(said_after(None, true), None);
        let answers: [(usize, Result<(), Said>); 2] = [(0, Err(Said::Offline)), (1, Ok(()))];
        assert_eq!(none_answered(&answers), None, "one account answered");
        let answers: [(usize, Result<(), Said>); 2] = [(0, Err(Said::Offline)), (1, Err(Said::NoAnswer))];
        assert_eq!(none_answered(&answers), Some(Said::Offline), "the first's reason");
        assert_eq!(none_answered::<()>(&[]), Some(Said::NoAnswer));
    }

    /// A period crosses the wire by its id and back.
    #[test]
    fn a_period_is_found_again_by_its_id() {
        for period in Period::NAMED.into_iter().chain([Period::Year(2023)]) {
            assert_eq!(Period::of_id(&period.id()), Some(period));
        }
        assert_eq!(Period::of_id("someday"), None);
    }

    fn now() -> Zoned {
        // Sunday 27 December 2026, 12:00 in Copenhagen.
        "2026-12-27T12:00:00+01:00[Europe/Copenhagen]".parse().expect("a time")
    }

    fn zoned(text: &str) -> Zoned {
        text.parse().expect("a time")
    }

    fn date(year: i16, month: i8, day: i8) -> Date {
        Date::new(year, month, day).expect("a date")
    }

    fn found(id: u64, subject: &str, name: &str, from: &str, time: u64, attachments: bool) -> Found {
        Found {
            row: MessageRow {
                trashed: false,
                id,
                conversation: false,
                from: from.into(),
                from_name: name.into(),
                to: String::new(),
                subject: subject.into(),
                time,
                unread: false,
                messages: 1,
                starred: false,
                attachments,
                size: 0,
                draft: false,
                recipients: Vec::new(),
                labels: Vec::new(),
                senders: Vec::new(),
                addressees: Vec::new(),
            },
            remote: Some(format!("r{id}")),
        }
    }

    fn titles(suggested: &Suggested) -> Vec<&str> {
        suggested.rows.iter().map(|(row, _)| row.title.as_str()).collect()
    }

    fn token_from_row<'a>(suggested: &'a Suggested, title: &str) -> &'a Token {
        let (_, pick) = suggested
            .rows
            .iter()
            .find(|(row, _)| row.title == title)
            .unwrap_or_else(|| panic!("no suggestion row {title:?}"));
        let Pick::Token(token) = pick else { panic!("not a token row {title:?}") };
        token
    }

    fn gathered() -> Vec<Gathered> {
        let day = |offset: u64| 1_798_369_200 - offset * 86_400;
        vec![Gathered {
            messages: vec![
                found(1, "Budget for 2027", "Anna Berg", "anna@example.org", day(1), true),
                found(2, "Lunch?", "Anna Berg", "anna@example.org", day(10), false),
                found(3, "Re: budget", "Carl", "carl@example.org", day(0), false),
            ],
            people: vec![("Anna Berg".into(), "anna@example.org".into()), ("Carl".into(), "carl@example.org".into())],
        }]
    }

    #[test]
    fn the_search_comes_first_and_says_where() {
        let gathered = gathered();
        let accounts = [("u1".to_owned(), "Work".to_owned())];
        let scope = Scope::Place { key: "inbox".into(), title: "Inbox".into() };
        let sources = Sources { gathered: &gathered, accounts: &accounts, places: &[], scope: &scope, names: &Arc::default() };
        let suggested = suggestions(&Query::new("budget"), &sources, &now());
        let (first, pick) = &suggested.rows[0];
        assert_eq!((first.title.as_str(), first.detail.as_deref(), pick), ("Search Mail for “budget”", Some("in Inbox"), &Pick::Search));
        // Both budgets match; the better match (a word's start in the subject's first word) first, then the newest.
        assert_eq!(titles(&suggested)[1..], ["Subject: budget", "Budget for 2027", "Re: budget"]);
        assert!(suggestions(&Query::new("  "), &sources, &now()).rows.is_empty(), "nothing typed, nothing suggested");
    }

    #[test]
    fn a_person_is_a_from_token_and_tokens_narrow_the_messages() {
        let gathered = gathered();
        let accounts = [("u1".to_owned(), "Work".to_owned()), ("u2".to_owned(), "Home".to_owned())];
        let sources = Sources { gathered: &gathered, accounts: &accounts, places: &[], scope: &Scope::All, names: &Arc::default() };
        let suggested = suggestions(&Query::new("ann"), &sources, &now());
        let (row, pick) = &suggested.rows[1];
        assert_eq!((row.title.as_str(), row.kind, row.detail.as_deref()), ("From: Anna Berg", RowKind::Filter, Some("anna@example.org")));
        let Pick::Token(token) = pick else { panic!("a token") };
        // Enter puts the token in the field in place of the words that found it.
        let narrowed = Query::new("ann").with(token.clone());
        assert_eq!((narrowed.text(), narrowed.describe()), ("", "From: Anna Berg".to_owned()));
        let suggested = suggestions(&narrowed, &sources, &now());
        assert_eq!(titles(&suggested), ["Search Mail", "Budget for 2027", "Lunch?"]);
        assert_eq!(suggested.rows[0].0.detail.as_deref(), Some("From: Anna Berg · in All Mailboxes"));
        let with_files = narrowed.with(Token::Attachments);
        assert_eq!(titles(&suggestions(&with_files, &sources, &now()))[1..], ["Budget for 2027"]);
        // A message says its day, so two of one subject from one sender are told apart, and with two accounts whose
        // it is.
        assert_eq!(suggestions(&with_files, &sources, &now()).rows[1].0.detail.as_deref(), Some("Anna Berg · 26 Dec 2026 · Work"));
    }

    #[test]
    fn dates_and_accounts_are_offered_as_typed_and_read_aloud() {
        let gathered = gathered();
        let accounts = [("u1".to_owned(), "Work".to_owned()), ("u2".to_owned(), "Home".to_owned())];
        let sources = Sources { gathered: &gathered, accounts: &accounts, places: &[], scope: &Scope::All, names: &Arc::default() };
        let shown = |text: &str| {
            suggestions(&Query::new(text), &sources, &now())
                .rows
                .into_iter()
                .filter(|(row, _)| row.kind == RowKind::Filter && !row.title.starts_with("Subject:"))
                .map(|(row, _)| (row.title, row.detail))
                .collect::<Vec<_>>()
        };
        assert_eq!(shown("this w"), [("Date: This Week".to_owned(), Some("Since Monday 21 December".to_owned()))]);
        assert_eq!(shown("last week"), [("Date: Last Week".to_owned(), Some("14 to 20 December".to_owned()))]);
        assert_eq!(shown("2025"), [("Date: 2025".to_owned(), Some("1 January to 31 December 2025".to_owned()))]);
        assert!(shown("2031").is_empty(), "a year to come is no period");
        assert_eq!(shown("attach"), [("With Attachments".to_owned(), None)]);
        assert_eq!(shown("account: h"), [("Account: Home".to_owned(), None)]);
        let one = [("u1".to_owned(), "Work".to_owned())];
        let alone = Sources { gathered: &gathered, accounts: &one, places: &[], scope: &Scope::All, names: &Arc::default() };
        assert!(suggestions(&Query::new("account"), &alone, &now()).rows.iter().all(|(row, _)| row.kind != RowKind::Filter || row.title.starts_with("Subject:")));
    }

    #[test]
    fn a_period_is_read_in_the_persons_zone() {
        let now = now();
        assert_eq!(Period::Today.read(&now), "27 December");
        assert_eq!(Period::Yesterday.read(&now), "26 December");
        assert_eq!(Period::ThisMonth.read(&now), "Since 1 December");
        assert_eq!(Period::LastMonth.read(&now), "1 to 30 November");
        // Copenhagen is an hour ahead of UTC in winter: today began at 23:00 UTC the day before.
        assert_eq!(Period::Today.span(&now), (1_798_326_000, None));
        let (begin, end) = Period::Yesterday.span(&now);
        assert_eq!((begin, end), (1_798_239_600, Some(1_798_325_999)));
        let query = Query::new("budget").with(Token::Date(Period::Yesterday));
        let options = Query { words: "budget".into(), ..query }.options(&now);
        assert_eq!((options.keywords.as_deref(), options.begin, options.end), (Some("budget"), Some(1_798_239_600), Some(1_798_325_999)));
    }

    #[test]
    fn tokens_of_a_kind_replace_each_other_and_ask_proton_as_its_fields() {
        let anna = Token::From { name: "Anna".into(), address: "anna@example.org".into() };
        let bo = Token::From { name: "Bo".into(), address: "bo@example.org".into() };
        let query = Query::new("x").with(anna).with(Token::Attachments).with(bo);
        assert_eq!(query.describe(), "With Attachments · From: Bo");
        let options = query.options(&now());
        assert_eq!((options.keywords, options.from.as_deref(), options.attachments), (None, Some("bo@example.org"), Some(true)));
        assert_eq!(query.without_last().describe(), "With Attachments");
        let account = Query::default().with(Token::Account { user_id: "u2".into(), name: "Home".into() });
        assert!(!account.searchable(), "an account alone would list all its mail");
        assert_eq!(account.account(), Some("u2"));
        assert!(!Query::new("a").searchable() && Query::new("ab").searchable() && Query::new(" 2 7 ").searchable());
        assert_eq!(Query::new("Budget ").key(), Query::new("budget").key());
    }

    fn place(id: u64, name: &str, kind: Kind, children: Vec<Place>) -> Place {
        Place { id, name: name.to_owned(), kind, color: None, count: 0, children }
    }

    fn places(tag: u64) -> Places {
        Places {
            system: vec![place(tag + 1, "Inbox", Kind::Inbox, vec![]), place(tag + 2, "All Mail", Kind::AllMail, vec![])],
            folders: vec![place(tag + 3, "Receipts", Kind::Folder, vec![place(tag + 4, "Taxes", Kind::Folder, vec![])])],
            labels: vec![place(tag + 5, "Travel", Kind::Label, vec![])],
            ..Places::default()
        }
    }

    #[test]
    fn people_are_also_to_tokens_and_the_words_are_a_subject_token() {
        let gathered = gathered();
        let accounts = [("u1".to_owned(), "Work".to_owned())];
        let sources = Sources { gathered: &gathered, accounts: &accounts, places: &[], scope: &Scope::All, names: &Arc::default() };
        let suggested = suggestions(&Query::new("ann"), &sources, &now());
        assert_eq!(titles(&suggested)[..4], ["Search Mail for “ann”", "From: Anna Berg", "To: Anna Berg", "Subject: ann"]);
        let kinds: Vec<RowKind> = suggested.rows[1..4].iter().map(|(row, _)| row.kind).collect();
        assert_eq!(kinds, [RowKind::Filter; 3]);
        assert_eq!(suggested.rows[3].0.detail.as_deref(), Some("In the subject"));
        // One letter reads as nothing a subject has; a subject already asked for is not offered again.
        assert!(titles(&suggestions(&Query::new("b"), &sources, &now())).iter().all(|title| !title.starts_with("Subject")));
        let subject = Query::new("budget").with(Token::Subject("budget".into()));
        assert!(titles(&suggestions(&Query { words: "re".into(), ..subject }, &sources, &now())).iter().all(|title| !title.starts_with("Subject")));

        // Proton's own fields, and what this computer keeps for them.
        let query = Query::default()
            .with(Token::To { name: "Anna".into(), address: "anna@example.org".into() })
            .with(Token::Subject("budget".into()));
        let options = query.options(&now());
        assert_eq!((options.to.as_deref(), options.subject.as_deref(), options.keywords.as_deref()), (Some("anna@example.org"), Some("budget"), None));
        assert!(query.searchable() && !options.keywords_only());
        let mut mine = found(1, "Budget for 2027", "Carl", "carl@example.org", 1, false);
        mine.row.recipients = vec!["anna@example.org".into()];
        assert!(query.keeps(&mine, &now()));
        mine.row.recipients = vec!["bo@example.org".into()];
        assert!(!query.keeps(&mine, &now()), "not to her");
        mine.row.recipients = vec!["anna@example.org".into()];
        mine.row.subject = "Lunch".into();
        assert!(!query.keeps(&mine, &now()), "not in the subject");
    }

    #[test]
    fn a_folder_or_a_label_is_offered_by_name_and_searched_where_each_account_has_it() {
        let gathered = vec![Gathered::default(), Gathered::default()];
        let accounts = [("u1".to_owned(), "Work".to_owned()), ("u2".to_owned(), "Home".to_owned())];
        let mut second = places(100);
        second.folders.clear();
        let all = [places(0), second];
        let sources = Sources { gathered: &gathered, accounts: &accounts, places: &all, scope: &Scope::All, names: &Arc::default() };
        let shown = |text: &str| {
            suggestions(&Query::new(text), &sources, &now())
                .rows
                .into_iter()
                .filter(|(row, _)| row.kind == RowKind::Filter && !row.title.starts_with("Subject:"))
                .map(|(row, _)| row.title)
                .collect::<Vec<_>>()
        };
        assert_eq!(shown("rec"), ["Folder: Receipts"]);
        assert_eq!(shown("tax"), ["Folder: Taxes"], "a folder inside a folder, by its own name");
        assert_eq!(shown("trav"), ["Label: Travel"], "once, though both accounts have it");
        assert_eq!(shown("inbo"), ["Folder: Inbox"]);
        assert!(shown("all mail").is_empty(), "every mailbox is no place to name");
        // A place token replaces the other: one place is searched at a time.
        let folder = Token::Folder { name: "Receipts".into() };
        let label = Token::Label { name: "travel".into() };
        let query = Query::new("x").with(folder.clone()).with(label.clone());
        assert_eq!(query.describe(), "Label: travel");
        assert!(!Query::default().with(folder.clone()).searchable(), "a folder alone would list all of it");
        assert!(Query { words: "ab".into(), tokens: vec![folder.clone()] }.searchable());
        // Each account is searched in the place of that name, or left out.
        let asked = Query::new("ab").with(folder);
        assert_eq!(searched(&asked, &all[0], None), Searched::In(Some(3)));
        assert_eq!(searched(&asked, &all[1], None), Searched::Nowhere);
        assert_eq!(searched(&Query::new("ab").with(Token::Folder { name: " taxes ".into() }), &all[0], None), Searched::In(Some(4)));
        assert_eq!(searched(&Query::new("ab").with(label), &all[1], Some(7)), Searched::In(Some(105)));
        assert_eq!(searched(&Query::new("ab"), &all[1], Some(7)), Searched::In(Some(7)), "no token, the scope's place");
        assert_eq!(searched(&Query::new("ab").with(Token::Folder { name: "All Mail".into() }), &all[0], None), Searched::Nowhere);
    }

    #[test]
    fn typed_new_tokens_are_rows_and_their_chip_text() {
        let gathered = gathered();
        let accounts = [("u1".to_owned(), "Work".to_owned())];
        let all = [places(0)];
        let sources = Sources { gathered: &gathered, accounts: &accounts, places: &all, scope: &Scope::All, names: &Arc::default() };

        let suggested = suggestions(&Query::new("ann"), &sources, &now());
        let to = token_from_row(&suggested, "To: Anna Berg");
        assert_eq!(to.words(), "To: Anna Berg");
        let query = Query::new("ann").with(to.clone());
        assert_eq!(query.text(), "", "the words that found the token are gone");
        assert_eq!(query.describe(), "To: Anna Berg");
        assert_eq!(query.options(&now()).to.as_deref(), Some("anna@example.org"));
        assert!(query.searchable(), "a recipient narrows the mail");

        for words in ["Budget for 2027", "\"Budget for 2027\""] {
            let typed = Query::new(words);
            let suggested = suggestions(&typed, &sources, &now());
            let title = format!("Subject: {words}");
            let subject = token_from_row(&suggested, &title);
            assert_eq!(subject.clone(), Token::Subject(words.to_owned()));
            let query = typed.with(subject.clone());
            assert_eq!(query.text(), "");
            assert_eq!(query.describe(), title);
            assert_eq!(query.options(&now()).subject.as_deref(), Some(words));
            assert!(query.searchable(), "a subject narrows the mail");
        }
        assert_eq!(
            Token::Subject("\"Budget for 2027\"".into()).id(),
            Token::Subject("budget for 2027".into()).id(),
            "quotes and case do not make another question"
        );
        assert_eq!(
            Token::Subject("Budget   for 2027".into()).id(),
            Token::Subject("budget for 2027".into()).id(),
            "spacing does not make another question"
        );

        for (typed, title, name) in [("rec", "Folder: Receipts", "Receipts"), ("trav", "Label: Travel", "Travel")] {
            let typed = Query::new(typed);
            let suggested = suggestions(&typed, &sources, &now());
            let token = token_from_row(&suggested, title);
            assert_eq!(token.words(), title);
            assert_eq!(token.place_name(), Some(name));
            assert!(token.is_place());
            let query = typed.with(token.clone());
            assert_eq!(query.text(), "");
            assert_eq!(query.describe(), title);
        }
    }

    #[test]
    fn a_to_token_without_a_name_uses_its_address_on_the_chip() {
        let gathered = [Gathered {
            messages: Vec::new(),
            people: vec![(" ".into(), "anna@example.org".into())],
        }];
        let accounts = [("u1".to_owned(), "Work".to_owned())];
        let sources = Sources { gathered: &gathered, accounts: &accounts, places: &[], scope: &Scope::All, names: &Arc::default() };
        let suggested = suggestions(&Query::new("anna"), &sources, &now());
        let to = token_from_row(&suggested, "To: anna@example.org");
        assert_eq!(to.words(), "To: anna@example.org");
        let query = Query::new("anna").with(to.clone());
        assert_eq!(query.describe(), "To: anna@example.org");
        assert_eq!(query.options(&now()).to.as_deref(), Some("anna@example.org"));
    }

    #[test]
    fn new_tokens_replace_their_kind_and_keep_other_kinds() {
        let anna = Token::From { name: "Anna".into(), address: "anna@example.org".into() };
        let to = Token::To { name: "Anna".into(), address: "anna@example.org".into() };
        let bo = Token::To { name: "Bo".into(), address: "bo@example.org".into() };
        let budget = Token::Subject("budget".into());
        let lunch = Token::Subject("lunch".into());
        let folder = Token::Folder { name: "Receipts".into() };
        let label = Token::Label { name: "travel".into() };
        let date = Token::Date(Period::Today);

        let query = Query::new("typed")
            .with(anna.clone())
            .with(to.clone())
            .with(budget.clone())
            .with(date.clone())
            .with(folder.clone());
        assert_eq!(query.tokens, vec![anna.clone(), to.clone(), budget.clone(), date.clone(), folder.clone()]);

        // A second recipient or subject replaces the first, not the other kinds.
        let query = query.with(bo.clone());
        assert_eq!(query.tokens, vec![anna.clone(), budget.clone(), date.clone(), folder.clone(), bo.clone()]);
        let query = query.with(lunch.clone());
        assert_eq!(query.tokens, vec![anna.clone(), date.clone(), folder.clone(), bo.clone(), lunch.clone()]);

        // A folder and a label are one place, so either one replaces the other.
        let query = query.with(label.clone());
        assert_eq!(query.tokens, vec![anna.clone(), date.clone(), bo.clone(), lunch.clone(), label.clone()]);
        assert_eq!(query.describe(), "From: Anna · Date: Today · To: Bo · Subject: lunch · Label: travel");
        let options = query.options(&now());
        assert_eq!(options.from.as_deref(), Some("anna@example.org"));
        assert_eq!(options.to.as_deref(), Some("bo@example.org"));
        assert_eq!(options.subject.as_deref(), Some("lunch"));
        let (begin, end) = Period::Today.span(&now());
        assert_eq!((options.begin, options.end), (Some(begin), end));

        // Backspace at the field's start takes off the last chip and nothing else.
        let removed = query.without_last();
        assert_eq!(removed.tokens, vec![anna.clone(), date.clone(), bo.clone(), lunch.clone()]);
        assert_eq!(removed.describe(), "From: Anna · Date: Today · To: Bo · Subject: lunch");

        for (first, second) in [
            (to.clone(), bo.clone()),
            (budget.clone(), lunch.clone()),
            (folder.clone(), Token::Folder { name: "Taxes".into() }),
            (label.clone(), Token::Label { name: "Work".into() }),
        ] {
            let replaced = Query::default().with(first).with(second.clone());
            assert_eq!(replaced.tokens, vec![second], "only the last token of one kind remains");
        }
        let reverse = Query::default().with(label).with(folder.clone());
        assert_eq!(reverse.tokens, vec![folder]);
        assert_eq!(reverse.describe(), "Folder: Receipts");
    }

    #[test]
    fn new_tokens_compose_with_date_and_from_for_both_searches() {
        let query = Query {
            words: "plan".into(),
            tokens: vec![
                Token::From { name: "Anna".into(), address: "anna@example.org".into() },
                Token::To { name: "Bo".into(), address: "bo@example.org".into() },
                Token::Subject("budget for 2027".into()),
                Token::Folder { name: "Receipts".into() },
                Token::Date(Period::Today),
            ],
        };
        let options = query.options(&now());
        assert_eq!(options.keywords.as_deref(), Some("plan"));
        assert_eq!(options.from.as_deref(), Some("anna@example.org"));
        assert_eq!(options.to.as_deref(), Some("bo@example.org"));
        assert_eq!(options.subject.as_deref(), Some("budget for 2027"));
        let (begin, end) = Period::Today.span(&now());
        assert_eq!((options.begin, options.end), (Some(begin), end));

        let mut mine = found(1, "BUDGET for 2027", "Carl", "ANNA@example.org", begin, false);
        mine.row.recipients = vec![canonical("bo@example.org")];
        assert!(query.keeps(&mine, &now()), "all the different kinds keep one message");
        mine.row.subject = "budget for 2026".into();
        assert!(!query.keeps(&mine, &now()), "the subject still narrows the message");
    }

    #[test]
    fn empty_new_tokens_keep_their_chip_text_and_stay_tokens() {
        let cases = [
            (Token::To { name: String::new(), address: String::new() }, "To: "),
            (Token::Subject(String::new()), "Subject: "),
            (Token::Folder { name: String::new() }, "Folder: "),
            (Token::Label { name: String::new() }, "Label: "),
        ];
        for (token, text) in cases {
            assert_eq!(token.words(), text);
            let query = Query::default().with(token.clone());
            assert!(!query.is_empty(), "a token is present even when its text is empty");
            assert_eq!(query.describe(), text);
            assert_eq!(query.tokens, vec![token]);
        }
    }

    #[test]
    fn place_and_person_matching_fold_case_and_danish_letters() {
        let mut first = places(0);
        first.folders.push(place(10, "Ærø", Kind::Folder, vec![]));
        first.folders.push(place(11, "Århus", Kind::Folder, vec![]));
        first.labels.push(place(12, "Søren", Kind::Label, vec![]));
        let mut second = places(100);
        second.folders.clear();
        second.folders.push(place(103, "RECEIPTS", Kind::Folder, vec![]));
        second.labels.clear();
        second.labels.push(place(105, "travel", Kind::Label, vec![]));
        let all = [first, second];
        let gathered = [
            Gathered { messages: Vec::new(), people: vec![("Søren Åse".into(), "soren@example.org".into())] },
            Gathered::default(),
        ];
        let accounts = [("u1".to_owned(), "Work".to_owned()), ("u2".to_owned(), "Home".to_owned())];
        let sources = Sources { gathered: &gathered, accounts: &accounts, places: &all, scope: &Scope::All, names: &Arc::default() };
        let has = |text: &str, title: &str| {
            suggestions(&Query::new(text), &sources, &now())
                .rows
                .iter()
                .any(|(row, _)| row.kind == RowKind::Filter && row.title == title)
        };
        let count = |text: &str, title: &str| {
            suggestions(&Query::new(text), &sources, &now())
                .rows
                .iter()
                .filter(|(row, _)| row.kind == RowKind::Filter && row.title == title)
                .count()
        };

        // Case is folded both in the rows and when the place is resolved in each account.
        assert_eq!(count("REC", "Folder: Receipts"), 1, "case variants are offered once");
        assert_eq!(count("TRAV", "Label: Travel"), 1, "case variants are offered once");
        let folder = Query::default().with(Token::Folder { name: " rEcEiPtS ".into() });
        assert_eq!(searched(&folder, &all[0], None), Searched::In(Some(3)));
        assert_eq!(searched(&folder, &all[1], None), Searched::In(Some(103)));
        let mut missing = places(200);
        missing.folders.clear();
        assert_eq!(searched(&folder, &missing, Some(7)), Searched::Nowhere, "an account without the folder is left out");
        let label = Query::default().with(Token::Label { name: " TrAvEl ".into() });
        assert_eq!(searched(&label, &all[0], None), Searched::In(Some(5)));
        assert_eq!(searched(&label, &all[1], None), Searched::In(Some(105)));

        // Danish letters and their plain second spellings find the same token rows.
        assert_eq!(Token::Subject("Søren".into()).id(), Token::Subject("soren".into()).id());
        assert_eq!(Token::Subject("Søren".into()).id(), Token::Subject("soeren".into()).id());
        for (text, title) in [
            ("æro", "Folder: Ærø"),
            ("aero", "Folder: Ærø"),
            ("århus", "Folder: Århus"),
            ("aarhus", "Folder: Århus"),
            ("arhus", "Folder: Århus"),
            ("søren", "Label: Søren"),
            ("soren", "Label: Søren"),
            ("soeren", "Label: Søren"),
            ("soren", "To: Søren Åse"),
            ("soeren", "To: Søren Åse"),
        ] {
            assert!(has(text, title), "{text} should find {title}");
        }
    }

    #[test]
    fn proton_s_matches_are_appended_once() {
        let gathered = gathered();
        let accounts = [("u1".to_owned(), "Work".to_owned())];
        let sources = Sources { gathered: &gathered, accounts: &accounts, places: &[], scope: &Scope::All, names: &Arc::default() };
        let mut suggested = suggestions(&Query::new("budget"), &sources, &now());
        let before = titles(&suggested).iter().map(|title| (*title).to_owned()).collect::<Vec<_>>();
        let mut new = found(0, "Budget review", "Dan", "dan@example.org", 1, false);
        new.remote = Some("r9".into());
        // Message 3 is on this computer already, found again by Proton under its Proton ID.
        let mut again = found(0, "Re: budget", "Carl", "carl@example.org", 1, false);
        again.remote = Some("r3".into());
        let late = suggested.append(0, &[again, new], None);
        assert_eq!(late.len(), 1);
        assert!(matches!(&late[0].1, Pick::Remote { account: 0, remote, .. } if remote == "r9"));
        assert_eq!(titles(&suggested)[..before.len()], before.iter().map(String::as_str).collect::<Vec<_>>()[..], "nothing moved");
        assert_eq!(titles(&suggested).last(), Some(&"Budget review"));
    }

    #[test]
    fn a_person_is_met_once_with_a_name_where_one_is_given() {
        let people = vec![
            ("john@example.org".to_owned(), "John@Example.org".to_owned()),
            ("Anna".to_owned(), "anna@example.org".to_owned()),
            ("John Smith".to_owned(), "john@example.org".to_owned()),
            ("Johnny".to_owned(), "john@example.org".to_owned()),
        ];
        assert_eq!(
            each_once(people),
            [("John Smith".to_owned(), "John@Example.org".to_owned()), ("Anna".to_owned(), "anna@example.org".to_owned())]
        );
    }

    #[test]
    fn proton_is_asked_once_per_pause_and_older_answers_are_dropped() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut pacer: Pacer<&str> = Pacer::default();
        assert_eq!(pacer.typed(&Query::new("b"), at(0)), Pace::Short, "one letter asks nothing");
        // Typing quickly: each letter restarts the wait, and nothing is due until it has rested.
        for (ms, text) in [(80, "bu"), (160, "bud"), (240, "budg")] {
            assert_eq!(pacer.typed(&Query::new(text), at(ms)), Pace::Rest(REST));
            assert_eq!(pacer.due(at(ms + 100)), None, "{text}: still typing");
        }
        let first = pacer.due(at(240 + 250)).expect("rested: asked");
        assert_eq!(pacer.due(at(1000)), None, "one question per pause");
        assert!(pacer.asking());
        // Typed on while it was out: a second question, and the first one's answer is not for the field any more.
        assert_eq!(pacer.typed(&Query::new("budget"), at(600)), Pace::Rest(REST));
        let second = pacer.due(at(900)).expect("asked again");
        assert_eq!(pacer.answered(first, "old"), None, "an older question's answer is dropped");
        assert_eq!(pacer.answered(second, "new"), Some("new"));
        // Going back to a text answered before asks nothing.
        assert_eq!(pacer.typed(&Query::new("Budget"), at(1200)), Pace::Known("new"));
        assert_eq!(pacer.due(at(2000)), None);
        // Return lists the results: the pending question is not asked.
        assert_eq!(pacer.typed(&Query::new("lunch"), at(2100)), Pace::Rest(REST));
        pacer.listed();
        assert_eq!(pacer.due(at(3000)), None);
    }

    #[test]
    fn a_question_without_an_answer_is_asked_again_at_the_next_pause() {
        let start = Instant::now();
        let mut pacer: Pacer<u8> = Pacer::default();
        pacer.typed(&Query::new("invoice"), start);
        let asked = pacer.due(start + REST).expect("asked");
        assert!(pacer.failed(asked), "for what the field says");
        assert!(!pacer.asking());
        assert_eq!(pacer.typed(&Query::new("invoice"), start + REST * 4), Pace::Rest(REST), "not kept: asked again");
        assert!(!pacer.failed(asked), "an old number again changes nothing");
    }

    #[test]
    fn period_days_at_the_edges() {
        // A Monday: this week is today alone, and last week ended on the previous Sunday.
        let monday = zoned("2026-12-21T12:00:00+01:00[Europe/Copenhagen]");
        assert_eq!(Period::ThisWeek.days(&monday), (date(2026, 12, 21), date(2026, 12, 21)));
        assert_eq!(Period::LastWeek.days(&monday), (date(2026, 12, 14), date(2026, 12, 20)));
        // A Sunday: this week runs from Monday to today.
        let sunday = now();
        assert_eq!(Period::ThisWeek.days(&sunday), (date(2026, 12, 21), date(2026, 12, 27)));
        assert_eq!(Period::LastWeek.days(&sunday), (date(2026, 12, 14), date(2026, 12, 20)));
        assert_eq!(Period::ThisYear.days(&sunday), (date(2026, 1, 1), date(2026, 12, 27)));
        // 1 January: last week and last month reach into the previous year.
        let new_year = zoned("2027-01-01T12:00:00+01:00[Europe/Copenhagen]");
        assert_eq!(Period::LastWeek.days(&new_year), (date(2026, 12, 21), date(2026, 12, 27)));
        assert_eq!(Period::LastMonth.days(&new_year), (date(2026, 12, 1), date(2026, 12, 31)));
        assert_eq!(Period::ThisMonth.days(&new_year), (date(2027, 1, 1), date(2027, 1, 1)));
        // 1 March 2028: last month is February of a leap year.
        let leap = zoned("2028-03-01T12:00:00+01:00[Europe/Copenhagen]");
        assert_eq!(Period::LastMonth.days(&leap), (date(2028, 2, 1), date(2028, 2, 29)));
        assert_eq!(Period::ThisMonth.days(&leap), (date(2028, 3, 1), date(2028, 3, 1)));
        // A whole earlier year.
        assert_eq!(Period::Year(2026).days(&sunday), (date(2026, 1, 1), date(2026, 12, 31)));
    }

    #[test]
    fn period_span_at_the_edges() {
        let sunday = now();
        // A period still going on has no end; a whole year runs to the last second of 31 December.
        assert_eq!(Period::ThisWeek.span(&sunday), (1_797_807_600, None));
        assert_eq!(Period::Year(2026).span(&sunday), (1_767_222_000, Some(1_798_757_999)));
        // A Monday: last week is closed, and ends where this week begins.
        let monday = zoned("2026-12-21T12:00:00+01:00[Europe/Copenhagen]");
        assert_eq!(Period::ThisWeek.span(&monday), (1_797_807_600, None));
        assert_eq!(Period::LastWeek.span(&monday), (1_797_202_800, Some(1_797_807_599)));
        // 1 January: last week and last month cross the year, begin and end in Copenhagen time.
        let new_year = zoned("2027-01-01T12:00:00+01:00[Europe/Copenhagen]");
        assert_eq!(Period::LastWeek.span(&new_year), (1_797_807_600, Some(1_798_412_399)));
        assert_eq!(Period::LastMonth.span(&new_year), (1_796_079_600, Some(1_798_757_999)));
        // 1 March 2028: last month is February of a leap year, 29 days.
        let leap = zoned("2028-03-01T12:00:00+01:00[Europe/Copenhagen]");
        assert_eq!(Period::LastMonth.span(&leap), (1_832_972_400, Some(1_835_477_999)));
        // Copenhagen's summer time begins on Sunday 29 March 2026: that day is 23 hours long,
        // from its own midnight to the next day's, and yesterday ends where today begins.
        let dst_monday = zoned("2026-03-30T12:00:00+02:00[Europe/Copenhagen]");
        let (begin, end) = Period::Yesterday.span(&dst_monday);
        assert_eq!((begin, end), (1_774_738_800, Some(1_774_821_599)));
        assert_eq!(end.map(|e| e - begin + 1), Some(23 * 3600), "the change day is 23 hours");
        assert_eq!(Period::Today.span(&dst_monday), (1_774_821_600, None), "today begins where yesterday ended");
    }

    #[test]
    fn periods_are_read_in_words() {
        let sunday = now();
        assert_eq!(Period::Today.read(&sunday), "27 December");
        assert_eq!(Period::Yesterday.read(&sunday), "26 December");
        assert_eq!(Period::ThisWeek.read(&sunday), "Since Monday 21 December");
        assert_eq!(Period::LastWeek.read(&sunday), "14 to 20 December");
        assert_eq!(Period::ThisMonth.read(&sunday), "Since 1 December");
        assert_eq!(Period::LastMonth.read(&sunday), "1 to 30 November");
        assert_eq!(Period::ThisYear.read(&sunday), "Since 1 January");
        assert_eq!(Period::Year(2026).read(&sunday), "1 January to 31 December", "this year needs no year in words");
        assert_eq!(Period::Year(2025).read(&sunday), "1 January to 31 December 2025");
        // A Monday: this week is today alone.
        let monday = zoned("2026-12-21T12:00:00+01:00[Europe/Copenhagen]");
        assert_eq!(Period::ThisWeek.read(&monday), "21 December");
        assert_eq!(Period::LastWeek.read(&monday), "14 to 20 December");
        // 1 January: the periods reaching back are read with the year they fall in.
        let new_year = zoned("2027-01-01T12:00:00+01:00[Europe/Copenhagen]");
        assert_eq!(Period::Today.read(&new_year), "1 January");
        assert_eq!(Period::Yesterday.read(&new_year), "31 December 2026");
        assert_eq!(Period::LastWeek.read(&new_year), "21 to 27 December 2026");
        assert_eq!(Period::LastMonth.read(&new_year), "1 to 31 December 2026");
        // A week across the new year, read from the Monday after it.
        let january = zoned("2027-01-04T12:00:00+01:00[Europe/Copenhagen]");
        assert_eq!(Period::LastWeek.read(&january), "28 December 2026 to 3 January");
        // 1 March 2028: last month is February of a leap year.
        let leap = zoned("2028-03-01T12:00:00+01:00[Europe/Copenhagen]");
        assert_eq!(Period::LastMonth.read(&leap), "1 to 29 February");
        assert_eq!(Period::ThisMonth.read(&leap), "1 March");
    }

    // ThisWeek's read leaves the year off when the week starts in the previous year: on 1 January 2027 it says
    // "Since Monday 28 December", where Yesterday the same day says "31 December 2026".
    #[test]
    fn this_week_read_across_the_new_year_keeps_the_year() {
        let new_year = zoned("2027-01-01T12:00:00+01:00[Europe/Copenhagen]");
        assert_eq!(Period::ThisWeek.read(&new_year), "Since Monday 28 December 2026");
    }

    #[test]
    fn a_query_is_searchable_with_two_letters_or_a_narrowing_token() {
        assert!(!Query::new("").searchable(), "nothing typed");
        assert!(!Query::new("   ").searchable(), "only spaces");
        assert!(!Query::new("a").searchable(), "one letter");
        assert!(Query::new("ab").searchable(), "two letters");
        assert!(Query::new("a b").searchable(), "two letters, a space apart");
        // Tokens alone: a narrowing one asks, an account alone would list everything.
        let anna = Token::From { name: "Anna".into(), address: "anna@example.org".into() };
        let account = Token::Account { user_id: "u1".into(), name: "Work".into() };
        assert!(Query::default().with(anna.clone()).searchable(), "a sender narrows the mail");
        assert!(Query::default().with(Token::Attachments).searchable(), "attachments narrow the mail");
        assert!(Query::default().with(Token::Date(Period::Today)).searchable(), "a period narrows the mail");
        assert!(!Query::default().with(account.clone()).searchable(), "an account alone would list everything");
        let one = Query { words: "a".into(), tokens: vec![account] };
        assert!(!one.searchable(), "one letter and an account alone ask nothing");
    }

    #[test]
    fn a_query_key_folds_case_spacing_and_token_order() {
        // The same words are the same question however spaced, punctuated or cased.
        assert_eq!(Query::new("budget").key(), Query::new("Budget").key());
        assert_eq!(Query::new("budget").key(), Query::new("  BUDGET  ").key());
        assert_eq!(Query::new("budget lunch").key(), Query::new("Budget   lunch").key());
        assert_eq!(Query::new("budget!").key(), Query::new("budget").key(), "punctuation is not the question");
        assert_ne!(Query::new("budget").key(), Query::new("lunch").key(), "different words, a different question");
        // The tokens are part of the key, sorted, so their order does not matter.
        let anna = Token::From { name: "Anna".into(), address: "anna@example.org".into() };
        let both = Query::default().with(anna.clone()).with(Token::Attachments);
        let reversed = Query::default().with(Token::Attachments).with(anna.clone());
        assert_eq!(both.key(), reversed.key());
        assert_ne!(both.key(), Query::default().with(anna.clone()).key(), "a token narrows the question");
        let upper = Token::From { name: "Anna".into(), address: "ANNA@example.org".into() };
        assert_eq!(
            Query::default().with(upper).key(),
            Query::default().with(anna).key(),
            "an address is the same whatever its case"
        );
        assert_ne!(
            Query::new("budget").key(),
            Query { words: "budget".into(), tokens: vec![Token::Attachments] }.key(),
            "words and tokens both make the question"
        );
    }

    #[test]
    fn with_then_without_last_gives_back_the_first_query() {
        let anna = Token::From { name: "Anna".into(), address: "anna@example.org".into() };
        let first = Query::default().with(anna.clone());
        let second = first.with(Token::Attachments);
        assert_eq!(second.without_last(), first, "Backspace at the field's start takes the last token off");
        assert_eq!(first.without_last(), Query::default());
        // The words that found a token are gone once the token is in the field.
        let narrowed = Query::new("ann").with(anna);
        assert_eq!(narrowed.text(), "");
        assert_eq!(narrowed.without_last(), Query::default(), "the words stay gone with the token that replaced them");
    }

    #[test]
    fn pacer_rests_then_asks_once_and_remembers_what_it_answered() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut pacer: Pacer<&str> = Pacer::default();
        assert_eq!(pacer.typed(&Query::new("b"), at(0)), Pace::Short, "one letter asks nothing");
        assert_eq!(pacer.typed(&Query::new("bu"), at(10)), Pace::Rest(REST), "two letters ask once typing rests");
        assert_eq!(pacer.due(at(259)), None, "not rested yet");
        let first = pacer.due(at(260)).expect("rested: asked");
        assert_eq!(pacer.due(at(1000)), None, "one question per pause");
        assert_eq!(pacer.due(at(5000)), None, "nothing more until the text changes");
        // A token alone is a question too.
        assert_eq!(pacer.typed(&Query::default().with(Token::Attachments), at(600)), Pace::Rest(REST));
        let second = pacer.due(at(850)).expect("asked again");
        assert_ne!(first, second);
        assert_eq!(pacer.answered(first, "old"), None, "an older question's answer is dropped");
        assert_eq!(pacer.answered(second, "files"), Some("files"), "the question out is kept");
        // Back to the question answered: the answer is given, and nothing is asked again.
        assert_eq!(pacer.typed(&Query::default().with(Token::Attachments), at(1200)), Pace::Known("files"));
        assert_eq!(pacer.due(at(2000)), None, "no new question for an answer had");
    }

    #[test]
    fn pacer_keeps_at_most_sixteen_answers_and_drops_the_oldest() {
        let start = Instant::now();
        let mut pacer: Pacer<u8> = Pacer::default();
        for n in 0..17u8 {
            let text = format!("word{n:02}");
            let typed_at = start + Duration::from_millis(u64::from(n) * 1000);
            assert_eq!(pacer.typed(&Query::new(text), typed_at), Pace::Rest(REST));
            let number = pacer.due(typed_at + REST).expect("rested: asked");
            assert_eq!(pacer.answered(number, n), Some(n));
        }
        // Seventeen answers: the oldest is dropped, and sixteen are kept.
        let later = start + Duration::from_secs(30);
        assert_eq!(pacer.typed(&Query::new("word00"), later), Pace::Rest(REST), "the oldest answer is dropped");
        assert_eq!(pacer.typed(&Query::new("word01"), later), Pace::Known(1), "the next oldest is kept");
        assert_eq!(pacer.typed(&Query::new("word16"), later), Pace::Known(16), "the newest is kept");
    }
}

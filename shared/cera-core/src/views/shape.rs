//! A list's filter and order (DESIGN.md, "The list": Filter and Sort By), the same for both apps. Sorting is Cera's,
//! a view ("What Cera may keep itself"): the default, newest first with nothing or only read mail hidden, follows
//! Proton's pages (its own unread filter included); every other shape reads the place's rows from the account's store,
//! whose metadata the SDK keeps whole by its backward sync, so the order is the whole place's, not the pages loaded.

use std::cmp::Ordering;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use mail_common::MailUserContext;
use mail_common::datatypes::ContextualConversation;
use mail_core_common::datatypes::LocalLabelId;
use mail_common::models::{Conversation, LabelWithCounters, Message};
use mail_core_common::models::Address;
use mail_stash::orm::Model as _;
use mail_stash::rusqlite::ToSql;
use serde::{Deserialize, Serialize};

use crate::mail::{MailError, MessageRow, conversation_row, row, sdk};

/// What a list is sorted by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Sort {
    /// Newest first.
    #[default]
    Date,
    /// By name, else address, A to Z.
    Sender,
    /// A to Z, "Re:" and "Fwd:" left out.
    Subject,
    /// Largest first.
    Size,
    /// Unread first, each newest first.
    UnreadFirst,
}

/// A list's filter and order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Shape {
    pub unread: bool,
    pub starred: bool,
    pub attachments: bool,
    /// Mail where one of the account's own addresses is in To or Cc (DESIGN.md, "The list": To Me), each account by
    /// its own addresses in a merged list. `serde(default)` so a view kept before To Me reads as it was.
    #[serde(default)]
    pub to_me: bool,
    pub sort: Sort,
    /// The sort's other way: oldest first, Z to A, smallest first.
    pub reversed: bool,
}

impl Shape {
    /// Nothing hidden, newest first.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Whether Proton's pages give this shape: newest first, nothing hidden but read mail (Proton's own filter).
    pub fn paged(&self) -> bool {
        self.sort == Sort::Date && !self.reversed && !self.starred && !self.attachments && !self.to_me
    }

    /// Whether `row` shows, `mine` being the account's own addresses as Proton compares them
    /// ([`crate::mail::canonical`]), as the row's recipients are.
    pub fn keeps(&self, row: &MessageRow, mine: &[String]) -> bool {
        (!self.unread || row.unread)
            && (!self.starred || row.starred)
            && (!self.attachments || row.attachments)
            && (!self.to_me || row.recipients.iter().any(|address| mine.contains(address)))
    }

    /// The order of two rows; ties go newest first, then by ID, so the order holds still.
    pub fn compare(&self, a: &MessageRow, b: &MessageRow) -> Ordering {
        let newest = b.time.cmp(&a.time);
        let by = match self.sort {
            Sort::Date => newest,
            Sender => sender_key(a).cmp(&sender_key(b)),
            Sort::Subject => subject_key(&a.subject).cmp(&subject_key(&b.subject)),
            Sort::Size => b.size.cmp(&a.size),
            Sort::UnreadFirst => b.unread.cmp(&a.unread),
        };
        let by = if self.reversed { by.reverse() } else { by };
        by.then(newest).then(a.id.cmp(&b.id))
    }

    /// `rows` kept and ordered as the shape says; `mine` are the account's own addresses, for To Me.
    pub fn apply(&self, rows: Vec<MessageRow>, mine: &[String]) -> Vec<MessageRow> {
        let mut kept: Vec<MessageRow> = rows.into_iter().filter(|row| self.keeps(row, mine)).collect();
        kept.sort_by(|a, b| self.compare(a, b));
        kept
    }
}

use Sort::Sender;

/// A row's sender as sorted: the first sender's name, else the address, in lower case.
fn sender_key(row: &MessageRow) -> String {
    let name = row.from_name.split(", ").next().unwrap_or_default().trim();
    if name.is_empty() { row.from.to_lowercase() } else { name.to_lowercase() }
}

/// A subject as sorted: "Re:", "Fwd:" and their kin left out, however many, in lower case.
pub fn subject_key(subject: &str) -> String {
    const PREFIXES: [&str; 8] = ["re:", "fw:", "fwd:", "sv:", "vs:", "aw:", "wg:", "tr:"];
    let mut rest = subject.trim().to_lowercase();
    while let Some(prefix) = PREFIXES.iter().find(|prefix| rest.starts_with(**prefix)) {
        rest = rest[prefix.len()..].trim_start().to_owned();
    }
    rest
}

/// The account's own addresses, every one it has (enabled or not), as Proton compares them
/// ([`crate::mail::canonical`]): whom To Me means.
pub(crate) async fn own_addresses(context: &Arc<MailUserContext>) -> Result<Vec<String>, MailError> {
    let tether = context.user_stash().connection();
    let addresses = Address::find("", Vec::new(), &tether).await.map_err(sdk)?;
    Ok(addresses.into_iter().map(|address| crate::mail::canonical(&address.email)).collect())
}

impl crate::core::OpenAccount {
    /// The account's own addresses, as Proton compares them: whom To Me means. From the store: no request.
    pub async fn own_addresses(&self) -> Result<Vec<String>, MailError> {
        own_addresses(self.context()).await
    }
}

/// What a stored list has read from the store so far (no request to Proton): the rows built as models, each from
/// every column and its labels, and the rows' signatures read, each from plain columns. A place of many rows costs
/// by the first; the second is what lets a list leave most writes alone.
#[derive(Debug, Default)]
pub struct StoredCost {
    pub models: AtomicU64,
    pub signatures: AtomicU64,
}

impl StoredCost {
    /// The rows built as models, and the signatures read, so far.
    pub fn read(&self) -> (u64, u64) {
        (self.models.load(AtomicOrdering::Relaxed), self.signatures.load(AtomicOrdering::Relaxed))
    }
}

/// How many the place holds as Proton counts it (`held` when the store has no counter for it yet).
pub(crate) async fn place_total(
    context: &Arc<MailUserContext>,
    place: u64,
    conversations: bool,
    held: u64,
) -> Result<u64, MailError> {
    let tether = context.user_stash().connection();
    let counters = LabelWithCounters::load(LocalLabelId::from(place), &tether).await.map_err(sdk)?;
    Ok(counters.map_or(held, |counters| if conversations { counters.total_conv } else { counters.total_msg }))
}

/// The rows of `place` as models built from the store: all of them, or only those of the IDs `only` names.
async fn place_models(
    context: &Arc<MailUserContext>,
    place: u64,
    conversations: bool,
    only: Option<&[u64]>,
    cost: &StoredCost,
) -> Result<Vec<MessageRow>, MailError> {
    let tether = context.user_stash().connection();
    let label = LocalLabelId::from(place);
    let listed = only.map(|ids| ids.iter().map(u64::to_string).collect::<Vec<_>>().join(","));
    let rows: Vec<MessageRow> = if conversations {
        let found = match &listed {
            None => Conversation::in_label(label, &tether).await.map_err(sdk)?,
            Some(listed) => {
                let query = format!(
                    "JOIN conversation_labels ON conversations.local_id = conversation_labels.local_conversation_id \
                     WHERE conversation_labels.local_label_id = ? AND conversation_labels.deleted = 0 \
                     AND conversations.local_id IN ({listed})"
                );
                let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(label)];
                Conversation::find(query, params, &tether).await.map_err(sdk)?
            }
        };
        found
            .into_iter()
            .filter_map(|conversation| ContextualConversation::new(conversation, label))
            .filter(|conversation| !conversation.deleted)
            .map(conversation_row)
            .collect()
    } else {
        let extra = listed.map(|listed| format!(" AND messages.local_id IN ({listed})")).unwrap_or_default();
        let query = format!(
            "JOIN message_labels ON messages.local_id = message_labels.local_message_id \
             WHERE message_labels.local_label_id = ? AND messages.deleted = 0{extra}"
        );
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(label)];
        Message::find(query, params, &tether).await.map_err(sdk)?.into_iter().map(row).collect()
    };
    cost.models.fetch_add(rows.len() as u64, AtomicOrdering::Relaxed);
    Ok(rows)
}

/// What every row of `place` shows, as one number each, read by one query of plain columns with no model built:
/// the row's ID, and a hash of every column a row is made from (and the labels it has). Two reads of a row that
/// gave the same number gave the same row, so a list kept from the one need read only the rows whose number moved.
pub(crate) async fn place_signatures(
    context: &Arc<MailUserContext>,
    place: u64,
    conversations: bool,
    cost: &StoredCost,
) -> Result<HashMap<u64, u64>, MailError> {
    const SEP: &str = " || char(31) || ";
    let tether = context.user_stash().connection();
    let query = if conversations {
        let columns = [
            "conversations.local_id",
            "conversations.subject",
            "ifnull(conversations.senders, '')",
            "ifnull(conversations.recipients, '')",
            "conversations.num_messages",
            "conversations.num_unread",
            "conversations.num_attachments",
            "conversations.size",
            "conversation_labels.context_time",
            "conversation_labels.context_size",
            "conversation_labels.context_num_messages",
            "conversation_labels.context_num_unread",
            "conversation_labels.context_num_attachments",
            "ifnull((SELECT group_concat(local_label_id) FROM conversation_labels AS each \
              WHERE each.local_conversation_id = conversations.local_id AND each.deleted = 0), '')",
        ];
        format!(
            "SELECT {} FROM conversations JOIN conversation_labels \
             ON conversations.local_id = conversation_labels.local_conversation_id \
             WHERE conversation_labels.local_label_id = ? AND conversation_labels.deleted = 0 \
             AND conversations.deleted = 0",
            columns.join(SEP)
        )
    } else {
        let columns = [
            "messages.local_id",
            "messages.subject",
            "messages.unread",
            "ifnull(messages.sender, '')",
            "ifnull(messages.to_list, '')",
            "ifnull(messages.cc_list, '')",
            "ifnull(messages.bcc_list, '')",
            "messages.time",
            "messages.size",
            "messages.num_attachments",
            "messages.flags",
            "ifnull((SELECT group_concat(local_label_id) FROM message_labels AS each \
              WHERE each.local_message_id = messages.local_id), '')",
        ];
        format!(
            "SELECT {} FROM messages JOIN message_labels ON messages.local_id = message_labels.local_message_id \
             WHERE message_labels.local_label_id = ? AND messages.deleted = 0",
            columns.join(SEP)
        )
    };
    let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(LocalLabelId::from(place))];
    let lines: Vec<String> = tether.query_values(query, params).await.map_err(sdk)?;
    cost.signatures.fetch_add(lines.len() as u64, AtomicOrdering::Relaxed);
    Ok(lines
        .iter()
        .filter_map(|line| {
            let (id, rest) = line.split_once('\u{1f}')?;
            let mut hasher = DefaultHasher::new();
            rest.hash(&mut hasher);
            Some((id.parse().ok()?, hasher.finish()))
        })
        .collect())
}

/// A stored place kept between reads, shaped and sorted: the signatures of its rows as last read, and the rows.
pub(crate) struct Kept {
    place: u64,
    conversations: bool,
    shape: Shape,
    mine: Vec<String>,
    signatures: HashMap<u64, u64>,
    shaped: Vec<MessageRow>,
    /// What was last given: how many rows the store holds of the place, and how many Proton counts.
    last: Option<(u64, u64)>,
    cost: Arc<StoredCost>,
}

/// More rows than this changed at once (a whole place marked read, a sync's page): read the place whole again, as the
/// patching of that many is no cheaper.
const PATCHED_AT_MOST: usize = 500;

impl Kept {
    pub(crate) fn new(place: u64, conversations: bool, shape: Shape, mine: Vec<String>, cost: Arc<StoredCost>) -> Self {
        Self { place, conversations, shape, mine, signatures: HashMap::new(), shaped: Vec::new(), last: None, cost }
    }

    /// Looks at the store again: the rows shaped and how many the store has of how many Proton counts, when
    /// anything a list shows moved (always the first time); none when it did not, as for a write to another place.
    /// Only rows whose signature moved are read as models, and put in their place in the order.
    pub(crate) async fn reread(
        &mut self,
        context: &Arc<MailUserContext>,
    ) -> Result<Option<(Vec<MessageRow>, u64, u64)>, MailError> {
        let now = place_signatures(context, self.place, self.conversations, &self.cost).await?;
        let first = self.last.is_none();
        let moved: Vec<u64> =
            now.iter().filter(|(id, signature)| self.signatures.get(id) != Some(signature)).map(|(id, _)| *id).collect();
        let left: Vec<u64> = self.signatures.keys().filter(|id| !now.contains_key(id)).copied().collect();
        let changed = moved.len() + left.len();
        if first || changed > PATCHED_AT_MOST {
            let rows = place_models(context, self.place, self.conversations, None, &self.cost).await?;
            self.shaped = self.shape.apply(rows, &self.mine);
        } else if changed > 0 {
            let fresh = place_models(context, self.place, self.conversations, Some(&moved), &self.cost).await?;
            let gone: HashSet<u64> = moved.iter().chain(&left).copied().collect();
            self.shaped.retain(|row| !gone.contains(&row.id));
            for row in fresh.into_iter().filter(|row| self.shape.keeps(row, &self.mine)) {
                let at = self.shaped.partition_point(|kept| self.shape.compare(kept, &row) == Ordering::Less);
                self.shaped.insert(at, row);
            }
        }
        self.signatures = now;
        let have = self.signatures.len() as u64;
        let total = place_total(context, self.place, self.conversations, have).await?;
        if changed == 0 && self.last == Some((have, total)) {
            return Ok(None);
        }
        self.last = Some((have, total));
        Ok(Some((self.shaped.clone(), have, total)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u64, from_name: &str, subject: &str, time: u64, size: u64, unread: bool) -> MessageRow {
        MessageRow {
            id,
            conversation: true,
            from: format!("{}@example.org", from_name.to_lowercase()),
            from_name: from_name.into(),
            to: String::new(),
            subject: subject.into(),
            time,
            unread,
            messages: 1,
            starred: id.is_multiple_of(2),
            attachments: id == 3,
            size,
            draft: false,
            recipients: if id == 2 { vec!["me@example.org".into()] } else { vec!["other@example.org".into()] },
        }
    }

    fn ids(rows: &[MessageRow]) -> Vec<u64> {
        rows.iter().map(|row| row.id).collect()
    }

    fn rows() -> Vec<MessageRow> {
        vec![
            row(1, "Bea", "Re: Lunch", 100, 5_000, false),
            row(2, "anna", "Budget", 300, 1_000, true),
            row(3, "Carl", "Fwd: RE: apples", 200, 9_000, false),
            row(4, "", "zebra", 400, 2_000, true),
        ]
    }

    #[test]
    fn each_sort_orders_the_whole_list() {
        let by = |sort, reversed| ids(&Shape { sort, reversed, ..Shape::default() }.apply(rows(), &[]));
        assert_eq!(by(Sort::Date, false), [4, 2, 3, 1], "newest first");
        assert_eq!(by(Sort::Date, true), [1, 3, 2, 4], "oldest first");
        // Row 4 has no name: its address, "@example.org", sorts first.
        assert_eq!(by(Sort::Sender, false), [4, 2, 1, 3], "by name, case set aside");
        assert_eq!(by(Sort::Subject, false), [3, 2, 1, 4], "apples, Budget, Lunch, zebra: prefixes left out");
        assert_eq!(by(Sort::Size, false), [3, 1, 4, 2], "largest first");
        assert_eq!(by(Sort::UnreadFirst, false), [4, 2, 3, 1], "unread first, each newest first");
    }

    #[test]
    fn filters_keep_what_they_name() {
        let shaped = |shape: Shape| ids(&shape.apply(rows(), &["me@example.org".to_owned()]));
        assert_eq!(shaped(Shape { unread: true, ..Shape::default() }), [4, 2]);
        assert_eq!(shaped(Shape { starred: true, ..Shape::default() }), [4, 2]);
        assert_eq!(shaped(Shape { attachments: true, ..Shape::default() }), [3]);
        assert_eq!(shaped(Shape { unread: true, starred: true, sort: Sort::Sender, ..Shape::default() }), [4, 2]);
        assert_eq!(shaped(Shape { to_me: true, ..Shape::default() }), [2], "one of my addresses in To or Cc");
        assert!(!Shape { to_me: true, ..Shape::default() }.paged(), "read from the store");
    }

    #[test]
    fn addresses_are_compared_as_proton_compares_mailboxes() {
        use crate::mail::canonical;
        assert_eq!(canonical("Cera-Lab.Jane_Doe+news@Proton.me"), "ceralabjanedoe@proton.me");
        assert_eq!(canonical("ceralab-vortnik@proton.me"), canonical("ceralabvortnik@proton.me"));
        assert_ne!(canonical("anna@example.org"), canonical("anna@example.com"));
        assert_eq!(canonical("not an address"), "not an address");
    }

    #[test]
    fn only_the_default_order_follows_protons_pages() {
        assert!(Shape::default().paged());
        assert!(Shape { unread: true, ..Shape::default() }.paged(), "Proton filters unread itself");
        assert!(!Shape { starred: true, ..Shape::default() }.paged());
        assert!(!Shape { sort: Sort::Subject, ..Shape::default() }.paged());
        assert!(!Shape { reversed: true, ..Shape::default() }.paged());
        assert_eq!(subject_key("RE: re:Fwd:  Hello"), "hello");
    }
}

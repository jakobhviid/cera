//! A list's filter and order (DESIGN.md, "The list": Filter and Sort By), the same for both apps. Sorting is Cera's,
//! a view ("What Cera may keep itself"): the default, newest first with nothing or only read mail hidden, follows
//! Proton's pages (its own unread filter included); every other shape reads the place's rows from the account's store,
//! whose metadata the SDK keeps whole by its backward sync, so the order is the whole place's, not the pages loaded.

use std::cmp::Ordering;
use std::sync::Arc;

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

/// The rows of `place` in the account's store, all of them: its conversations in conversation mode, its messages
/// otherwise; and how many Proton says the place holds, so a window can say how far the store has come.
pub(crate) async fn stored_rows(
    context: &Arc<MailUserContext>,
    place: u64,
    conversations: bool,
) -> Result<(Vec<MessageRow>, u64), MailError> {
    let tether = context.user_stash().connection();
    let label = LocalLabelId::from(place);
    let rows: Vec<MessageRow> = if conversations {
        Conversation::in_label(label, &tether)
            .await
            .map_err(sdk)?
            .into_iter()
            .filter_map(|conversation| ContextualConversation::new(conversation, label))
            .filter(|conversation| !conversation.deleted)
            .map(conversation_row)
            .collect()
    } else {
        let query = "JOIN message_labels ON messages.local_id = message_labels.local_message_id \
                     WHERE message_labels.local_label_id = ? AND messages.deleted = 0";
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(label)];
        Message::find(query, params, &tether).await.map_err(sdk)?.into_iter().map(row).collect()
    };
    let counters = LabelWithCounters::load(label, &tether).await.map_err(sdk)?;
    let total = counters.map_or(rows.len() as u64, |counters| if conversations { counters.total_conv } else { counters.total_msg });
    Ok((rows, total))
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

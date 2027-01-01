//! What the person does about a sender (DESIGN.md, "The conversation", Block Sender…, Report Phishing…, Unsubscribe,
//! and the Not Spam of a verdict's notice; "Preferences", Blocked Senders). Each is Proton's own feature through the
//! SDK, and **each is the requests the SDK makes for it, no more** (ARCHITECTURE.md, "Using the SDK"):
//!
//! | Action | What Proton is asked |
//! |---|---|
//! | Report Phishing | the message moved to Spam (one request) and its body sent to Proton's phishing report (one) |
//! | Not Spam (the notice's button) | the message moved to the Inbox (one) and marked not spam, which allows the sender (one) |
//! | Block Sender | the address added to Proton's block list (one) |
//! | Unblock | the address taken off it (one) |
//! | Unsubscribe | the list's own link asked once (a request to the sender's server, not Proton's), then the message marked unsubscribed at Proton (one) |
//!
//! The blocked list is read from the SDK's store ([`OpenAccount::blocked_senders`]), which Proton's events keep: no
//! request.

use mail_common::actions::addresses::block::Block;
use mail_common::actions::addresses::unblock::Unblock;
use mail_common::actions::messages::{Ham, ReportPhishing, UnsubscribeNewsletter};
use mail_common::datatypes::LocalMessageId;
use mail_common::models::{IncomingDefault, IncomingDefaultLocation, Message};
use mail_core_api::services::proton::PrivateEmail;
use mail_stash::orm::Model as _;
use mail_stash::params;

use crate::actions::{Act, Finished, Pending, failed};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::places::Kind;

/// What a window asks before Report Phishing…: its heading, its words and the destructive button (`_` marks a GTK
/// mnemonic: [`plain`] drops it for a window that has none).
pub const REPORT_PHISHING_ASKS: (&str, &str, &str) = (
    "Report Phishing?",
    "Cera sends this message, with everything in it, to Proton's phishing report and moves it to Spam. This cannot be undone.",
    "_Report Phishing",
);

/// What it says once Proton has it.
pub const REPORTED: &str = "Reported as phishing and moved to Spam";

/// What a window asks before Block Sender…: the heading, the words for `sender` and the destructive button.
pub fn block_asks(sender: &Sender) -> (&'static str, String, &'static str) {
    let shown = if sender.name.is_empty() { sender.address.clone() } else { format!("{} ({})", sender.name, sender.address) };
    (
        "Block This Sender?",
        format!(
            "Proton deletes everything {shown} sends from now on, before it reaches any of your mailboxes. \
             Mail already here stays. Preferences, Accounts lists blocked senders, and Undo unblocks."
        ),
        "_Block Sender",
    )
}

/// What it says once the address is blocked.
pub fn blocked_words(address: &str) -> String {
    format!("Blocked {address}")
}

/// `label` without its GTK mnemonic mark.
pub fn plain(label: &str) -> String {
    label.replace('_', "")
}

/// Who sent a message, as its metadata has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub name: String,
    pub address: String,
}

/// An address or a whole domain the person blocked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    /// The blocked address; none for a domain.
    pub address: Option<String>,
    /// The blocked domain, set at Proton's web app; Cera lists it but unblocks only addresses.
    pub domain: Option<String>,
}

impl Blocked {
    /// What the list shows.
    pub fn title(&self) -> String {
        self.address.clone().or_else(|| self.domain.as_ref().map(|domain| format!("Everyone at {domain}"))).unwrap_or_default()
    }
}

impl OpenAccount {
    /// Who sent the message `id`, from the store: no request.
    pub async fn sender_of(&self, id: u64) -> Result<Sender, MailError> {
        let tether = self.context().user_stash().connection();
        let message = Message::load(LocalMessageId::from(id), &tether).await.map_err(sdk)?.ok_or(MailError::Gone)?;
        Ok(Sender {
            name: message.sender.name.as_clear_text_str().to_owned(),
            address: message.sender.address.as_clear_text_str().to_owned(),
        })
    }

    /// Reports the message `id` as phishing and moves it to Spam, as Proton's apps do: the move is undone by
    /// [`Pending::take_back`] of the first change, the report cannot be. The report sends the message's body to Proton
    /// (the phishing team reads it), which a window says before asking.
    pub async fn report_phishing(&self, id: u64) -> Result<Vec<Pending>, MailError> {
        let spam = self
            .system_place(Kind::Spam)
            .await?
            .ok_or_else(|| MailError::Sdk("the account has no Spam place yet".into()))?;
        let moved = self.act(Act::MoveTo(spam), &[id]).await?;
        let finished = Finished::new(self.context());
        let queued = self
            .context()
            .action_queue()
            .queue_action(ReportPhishing::new(LocalMessageId::from(id)))
            .await
            .map_err(|error| failed::<ReportPhishing>(&error))?;
        Ok(vec![moved, Pending::new(finished, queued.id, failed::<ReportPhishing>)])
    }

    /// Says the messages `ids` are not spam (the notice's Not Spam): moves them to the Inbox and tells Proton, which
    /// allows their senders from then on. One request to move, one for each message to mark.
    pub async fn not_spam(&self, ids: &[u64]) -> Result<Vec<Pending>, MailError> {
        let inbox = self
            .system_place(Kind::Inbox)
            .await?
            .ok_or_else(|| MailError::Sdk("the account has no Inbox yet".into()))?;
        let moved = self.act(Act::MoveTo(inbox), ids).await?;
        let finished = Finished::new(self.context());
        let queued = self
            .context()
            .action_queue()
            .queue_action(Ham::new(ids.iter().map(|&id| LocalMessageId::from(id)).collect()))
            .await
            .map_err(|error| failed::<Ham>(&error))?;
        Ok(vec![moved, Pending::new(finished, queued.id, failed::<Ham>)])
    }

    /// Blocks the address: Proton deletes what it sends from then on, before it reaches any mailbox. One request.
    /// [`OpenAccount::unblock`] takes it back.
    pub async fn block_sender(&self, address: &str) -> Result<Pending, MailError> {
        let finished = Finished::new(self.context());
        let queued = IncomingDefault::action_block(self.context().action_queue(), PrivateEmail::from(address.to_owned()))
            .await
            .map_err(|error| failed::<Block>(&error))?;
        Ok(Pending::new(finished, queued.id, failed::<Block>))
    }

    /// Takes the address off the block list. One request.
    pub async fn unblock(&self, address: &str) -> Result<Pending, MailError> {
        let finished = Finished::new(self.context());
        let queued = IncomingDefault::action_unblock(self.context().action_queue(), PrivateEmail::from(address.to_owned()))
            .await
            .map_err(|error| failed::<Unblock>(&error))?;
        Ok(Pending::new(finished, queued.id, failed::<Unblock>))
    }

    /// The addresses and domains blocked, from the store, in the order of the list: no request. Proton's events keep
    /// the store current, and the SDK read the list when the account was opened.
    pub async fn blocked_senders(&self) -> Result<Vec<Blocked>, MailError> {
        let tether = self.context().user_stash().connection();
        let listed = IncomingDefault::find(
            "WHERE location = ? AND deleted = 0 ORDER BY local_id",
            params![IncomingDefaultLocation::Blocked],
            &tether,
        )
        .await
        .map_err(sdk)?;
        Ok(listed
            .into_iter()
            .map(|entry| Blocked {
                address: entry.email.map(|email| email.as_clear_text_str().to_owned()),
                domain: entry.domain,
            })
            .collect())
    }

    /// Whether the message `id` can be unsubscribed from here: its `List-Unsubscribe` header has a link the SDK can ask
    /// (one by mail only cannot: the SDK has not built that), from the body the store has (the body of a message
    /// open, so no request).
    pub async fn can_unsubscribe(&self, id: u64) -> bool {
        match Message::message_body_with_sender(self.context(), LocalMessageId::from(id)).await {
            Ok((_, body)) => body.unsubscribe_from_newsletter().is_ok(),
            Err(_) => false,
        }
    }

    /// Unsubscribes from the mailing list of the message `id`: asks the list's own link (a request to the sender's
    /// server), then marks the message unsubscribed at Proton (one request). Not undone.
    pub async fn unsubscribe(&self, id: u64) -> Result<Pending, MailError> {
        let (_, body) = Message::message_body_with_sender(self.context(), LocalMessageId::from(id)).await.map_err(sdk)?;
        let finished = Finished::new(self.context());
        if body.unsubscribe_from_newsletter().is_err() {
            return Err(MailError::Unsupported("unsubscribing from a list that takes only an email"));
        }
        let queued = body
            .action_unsubscribe_from_newsletter(self.context())
            .await
            .map_err(|error| MailError::Sdk(error.to_string()))?;
        Ok(Pending::new(finished, queued, failed::<UnsubscribeNewsletter>))
    }
}

#[cfg(test)]
mod words_tests {
    use super::*;

    #[test]
    fn the_questions_say_who_is_blocked_and_that_a_report_cannot_be_taken_back() {
        let named = Sender { name: "Ana".into(), address: "ana@example.com".into() };
        let (title, words, confirm) = block_asks(&named);
        assert_eq!((title, confirm), ("Block This Sender?", "_Block Sender"));
        assert!(words.contains("Ana (ana@example.com) sends"), "{words}");
        assert!(block_asks(&Sender { name: String::new(), address: "a@b.c".into() }).1.contains("everything a@b.c sends"));
        assert_eq!(plain(confirm), "Block Sender");
        assert!(REPORT_PHISHING_ASKS.1.ends_with("cannot be undone."));
        assert_eq!(blocked_words("a@b.c"), "Blocked a@b.c");
    }
}

//! Send Read Receipt (D-0058): a received message that asks for a read receipt (its `Disposition-Notification-To`
//! header) shows a notice above its body with Send Read Receipt, as Proton's web app does (`ExtraReadReceipt.tsx`); the
//! receipt is sent only when the person presses it, never by itself. Sending is one request, the web app's
//! `POST mail/v4/messages/{ID}/receipt`, which the SDK does not make; Proton then sends the receipt and marks the message
//! (`MessageFlags::RECEIPT_SENT`), which its next event brings to the store. Until then the core remembers the receipts
//! it sent this run, so the notice says so at once. Reading the notice asks nothing: the header and the flag are the
//! store's (DESIGN.md, the message view's notices).

use std::collections::{HashMap, HashSet};

use mail_common::datatypes::{LocalMessageId, MessageFlags};
use mail_common::models::Message;
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use mail_stash::orm::Model as _;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// The header a sender asks for a read receipt with.
pub const HEADER: &str = "Disposition-Notification-To";

/// What the notice's button says.
pub const SEND: &str = "Send Read Receipt";

/// What a window says once the receipt is sent (Proton's web app's words).
pub const SENT: &str = "Read receipt sent";

/// Whether a message with these parsed headers and flags asks for a read receipt the person may send: the header is
/// there and not empty, and the message is not one the person sent (Proton's web app's `requireReadReceipt`).
pub fn asked(headers: &HashMap<String, serde_json::Value>, flags: MessageFlags) -> bool {
    if flags.contains(MessageFlags::SENT) {
        return false;
    }
    headers.iter().any(|(name, value)| name.eq_ignore_ascii_case(HEADER) && !empty(value))
}

fn empty(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => true,
        serde_json::Value::String(text) => text.trim().is_empty(),
        serde_json::Value::Array(values) => values.iter().all(empty),
        _ => false,
    }
}

/// What a window says where the receipt could not be sent.
pub fn failed(error: &MailError) -> String {
    format!("The read receipt could not be sent: {}", crate::sending::flights::words(error))
}

/// The receipts this run has sent, by the store's message ID, until Proton's event marks each message.
#[derive(Default)]
pub(crate) struct Sent {
    ids: std::sync::Mutex<HashSet<u64>>,
}

impl Sent {
    fn has(&self, id: u64) -> bool {
        self.ids.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(&id)
    }

    fn add(&self, id: u64) {
        self.ids.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(id);
    }
}

impl OpenAccount {
    /// The read receipt notice of the message `id`, from the store: `None` where it asks for none, else whether the
    /// receipt has been sent. Asks Proton nothing.
    pub async fn read_receipt(&self, id: u64, headers: &HashMap<String, serde_json::Value>) -> Option<bool> {
        let mut tether = self.context().user_stash().connection();
        let message = Message::load(LocalMessageId::from(id), &mut tether).await.ok().flatten()?;
        asked(headers, message.flags)
            .then(|| message.flags.contains(MessageFlags::RECEIPT_SENT) || self.receipts_sent().has(id))
    }

    /// Send Read Receipt on the message `id`: one request (`POST mail/v4/messages/{ID}/receipt`, as Proton's web app
    /// sends it). Refused, asking nothing, where the message asks for none or its receipt has gone.
    pub async fn send_read_receipt(&self, id: u64) -> Result<(), MailError> {
        let (_, body) = Message::message_body_with_sender(self.context(), LocalMessageId::from(id)).await.map_err(sdk)?;
        let mut tether = self.context().user_stash().connection();
        let message = Message::load(LocalMessageId::from(id), &mut tether)
            .await
            .map_err(sdk)?
            .ok_or(MailError::Unsupported("a message no longer here"))?;
        if !asked(&body.metadata.parsed_headers.headers, message.flags) {
            return Err(MailError::Unsupported("a read receipt for a message that asks for none"));
        }
        if message.flags.contains(MessageFlags::RECEIPT_SENT) || self.receipts_sent().has(id) {
            return Ok(());
        }
        let remote = message.remote_id.ok_or(MailError::Unsupported("a read receipt for a message Proton has not got"))?;
        let request = HttpReq::new(Method::POST, format!("/mail/v4/messages/{remote}/receipt"));
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?;
        self.receipts_sent().add(id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_receipt_is_asked_by_the_header_on_mail_received_alone() {
        let with = |value: serde_json::Value| HashMap::from([(HEADER.to_owned(), value)]);
        assert!(asked(&with(json!("Ann <ann@example.com>")), MessageFlags::RECEIVED));
        assert!(asked(&HashMap::from([("disposition-notification-to".to_owned(), json!("a@b.c"))]), MessageFlags::RECEIVED));
        assert!(asked(&with(json!(["a@b.c"])), MessageFlags::RECEIVED));
        assert!(!asked(&with(json!("")), MessageFlags::RECEIVED));
        assert!(!asked(&with(json!([" "])), MessageFlags::RECEIVED));
        assert!(!asked(&HashMap::new(), MessageFlags::RECEIVED));
        assert!(!asked(&with(json!("a@b.c")), MessageFlags::SENT), "one's own message asks nothing of oneself");
    }
}

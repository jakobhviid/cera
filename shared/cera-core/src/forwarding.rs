//! Forward as Attachment (DESIGN.md, "The conversation"; `docs/design/drag-and-drop.md`, section 3): a new message
//! from the account's default address with a message attached whole, as an `.eml` file (`message/rfc822`), and no
//! quote. Proton's SDK has no such forward and no `.eml` of a message, so Cera writes one: the message's own headers
//! as Proton keeps them, its body as it was sent (not cleaned for showing), and its files, put together by the SDK's
//! own MIME writer (`InboxMimeBuilder`, the one it builds PGP/MIME with). Nothing of it is written to the disk in the
//! clear: the file goes straight into the SDK's encrypted attachment cache, as the public key does.

use mail_common::datatypes::{Disposition, LocalMessageId};
use mail_common::models::{Attachment, AttachmentType, DraftAttachmentMetadata, Message, MessageMimeType};
use mail_common::MailContextError;
use mail_core_common::models::ModelIdExtension as _;
use mail_crypto_inbox::mail_crypto_inbox_mime::write::InboxMimeBuilder;
use mail_stash::orm::Model as _;

use crate::core::OpenAccount;
use crate::drafts::OpenDraft;
use crate::mail::{MailError, sdk};

/// The type an attached message is sent as.
pub const MESSAGE_TYPE: &str = "message/rfc822";

/// The headers a message's own block keeps in its `.eml`: all but those that describe its body, which Cera writes
/// anew (the body Proton keeps is no longer the MIME it came as). Folded lines go with their header.
pub fn kept_headers(raw: &str) -> String {
    let mut kept = String::new();
    let mut keeping = false;
    for line in raw.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        if bare.is_empty() {
            // The block's end.
            break;
        }
        if !bare.starts_with([' ', '\t']) {
            let name = bare.split(':').next().unwrap_or_default().trim().to_ascii_lowercase();
            keeping = !(name.starts_with("content-") || name == "mime-version");
        }
        if keeping {
            kept.push_str(bare);
            kept.push_str("\r\n");
        }
    }
    kept
}

/// A header's value as it may be written: as it is in plain ASCII, else as an RFC 2047 word in UTF-8.
fn header_value(value: &str) -> String {
    if value.is_ascii() {
        value.to_owned()
    } else {
        use base64::Engine as _;
        format!("=?UTF-8?B?{}?=", base64::engine::general_purpose::STANDARD.encode(value))
    }
}

/// "Anna Berg <anna@example.com>", the name encoded when it needs to be.
fn mailbox(name: &str, email: &str) -> String {
    if name.trim().is_empty() || name == email { email.to_owned() } else { format!("{} <{email}>", header_value(name)) }
}

/// A header block made from what Proton says of the message, for one that came with none (a message of one's own
/// not sent yet has none).
pub(crate) fn made_headers(message: &Message) -> String {
    let mut headers = String::new();
    let sender = &message.sender;
    headers.push_str(&format!("From: {}\r\n", mailbox(sender.name.as_clear_text_str(), sender.address.as_clear_text_str())));
    for (name, list) in [("To", &message.to_list), ("Cc", &message.cc_list)] {
        let addresses: Vec<String> =
            list.iter().map(|recipient| mailbox(recipient.name.as_clear_text_str(), recipient.address.as_clear_text_str())).collect();
        if !addresses.is_empty() {
            headers.push_str(&format!("{name}: {}\r\n", addresses.join(", ")));
        }
    }
    headers.push_str(&format!("Subject: {}\r\n", header_value(&message.subject)));
    if let Some(date) = chrono::DateTime::from_timestamp(message.time.as_u64() as i64, 0) {
        headers.push_str(&format!("Date: {}\r\n", date.to_rfc2822()));
    }
    if let Some(id) = &message.external_id {
        headers.push_str(&format!("Message-ID: <{}>\r\n", id.to_string().trim_matches(['<', '>'])));
    }
    headers
}

/// The `.eml`'s name: the subject, made safe for a file's name, as Proton's web app names a message saved.
pub fn eml_name(subject: &str) -> String {
    let cleaned: String = subject
        .trim()
        .chars()
        .map(|character| if matches!(character, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || character.is_control() { '_' } else { character })
        .take(120)
        .collect();
    let cleaned = cleaned.trim();
    format!("{}.eml", if cleaned.is_empty() { "(No Subject)" } else { cleaned })
}

/// How large a message is as an `.eml`, before it is written: its body and files with base64's third more, so a
/// message too large to send attached is refused before anything is fetched.
fn eml_estimate(body: usize, files: &[u64]) -> u64 {
    let files: u64 = files.iter().sum();
    (body as u64 + files) * 4 / 3 + 4096
}

impl OpenAccount {
    /// A new message from the account's default address, its subject "Fw: …", with the message `id` attached as an
    /// `.eml` and nothing quoted. Its body and files are fetched from Proton if the SDK has not got them yet, once each,
    /// as reading and saving them would. Refused for a draft (not a message yet), and before anything is fetched for
    /// one too large to send attached. Nothing goes to Proton for the new message until it is saved: the `.eml` waits
    /// in the SDK's cache and goes with the first save, so a message closed with nothing written leaves nothing behind.
    pub async fn forward_as_attachment(&self, id: u64) -> Result<OpenDraft, MailError> {
        let (name, subject, eml) = self.message_as_eml(id).await?;
        let draft = self.new_draft().await?;
        let mut fields = draft.fields().await?;
        fields.subject = mail_common::draft::compose::apply_prefix_to_subject(mail_common::draft::compose::FORWARD_PREFIX, &subject);
        draft.write_fields_unsaved(&fields).await?;
        draft.attach_unsaved(&name, eml).await?;
        Ok(draft)
    }

    /// The message `id` as an `.eml`: its name (from the subject), its subject, and the file's bytes. Refused for a
    /// draft, and before anything is fetched for a message too large to send attached.
    pub async fn message_as_eml(&self, id: u64) -> Result<(String, String, Vec<u8>), MailError> {
        let context = self.context();
        let (_, body) = Message::message_body_with_sender(context, LocalMessageId::from(id)).await.map_err(sdk)?;
        if let Some(error) = &body.decryption_error {
            return Err(MailError::Sdk(format!("the message could not be decrypted: {error}")));
        }
        let mut tether = context.user_stash().connection();
        let message = Message::load(LocalMessageId::from(id), &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk("the message is not in the store".into()))?;
        if message.is_draft() {
            return Err(MailError::Unsupported("forwarding a draft"));
        }
        let name = eml_name(&message.subject);
        let sizes: Vec<u64> = body.metadata.attachments.iter().map(|file| file.size).collect();
        crate::drafts::room_for(&[], &[(name.clone(), eml_estimate(body.body.len(), &sizes))]).map_err(MailError::Attach)?;

        // Its files, decrypted into memory, each fetched once and kept encrypted (`third_party/patches/0017`).
        let mut files = Vec::new();
        for file in &body.metadata.attachments {
            let Some(local) = file.local_id else { continue };
            let found = Attachment::sync(context, local, &mut tether).await.map_err(sdk)?;
            let data = found.content_data(context, &mut tether).await.map_err(|error| MailError::Sdk(format!("{}: {error}", file.filename)))?;
            files.push((file.clone(), data));
        }
        let mut builder = InboxMimeBuilder::new();
        let inline: Vec<&(Attachment, Vec<u8>)> =
            files.iter().filter(|(file, _)| file.disposition == Disposition::Inline && file.content_id.is_some()).collect();
        builder = match body.mime_type {
            MessageMimeType::TextPlain => builder.text_body(&body.body),
            MessageMimeType::TextHtml => {
                let mut html = builder.begin_html_body(&body.body);
                for (file, data) in &inline {
                    let cid = file.content_id.as_ref().map(|cid| cid.as_str()).unwrap_or_default();
                    html = html.inline_attachment(cid, &file.filename, Some(file.mime_type.to_string()), data.clone());
                }
                html.end_html_body()
            }
        };
        for (file, data) in &files {
            let is_inline = body.mime_type == MessageMimeType::TextHtml && inline.iter().any(|(kept, _)| kept.local_id == file.local_id);
            if !is_inline {
                builder = builder.attachment(&file.filename, Some(file.mime_type.to_string()), data.clone());
            }
        }
        let mut eml = Vec::new();
        let header = if body.metadata.header.trim().is_empty() { made_headers(&message) } else { kept_headers(&body.metadata.header) };
        eml.extend_from_slice(header.as_bytes());
        eml.extend_from_slice(b"MIME-Version: 1.0\r\n");
        builder.write_to(&mut eml).map_err(|error| MailError::Sdk(format!("the message could not be written as a file: {error}")))?;
        crate::drafts::room_for(&[], &[(name.clone(), eml.len() as u64)]).map_err(MailError::Attach)?;
        Ok((name, message.subject, eml))
    }
}

impl OpenDraft {
    /// Puts the file `name` holding `data` on it, as a message attached (`message/rfc822`), kept in the SDK's cache
    /// until the draft's first save takes it to Proton (at once when Proton has the draft already).
    async fn attach_unsaved(&self, name: &str, data: Vec<u8>) -> Result<(), MailError> {
        let context = self.context();
        let mut tether = context.user_stash().connection();
        let address_id = self.draft().address_id().await.map_err(sdk)?;
        let local_address_id = mail_core_common::models::Address::remote_id_counterpart(address_id.clone(), &tether).await.map_err(sdk)?;
        let mut attachment = Attachment {
            local_id: None,
            attachment_type: AttachmentType::Remote(None),
            local_address_id,
            remote_address_id: Some(address_id),
            local_conversation_id: None,
            remote_conversation_id: None,
            local_message_id: None,
            remote_message_id: None,
            disposition: Disposition::Attachment,
            enc_signature: None,
            is_auto_forwardee: false,
            key_packets: None,
            mime_type: MESSAGE_TYPE.parse().map_err(sdk)?,
            filename: name.to_owned(),
            sender: None,
            signature: None,
            size: data.len() as u64,
            content_id: None,
            transfer_encoding: None,
            image_width: None,
            image_height: None,
        };
        let metadata_id = self.draft().metadata_id;
        let attachment = tether
            .write_tx::<_, _, MailContextError>(async |tx| {
                attachment.save(tx).await?;
                Attachment::store_in_cache(context, &attachment.filename, attachment.id(), data, tx).await?;
                let order = DraftAttachmentMetadata::next_display_order(metadata_id, tx).await? + 1;
                DraftAttachmentMetadata::pending(metadata_id, attachment.id(), order, false).save(tx).await?;
                Ok(attachment)
            })
            .await
            .map_err(sdk)?;
        if self.at_proton() {
            self.draft().add_attachment(&attachment).await.map_err(sdk)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{eml_name, kept_headers};

    /// The message's own headers stay, folded lines with them; those that described its body go.
    #[test]
    fn an_eml_keeps_the_messages_headers_but_its_bodys() {
        let raw = "Received: from mail.example.com\r\n\tby proton.me\r\nFrom: Anna <anna@example.com>\r\n\
                   Content-Type: multipart/alternative;\r\n boundary=\"abc\"\r\nMIME-Version: 1.0\r\n\
                   Subject: Budget\r\nContent-Transfer-Encoding: 7bit\r\n\r\nbody";
        assert_eq!(
            kept_headers(raw),
            "Received: from mail.example.com\r\n\tby proton.me\r\nFrom: Anna <anna@example.com>\r\nSubject: Budget\r\n"
        );
        assert_eq!(kept_headers("From: a@b.c\nTo: d@e.f\n"), "From: a@b.c\r\nTo: d@e.f\r\n");
    }

    #[test]
    fn an_emls_name_is_its_subject() {
        assert_eq!(eml_name("Budget for 2027"), "Budget for 2027.eml");
        assert_eq!(eml_name("Re: a/b: c?"), "Re_ a_b_ c_.eml");
        assert_eq!(eml_name("  "), "(No Subject).eml");
    }
}

//! What a conversation's messages are asked besides their bodies, the same as GNOME's window does them (DESIGN.md, "The
//! conversation"): the lock with its popover and Trust This Key, the shield, the background remembered for a sender,
//! Print, Save as File, and Report Phishing and Block Sender. Each is the calls GNOME's window makes, through the same
//! words (`cera_core::lock`, `privacy`, `reading`, `sender_actions`), so it makes the same requests: the lock asks
//! what the SDK asks to check a signature (once per sender), Trust This Key one lookup and one contact change, Report
//! Phishing and Block Sender what `sender_actions` lists; the shield, the background and Print read the store.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cera_wire::messages::{Question, ReadingAnswer, ReadingRequest};
use cera_wire::reading::{ShieldGroup, ShieldRow, ShieldShown};

use super::Inner;
use super::conversation::{Conversation, State};
use crate::bodies::{Background, BySender, Showing};
use crate::core::OpenAccount;
use crate::{lock, privacy, reading, sender_actions};

/// How long a shield's wait for the protection's findings lasts before it answers as it stands.
pub(super) const SHIELD_WAITS: Duration = Duration::from_secs(20);

/// What a conversation keeps between its asks: the keys it trusted, by the number its Undo names.
#[derive(Default)]
pub(super) struct Kept {
    trusted: Mutex<HashMap<u64, lock::Trusted>>,
    next: Mutex<u64>,
}

impl Kept {
    fn keep(&self, trusted: lock::Trusted) -> u64 {
        let mut next = self.next.lock().unwrap_or_else(PoisonError::into_inner);
        *next += 1;
        self.trusted.lock().unwrap_or_else(PoisonError::into_inner).insert(*next, trusted);
        *next
    }

    fn take(&self, token: u64) -> Option<lock::Trusted> {
        self.trusted.lock().unwrap_or_else(PoisonError::into_inner).remove(&token)
    }
}

fn refused(words: impl Into<String>) -> (ReadingAnswer, Vec<u8>) {
    (ReadingAnswer::Refused { words: words.into(), retry: false }, Vec::new())
}

fn done(said: Option<String>) -> (ReadingAnswer, Vec<u8>) {
    (ReadingAnswer::Done { said }, Vec::new())
}

/// The shield of `privacy`: its words, and the rows that unfold.
pub(super) fn shield_of(privacy: &privacy::Privacy, more: bool) -> ShieldShown {
    let counted = privacy.protected && privacy.count() > 0;
    ShieldShown {
        filled: privacy.protected,
        count: privacy.count_label(),
        accent: privacy.accent(),
        title: privacy.title(),
        spoken: privacy.spoken(),
        description: privacy.description().map(str::to_owned),
        turn_on: (!privacy.protected).then(|| privacy::BLOCK_TRACKERS.to_owned()),
        trackers: (counted && !privacy.trackers.is_empty()).then(|| ShieldGroup {
            title: privacy.trackers_words(),
            rows: privacy
                .trackers
                .iter()
                .map(|tracker| ShieldRow { title: tracker.name.clone(), detail: tracker.addresses.join("\n"), ..ShieldRow::default() })
                .collect(),
        }),
        links: (counted && !privacy.links.is_empty()).then(|| ShieldGroup {
            title: privacy.links_words(),
            rows: privacy
                .links
                .iter()
                .map(|link| ShieldRow {
                    title: link.cleaned.clone(),
                    detail: privacy::Privacy::was(&link.original),
                    copy: Some(link.cleaned.clone()),
                    copy_tip: Some(privacy::COPY_CLEANED_LINK.to_owned()),
                })
                .collect(),
        }),
        more,
    }
}

/// The answer to one of the asks of this module, on message `message` of `state`.
pub(super) async fn answer(
    inner: &Inner,
    conversation: &Conversation,
    state: &State,
    open: &Arc<OpenAccount>,
    message: u64,
    request: ReadingRequest,
) -> (ReadingAnswer, Vec<u8>) {
    let row = state.messages.iter().find(|row| row.id == message).cloned();
    match request {
        ReadingRequest::Lock { .. } => match open.message_lock(message).await {
            Ok(read) => (ReadingAnswer::Lock { lock: read.shown() }, Vec::new()),
            Err(error) => {
                open.note(&error);
                refused(format!("The lock could not be read: {error}"))
            }
        },
        ReadingRequest::TrustKey { .. } => match open.trust_sender_key(message).await {
            Ok(trusted) => {
                let said = lock::trusted_words(&trusted.address);
                let token = conversation.kept.keep(trusted);
                (ReadingAnswer::Trusted { said, undo: lock::UNDO.to_owned(), token }, Vec::new())
            }
            Err(error) => {
                open.note(&error);
                refused(format!("Could not trust the key: {error}"))
            }
        },
        ReadingRequest::UntrustKey { token, .. } => {
            let Some(trusted) = conversation.kept.take(token) else { return refused(lock::UNTRUSTED) };
            match open.untrust_sender_key(&trusted).await {
                Ok(()) => done(Some(lock::UNTRUSTED.to_owned())),
                Err(error) => {
                    open.note(&error);
                    refused(format!("Could not take the key back: {error}"))
                }
            }
        }
        ReadingRequest::Shield { wait, .. } => {
            let watched = open.watch_privacy(message).await;
            let (first, mut changed) = match watched {
                Ok(watched) => watched,
                Err(error) => return refused(format!("What the protection did could not be read: {error}")),
            };
            if !wait {
                let more = first.more();
                return (ReadingAnswer::Shield { shield: shield_of(&first, more) }, Vec::new());
            }
            // Asked again for what the tracker service writes as the body opens: the store's ring, or the wait's end.
            let deadline = tokio::time::Instant::now() + SHIELD_WAITS;
            loop {
                match tokio::time::timeout_at(deadline, changed.next()).await {
                    Ok(Some(())) => match open.privacy(message).await {
                        Ok(now) if now != first => {
                            let more = now.more();
                            return (ReadingAnswer::Shield { shield: shield_of(&now, more) }, Vec::new());
                        }
                        _ => {}
                    },
                    // The wait's end: what there is now, and nothing more to wait for.
                    _ => return (ReadingAnswer::Shield { shield: shield_of(&first, false) }, Vec::new()),
                }
            }
        }
        ReadingRequest::Background { background, .. } => {
            let (Some(row), Some(chosen), Some(data)) = (row, Background::parse(&background), inner.serving.data.as_deref()) else {
                return refused("The background could not be kept.");
            };
            let path = data.join(crate::bodies::BACKGROUNDS_FILE);
            let mut kept = BySender::load(&path);
            if kept.set(&row.from, chosen)
                && let Err(error) = kept.save(&path)
            {
                tracing::warn!(%error, "Cera could not keep the message background");
                return refused("The background could not be kept.");
            }
            done(None)
        }
        ReadingRequest::Print { .. } => {
            let Some(row) = row else { return refused("This message is not in the conversation shown.") };
            let preferences = super::settings::preferences(inner);
            let showing = Showing { background: Background::Light, standard: preferences.message_backgrounds, ..Showing::default() };
            let opened = {
                let Ok(_turn) = conversation.turns.acquire().await else { return refused(String::new()) };
                open.open(message, showing).await
            };
            match opened {
                Ok(opened) => {
                    let now = jiff::Zoned::now();
                    let when = reading::print_when(row.time, &now, &*inner.serving.clock);
                    let head = reading::print_head(&row.subject, &row.from_name, &row.from, &row.to, &when);
                    let page = format!("<div style=\"color:#000;background:#fff\">{head}{}</div>", opened.html);
                    (ReadingAnswer::Print { title: row.subject }, page.into_bytes())
                }
                Err(error) => {
                    open.note(&error);
                    refused(format!("The message could not be printed: {}", crate::sending::flights::words(&error)))
                }
            }
        }
        ReadingRequest::SaveAsFile { confirmed, .. } => {
            if !confirmed && open.message_expires(message).await.ok().flatten().is_some() {
                let (title, words, cancel, save) = reading::SAVE_A_COPY;
                let question = Question { title: title.to_owned(), words: words.to_owned(), confirm: save.to_owned(), cancel: cancel.to_owned() };
                return (ReadingAnswer::Asks { question }, Vec::new());
            }
            match open.message_as_eml(message).await {
                Ok((name, _, eml)) => (ReadingAnswer::File { name, mime: "message/rfc822".to_owned(), asks: None }, eml),
                Err(error) => {
                    open.note(&error);
                    refused(format!("The message was not saved: {}", crate::sending::flights::words(&error)))
                }
            }
        }
        ReadingRequest::Sender { act, confirmed, .. } => sender(inner, open, message, &act, confirmed).await,
        // The asks of `conversation::answer`.
        _ => refused("Cera does not know that ask."),
    }
}

/// Waits for what Proton was asked, as long as a window listens (`triage::WAIT`): one not answered by then is still in
/// the SDK's queue and goes on there.
async fn settle(pending: Vec<crate::actions::Pending>) -> Result<(), crate::mail::MailError> {
    for one in pending {
        match one.done(crate::triage::WAIT).await {
            Ok(()) | Err(crate::mail::MailError::Timeout(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Report Phishing… and Block Sender… on message `message`'s sender, asked first unless `confirmed`.
async fn sender(inner: &Inner, open: &Arc<OpenAccount>, message: u64, act: &str, confirmed: bool) -> (ReadingAnswer, Vec<u8>) {
    let asks = |title: &str, words: String, confirm: &str| {
        let question = Question { title: title.to_owned(), words, confirm: sender_actions::plain(confirm), cancel: "Cancel".to_owned() };
        (ReadingAnswer::Asks { question }, Vec::new())
    };
    match act {
        "report-phishing" => {
            let (title, words, confirm) = sender_actions::REPORT_PHISHING_ASKS;
            if !confirmed {
                return asks(title, words.to_owned(), confirm);
            }
            match open.report_phishing(message).await {
                Ok(pending) => match settle(pending).await {
                    Ok(()) => done(Some(sender_actions::REPORTED.to_owned())),
                    Err(error) => refused(format!("Could not report the message: {error}")),
                },
                Err(error) => {
                    open.note(&error);
                    refused(format!("Could not report the message: {error}"))
                }
            }
        }
        "block-sender" => {
            let who = match open.sender_of(message).await {
                Ok(who) => who,
                Err(error) => return refused(format!("Could not read the sender: {error}")),
            };
            if !confirmed {
                let (title, words, confirm) = sender_actions::block_asks(&who);
                return asks(title, words, confirm);
            }
            match open.block_sender(&who.address).await {
                Ok(pending) => {
                    let again = crate::triage::again::Again::new(Arc::clone(open), crate::triage::again::What::Unblock { address: who.address.clone() });
                    inner.undos.lock().unwrap_or_else(PoisonError::into_inner).push(crate::triage::Undo::Again(again));
                    match settle(vec![pending]).await {
                        Ok(()) => done(Some(sender_actions::blocked_words(&who.address))),
                        Err(error) => refused(format!("Could not block the sender: {error}")),
                    }
                }
                Err(error) => {
                    open.note(&error);
                    refused(format!("Could not block the sender: {error}"))
                }
            }
        }
        other => refused(format!("Cera has no {other} for a message.")),
    }
}

/// Zoom In, Zoom Out and Actual Size of a message's text as GNOME's window does them (`preferences::zoom_in`, `zoom_out`):
/// one step, or back to 100%, kept on this computer and shown at once in every window (the conversation's head row says
/// it); nothing is asked of Proton.
pub(super) fn zoom(inner: &Arc<Inner>, name: &str) -> cera_wire::messages::Outcome {
    use crate::preferences::{DEFAULT_MESSAGE_ZOOM, Preferences};
    let Some(data) = inner.serving.data.as_deref() else {
        return cera_wire::messages::Outcome::Refused { words: "Cera keeps no settings here.".into() };
    };
    let path = data.join(crate::preferences::FILE);
    let before = Preferences::load(&path);
    let size = match name {
        "zoom-in" => crate::preferences::zoom_in(before.message_zoom),
        "zoom-out" => crate::preferences::zoom_out(before.message_zoom),
        _ => DEFAULT_MESSAGE_ZOOM,
    };
    if size == before.message_zoom {
        return cera_wire::messages::Outcome::Done { changed: Vec::new() };
    }
    if let Err(error) = (Preferences { message_zoom: size, ..before }).save(&path) {
        tracing::warn!(%error, "Cera could not keep the text size");
        return cera_wire::messages::Outcome::Refused { words: "Cera could not keep the text size.".into() };
    }
    super::settings::touched(inner, false);
    cera_wire::messages::Outcome::Done { changed: Vec::new() }
}

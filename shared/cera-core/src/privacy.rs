//! What Proton's protection did to a message: the trackers blocked in its pictures and the links cleaned of tracking,
//! as the shield in a message's head shows them (DESIGN.md, "The conversation": the shield; Proton's web app's
//! `PrivacyDropdown`).
//!
//! Reading asks Proton nothing. The SDK's tracker service writes both to the store as a body opens
//! ([`OpenAccount::check_trackers`], the pass Cera runs for `bodies::open`): the links it cleaned at once, and, while
//! Block Email Trackers is on, which of the body's pictures are trackers, asked of Proton's image proxy once in three
//! days per message. Cera reads what is stored, and watches the store for the rest to arrive.

use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use mail_common::TrackerService;
use mail_common::datatypes::{LocalMessageId, PrivacyInfo, PrivacyInfoStatus};
use mail_html_transformer::utm::StrippedUTM;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// One tracking company whose pictures in the message were blocked, with the addresses of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tracker {
    pub name: String,
    pub addresses: Vec<String>,
}

/// A link cleaned of tracking: as the message had it, and as it opens now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CleanedLink {
    pub original: String,
    pub cleaned: String,
}

/// What the protection did to one message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Privacy {
    /// Block Email Trackers is on: pictures come through Proton's proxy, which tells the trackers among them.
    pub protected: bool,
    /// Its pictures were checked for trackers (none checked yet, or the protection off: false).
    pub checked: bool,
    pub trackers: Vec<Tracker>,
    pub links: Vec<CleanedLink>,
}

impl Privacy {
    /// How many pictures were trackers: each address once.
    pub fn trackers_blocked(&self) -> usize {
        self.trackers.iter().map(|tracker| tracker.addresses.len()).sum()
    }

    /// The trackers blocked and the links cleaned, together: the number beside the shield.
    pub fn count(&self) -> usize {
        self.trackers_blocked() + self.links.len()
    }

    /// The popover's title, in Proton's words.
    pub fn title(&self) -> String {
        match (self.protected, self.count()) {
            (false, _) => "Protect yourself from trackers".to_owned(),
            (true, 0) => "No trackers found".to_owned(),
            (true, 1) => "We protected you from 1 tracker".to_owned(),
            (true, count) => format!("We protected you from {count} trackers"),
        }
    }

    /// The words under the title, where Proton has any.
    pub fn description(&self) -> Option<&'static str> {
        if !self.protected {
            Some("Turn on Block Email Trackers to stop advertisers and others from learning your location and when you read their mail.")
        } else if self.count() == 0 {
            Some("No known trackers or tracking links were found in this message.")
        } else {
            None
        }
    }

    /// The trackers' row: "2 trackers blocked", "No trackers found".
    pub fn trackers_words(&self) -> String {
        match self.trackers_blocked() {
            0 => "No trackers found".to_owned(),
            1 => "1 tracker blocked".to_owned(),
            count => format!("{count} trackers blocked"),
        }
    }

    /// The links' row: "3 links cleaned", "No links cleaned".
    pub fn links_words(&self) -> String {
        match self.links.len() {
            0 => "No links cleaned".to_owned(),
            1 => "1 link cleaned".to_owned(),
            count => format!("{count} links cleaned"),
        }
    }
}

/// The button that opens the setting while the protection is off.
pub const BLOCK_TRACKERS: &str = "Block Email Trackers…";
/// A cleaned link's Copy button's tooltip.
pub const COPY_CLEANED_LINK: &str = "Copy Cleaned Link";

impl Privacy {
    /// The number beside the shield ("99+" past 99); empty for none.
    pub fn count_label(&self) -> String {
        match self.count() {
            0 => String::new(),
            count if count > 99 => "99+".to_owned(),
            count => count.to_string(),
        }
    }

    /// The shield is in the accent: the protection is on and found something.
    pub fn accent(&self) -> bool {
        self.protected && self.count() > 0
    }

    /// What a screen reader says for the shield's button.
    pub fn spoken(&self) -> String {
        format!("Tracker protection: {}", self.title())
    }

    /// A cleaned link's second line: what it was before.
    pub fn was(original: &str) -> String {
        format!("Was {original}")
    }

    /// What the store may still be told: the protection is on and the pictures were not checked yet.
    pub fn more(&self) -> bool {
        self.protected && !self.checked
    }
}

impl From<PrivacyInfo> for Privacy {
    fn from(info: PrivacyInfo) -> Self {
        let protected = !info.trackers.is_disabled();
        let (checked, trackers) = match info.trackers {
            PrivacyInfoStatus::Detected(found) => (
                true,
                found
                    .trackers
                    .into_iter()
                    .map(|domain| Tracker { name: domain.name, addresses: domain.urls.into_iter().collect() })
                    .collect(),
            ),
            PrivacyInfoStatus::Pending | PrivacyInfoStatus::Disabled => (false, Vec::new()),
        };
        let links = info
            .utm_links
            .map(|stripped| {
                stripped.links.into_iter().map(|link| CleanedLink { original: link.original_url, cleaned: link.cleaned_url }).collect()
            })
            .unwrap_or_default();
        Self { protected, checked, trackers, links }
    }
}

/// Rings when what the protection found may have changed ([`OpenAccount::watch_privacy`]): the window reads
/// [`OpenAccount::privacy`] again, from the store.
pub struct PrivacyChanged(mail_stash::stash::WatcherHandle);

impl PrivacyChanged {
    /// Waits for the next change; changes in a burst ring once. None once the store is gone.
    pub async fn next(&mut self) -> Option<()> {
        self.0.receiver.recv_async().await.ok()?;
        while self.0.receiver.try_recv().is_ok() {}
        Some(())
    }
}

/// The tracker passes running, by message.
#[derive(Default)]
pub(crate) struct Passes(Mutex<HashSet<u64>>);

impl Passes {
    /// Whether a pass for message `id` may start: none runs for it.
    fn start(&self, id: u64) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(id)
    }

    fn end(&self, id: u64) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
    }
}

/// A pass's place among those running, given up however the pass ends.
struct Running(Arc<Passes>, u64);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.end(self.1);
    }
}

impl OpenAccount {
    /// The SDK's tracker pass for message `id`, whose body just opened with the pictures at `urls` and the links
    /// `cleaned` of tracking: the links written to the store, and, once in three days, each picture asked of Proton's
    /// image proxy whether it is a tracker (`DryRun=1`). One pass at a time per message: an opening while one runs (the
    /// light and dark bodies, a conversation shown twice at once) starts none, since the pass running writes what a
    /// second would find; the SDK started one each time, asking about every picture again before the first had
    /// written it checked (ARCHITECTURE.md, "Using the SDK"). Counted as the core's work until it has written
    /// (`cera_core::settle`).
    pub(crate) fn check_trackers(&self, id: u64, urls: HashSet<String>, cleaned: BTreeSet<StrippedUTM>) {
        if !self.tracker_passes().start(id) {
            return;
        }
        let running = Running(Arc::clone(self.tracker_passes()), id);
        let busy = self.busy();
        drop(self.context().spawn_ex(move |context| async move {
            let _running = running;
            let _busy = busy;
            let service = context.get_service::<TrackerService>();
            if let Err(error) = service.update(LocalMessageId::from(id), urls, cleaned).await {
                tracing::error!(message = id, %error, "the tracker pass could not write what it found");
            }
        }));
    }

    /// What the protection did to message `id`, from the store (no request).
    pub async fn privacy(&self, id: u64) -> Result<Privacy, MailError> {
        let service = self.context().get_service::<TrackerService>();
        Ok(service.get_info(LocalMessageId::from(id)).await.map_err(sdk)?.into())
    }

    /// Watches the store for what the protection finds (the tracker service writes as a body opens).
    pub async fn watch_privacy(&self, id: u64) -> Result<(Privacy, PrivacyChanged), MailError> {
        let service = self.context().get_service::<TrackerService>();
        let watched = service.watch(LocalMessageId::from(id)).await.map_err(sdk)?;
        Ok((watched.initial.into(), PrivacyChanged(watched.handle)))
    }
}

#[cfg(test)]
mod tests {
    use super::{CleanedLink, Privacy, Tracker};

    #[test]
    fn the_shield_says_what_was_done_in_protons_words() {
        let off = Privacy::default();
        assert_eq!(off.title(), "Protect yourself from trackers");
        assert!(off.description().is_some());
        let none = Privacy { protected: true, checked: true, ..Privacy::default() };
        assert_eq!(none.title(), "No trackers found");
        assert_eq!((none.trackers_words().as_str(), none.links_words().as_str()), ("No trackers found", "No links cleaned"));
        let found = Privacy {
            protected: true,
            checked: true,
            trackers: vec![Tracker { name: "Mailchimp".into(), addresses: vec!["https://a.example/p.gif".into(), "https://a.example/q.gif".into()] }],
            links: vec![CleanedLink { original: "https://b.example/?utm_source=x".into(), cleaned: "https://b.example/".into() }],
        };
        assert_eq!(found.count(), 3, "each tracker's picture, and each link");
        assert_eq!(found.title(), "We protected you from 3 trackers");
        assert_eq!(found.description(), None);
        assert_eq!((found.trackers_words().as_str(), found.links_words().as_str()), ("2 trackers blocked", "1 link cleaned"));
        assert_eq!((found.count_label().as_str(), none.count_label().as_str()), ("3", ""));
        assert!(found.accent() && !none.accent() && !off.accent());
        assert_eq!(found.spoken(), "Tracker protection: We protected you from 3 trackers");
        assert_eq!(Privacy::was("https://b.example/?utm_source=x"), "Was https://b.example/?utm_source=x");
        assert!(!found.more() && Privacy { protected: true, ..Privacy::default() }.more() && !off.more());
        assert_eq!(Privacy { protected: true, checked: true, links: vec![CleanedLink::default(); 120], ..Privacy::default() }.count_label(), "99+");
    }
}

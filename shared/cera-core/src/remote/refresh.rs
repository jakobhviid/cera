//! Refresh from an app (`cera_core::refresh`; DESIGN.md, "Refresh"): the same ask as GNOME's, once for each open
//! account, through the same [`OpenAccount::refresh`], so the requests are the ones the person's own press makes and
//! no more: the event loop's next poll and the change log of each calendar shown, a log asked in the last five seconds
//! not asked again, and a press while one runs asking nothing. An account that failed is named in the words of GNOME's
//! toast ([`crate::refresh::failed_words`]).

use std::sync::Arc;

use cera_wire::messages::Outcome;

use super::Inner;
use crate::preferences::Preferences;
use crate::refresh::Refreshed;

/// Refreshes every open account at once and waits for each, as the window's press does; done when all asked (or one was
/// asking already), refused in the words of the first failure.
pub(super) async fn all(inner: &Arc<Inner>) -> Outcome {
    let accounts: Vec<_> = inner.accounts.borrow().iter().filter_map(|served| served.open.clone().map(|open| (served.label.clone(), open))).collect();
    if accounts.is_empty() {
        return Outcome::Done { changed: Vec::new() };
    }
    // "Updating…" shows in every app until the last account has answered.
    let _refreshing = inner.updating.refreshing();
    let shown = inner.calendars.shown_now(inner.serving.data.as_deref());
    let everywhere = inner
        .serving
        .data
        .as_deref()
        .map(|data| Preferences::load(&data.join(crate::preferences::FILE)))
        .unwrap_or_default()
        .calendars_on_every_device;
    let asked = accounts.iter().map(|(label, open)| {
        let (shown, label) = (shown.clone(), label.clone());
        async move {
            match open.refresh(&shown, everywhere, crate::running::REFRESH_WAIT).await {
                Ok(Refreshed::Asked | Refreshed::Running) => None,
                Err(error) => {
                    tracing::info!(%error, "an account's Refresh failed");
                    Some(crate::refresh::failed_words(&label, &error))
                }
            }
        }
    });
    let failures: Vec<String> = futures::future::join_all(asked).await.into_iter().flatten().collect();
    match failures.first() {
        Some(words) => Outcome::Refused { words: words.clone() },
        None => Outcome::Done { changed: Vec::new() },
    }
}

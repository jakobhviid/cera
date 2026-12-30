//! How often the event loop asks Proton for changes (ARCHITECTURE.md, "Notifications and running in the background";
//! PRINCIPLES.md, 12 and 13): [`EVENT_INTERVAL`] while a window is in use, [`BACKGROUND_INTERVAL`] behind, and never
//! sooner than Proton asks its own web app to (its `EventLoopInterval` flag: a foreground and a background interval
//! in milliseconds, which the web app clamps between 30 s and 300 s, `getTimeoutIntervalsFromUnleash`).

use std::time::Duration;

use mail_core_common::datatypes::Variant;
use serde_json::Value;

use crate::core::{Core, EVENT_INTERVAL, OpenAccount};

/// How often each account's event loop asks Proton for changes with no window in use: new mail is still told within
/// a minute, with half the wake-ups of the web app's 30 s.
pub const BACKGROUND_INTERVAL: Duration = Duration::from_secs(60);

/// The longest interval Proton's flag can set (the web app's clamp, ten times its 30 s).
const LONGEST: Duration = Duration::from_secs(300);

/// The flag Proton paces its web app's event loop with (`EVENT_LOOP_INTERVAL_FLAG`).
const FLAG: &str = "EventLoopInterval";

/// The intervals Proton asks for, foreground and background.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pace {
    pub foreground: Duration,
    pub background: Duration,
}

impl Pace {
    /// The flag's payload read as the web app reads it (`parseTimeoutIntervals`): both numbers, the background not
    /// shorter than the foreground, each clamped between 30 s and 300 s. Anything else is no pace.
    pub fn from_flag(payload: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(payload).ok()?;
        let (foreground, background) = (value["foreground"].as_f64()?, value["background"].as_f64()?);
        if !foreground.is_finite() || !background.is_finite() || background < foreground {
            return None;
        }
        let clamped = |millis: f64| Duration::from_secs_f64((millis / 1000.0).max(0.0)).clamp(EVENT_INTERVAL, LONGEST);
        Some(Self { foreground: clamped(foreground), background: clamped(background) })
    }
}

fn pace_of(variant: Option<Variant>) -> Option<Pace> {
    let variant = variant.filter(|variant| variant.enabled)?;
    Pace::from_flag(&variant.payload?.value)
}

impl OpenAccount {
    /// The pace Proton asks for, from the flags the SDK keeps for the account (no request), if it sets one.
    pub async fn proton_pace(&self) -> Option<Pace> {
        pace_of(self.context().core_context().feature_flags().get_feature_flag_variant(FLAG).await.ok()?)
    }
}

impl Core {
    /// The pace Proton asks for of every client, from the flags the SDK keeps before any account (no request).
    pub async fn proton_pace(&self) -> Option<Pace> {
        pace_of(self.mail().core_context().feature_flags().get_feature_flag_variant(FLAG).await.ok()?)
    }

    /// The interval for the event loop with a window in use or not, never sooner than Proton asks of every client or
    /// of any of the open `accounts` (one loop interval serves them all); give it to [`Core::set_poll_interval`].
    pub async fn poll_interval_for(&self, in_use: bool, accounts: &[&OpenAccount]) -> Duration {
        let mut every = if in_use { EVENT_INTERVAL } else { BACKGROUND_INTERVAL };
        let mut paces = vec![self.proton_pace().await];
        for account in accounts {
            paces.push(account.proton_pace().await);
        }
        for pace in paces.into_iter().flatten() {
            every = every.max(if in_use { pace.foreground } else { pace.background });
        }
        every
    }

    /// Paces every account's event loop by how Cera's windows stand (ARCHITECTURE.md, "The event loop slows when no
    /// window is open"): [`Core::poll_interval_for`] with one in use or not, set where it differs from the interval
    /// now, so a loop's next poll is not put off by the same interval set again. Gives the interval.
    pub async fn follow_windows(&self, windows: crate::calendar::Windows, accounts: &[&OpenAccount]) -> Duration {
        let every = self.poll_interval_for(windows == crate::calendar::Windows::InUse, accounts).await;
        if self.poll_interval() != Some(every) {
            tracing::debug!(?windows, seconds = every.as_secs(), "the event loop's pace follows the windows");
            self.set_poll_interval(every);
        }
        every
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_read_as_the_web_app_reads_it() {
        let secs = |s| Duration::from_secs(s);
        assert_eq!(
            Pace::from_flag(r#"{"foreground": 60000, "background": 120000}"#),
            Some(Pace { foreground: secs(60), background: secs(120) })
        );
        assert_eq!(
            Pace::from_flag(r#"{"foreground": 1000, "background": 9000000}"#),
            Some(Pace { foreground: secs(30), background: secs(300) }),
            "clamped"
        );
        assert_eq!(Pace::from_flag(r#"{"foreground": 120000, "background": 60000}"#), None, "out of order");
        assert_eq!(Pace::from_flag(r#"{"foreground": "60000", "background": 60000}"#), None);
        assert_eq!(Pace::from_flag("not JSON"), None);
    }
}

//! What an account's page says of its plan and storage (DESIGN.md, "Settings and Preferences": Accounts, "plan and
//! storage"): read from the SDK's store, which the event loop keeps current, so showing it asks Proton nothing. The
//! store knows whether the account has a paid Mail plan and how much of its storage is used, not the plan's name (that
//! is a request of the payments service, which Cera does not make for a line of words), so the page says Free or Paid.

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// An account's plan and storage, as the SDK's store has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// A paid plan for Mail (what the web app's `hasPaidMail` gates).
    pub paid: bool,
    /// Bytes used and bytes the account may use.
    pub used: u64,
    pub max: u64,
}

impl Plan {
    pub fn new(paid: bool, used: i64, max: i64) -> Self {
        Self { paid, used: used.max(0) as u64, max: max.max(0) as u64 }
    }

    /// The plan, in a word.
    pub fn plan_words(self) -> &'static str {
        if self.paid { "Paid" } else { "Free" }
    }

    /// The storage, as the web app's usage line says it: "1.2 GB of 5 GB used".
    pub fn storage_words(self) -> String {
        if self.max == 0 {
            return format!("{} used", size_words(self.used));
        }
        format!("{} of {} used", size_words(self.used), size_words(self.max))
    }

    /// How much of the storage is used, from 0 to 1.
    pub fn fraction(self) -> f64 {
        if self.max == 0 { 0.0 } else { (self.used as f64 / self.max as f64).clamp(0.0, 1.0) }
    }
}

/// A size in bytes in the words of Proton's web app (`humanSize`): units of 1024, one decimal below ten, none above.
pub fn size_words(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 || value >= 10.0 {
        format!("{} {}", value.round() as u64, UNITS[unit])
    } else {
        let tenths = format!("{value:.1}");
        format!("{} {}", tenths.strip_suffix(".0").unwrap_or(&tenths), UNITS[unit])
    }
}

impl OpenAccount {
    /// The account's plan and storage, from the SDK's store: no request.
    pub async fn plan(&self) -> Result<Plan, MailError> {
        let user = self.context().user().await.map_err(sdk)?;
        Ok(Plan::new(user.has_paid_mail_plan(), user.used_space, user.max_space))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_said_as_the_web_app_says_them() {
        assert_eq!(size_words(0), "0 B");
        assert_eq!(size_words(1023), "1023 B");
        assert_eq!(size_words(1024), "1 KB");
        assert_eq!(size_words(1536), "1.5 KB");
        assert_eq!(size_words(1_288_490_189), "1.2 GB");
        assert_eq!(size_words(5 * 1024 * 1024 * 1024), "5 GB");
        assert_eq!(size_words(500 * 1024 * 1024), "500 MB");
        assert_eq!(size_words(15 * 1024 * 1024 * 1024), "15 GB");
        assert_eq!(size_words(3 * 1024 * 1024 * 1024 * 1024), "3 TB");
    }

    #[test]
    fn the_plan_and_storage_read_whole() {
        let free = Plan::new(false, 1_288_490_189, 5 * 1024 * 1024 * 1024);
        assert_eq!((free.plan_words(), free.storage_words().as_str()), ("Free", "1.2 GB of 5 GB used"));
        assert!((free.fraction() - 0.24).abs() < 0.01);
        let paid = Plan::new(true, -4, 0);
        assert_eq!((paid.plan_words(), paid.storage_words().as_str()), ("Paid", "0 B used"), "a negative or unknown size is nothing");
        assert_eq!(Plan::new(false, 9, 3).fraction(), 1.0, "over the limit shows full");
    }
}

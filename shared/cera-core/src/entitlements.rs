//! What the account's plan offers beyond what the SDK's user says (ARCHITECTURE.md, "Calendar", "The plan's
//! entitlements"): today only whether it has Proton's busy slots, which Busy Times and "Show others when I'm busy"
//! are offered by (DESIGN.md, "Busy Times").
//!
//! The web app reads it from its entitlements (`useBusySlotsAvailable`, `entitlementChecksForSelection.hasBusySlots`
//! in `packages/payments/core/entitlements/checks.ts`: a plan that is both for several people and has Mail, Proton's
//! `multi-user` and `flags-inbox`). It asks `core/v5/entitlements`, the subscriptions and the plans' catalog at its
//! start; Cera asks as little as it can:
//! - the SDK's user, which the event loop keeps current, says first: an account with no paid Mail plan and not a
//!   member of an organisation has no busy slots, so a free account asks nothing, ever;
//! - an account that may have them asks `GET core/v5/entitlements` once, the first time something needs to know, and
//!   the answer is kept in the account's store with the plan it was read on (the user's `Subscribed` and `Role`), so a
//!   later start asks nothing until the plan changes.
//!
//! The one request answers for the organisation (`OrganizationEntitlements`), as the web app's own check does for a
//! member of one (`checkConditionsForOrganization`); for the one who pays, the web app matches each subscription
//! against the catalog instead, which costs two more requests and differs only for an account with two subscriptions
//! that each have one of the two (Mail Plus beside VPN Business, which the web app's test calls out).

use std::time::{Duration, Instant};

use mail_stash::stash::{StashError, Tether};
use serde_json::{Value, json};

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// Proton's route for the account's entitlements (the web app's `queryEntitlements`).
pub const ENTITLEMENTS: &str = "/core/v5/entitlements";

/// What a plan needs for busy slots, all of them in one subscription (`hasBusySlots`).
pub const BUSY_SLOTS_NEED: [&str; 2] = ["multi-user", "flags-inbox"];

/// How long a failed read waits before the next need asks again, so a refusal is not asked again at every opening.
const FAILED_WAIT: Duration = Duration::from_secs(10 * 60);

/// What this run holds of the account's entitlements: the answer kept (with the plan it was read on) and when a read
/// last failed.
#[derive(Default)]
pub(crate) struct Kept {
    read: tokio::sync::Mutex<Option<Read>>,
    failed: std::sync::Mutex<Option<Instant>>,
}

/// The plan's entitlements as read: the plan's `Subscribed` and `Role` then, and whether it had busy slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Read {
    subscribed: u32,
    role: i64,
    busy_slots: bool,
}

/// Whether an entitlements answer grants busy slots: every one of [`BUSY_SLOTS_NEED`] with a quantity above nothing,
/// among the organisation's, else the user's where the answer names no organisation's (the web app's
/// `checkConditions`: a quantity of 0 is not granted).
pub fn busy_slots_in(answer: &Value) -> bool {
    let granted = |list: &Value| -> Vec<String> {
        list.as_array()
            .map(|list| {
                list.iter()
                    .filter(|each| each["Quantity"].as_f64().is_some_and(|quantity| quantity > 0.0))
                    .filter_map(|each| each["Name"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    let organisation = granted(&answer["OrganizationEntitlements"]);
    let names = if organisation.is_empty() { granted(&answer["UserEntitlements"]) } else { organisation };
    BUSY_SLOTS_NEED.iter().all(|need| names.iter().any(|name| name == need))
}

/// Whether a user as the SDK has them may have busy slots at all: a paid Mail plan, or a member of an organisation
/// (the SDK's `has_paid_mail_plan`, which counts a member as paid).
fn may_have(user: &mail_core_common::models::User) -> bool {
    user.has_paid_mail_plan()
}

impl OpenAccount {
    /// Whether the account's plan offers Proton's busy slots, as far as the core knows without asking: `Some(false)`
    /// for an account with no paid Mail plan, the kept answer where it was read on the plan the account has now, and
    /// `None` where it must be asked ([`Self::busy_slots_offered`]). Never asks Proton.
    pub async fn kept_busy_slots_offered(&self) -> Option<bool> {
        let user = self.context().user().await.ok()?;
        if !may_have(&user) {
            return Some(false);
        }
        let (subscribed, role) = (user.subscribed.0, i64::from(user.role));
        let mut kept = self.entitlements().read.lock().await;
        if kept.is_none() {
            *kept = kept_read(&mut self.context().user_stash().connection()).await.ok().flatten();
        }
        kept.filter(|read| read.subscribed == subscribed && read.role == role).map(|read| read.busy_slots)
    }

    /// Whether the account's plan offers Proton's busy slots: [`Self::kept_busy_slots_offered`], else one request of
    /// `core/v5/entitlements`, kept in the account's store with the plan it was read on. A failure says no for now and
    /// is asked again only after a while, at the next need. Asked only where a person's act needs it (Calendar
    /// Settings opened, an event with people shown in the pane), never at a start or in the background.
    pub async fn busy_slots_offered(&self) -> bool {
        if let Some(known) = self.kept_busy_slots_offered().await {
            return known;
        }
        let Ok(user) = self.context().user().await else { return false };
        let mut kept = self.entitlements().read.lock().await;
        let (subscribed, role) = (user.subscribed.0, i64::from(user.role));
        // Another need read it while this one waited.
        if let Some(read) = kept.filter(|read| read.subscribed == subscribed && read.role == role) {
            return read.busy_slots;
        }
        if self.entitlements().failed.lock().expect("not poisoned").is_some_and(|at| at.elapsed() < FAILED_WAIT) {
            return false;
        }
        let _asking = self.busy();
        let answer = match self.calendar_get(ENTITLEMENTS).await {
            Ok(answer) => answer,
            Err(error) => {
                tracing::info!(%error, "the plan's entitlements could not be read");
                *self.entitlements().failed.lock().expect("not poisoned") = Some(Instant::now());
                return false;
            }
        };
        let read = Read { subscribed, role, busy_slots: busy_slots_in(&answer) };
        *kept = Some(read);
        if let Err(error) = keep_read(&mut self.context().user_stash().connection(), read).await {
            tracing::info!(%error, "the plan's entitlements could not be kept");
        }
        read.busy_slots
    }
}

// Kept in the account's own store, encrypted with the mail, gone with the account.

async fn table(tether: &mut Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("CREATE TABLE IF NOT EXISTS cera_entitlements (id INTEGER PRIMARY KEY CHECK (id = 0), read TEXT NOT NULL)", vec![])
                .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

async fn kept_read(tether: &mut Tether) -> Result<Option<Read>, MailError> {
    table(tether).await?;
    let text = tether.query_value_opt::<String>("SELECT read AS value FROM cera_entitlements WHERE id = 0", vec![]).await.map_err(sdk)?;
    let Some(value) = text.and_then(|text| serde_json::from_str::<Value>(&text).ok()) else { return Ok(None) };
    Ok(Some(Read {
        subscribed: value["subscribed"].as_u64().and_then(|it| u32::try_from(it).ok()).unwrap_or(0),
        role: value["role"].as_i64().unwrap_or(0),
        busy_slots: value["busy_slots"].as_bool().unwrap_or(false),
    }))
}

async fn keep_read(tether: &mut Tether, read: Read) -> Result<(), MailError> {
    table(tether).await?;
    let text = json!({ "subscribed": read.subscribed, "role": read.role, "busy_slots": read.busy_slots }).to_string();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("INSERT INTO cera_entitlements (id, read) VALUES (0, ?) ON CONFLICT (id) DO UPDATE SET read = excluded.read", vec![Box::new(text)])
                .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entitlement(name: &str, quantity: f64) -> Value {
        json!({ "Name": name, "Type": "switch", "Quantity": quantity, "Scope": "organization" })
    }

    /// A plan for several people with Mail has busy slots (Family, Duo, Visionary, the business plans with Mail); one
    /// for one person (Mail Plus), or for several without Mail (VPN Business), has none; a quantity of nothing is not
    /// granted.
    #[test]
    fn busy_slots_need_several_people_and_mail() {
        let answer = |names: &[(&str, f64)]| {
            json!({ "UserEntitlements": [], "MemberEntitlements": [],
                "OrganizationEntitlements": names.iter().map(|(name, quantity)| entitlement(name, *quantity)).collect::<Vec<_>>() })
        };
        assert!(busy_slots_in(&answer(&[("multi-user", 1.0), ("flags-inbox", 1.0), ("max-space", 5e11)])), "Family");
        assert!(!busy_slots_in(&answer(&[("flags-inbox", 1.0)])), "Mail Plus");
        assert!(!busy_slots_in(&answer(&[("multi-user", 1.0), ("flags-vpn", 1.0)])), "VPN Business");
        assert!(!busy_slots_in(&answer(&[("multi-user", 0.0), ("flags-inbox", 1.0)])), "nothing granted is not granted");
        assert!(!busy_slots_in(&json!({ "Code": 1000 })), "an answer with none");
        let user_only = json!({ "OrganizationEntitlements": [], "UserEntitlements": [entitlement("multi-user", 1.0), entitlement("flags-inbox", 1.0)] });
        assert!(busy_slots_in(&user_only), "the user's where no organisation's are named");
    }
}

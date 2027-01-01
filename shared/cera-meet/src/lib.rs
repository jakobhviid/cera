//! Proton Meet in Cera: the glue between Cera's core and Proton's Meet core (`proton-meet-core`, vendored and
//! patched in `third_party/proton-meet`; third_party/README.md, "proton-meet").
//!
//! With the feature `meet`, the crate builds the core ([`Meet`]) and runs meetings on it and on Cera's call engine
//! ([`live`]); without it, only what needs neither (the identity, the request count, and the meeting's runner,
//! [`meeting`], behind its traits), so Cera's other builds and tests never compile Meet or WebRTC.
//!
//! What it holds against the core's traps (ARCHITECTURE.md, "Using the SDK"):
//! - the core made with Cera's client identity ([`Identity`], `linux-mail-cera@<version>`, never a Meet app's), its
//!   stores encrypted under a key (`App::new_with_store_key`), opened only after Cera's core has opened, which starts
//!   SQLite once before any other thread uses it;
//! - the session it runs on, a fork of the account's kept session that Cera's core makes (`OpenAccount::meet_fork`)
//!   and the core takes ([`Meet::take_fork`]), and its ending, always `DELETE core/v4/auth?Child=1`
//!   ([`Meet::end_fork`]), counted and never refused, never the core's own `App::logout`, which sends `muon`'s
//!   `DELETE auth/v4` and would end the account's own session too;
//! - the key passphrase the core's `UserKeyProvider` asks for, held in memory for the one account, never written down;
//! - every request counted, and refused past a limit ([`Requests`]).

mod identity;
#[cfg(feature = "meet")]
pub mod live;
#[cfg(feature = "media")]
pub mod media;
pub mod meeting;
mod requests;
#[cfg(feature = "meet")]
mod session;

pub use identity::Identity;
pub use requests::{Limits, Observer, Requests, Seen, shape};
#[cfg(feature = "meet")]
pub use session::{Error, HOST, Meet};
#[cfg(feature = "meet")]
pub use proton_meet_core;

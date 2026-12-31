//! Proton Meet in Cera: the glue between Cera's core and Proton's Meet core (`proton-meet-core`, vendored and
//! patched in `third_party/proton-meet`; third_party/README.md, "proton-meet").
//!
//! With the feature `meet`, the crate builds the core; without it, only this shell, so Cera's other builds and tests
//! never compile Meet.
//!
//! What it is to hold (ARCHITECTURE.md, "Using the SDK", the Meet core's traps):
//! - the core's `App` made with Cera's client identity (`linux-mail-cera@<version>`, never a Meet app's), its stores
//!   under the account's folder and encrypted (`App::new_with_store_key`), opened only after SQLite has started once
//!   (`cera-core`'s `stores::ready`, crate-private today);
//! - the session it runs on, forked from the account's kept session, and its ending, always
//!   `DELETE core/v4/auth?Child=1`, never the core's own `App::logout`, which ends the parent session too;
//! - the key passphrase the core's `UserKeyProvider` asks for, from the account's session, never written down.

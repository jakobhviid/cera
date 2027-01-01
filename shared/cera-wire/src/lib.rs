//! What crosses between the Mac's core process and its three apps (ARCHITECTURE.md, "The wire";
//! docs/design/mac-process-model.md, 3), defined once and spoken by Rust at both ends: `cera_core::remote` serves it,
//! `cera-client` speaks it, and Swift never touches a message.
//!
//! - [`frame`]: a frame is a JSON head and a tail of raw bytes, each with its length.
//! - [`hello`]: the first frame each way, whose shape is fixed for good: the protocol, the version and the build at
//!   both ends, and the bundle tree the app runs from. A core and an app of different builds never talk.
//! - [`messages`]: everything after hello. A view is a subscription answered with a snapshot, then changes by stable
//!   key, and a snapshot again when the app fell behind; a command is one message naming the core's own command; a
//!   route is a link the core carries to the app whose window it is.
//! - [`views`]: the rows of each view and their changes; [`composer`]: a composer's session, its state and its text;
//!   [`calendar`]: the Calendar window's sidebar and a period laid out; [`drag`]: what a drag carries between the apps
//!   and gives others, and what a drop means; [`places`]: what the sidebar's rows offer and do;
//!   [`meeting`]: a Proton Meet meeting's rows and what an app asks of it.
//! - [`socket`]: a socket at a long path, as the Mac's group container gives one; [`tree`]: whether the bundle tree
//!   runs from where Cera's processes can check each other, the rule the core and the apps both hold to.
//!
//! It grows one window at a time: a message is added with the view that draws it, never ahead of it (ROADMAP.md, M3).
//! Every change to a message after hello raises [`PROTOCOL`].

pub mod about;
pub mod calendar;
pub mod composer;
pub mod drag;
pub mod frame;
pub mod hello;
pub mod intents;
pub mod invitation;
pub mod kept;
pub mod keys;
pub mod meeting;
pub mod mention;
pub mod messages;
pub mod people;
pub mod picture_contrast;
pub mod places;
pub mod reading;
pub mod search;
pub mod socket;
pub mod tree;
pub mod views;
pub mod zoom;

/// The wire's own version, said at hello: raised with every change to a message after hello, so two builds that
/// carry no build number (a build of one's own) and speak different messages refuse each other too.
pub const PROTOCOL: u32 = 64;

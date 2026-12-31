//! Cera's calls: Vox Nubis's call engine, copied (NOTICE.md), joined to a LiveKit room as Proton Meet's clients join
//! it (docs/design/meet-native-spike.md; ARCHITECTURE.md, "Proton Meet").
//!
//! - [`frames`]: LiveKit's frame encryption as Meet uses it, a key per MLS epoch. Always built: it needs no WebRTC.
//!
//! With the feature `engine`:
//! - [`engine`]: the peer connections on webrtc-rs (Vox Nubis's, with Cera's changes).
//! - [`audio`]: noise suppression, Opus, playback (Vox Nubis's).
//! - [`codecs`]: the video codecs, their SDP and RTP payloaders (Vox Nubis's; VP9's takes what its encoder said).
//! - [`assemble`]: a remote video track's RTP packets put back together into frames, in order, losses told.
//! - [`room`]: a LiveKit room, the interface Meet's layer drives: keys in per epoch, tracks and data out, media and
//!   data in.
//! - [`video`] (feature `video`): encoding and decoding with libvpx (Vox Nubis's).

pub mod frames;

#[cfg(feature = "engine")]
pub mod assemble;
#[cfg(feature = "engine")]
pub mod audio;
#[cfg(feature = "engine")]
pub mod codecs;
#[cfg(feature = "engine")]
pub mod engine;
#[cfg(feature = "engine")]
pub mod room;
#[cfg(feature = "video")]
pub mod video;

#[cfg(feature = "engine")]
pub use room::{DataIn, DataOut, OutgoingVideo, Participant, Room, RoomError, RoomEvent, RoomOptions, RoomStats, Source, Speaker, TrackRef};

//! LiveKit's frame encryption as Proton Meet uses it (docs/design/meet-native-spike.md, "LiveKit's frame
//! encryption"; MN1's `tools/meet-try/src/frames.rs`, made the engine's): one shared key per MLS epoch, derived with
//! PBKDF2-SHA-256 (salt `LKFrameEncryptionKey`, 100,000 rounds) to AES-GCM-128 from the epoch's key as Meet's core
//! gives it (base64, decoded, as Meet's web `ProtonMeetKeyProvider` imports it), and each encoded frame sealed as
//! `clear header ‖ AES-GCM(rest, iv, aad = header) ‖ iv(12) ‖ 12 ‖ key index`, the index the epoch modulo 256.
//!
//! The hooks sit where the spike placed them: a frame is sealed after its encoder and before the payloader, and
//! opened after the depacketizer and before its decoder ([`crate::assemble`]). Nothing here needs WebRTC, so it builds
//! and is tested without the engine.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes128Gcm, Nonce};
use base64::Engine as _;

const SALT: &[u8] = b"LKFrameEncryptionKey";
const ROUNDS: u32 = 100_000;
const IV_LENGTH: usize = 12;
/// The trailer after the sealed bytes: the IV, its length, the key index.
const TRAILER: usize = IV_LENGTH + 2;

/// What a frame is, for how much of it stays clear (LiveKit's `FrameCryptor`, `getUnencryptedBytes`): an Opus
/// packet's first byte (its TOC), a VP8 keyframe's first 10 bytes and a delta frame's 3, nothing of a VP9 frame.
/// H.264 (its slice headers left clear, emulation prevention added after sealing) and AV1 (which LiveKit's
/// encryption refuses) are not sent or opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Audio,
    Vp8,
    Vp9,
}

/// How many bytes of `frame` stay clear.
fn clear_bytes(kind: Kind, frame: &[u8]) -> usize {
    let wanted = match kind {
        Kind::Audio => 1,
        // VP8's frame tag: the low bit of the first byte is 0 on a keyframe.
        Kind::Vp8 if frame.first().is_some_and(|byte| byte & 1 == 0) => 10,
        Kind::Vp8 => 3,
        Kind::Vp9 => 0,
    };
    wanted.min(frame.len())
}

/// Why a key could not be made.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KeyError {
    #[error("the group key is not base64")]
    NotBase64,
    #[error("the group key is empty")]
    Empty,
}

/// One epoch's frame key.
pub struct FrameKey {
    cipher: Aes128Gcm,
    index: u8,
    epoch: u64,
}

impl std::fmt::Debug for FrameKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("FrameKey").field("epoch", &self.epoch).field("index", &self.index).finish_non_exhaustive()
    }
}

impl FrameKey {
    /// Derives the frame key of `epoch` from Meet's group key (base64, as `App::get_group_key` gives it). A hundred
    /// thousand rounds of PBKDF2: tens of milliseconds, so never on a media path (`Room::set_group_key` derives it on
    /// a blocking thread).
    pub fn derive(group_key: &str, epoch: u64) -> Result<Self, KeyError> {
        let material = zeroize::Zeroizing::new(base64::engine::general_purpose::STANDARD.decode(group_key.trim()).map_err(|_| KeyError::NotBase64)?);
        Self::from_secret(&material, epoch)
    }

    /// The same from the decoded secret.
    pub fn from_secret(secret: &[u8], epoch: u64) -> Result<Self, KeyError> {
        if secret.is_empty() {
            return Err(KeyError::Empty);
        }
        let mut key = zeroize::Zeroizing::new([0u8; 16]);
        pbkdf2::pbkdf2_hmac::<sha2::Sha256>(secret, SALT, ROUNDS, key.as_mut());
        let cipher = Aes128Gcm::new_from_slice(key.as_ref()).map_err(|_| KeyError::Empty)?;
        Ok(Self { cipher, index: (epoch % 256) as u8, epoch })
    }

    /// The key index frames sealed with it carry: the epoch modulo 256.
    pub fn index(&self) -> u8 {
        self.index
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Seals one encoded frame with `iv`, which must be unique under this key.
    fn seal(&self, kind: Kind, frame: &[u8], iv: [u8; IV_LENGTH]) -> Option<Vec<u8>> {
        let clear = clear_bytes(kind, frame);
        let (header, rest) = frame.split_at(clear);
        let sealed = self.cipher.encrypt(Nonce::from_slice(&iv), Payload { msg: rest, aad: header }).ok()?;
        let mut out = Vec::with_capacity(frame.len() + 16 + TRAILER);
        out.extend_from_slice(header);
        out.extend_from_slice(&sealed);
        out.extend_from_slice(&iv);
        out.push(IV_LENGTH as u8);
        out.push(self.index);
        Some(out)
    }
}

/// What opening a frame gave.
#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    Frame(Vec<u8>),
    /// A frame the media server put in (it ends in the join's `sif_trailer`): dropped, never opened.
    ServerFrame,
}

/// Why a frame did not open; each is counted apart ([`crate::RoomStats`]), so a failure can be told from a frame
/// that came before its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    #[error("a frame too short for its trailer")]
    Short,
    #[error("a trailer with an IV of {0} bytes")]
    IvLength(u8),
    /// Sealed under a key index this side holds no key for (yet): a sender ahead in a key change.
    #[error("no key of index {0}")]
    NoKey(u8),
    /// The key of its index did not open it: a broken frame, or a key of another epoch at the same index.
    #[error("a frame that did not open under key {0}")]
    Failed(u8),
}

/// The epochs' frame keys of one meeting: the one this client seals with (the newest installed), and every one a
/// received frame may name by its index (LiveKit's key ring of 256, `ratchetWindowSize: 0`), so a sender still on an
/// earlier epoch's key is opened during a change.
#[derive(Debug, Default)]
pub struct KeyRing {
    inner: RwLock<Ring>,
}

#[derive(Debug, Default)]
struct Ring {
    keys: HashMap<u8, Arc<FrameKey>>,
    current: Option<u8>,
}

impl KeyRing {
    pub fn new() -> Self {
        Self::default()
    }

    /// Puts an epoch's key in and seals with it from now on, unless a later epoch's is in already (a key change
    /// that arrives late does not take the sender back). An earlier key at the same index (256 epochs before) is
    /// replaced.
    pub fn install(&self, key: FrameKey) {
        let Ok(mut ring) = self.inner.write() else { return };
        let newest = ring.current.and_then(|index| ring.keys.get(&index)).map(|key| key.epoch);
        let index = key.index;
        let newer = newest.is_none_or(|newest| key.epoch >= newest);
        ring.keys.insert(index, Arc::new(key));
        if newer {
            ring.current = Some(index);
        }
    }

    /// The epoch this client seals with, once a key is in.
    pub fn sealing_epoch(&self) -> Option<u64> {
        let ring = self.inner.read().ok()?;
        ring.current.and_then(|index| ring.keys.get(&index)).map(|key| key.epoch)
    }

    fn sealing_key(&self) -> Option<Arc<FrameKey>> {
        let ring = self.inner.read().ok()?;
        ring.current.and_then(|index| ring.keys.get(&index).cloned())
    }

    /// Seals one frame with the current key; `None` before a key is in (nothing goes unsealed).
    pub fn seal(&self, kind: Kind, frame: &[u8], ivs: &mut Ivs) -> Option<Vec<u8>> {
        let key = self.sealing_key()?;
        key.seal(kind, frame, ivs.next())
    }

    /// Opens one sealed frame with the key its trailer names.
    pub fn open(&self, kind: Kind, frame: &[u8], sif_trailer: &[u8]) -> Result<Opened, OpenError> {
        if !sif_trailer.is_empty() && frame.ends_with(sif_trailer) {
            return Ok(Opened::ServerFrame);
        }
        let [.., iv_length, index] = frame else { return Err(OpenError::Short) };
        let (iv_length, index) = (*iv_length, *index);
        if usize::from(iv_length) != IV_LENGTH {
            return Err(OpenError::IvLength(iv_length));
        }
        if frame.len() < TRAILER {
            return Err(OpenError::Short);
        }
        let key = self.inner.read().ok().and_then(|ring| ring.keys.get(&index).cloned()).ok_or(OpenError::NoKey(index))?;
        let body = &frame[..frame.len() - TRAILER];
        let iv = &frame[frame.len() - TRAILER..frame.len() - 2];
        let clear = clear_bytes(kind, body);
        let (header, sealed) = body.split_at(clear);
        let rest = key.cipher.decrypt(Nonce::from_slice(iv), Payload { msg: sealed, aad: header }).map_err(|_| OpenError::Failed(index))?;
        let mut out = Vec::with_capacity(header.len() + rest.len());
        out.extend_from_slice(header);
        out.extend_from_slice(&rest);
        Ok(Opened::Frame(out))
    }
}

/// The IVs of one sender: a random prefix and a counter, so no two frames under a key share one (a receiver takes
/// the IV from the trailer, so only uniqueness matters).
#[derive(Debug)]
pub struct Ivs {
    prefix: [u8; 4],
    counter: u64,
}

impl Ivs {
    pub fn new() -> Self {
        let mut prefix = [0u8; 4];
        // Without the system's random source the counter alone keeps them unique within a run.
        let _ = getrandom::fill(&mut prefix);
        Self { prefix, counter: 0 }
    }

    fn next(&mut self) -> [u8; IV_LENGTH] {
        self.counter = self.counter.wrapping_add(1);
        let mut iv = [0u8; IV_LENGTH];
        iv[..4].copy_from_slice(&self.prefix);
        iv[4..].copy_from_slice(&self.counter.to_be_bytes());
        iv
    }
}

impl Default for Ivs {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUP_KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

    fn ring(keys: impl IntoIterator<Item = FrameKey>) -> KeyRing {
        let ring = KeyRing::new();
        for key in keys {
            ring.install(key);
        }
        ring
    }

    #[test]
    fn a_sealed_frame_opens_and_keeps_its_header_clear() {
        let keys = ring([FrameKey::derive(GROUP_KEY, 257).expect("a key")]);
        let mut ivs = Ivs::new();
        let keyframe: Vec<u8> = std::iter::once(0x10).chain(1..=60).collect();
        let sealed = keys.seal(Kind::Vp8, &keyframe, &mut ivs).expect("sealed");
        assert_eq!(&sealed[..10], &keyframe[..10], "a keyframe's ten bytes stay clear");
        assert_eq!(sealed.len(), keyframe.len() + 16 + 12 + 2);
        assert_eq!(&sealed[sealed.len() - 2..], &[12, 1], "the IV's length and the index, 257 % 256");
        assert_eq!(keys.open(Kind::Vp8, &sealed, b""), Ok(Opened::Frame(keyframe)));
        let delta = [0x11, 2, 3, 4, 5, 6];
        let sealed = keys.seal(Kind::Vp8, &delta, &mut ivs).expect("sealed");
        assert_eq!(&sealed[..3], &delta[..3], "a delta frame's three");
        assert_eq!(keys.open(Kind::Vp8, &sealed, b""), Ok(Opened::Frame(delta.to_vec())));
    }

    #[test]
    fn a_vp9_frame_keeps_nothing_clear() {
        let keys = ring([FrameKey::derive(GROUP_KEY, 1).expect("a key")]);
        let frame = [0x82, 0x49, 0x83, 0x42, 0x20, 0x07, 0xf0, 0x05, 0xf6, 0x00];
        // A fixed IV, so the sealed bytes are the same each run: with a random one, any one byte of the sealed frame
        // equals the clear one once in 256 runs.
        let sealed = keys.seal(Kind::Vp9, &frame, &mut Ivs { prefix: [0; 4], counter: 0 }).expect("sealed");
        assert!(sealed[..frame.len()].iter().zip(&frame).all(|(sealed, clear)| sealed != clear), "{sealed:?}");
        assert_eq!(keys.open(Kind::Vp9, &sealed, b""), Ok(Opened::Frame(frame.to_vec())));
    }

    #[test]
    fn each_failure_is_told_apart() {
        let keys = ring([FrameKey::derive(GROUP_KEY, 3).expect("a key")]);
        let sealed = keys.seal(Kind::Audio, &[0xfc, 1, 2, 3, 4], &mut Ivs::new()).expect("sealed");
        let other = ring([FrameKey::derive("BAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=", 3).expect("a key")]);
        assert_eq!(other.open(Kind::Audio, &sealed, b""), Err(OpenError::Failed(3)), "another key at the same index");
        let mut tampered = sealed.clone();
        tampered[2] ^= 1;
        assert_eq!(keys.open(Kind::Audio, &tampered, b""), Err(OpenError::Failed(3)));
        assert_eq!(ring([FrameKey::derive(GROUP_KEY, 4).expect("a key")]).open(Kind::Audio, &sealed, b""), Err(OpenError::NoKey(3)));
        assert_eq!(keys.open(Kind::Audio, &[], b""), Err(OpenError::Short));
        assert_eq!(keys.open(Kind::Audio, &[1, 2, 7, 3], b""), Err(OpenError::IvLength(7)));
        assert_eq!(keys.open(Kind::Audio, &[12, 3], b""), Err(OpenError::Short));
        assert_eq!(keys.open(Kind::Vp8, b"abcSIF", b"SIF"), Ok(Opened::ServerFrame));
    }

    /// A key change: frames of the earlier epoch still open, the sender moves to the newer key, and a key that
    /// arrives late does not take it back.
    #[test]
    fn a_key_change_keeps_the_earlier_key_for_opening() {
        let keys = KeyRing::new();
        assert!(keys.seal(Kind::Audio, &[1, 2], &mut Ivs::new()).is_none(), "nothing is sealed before a key is in");
        keys.install(FrameKey::derive(GROUP_KEY, 1).expect("a key"));
        let old = keys.seal(Kind::Audio, &[0xfc, 9, 9], &mut Ivs::new()).expect("sealed");
        keys.install(FrameKey::derive("BAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=", 2).expect("a key"));
        assert_eq!(keys.sealing_epoch(), Some(2));
        assert_eq!(keys.open(Kind::Audio, &old, b""), Ok(Opened::Frame(vec![0xfc, 9, 9])), "the earlier epoch's frame opens");
        let new = keys.seal(Kind::Audio, &[0xfc, 7], &mut Ivs::new()).expect("sealed");
        assert_eq!(new.last(), Some(&2));
        keys.install(FrameKey::derive(GROUP_KEY, 1).expect("a key"));
        assert_eq!(keys.sealing_epoch(), Some(2), "a late key does not take the sender back");
    }

    #[test]
    fn ivs_are_unique() {
        let mut ivs = Ivs::new();
        let (first, second) = (ivs.next(), ivs.next());
        assert_ne!(first, second);
        assert_eq!(first[..4], second[..4]);
    }

    #[test]
    fn a_group_key_must_be_base64() {
        assert_eq!(FrameKey::derive("not base64!", 1).err(), Some(KeyError::NotBase64));
        assert_eq!(FrameKey::derive("", 1).err(), Some(KeyError::Empty));
    }

    #[test]
    fn the_key_is_pbkdf2_sha256_of_the_decoded_group_key() {
        // The derivation alone, against an independent PBKDF2-HMAC-SHA-256 vector (RFC 7914, section 11, cut to 16
        // bytes): "passwd", salt "salt", one round.
        let mut out = [0u8; 16];
        pbkdf2::pbkdf2_hmac::<sha2::Sha256>(b"passwd", b"salt", 1, &mut out);
        assert_eq!(out, [0x55, 0xac, 0x04, 0x6e, 0x56, 0xe3, 0x08, 0x9f, 0xec, 0x16, 0x91, 0xc2, 0x25, 0x44, 0xb6, 0x05]);
    }
}

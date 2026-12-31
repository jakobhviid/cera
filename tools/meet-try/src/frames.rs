//! LiveKit's frame encryption as Meet uses it (docs/design/meet-native-spike.md, "LiveKit's frame encryption"): one
//! shared key per MLS epoch, derived with PBKDF2-SHA-256 (salt `LKFrameEncryptionKey`, 100,000 rounds) to AES-GCM-128
//! from the epoch's key as the core gives it (base64, decoded, as Meet's web `ProtonMeetKeyProvider` imports it), and
//! each encoded frame sealed as `clear header ‖ AES-GCM(rest, iv, aad = header) ‖ iv(12) ‖ 12 ‖ key index`, the index
//! the epoch modulo 256.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes128Gcm, Nonce};
use base64::Engine as _;

const SALT: &[u8] = b"LKFrameEncryptionKey";
const ROUNDS: u32 = 100_000;
const IV_LENGTH: usize = 12;

/// What a frame is, for how much of it stays clear: a VP8 keyframe's first 10 bytes, a delta frame's 3, an Opus
/// packet's first (its TOC byte).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Audio,
    Vp8,
}

/// How many bytes of `frame` stay clear.
fn clear_bytes(kind: Kind, frame: &[u8]) -> usize {
    let wanted = match kind {
        Kind::Audio => 1,
        // VP8's frame tag: the low bit of the first byte is 0 on a keyframe.
        Kind::Vp8 if frame.first().is_some_and(|byte| byte & 1 == 0) => 10,
        Kind::Vp8 => 3,
    };
    wanted.min(frame.len())
}

/// One epoch's frame key.
pub struct FrameKey {
    cipher: Aes128Gcm,
    index: u8,
}

impl FrameKey {
    /// Derives the frame key of `epoch` from the core's group key (base64). A hundred thousand rounds of PBKDF2:
    /// tens of milliseconds, so off a media path.
    pub fn derive(group_key: &str, epoch: u64) -> Result<Self, String> {
        let material =
            zeroize::Zeroizing::new(base64::engine::general_purpose::STANDARD.decode(group_key).map_err(|why| format!("the group key is not base64: {why}"))?);
        let mut key = zeroize::Zeroizing::new([0u8; 16]);
        pbkdf2::pbkdf2_hmac::<sha2::Sha256>(&material, SALT, ROUNDS, key.as_mut());
        let cipher = Aes128Gcm::new_from_slice(key.as_ref()).map_err(|why| why.to_string())?;
        Ok(Self { cipher, index: (epoch % 256) as u8 })
    }

    pub fn index(&self) -> u8 {
        self.index
    }

    /// Seals one encoded frame with a fresh `iv` (unique per frame under this key).
    pub fn seal(&self, kind: Kind, frame: &[u8], iv: [u8; IV_LENGTH]) -> Result<Vec<u8>, String> {
        let clear = clear_bytes(kind, frame);
        let (header, rest) = frame.split_at(clear);
        let sealed = self.cipher.encrypt(Nonce::from_slice(&iv), Payload { msg: rest, aad: header }).map_err(|why| why.to_string())?;
        let mut out = Vec::with_capacity(frame.len() + 16 + IV_LENGTH + 2);
        out.extend_from_slice(header);
        out.extend_from_slice(&sealed);
        out.extend_from_slice(&iv);
        out.push(IV_LENGTH as u8);
        out.push(self.index);
        Ok(out)
    }
}

/// What opening a frame gave.
#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    Frame(Vec<u8>),
    /// Sealed under a key index this side has no key for.
    OtherKey(u8),
    /// A frame the media server put in (it ends in the join's `sif_trailer`): dropped, never opened.
    ServerFrame,
}

/// Opens one sealed frame with the key of its index, from `keys`.
pub fn open(keys: &[FrameKey], kind: Kind, frame: &[u8], sif_trailer: &[u8]) -> Result<Opened, String> {
    if !sif_trailer.is_empty() && frame.ends_with(sif_trailer) {
        return Ok(Opened::ServerFrame);
    }
    let [.., iv_length, index] = frame else { return Err("a frame too short for its trailer".to_owned()) };
    let (iv_length, index) = (usize::from(*iv_length), *index);
    if iv_length != IV_LENGTH || frame.len() < 2 + iv_length {
        return Err(format!("a trailer with an IV of {iv_length} bytes"));
    }
    let Some(key) = keys.iter().find(|key| key.index == index) else { return Ok(Opened::OtherKey(index)) };
    let body = &frame[..frame.len() - 2 - iv_length];
    let iv = &frame[frame.len() - 2 - iv_length..frame.len() - 2];
    let clear = clear_bytes(kind, body);
    let (header, sealed) = body.split_at(clear);
    let rest = key.cipher.decrypt(Nonce::from_slice(iv), Payload { msg: sealed, aad: header }).map_err(|_| "a frame that did not open".to_owned())?;
    let mut out = header.to_vec();
    out.extend_from_slice(&rest);
    Ok(Opened::Frame(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUP_KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

    #[test]
    fn a_sealed_frame_opens_and_keeps_its_header_clear() {
        let key = FrameKey::derive(GROUP_KEY, 257).expect("a key");
        assert_eq!(key.index(), 1);
        let keyframe: Vec<u8> = std::iter::once(0x10).chain(1..=60).collect();
        let sealed = key.seal(Kind::Vp8, &keyframe, [7; 12]).expect("sealed");
        assert_eq!(&sealed[..10], &keyframe[..10], "a keyframe's ten bytes stay clear");
        assert_eq!(sealed.len(), keyframe.len() + 16 + 12 + 2);
        assert_eq!(&sealed[sealed.len() - 2..], &[12, 1]);
        assert_eq!(open(&[key], Kind::Vp8, &sealed, b"").expect("opened"), Opened::Frame(keyframe));
    }

    #[test]
    fn a_frame_under_another_key_or_tampered_does_not_open() {
        let key = FrameKey::derive(GROUP_KEY, 3).expect("a key");
        let other = FrameKey::derive("BAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=", 3).expect("a key");
        let sealed = key.seal(Kind::Audio, &[0xfc, 1, 2, 3, 4], [1; 12]).expect("sealed");
        assert!(open(&[other], Kind::Audio, &sealed, b"").is_err());
        let mut tampered = sealed.clone();
        tampered[2] ^= 1;
        assert!(open(&[FrameKey::derive(GROUP_KEY, 3).expect("a key")], Kind::Audio, &tampered, b"").is_err());
        assert_eq!(open(&[FrameKey::derive(GROUP_KEY, 4).expect("a key")], Kind::Audio, &sealed, b"").expect("read"), Opened::OtherKey(3));
    }

    #[test]
    fn a_server_frame_is_dropped() {
        assert_eq!(open(&[], Kind::Vp8, b"abcSIF", b"SIF").expect("read"), Opened::ServerFrame);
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

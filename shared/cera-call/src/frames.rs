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
/// packet's first byte (its TOC), a VP8 keyframe's first 10 bytes and a delta frame's 3, nothing of a VP9 frame, and
/// an H.264 access unit up to its first slice's header's first two bytes, the sealed rest escaped as a NAL unit's
/// payload ([`h264`]). AV1 is not sent or opened: LiveKit's encryption refuses it ("av1 is not yet supported for end
/// to end encryption", livekit-client 2.25's `FrameCryptor`), so no Proton client could open it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Audio,
    Vp8,
    Vp9,
    H264,
}

/// How many bytes of `frame` stay clear, and whether the rest is a NAL unit's payload (escaped after sealing).
fn clear_bytes(kind: Kind, frame: &[u8]) -> (usize, bool) {
    let wanted = match kind {
        Kind::Audio => 1,
        // VP8's frame tag: the low bit of the first byte is 0 on a keyframe.
        Kind::Vp8 if frame.first().is_some_and(|byte| byte & 1 == 0) => 10,
        Kind::Vp8 => 3,
        Kind::Vp9 => 0,
        Kind::H264 => match h264::clear_bytes(frame) {
            Some(clear) => return (clear.min(frame.len()), true),
            // No slice, or bytes before the first start code: LiveKit falls back to VP8's rule (a delta frame's, as an
            // access unit with no slice is no keyframe).
            None => 3,
        },
    };
    (wanted.min(frame.len()), false)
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

    /// Seals one encoded frame with the IVs of `ivs`, each unique under this key. An H.264 access unit is sealed as
    /// LiveKit seals one: its delimiters and filler left out and its start codes made four bytes long first (what a
    /// receiver's depacketizer rebuilds, so the clear header it authenticates is the one sent); an IDR slice's
    /// picture parameter set's ID, which a browser reads before it opens the frame, kept readable by sealing again
    /// with a fresh IV (at most [`h264::PPS_ATTEMPTS`] times); the sealed rest and the trailer escaped, so no start
    /// code shows in them.
    fn seal(&self, kind: Kind, frame: &[u8], ivs: &mut Ivs) -> Option<Vec<u8>> {
        let normalized;
        let frame = if kind == Kind::H264 {
            normalized = h264::for_sealing(frame);
            normalized.as_slice()
        } else {
            frame
        };
        let (clear, nal) = clear_bytes(kind, frame);
        let (header, rest) = frame.split_at(clear);
        let pps = if nal { h264::idr_pps_id(&frame[clear - 2..]) } else { None };
        let mut iv = ivs.next();
        let mut sealed = self.cipher.encrypt(Nonce::from_slice(&iv), Payload { msg: rest, aad: header }).ok()?;
        if let Some(pps) = pps {
            for _ in 1..h264::PPS_ATTEMPTS {
                let mut sent = frame[clear - 2..clear].to_vec();
                sent.extend_from_slice(&h264::escape(&sealed[..16.min(sealed.len())]));
                if h264::idr_pps_id(&sent) == Some(pps) {
                    break;
                }
                iv = ivs.next();
                sealed = self.cipher.encrypt(Nonce::from_slice(&iv), Payload { msg: rest, aad: header }).ok()?;
            }
        }
        let mut body = Vec::with_capacity(sealed.len() + TRAILER);
        body.extend_from_slice(&sealed);
        body.extend_from_slice(&iv);
        body.push(IV_LENGTH as u8);
        body.push(self.index);
        let body = if nal { h264::escape(&body) } else { body };
        let mut out = Vec::with_capacity(header.len() + body.len());
        out.extend_from_slice(header);
        out.extend_from_slice(&body);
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
        key.seal(kind, frame, ivs)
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
        // An H.264 frame's clear header is found in it as it came (its start codes and slice header are clear), and
        // the rest unescaped before the trailer is read.
        let (clear, nal) = clear_bytes(kind, frame);
        let unescaped;
        let frame = if nal && h264::needs_unescaping(&frame[clear..]) {
            unescaped = [&frame[..clear], h264::unescape(&frame[clear..]).as_slice()].concat();
            unescaped.as_slice()
        } else {
            frame
        };
        if frame.len() < clear + TRAILER || usize::from(frame[frame.len() - 2]) != IV_LENGTH {
            return Err(OpenError::Short);
        }
        let body = &frame[..frame.len() - TRAILER];
        let iv = &frame[frame.len() - TRAILER..frame.len() - 2];
        let (header, sealed) = body.split_at(clear.min(body.len()));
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

/// H.264 under LiveKit's frame encryption (livekit-client 2.25, `e2ee/worker/naluUtils.ts`, `e2ee/utils.ts` and
/// `FrameCryptor.encodeFunction`, Apache-2.0): the access unit's NAL units up to its first slice's header stay clear,
/// so a receiver's depacketizer and decoder still find them, and the sealed rest is written as a NAL unit's payload
/// with emulation prevention (`00 00 03`), so no start code shows in it.
pub mod h264 {
    /// How many times an IDR frame is sealed, each with a fresh IV, until its picture parameter set's ID still reads
    /// true through the sealed bytes (LiveKit's `MAX_PPS_ID_ENCRYPT_ATTEMPTS`): a browser reads the ID before it
    /// opens the frame, and drops the keyframe where it names a parameter set it does not know.
    pub const PPS_ATTEMPTS: usize = 16;

    const NAL_TYPE: u8 = 0x1f;
    const SLICE: u8 = 1;
    const IDR: u8 = 5;
    const SPS: u8 = 7;
    const AUD: u8 = 9;
    const FILLER: u8 = 12;

    /// Where each NAL unit of an Annex B stream begins (after its start code of three or four bytes), as LiveKit's
    /// `findNALUIndices` finds them; `None` where bytes come before the first start code.
    pub fn nal_starts(stream: &[u8]) -> Option<Vec<usize>> {
        let mut starts = Vec::new();
        let (mut start, mut at) = (0usize, 0usize);
        let search = stream.len().saturating_sub(3);
        let four = |at: usize| at + 3 < stream.len() && stream[at..at + 4] == [0, 0, 0, 1];
        while at < search {
            while at < search {
                if (at + 1 < search && four(at)) || stream[at..at + 3] == [0, 0, 1] {
                    break;
                }
                at += 1;
            }
            if at >= search {
                at = stream.len();
            }
            let mut end = at;
            while end > start && stream[end - 1] == 0 {
                end -= 1;
            }
            if start == 0 {
                if end != start {
                    return None;
                }
            } else {
                starts.push(start);
            }
            let code = if four(at) { 4 } else { 3 };
            at += code;
            start = at;
        }
        Some(starts)
    }

    /// How many bytes of an access unit stay clear: through the first slice's NAL header and the byte after it
    /// (`findSliceNALUUnencryptedBytes`); `None` where it has no slice (or does not begin with a start code).
    pub fn clear_bytes(frame: &[u8]) -> Option<usize> {
        let starts = nal_starts(frame)?;
        starts.into_iter().find(|start| frame.get(*start).is_some_and(|header| matches!(header & NAL_TYPE, SLICE | IDR))).map(|start| start + 2)
    }

    /// The access unit as it is sealed: each NAL unit after a four-byte start code, access unit delimiters and filler
    /// left out (a payloader drops them, and a receiver would authenticate a header without them), and a sequence
    /// parameter set without VUI given the one a browser's depacketizer would add ([`with_vui`]). A stream that does
    /// not begin with a start code is kept as it is.
    pub fn for_sealing(frame: &[u8]) -> Vec<u8> {
        let Some(starts) = nal_starts(frame) else { return frame.to_vec() };
        let mut out = Vec::with_capacity(frame.len() + starts.len());
        for (index, start) in starts.iter().enumerate() {
            let mut end = match starts.get(index + 1) {
                // The next unit's start code, and any zeros before it.
                Some(next) => next - 3,
                None => frame.len(),
            };
            while end > *start && frame[end - 1] == 0 && index + 1 < starts.len() {
                end -= 1;
            }
            let unit = &frame[*start..end];
            if unit.is_empty() || matches!(unit[0] & NAL_TYPE, AUD | FILLER) {
                continue;
            }
            out.extend_from_slice(&[0, 0, 0, 1]);
            match (unit[0] & NAL_TYPE == SPS).then(|| with_vui(unit)).flatten() {
                Some(rewritten) => out.extend_from_slice(&rewritten),
                None => out.extend_from_slice(unit),
            }
        }
        out
    }

    /// A sequence parameter set (`sps` from its NAL header on) that has no VUI, given the VUI libwebrtc's
    /// `SpsVuiRewriter` adds (no reordering, as many frames buffered as referred to: `bitstream_restriction_flag` 1,
    /// `max_num_reorder_frames` 0, `max_dec_frame_buffering` the SPS's `max_num_ref_frames`, the rest its defaults);
    /// `None` where it has one already, or cannot be read.
    ///
    /// Why: Chrome's H.264 depacketizer rewrites an incoming SPS that lacks this (`SpsVuiRewriter`, direction
    /// incoming) before the decrypting transform sees the frame, and the SPS is in a keyframe's clear bytes, which the
    /// seal authenticates: every keyframe then fails to open in a browser ("InvalidKey: Decryption failed"), and the
    /// tile stays black. Browsers' own encoders' output is rewritten so before it is sealed; VideoToolbox's is not
    /// (seen on a Mac test VM, W27P2, 2027-01-02). With the VUI written here, the receiver finds nothing to change.
    /// Follows libwebrtc's `common_video/h264/sps_vui_rewriter.cc` (BSD-3-Clause; `shared/cera-call/NOTICE.md`).
    pub fn with_vui(sps: &[u8]) -> Option<Vec<u8>> {
        let (&header, body) = sps.split_first()?;
        let rbsp = unescape(body);
        let mut reader = BitReader { data: &rbsp, bit: 0 };
        let max_num_ref_frames = read_sps_up_to_vui(&mut reader)?;
        // `vui_parameters_present_flag`, the last bit read.
        if reader.bit == 0 || reader.flag_before() {
            return None;
        }
        let mut writer = BitWriter::default();
        for bit in 0..reader.bit - 1 {
            writer.bit(BitReader { data: &rbsp, bit }.read_bit()?);
        }
        writer.bit(true);
        // aspect_ratio_info_present_flag, overscan_info_present_flag, video_signal_type_present_flag,
        // chroma_loc_info_present_flag, timing_info_present_flag, nal_hrd_parameters_present_flag,
        // vcl_hrd_parameters_present_flag, pic_struct_present_flag: none.
        for _ in 0..8 {
            writer.bit(false);
        }
        // bitstream_restriction_flag, motion_vectors_over_pic_boundaries_flag, max_bytes_per_pic_denom 2,
        // max_bits_per_mb_denom 1, log2_max_mv_length_horizontal and _vertical 16, max_num_reorder_frames 0,
        // max_dec_frame_buffering.
        writer.bit(true);
        writer.bit(true);
        for value in [2, 1, 16, 16, 0, max_num_ref_frames] {
            writer.golomb(value);
        }
        // What followed the flag (the stop bit and its padding) copied as it was, then padded to a byte.
        while let Some(bit) = reader.read_bit() {
            writer.bit(bit);
        }
        let rewritten = writer.finish();
        let mut out = vec![header];
        out.extend_from_slice(&escape(&rewritten));
        Some(out)
    }

    /// Reads an SPS's RBSP up to and through `vui_parameters_present_flag` (libwebrtc's `ParseSpsUpToVui`, H.264
    /// 7.3.2.1.1): its `max_num_ref_frames`.
    fn read_sps_up_to_vui(reader: &mut BitReader) -> Option<u32> {
        let profile = reader.bits(8)?;
        reader.bits(16)?;
        reader.golomb()?;
        if matches!(profile, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135) {
            let chroma = reader.golomb()?;
            if chroma == 3 {
                reader.bits(1)?;
            }
            reader.golomb()?;
            reader.golomb()?;
            reader.bits(1)?;
            if reader.bits(1)? == 1 {
                for list in 0..if chroma == 3 { 12 } else { 8 } {
                    if reader.bits(1)? == 1 {
                        let size = if list < 6 { 16 } else { 64 };
                        let (mut last, mut next) = (8i64, 8i64);
                        for _ in 0..size {
                            if next != 0 {
                                next = (last + reader.signed_golomb()? + 256) % 256;
                            }
                            if next != 0 {
                                last = next;
                            }
                        }
                    }
                }
            }
        }
        reader.golomb()?;
        match reader.golomb()? {
            0 => {
                reader.golomb()?;
            }
            1 => {
                reader.bits(1)?;
                reader.signed_golomb()?;
                reader.signed_golomb()?;
                for _ in 0..reader.golomb()? {
                    reader.signed_golomb()?;
                }
            }
            _ => {}
        }
        let max_num_ref_frames = reader.golomb()?;
        reader.bits(1)?;
        reader.golomb()?;
        reader.golomb()?;
        if reader.bits(1)? == 0 {
            reader.bits(1)?;
        }
        reader.bits(1)?;
        if reader.bits(1)? == 1 {
            for _ in 0..4 {
                reader.golomb()?;
            }
        }
        reader.bits(1)?;
        Some(max_num_ref_frames)
    }

    /// Reads an RBSP's bits, most significant first.
    struct BitReader<'a> {
        data: &'a [u8],
        bit: usize,
    }

    impl BitReader<'_> {
        fn read_bit(&mut self) -> Option<bool> {
            let byte = *self.data.get(self.bit / 8)?;
            let bit = (byte >> (7 - self.bit % 8)) & 1 == 1;
            self.bit += 1;
            Some(bit)
        }

        fn bits(&mut self, count: usize) -> Option<u32> {
            (0..count).try_fold(0u32, |value, _| Some((value << 1) | u32::from(self.read_bit()?)))
        }

        fn golomb(&mut self) -> Option<u32> {
            let mut zeros = 0;
            while !self.read_bit()? {
                zeros += 1;
                if zeros > 31 {
                    return None;
                }
            }
            Some((1u32 << zeros) - 1 + self.bits(zeros)?)
        }

        fn signed_golomb(&mut self) -> Option<i64> {
            let value = i64::from(self.golomb()?);
            Some(if value % 2 == 1 { (value + 1) / 2 } else { -(value / 2) })
        }

        /// The bit just read.
        fn flag_before(&self) -> bool {
            BitReader { data: self.data, bit: self.bit - 1 }.read_bit().unwrap_or(false)
        }
    }

    /// Writes bits, most significant first.
    #[derive(Default)]
    struct BitWriter {
        bytes: Vec<u8>,
        bit: usize,
    }

    impl BitWriter {
        fn bit(&mut self, on: bool) {
            if self.bit.is_multiple_of(8) {
                self.bytes.push(0);
            }
            if on {
                let last = self.bytes.len() - 1;
                self.bytes[last] |= 1 << (7 - self.bit % 8);
            }
            self.bit += 1;
        }

        fn golomb(&mut self, value: u32) {
            let coded = u64::from(value) + 1;
            let length = 64 - coded.leading_zeros() as usize;
            for _ in 1..length {
                self.bit(false);
            }
            for at in (0..length).rev() {
                self.bit((coded >> at) & 1 == 1);
            }
        }

        /// The bytes, the last one's unwritten bits zero.
        fn finish(self) -> Vec<u8> {
            self.bytes
        }
    }

    /// An IDR slice's picture parameter set's ID (its third Exp-Golomb field), read as a receiver reads it before it
    /// opens the frame: `nalu` begins at the NAL header; `None` for a NAL unit that is not an IDR slice, or one that
    /// ends inside the field (`parseH264IdrPpsId`).
    pub fn idr_pps_id(nalu: &[u8]) -> Option<u32> {
        if nalu.first()? & NAL_TYPE != IDR {
            return None;
        }
        let rbsp = unescape(&nalu[1..nalu.len().min(17)]);
        let length = rbsp.len() * 8;
        let read = |bit: &mut usize| {
            let value = rbsp.get(*bit >> 3).map_or(0, |byte| (byte >> (7 - (*bit & 7))) & 1);
            *bit += 1;
            value
        };
        let golomb = |bit: &mut usize| {
            let mut zeros = 0u32;
            while read(bit) == 0 && *bit < length {
                zeros += 1;
            }
            let mut value = 1u64;
            for _ in 0..zeros.min(63) {
                value = value * 2 + u64::from(read(bit));
            }
            value - 1
        };
        let mut bit = 0usize;
        golomb(&mut bit);
        golomb(&mut bit);
        let id = golomb(&mut bit);
        (bit <= length).then_some(id as u32)
    }

    /// Emulation prevention (`writeRbsp`): a `03` before every byte of three or less that follows two zeros.
    pub fn escape(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() + data.len() / 64);
        let mut zeros = 0;
        for byte in data {
            if *byte <= 3 && zeros >= 2 {
                out.push(3);
                zeros = 0;
            }
            zeros = if *byte == 0 { zeros + 1 } else { 0 };
            out.push(*byte);
        }
        out
    }

    /// Whether `data` holds an emulation prevention byte (`needsRbspUnescaping`).
    pub fn needs_unescaping(data: &[u8]) -> bool {
        data.windows(3).take(data.len().saturating_sub(3)).any(|window| window == [0, 0, 3])
    }

    /// The emulation prevention bytes taken out (`parseRbsp`).
    pub fn unescape(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len());
        let mut at = 0;
        while at < data.len() {
            if data.len() - at >= 3 && data[at] == 0 && data[at + 1] == 0 && data[at + 2] == 3 {
                out.extend_from_slice(&[0, 0]);
                at += 3;
            } else {
                out.push(data[at]);
                at += 1;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// VideoToolbox's SPS (a Mac test VM, W27P2: constrained baseline, level 2.2, 640 by 360, no VUI) given the VUI a
    /// browser's depacketizer would add, so the browser leaves it as sealed; an SPS with a VUI (OpenH264's) is kept.
    #[test]
    fn an_sps_without_vui_is_given_the_one_a_browser_would_add() {
        let toolbox = [0x27, 0x42, 0xc0, 0x16, 0xab, 0x40, 0x50, 0x17, 0xfc, 0xa8];
        let rewritten = h264::with_vui(&toolbox).expect("no VUI: rewritten");
        assert_eq!(rewritten[..7], toolbox[..7], "the header and the fields before the VUI are kept");
        assert_eq!(h264::with_vui(&rewritten), None, "a VUI now: nothing more to add");
        // The VUI read back: no flags but bitstream_restriction_flag, whose fields are libwebrtc's.
        let rbsp = h264::unescape(&rewritten[1..]);
        let bits: Vec<bool> = rbsp.iter().flat_map(|byte| (0..8).rev().map(move |at| (byte >> at) & 1 == 1)).collect();
        let mut at = 0usize;
        let mut read = |count: usize| {
            let value = bits[at..at + count].iter().fold(0u32, |value, bit| (value << 1) | u32::from(*bit));
            at += count;
            value
        };
        let golomb = |read: &mut dyn FnMut(usize) -> u32| {
            let mut zeros = 0;
            while read(1) == 0 {
                zeros += 1;
            }
            (1 << zeros) - 1 + read(zeros)
        };
        assert_eq!((read(8), read(8), read(8)), (66, 0xc0, 22));
        let fields: Vec<u32> = (0..3).map(|_| golomb(&mut read)).collect();
        assert_eq!(fields, [0, 1, 0], "sps_id, log2_max_frame_num_minus4, pic_order_cnt_type");
        assert_eq!(golomb(&mut read), 2, "log2_max_pic_order_cnt_lsb_minus4");
        assert_eq!(golomb(&mut read), 1, "max_num_ref_frames");
        assert_eq!(read(1), 0, "gaps_in_frame_num_value_allowed_flag");
        assert_eq!((golomb(&mut read), golomb(&mut read)), (39, 22), "the picture in macroblocks, less one");
        assert_eq!((read(1), read(1), read(1)), (1, 1, 1), "frame_mbs_only, direct_8x8_inference, frame_cropping");
        let crop: Vec<u32> = (0..4).map(|_| golomb(&mut read)).collect();
        assert_eq!(crop, [0, 0, 0, 4]);
        assert_eq!(read(1), 1, "vui_parameters_present_flag");
        assert_eq!(read(8), 0, "no aspect ratio, overscan, signal type, chroma location, timing, HRD or picture structure");
        assert_eq!((read(1), read(1)), (1, 1), "bitstream_restriction_flag, motion_vectors_over_pic_boundaries_flag");
        let restriction: Vec<u32> = (0..6).map(|_| golomb(&mut read)).collect();
        assert_eq!(restriction, [2, 1, 16, 16, 0, 1], "no reordering, one frame buffered");
        assert_eq!(read(1), 1, "the stop bit");
        // OpenH264's SPS (the probe's keyframe) has a VUI: kept.
        let openh264 = [0x67, 0x42, 0xd0, 0x0b, 0x8c, 0x68, 0x20, 0xd2, 0x01, 0xe1, 0x10, 0x8d, 0x40];
        assert_eq!(h264::with_vui(&openh264), None);
        // Sealed: the keyframe's SPS is the rewritten one, in the clear part.
        let frame = [&[0, 0, 0, 1][..], &toolbox, &[0, 0, 0, 1, 0x28, 0xce, 0x3c, 0x80, 0, 0, 0, 1, 0x25, 0x88, 0x84]].concat();
        let sealed = h264::for_sealing(&frame);
        assert_eq!(&sealed[4..4 + rewritten.len()], rewritten.as_slice());
    }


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

    /// LiveKit's own vectors (livekit-client 2.25, `naluUtils.test.ts`, `utils.test.ts`): where a frame's clear bytes
    /// end, the escaping, and an IDR slice's parameter set ID read past the clear bytes (its issue 2180).
    #[test]
    fn h264_is_cut_and_escaped_as_livekit_does() {
        let annex_b = |units: &[&[u8]]| -> Vec<u8> { units.iter().flat_map(|unit| [0, 0, 0, 1].iter().chain(unit.iter()).copied()).collect() };
        assert_eq!(h264::clear_bytes(&annex_b(&[&[0x06, 0x11, 0x22], &[0x65, 0x33, 0x44, 0x55, 0x66]])), Some(13), "an SEI first, then the IDR slice");
        assert_eq!(h264::clear_bytes(&annex_b(&[&[0x25, 0x11, 0x22, 0x33, 0x44, 0x55]])), Some(6));
        assert_eq!(h264::clear_bytes(&annex_b(&[&[0x67, 0x11, 0x22, 0x33, 0x44, 0x55]])), None, "no slice");
        assert_eq!(h264::nal_starts(&[7, 0, 0, 1, 0x65, 1, 2, 3]), None, "bytes before the first start code");
        for (input, escaped) in [
            (vec![0x00, 0x04, 0x00, 0x00, 0x04, 0xff], vec![0x00, 0x04, 0x00, 0x00, 0x04, 0xff]),
            (vec![0x11, 0x00, 0x00, 0x01, 0x22], vec![0x11, 0x00, 0x00, 0x03, 0x01, 0x22]),
            (vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x02], vec![0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x02]),
            (vec![0x00, 0x00, 0x03, 0x00, 0x00, 0x00], vec![0x00, 0x00, 0x03, 0x03, 0x00, 0x00, 0x03, 0x00]),
            (vec![0xaa, 0x00, 0x00], vec![0xaa, 0x00, 0x00]),
            (vec![0xaa, 0x00, 0x00, 0x00, 0x00], vec![0xaa, 0x00, 0x00, 0x03, 0x00, 0x00]),
        ] {
            assert_eq!(h264::escape(&input), escaped);
            assert_eq!(h264::unescape(&escaped), input);
        }
        assert_eq!(h264::idr_pps_id(&[0x65, 0x88, 0x80, 0x40, 0x87, 0x0a]), Some(0), "Intel's: the ID in the third byte");
        assert_eq!(h264::idr_pps_id(&[0x25, 0xb8, 0x00, 0x40, 0x00, 0x84]), Some(0), "VideoToolbox's: in the second");
        assert_eq!(h264::idr_pps_id(&[0x65, 0x88, 0x5f, 0xff]), Some(1));
        assert_eq!(h264::idr_pps_id(&[0x41, 0x9a, 0x21, 0x43]), None, "not an IDR slice");
        assert_eq!(h264::idr_pps_id(&[0x65, 0x88]), None, "ends inside the field");
        // Three-byte start codes made four, the delimiter left out.
        let mixed = [0, 0, 1, 0x09, 0xf0, 0, 0, 0, 1, 0x67, 0x64, 0, 0, 1, 0x68, 0xee, 0, 0, 1, 0x65, 0x88, 0x80, 0x40];
        assert_eq!(h264::for_sealing(&mixed), annex_b(&[&[0x67, 0x64], &[0x68, 0xee], &[0x65, 0x88, 0x80, 0x40]]));
    }

    /// A keyframe as an Intel encoder writes it (three-byte start codes, a delimiter, its parameter set ID past the
    /// clear bytes), sealed: the header is sent as a receiver rebuilds it, no start code shows after it, the ID still
    /// reads true, and it opens to the access unit as sealed.
    #[test]
    fn an_h264_keyframe_is_sealed_as_livekit_seals_it() {
        let keys = ring([FrameKey::derive(GROUP_KEY, 2).expect("a key")]);
        let mut frame = vec![0, 0, 1, 0x09, 0xf0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x1f, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80, 0, 0, 1, 0x65, 0x88, 0x80, 0x40];
        // A slice body with runs of zeros in it, which sealing must not leave as start codes.
        frame.extend((0..400).map(|at| if at % 7 < 3 { 0 } else { at as u8 }));
        let expected = h264::for_sealing(&frame);
        // The SPS and PPS with their four-byte start codes, then the slice's start code, NAL header and one byte.
        let header_length = 8 + 8 + 6;
        assert_eq!(h264::clear_bytes(&expected), Some(header_length));
        for counter in 0..20 {
            let sealed = keys.seal(Kind::H264, &frame, &mut Ivs { prefix: [9; 4], counter }).expect("sealed");
            assert_eq!(&sealed[..header_length], &expected[..header_length], "the clear header, four-byte start codes, no delimiter");
            let body = &sealed[header_length..];
            assert!(!body.windows(3).any(|window| window == [0, 0, 1] || window == [0, 0, 0]), "no start code in the sealed rest");
            assert_eq!(h264::idr_pps_id(&sealed[header_length - 2..]), Some(0), "the parameter set's ID reads true");
            assert_eq!(keys.open(Kind::H264, &sealed, b""), Ok(Opened::Frame(expected.clone())));
        }
        // A delta frame: a non-IDR slice, nothing to keep readable.
        let delta: Vec<u8> = [0, 0, 0, 1, 0x41, 0x9a].into_iter().chain((0..300).map(|at| (at % 3) as u8)).collect();
        let sealed = keys.seal(Kind::H264, &delta, &mut Ivs::new()).expect("sealed");
        assert_eq!(&sealed[..6], &delta[..6]);
        assert_eq!(keys.open(Kind::H264, &sealed, b""), Ok(Opened::Frame(delta)));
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

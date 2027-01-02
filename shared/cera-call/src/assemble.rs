//! A remote video track's RTP packets put back together into its encoded frames, and each frame opened with the
//! meeting's keys before anything decodes it (the receiving hook of LiveKit's frame encryption).
//!
//! The frames are rebuilt by webrtc-rs's sample builder, as Vox Nubis's `VideoReceiver` rebuilds them: in sequence
//! order, packets that came out of order put back, and a frame missing a packet never handed on (its loss is told
//! with the next frame, `after_loss`). MN1's try joined a frame's packets by timestamp as they came, so a frame with a
//! packet lost or late was opened broken and counted as one that failed to open; that was the 14 failures in its two
//! minutes (docs/design/meet-native-spike.md, "MN1").

use std::time::Instant;

use bytes::Bytes;
use rtc::media::io::sample_builder::SampleBuilder;

use crate::codecs::{VideoCodec, VideoDepacketizer};
use crate::frames::{Kind, KeyRing, OpenError, Opened};

/// Packets a frame may arrive late by before the builder gives it up (Vox Nubis's `VideoReceiver`'s).
const MAX_LATE: u16 = 128;

/// One frame of a remote video track, opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceivedFrame {
    pub codec: VideoCodec,
    /// The encoded frame, as its sender's encoder made it, for a decoder.
    pub data: Bytes,
    /// Whether it decodes on its own (told from the opened bytes).
    pub keyframe: bool,
    /// Whether a frame was lost before this one: what follows a loss may refer to a picture the decoder lacks, so it
    /// waits for a keyframe (Vox Nubis's `VideoReceiver` does so) and the sender is asked for one.
    pub after_loss: bool,
}

/// What became of a frame the builder put together.
#[derive(Debug, PartialEq, Eq)]
pub enum Assembled {
    Frame(ReceivedFrame),
    /// A frame the media server put in, dropped.
    ServerFrame,
    /// A frame that did not open; the next frame is told it follows a loss.
    NotOpened(OpenError),
}

/// The kind of frame encryption a codec's frames carry; `None` where the room neither sends nor opens the codec (AV1,
/// which LiveKit's encryption refuses).
pub fn kind(codec: VideoCodec) -> Option<Kind> {
    match codec {
        VideoCodec::Vp8 => Some(Kind::Vp8),
        VideoCodec::Vp9 => Some(Kind::Vp9),
        VideoCodec::H264 => Some(Kind::H264),
        VideoCodec::Av1 => None,
    }
}

/// One remote video track of one codec.
pub struct Assembler {
    codec: VideoCodec,
    kind: Kind,
    builder: SampleBuilder<VideoDepacketizer>,
    /// A frame was lost or did not open since the last frame handed on.
    lost: bool,
}

impl Assembler {
    /// An assembler for `codec`; `None` for a codec the room does not open (AV1).
    pub fn new(codec: VideoCodec) -> Option<Self> {
        Some(Self { codec, kind: kind(codec)?, builder: SampleBuilder::new(MAX_LATE, VideoDepacketizer::new(codec), 90_000), lost: false })
    }

    pub fn codec(&self) -> VideoCodec {
        self.codec
    }

    /// An RTP packet of the track; the frames it completes, opened with `keys`.
    pub fn push(&mut self, packet: rtc::rtp::Packet, keys: &KeyRing, sif_trailer: &[u8]) -> Vec<Assembled> {
        let now = Instant::now();
        self.builder.push(now, packet);
        let mut out = Vec::new();
        while let Some(sample) = self.builder.pop(now) {
            // Padding packets (a sender keeping its rate up) are dropped too, and lose nothing.
            if sample.prev_dropped_packets > sample.prev_padding_packets {
                self.lost = true;
            }
            match keys.open(self.kind, &sample.data, sif_trailer) {
                Ok(Opened::Frame(frame)) => {
                    let keyframe = self.codec.is_keyframe(&frame);
                    let after_loss = std::mem::take(&mut self.lost);
                    out.push(Assembled::Frame(ReceivedFrame { codec: self.codec, data: Bytes::from(frame), keyframe, after_loss }));
                }
                Ok(Opened::ServerFrame) => out.push(Assembled::ServerFrame),
                Err(why) => {
                    self.lost = true;
                    out.push(Assembled::NotOpened(why));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::{FrameKey, Ivs};
    use rtc::rtp::packetizer::Payloader as _;

    const GROUP_KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

    /// A stream of VP8 frames sealed and packetized as a sender sends them: a keyframe, then delta frames, each
    /// several packets.
    struct Sender {
        keys: KeyRing,
        ivs: Ivs,
        payloader: rtc::rtp::codec::vp8::Vp8Payloader,
        sequence: u16,
        timestamp: u32,
    }

    impl Sender {
        fn new(keys: KeyRing) -> Self {
            Self { keys, ivs: Ivs::new(), payloader: rtc::rtp::codec::vp8::Vp8Payloader::default(), sequence: 65_530, timestamp: 1000 }
        }

        fn frame(index: u8) -> Vec<u8> {
            // VP8's frame tag: bit 0 clear on a keyframe.
            let tag = if index == 0 { 0x10 } else { 0x11 };
            std::iter::once(tag).chain((0..2500).map(|at| (at as u8).wrapping_add(index))).collect()
        }

        fn packets(&mut self, index: u8) -> Vec<rtc::rtp::Packet> {
            let sealed = self.keys.seal(Kind::Vp8, &Self::frame(index), &mut self.ivs).expect("sealed");
            let payloads = self.payloader.payload(1000, &Bytes::from(sealed)).expect("packetized");
            let count = payloads.len();
            self.timestamp = self.timestamp.wrapping_add(3000);
            payloads
                .into_iter()
                .enumerate()
                .map(|(at, payload)| {
                    let header = rtc::rtp::header::Header {
                        version: 2,
                        marker: at + 1 == count,
                        payload_type: 96,
                        sequence_number: self.sequence,
                        timestamp: self.timestamp,
                        ssrc: 7,
                        ..Default::default()
                    };
                    self.sequence = self.sequence.wrapping_add(1);
                    rtc::rtp::Packet { header, payload }
                })
                .collect()
        }
    }

    fn keys() -> KeyRing {
        let keys = KeyRing::new();
        keys.install(FrameKey::derive(GROUP_KEY, 2).expect("a key"));
        keys
    }

    fn frames(out: Vec<Assembled>) -> Vec<ReceivedFrame> {
        out.into_iter()
            .map(|assembled| match assembled {
                Assembled::Frame(frame) => frame,
                other => panic!("not a frame: {other:?}"),
            })
            .collect()
    }

    /// Packets out of order (after the first frame, which starts the stream), across the sequence number's wrap: every
    /// frame opens, in order, none told lost.
    #[test]
    fn frames_are_rebuilt_in_order_and_open() {
        let mut sender = Sender::new(keys());
        let mut assembler = Assembler::new(VideoCodec::Vp8).expect("VP8");
        let receiver = keys();
        let mut got = Vec::new();
        for index in 0..6 {
            let mut packets = sender.packets(index);
            assert!(packets.len() >= 3, "a frame of several packets");
            if index > 0 {
                packets.swap(0, 1);
                packets.reverse();
            }
            for packet in packets {
                got.extend(frames(assembler.push(packet, &receiver, b"")));
            }
        }
        // The builder hands a frame on once the next one begins: the last waits.
        assert_eq!(got.len(), 5);
        for (index, frame) in got.iter().enumerate() {
            assert_eq!(frame.data.as_ref(), Sender::frame(index as u8).as_slice());
            assert_eq!(frame.keyframe, index == 0);
            assert!(!frame.after_loss);
        }
    }

    /// A packet lost in the middle of a frame: that frame is never opened broken (MN1's try counted such a frame as
    /// one that failed to open), and the next frame comes told it follows a loss, once the builder has given the
    /// missing packet up (it waits for a late or resent one).
    #[test]
    fn a_frame_missing_a_packet_is_lost_not_failed() {
        let mut sender = Sender::new(keys());
        let mut assembler = Assembler::new(VideoCodec::Vp8).expect("VP8");
        let receiver = keys();
        let mut got = Vec::new();
        for index in 0..80 {
            let mut packets = sender.packets(index);
            if index == 2 {
                packets.remove(1);
            }
            for packet in packets {
                for assembled in assembler.push(packet, &receiver, b"") {
                    match assembled {
                        Assembled::Frame(frame) => got.push(frame),
                        other => panic!("only frames, never a broken one: {other:?}"),
                    }
                }
            }
        }
        let indices: Vec<u8> = got.iter().map(|frame| frame.data[1]).collect();
        assert_eq!(&indices[..3], &[0, 1, 3], "frame 2 is gone");
        assert!(indices[2..].windows(2).all(|pair| pair[1] == pair[0] + 1), "the rest in order: {indices:?}");
        let lost: Vec<u8> = got.iter().filter(|frame| frame.after_loss).map(|frame| frame.data[1]).collect();
        assert_eq!(lost, vec![3], "the frame after the loss is told");
    }

    /// A frame under a key this side does not hold yet is told as such, and the next frame follows a loss.
    #[test]
    fn a_frame_before_its_key_is_told_apart() {
        let early = KeyRing::new();
        early.install(FrameKey::derive(GROUP_KEY, 3).expect("a key"));
        let mut sender = Sender::new(early);
        let mut assembler = Assembler::new(VideoCodec::Vp8).expect("VP8");
        let receiver = keys();
        let mut out = Vec::new();
        for index in 0..3 {
            for packet in sender.packets(index) {
                out.extend(assembler.push(packet, &receiver, b""));
            }
        }
        assert_eq!(out, vec![Assembled::NotOpened(OpenError::NoKey(3)), Assembled::NotOpened(OpenError::NoKey(3))]);
        receiver.install(FrameKey::derive(GROUP_KEY, 3).expect("a key"));
        for packet in sender.packets(3) {
            out.extend(assembler.push(packet, &receiver, b""));
        }
        match out.last() {
            Some(Assembled::Frame(frame)) => assert!(frame.after_loss),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn av1_is_never_opened() {
        assert!(Assembler::new(VideoCodec::Vp9).is_some());
        assert!(Assembler::new(VideoCodec::H264).is_some());
        assert!(Assembler::new(VideoCodec::Av1).is_none(), "LiveKit's encryption refuses AV1");
    }

    /// An H.264 keyframe as an encoder writes it (a delimiter, three-byte start codes), sealed, put in RTP by
    /// webrtc-rs's payloader (the parameter sets in a STAP-A, the slice in fragments), and rebuilt and opened here: the
    /// access unit as sealed, a keyframe.
    #[test]
    fn a_sealed_h264_keyframe_goes_through_rtp_and_opens() {
        let keys = KeyRing::new();
        keys.install(FrameKey::derive(GROUP_KEY, 1).expect("a key"));
        let mut frame = vec![0, 0, 1, 0x09, 0xf0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x1f, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80, 0, 0, 1, 0x65, 0x88, 0x80, 0x40];
        frame.extend((0..3000).map(|at| if at % 5 < 2 { 0 } else { at as u8 }));
        let sealed = keys.seal(Kind::H264, &frame, &mut Ivs::new()).expect("sealed");
        let mut payloader = rtc::rtp::codec::h264::H264Payloader::default();
        let payloads = payloader.payload(1200, &Bytes::from(sealed)).expect("packetized");
        assert!(payloads.len() > 3);
        let mut assembler = Assembler::new(VideoCodec::H264).expect("H.264 opens");
        let mut out = Vec::new();
        let count = payloads.len();
        for (index, payload) in payloads.into_iter().enumerate() {
            let header = rtc::rtp::header::Header { version: 2, marker: index + 1 == count, payload_type: 102, sequence_number: 100 + index as u16, timestamp: 9000, ssrc: 7, ..Default::default() };
            out.extend(assembler.push(rtc::rtp::Packet { header, payload }, &keys, b""));
        }
        // The builder hands a frame on once the next frame's first packet shows its end.
        let header = rtc::rtp::header::Header { version: 2, marker: true, payload_type: 102, sequence_number: 100 + count as u16, timestamp: 12000, ssrc: 7, ..Default::default() };
        out.extend(assembler.push(rtc::rtp::Packet { header, payload: Bytes::from_static(&[0x41, 0x9a, 0x00]) }, &keys, b""));
        match out.first() {
            Some(Assembled::Frame(opened)) => {
                assert_eq!(opened.data.as_ref(), crate::frames::h264::for_sealing(&frame).as_slice());
                assert!(opened.keyframe);
            }
            other => panic!("{other:?}"),
        }
    }
}

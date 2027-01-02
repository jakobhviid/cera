//! Meet's video on the Mac (ARCHITECTURE.md, "Proton Meet natively", the Mac's encoders and decoders): the platform's
//! encoders and decoders, VideoToolbox's, behind `cera-call`'s factories, chosen by a probe as GNOME's are.
//!
//! Adapted from Vox Nubis's `shared/vox-bridge/src/video.rs` (MIT, Jakob Hviid; `shared/cera-call/NOTICE.md`), with
//! VP9 decoding added (D-0141: "VP9 is decoded on the GPU where the probe finds it works").
//!
//! **What is whose.** Swift makes VideoToolbox's sessions and runs them ([`PlatformVideo`], [`PlatformEncoder`],
//! [`PlatformDecoder`], `mac/Core/Meet/VideoToolboxCoders.swift`); everything else is here or in `cera-call`: which
//! codecs to try, the probe's checks (`cera_call::video::probe`, the same test pictures and keyframes as GNOME's),
//! H.264's framing between RTP's Annex B and VideoToolbox's AVCC (`cera_call::codecs::h264`), a VP9 stream's format
//! read from its keyframe (`cera_call::codecs::vp9_format`), the codec plan (`MeetCodecs`), the fallbacks and
//! libvpx's VP8 and VP9, which every Mac has. Pictures cross as I420 in memory both ways, as libvpx's do.
//!
//! **What the Mac offers:** H.264 both ways (on the media engine where the Mac has one, else in software), and VP9
//! decoding on the media engine alone (VideoToolbox's supplemental VP9 decoder; in software VP9 is libvpx's). No VP8
//! (none of Apple's) and no AV1 (Proton's clients cannot read it under end-to-end encryption).
//!
//! **The probe** runs once per process, on a thread of its own, when the first meeting opens its lobby
//! ([`start_probe`]): each codec the platform offers is made in hardware, then in software, and tried; the first that
//! works is the codec's rung. Its table goes to the log, one line a codec and direction. A call waits for it
//! ([`codecs`]), which takes well under a second.

use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};

use cera_call::codecs::{Rung, VideoCodec, h264, vp9_format};
use cera_call::video::{DecoderFactory, EncodedFrame, EncoderFactory, EncoderSettings, I420Frame, Picture, VideoDecode, VideoEncode, VideoError, probe};

/// A video codec, as Swift names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum VideoKind {
    Av1,
    Vp9,
    H264,
    Vp8,
}

impl From<VideoKind> for VideoCodec {
    fn from(kind: VideoKind) -> Self {
        match kind {
            VideoKind::Av1 => VideoCodec::Av1,
            VideoKind::Vp9 => VideoCodec::Vp9,
            VideoKind::H264 => VideoCodec::H264,
            VideoKind::Vp8 => VideoCodec::Vp8,
        }
    }
}

impl From<VideoCodec> for VideoKind {
    fn from(codec: VideoCodec) -> Self {
        match codec {
            VideoCodec::Av1 => VideoKind::Av1,
            VideoCodec::Vp9 => VideoKind::Vp9,
            VideoCodec::H264 => VideoKind::H264,
            VideoCodec::Vp8 => VideoKind::Vp8,
        }
    }
}

/// A picture in I420 (planar YUV 4:2:0, BT.601 limited range): the Y plane, then U and V at half the width and height,
/// rows packed. Even sizes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VideoPicture {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// One encoded frame from the platform's encoder: for H.264, AVCC (each NAL unit after its length in four bytes), with
/// the stream's parameter sets (SPS, PPS) on a keyframe; for another codec, the frame as RTP carries it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EncodedSample {
    pub data: Vec<u8>,
    pub keyframe: bool,
    pub parameter_sets: Vec<Vec<u8>>,
}

/// What a frame handed to a platform decoder carries of its stream, read here from the bitstream: for H.264 its
/// parameter sets (SPS, PPS; a keyframe's, empty otherwise, the last ones still holding); for VP9 a keyframe's `vpcC`
/// record and size (empty and zero otherwise).
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct SampleFormat {
    pub parameter_sets: Vec<Vec<u8>>,
    pub width: u32,
    pub height: u32,
}

/// A platform encoder or decoder failed; the reason is for the log.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum VideoFailure {
    #[error("{reason}")]
    Failed { reason: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for VideoFailure {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        VideoFailure::Failed { reason: error.reason }
    }
}

/// One of the platform's encoders, made for one size, bit rate and rate ([`PlatformVideo::make_encoder`]): real time,
/// constant bit rate, no frames held back or reordered, a keyframe at least every two seconds (for H.264, the
/// constrained baseline profile, which every browser decodes). Called from one thread at a time.
#[uniffi::export(with_foreign)]
pub trait PlatformEncoder: Send + Sync {
    /// What encodes, for the log: `VideoToolbox`.
    fn name(&self) -> String;
    /// Whether it encodes on the media engine (VideoToolbox's `UsingHardwareAcceleratedVideoEncoder`).
    fn hardware(&self) -> bool;
    /// Encodes one picture of its size, a keyframe where `keyframe` asks, and gives what came out (usually one frame).
    fn encode(&self, picture: VideoPicture, keyframe: bool) -> Result<Vec<EncodedSample>, VideoFailure>;
    /// Changes the bit rate while it runs; false where it cannot.
    fn set_bitrate(&self, kbps: u32) -> bool;
}

/// One of the platform's decoders ([`PlatformVideo::make_decoder`]). Called from one thread at a time.
#[uniffi::export(with_foreign)]
pub trait PlatformDecoder: Send + Sync {
    fn name(&self) -> String;
    fn hardware(&self) -> bool;
    /// Decodes one frame, synchronously, into the pictures it holds (usually one), as I420. For H.264 the frame is
    /// AVCC; `format` is what it carries of its stream ([`SampleFormat`]).
    fn decode(&self, sample: Vec<u8>, format: SampleFormat) -> Result<Vec<VideoPicture>, VideoFailure>;
}

/// The platform's video: which codecs it may encode and decode, and its encoders and decoders, in hardware or in
/// software, each `None` where it cannot make one.
#[uniffi::export(with_foreign)]
pub trait PlatformVideo: Send + Sync {
    fn encoders(&self) -> Vec<VideoKind>;
    fn decoders(&self) -> Vec<VideoKind>;
    fn make_encoder(&self, codec: VideoKind, width: u32, height: u32, bitrate_kbps: u32, fps: u32, hardware: bool) -> Option<Arc<dyn PlatformEncoder>>;
    fn make_decoder(&self, codec: VideoKind, hardware: bool) -> Option<Arc<dyn PlatformDecoder>>;
}

/// A platform encoder as `cera-call` runs it.
struct Encoder {
    codec: VideoCodec,
    inner: Arc<dyn PlatformEncoder>,
    name: String,
    hardware: bool,
}

impl VideoEncode for Encoder {
    fn codec(&self) -> VideoCodec {
        self.codec
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn hardware(&self) -> bool {
        self.hardware
    }

    fn encode(&mut self, frame: &I420Frame, keyframe: bool) -> Result<Vec<EncodedFrame>, VideoError> {
        let picture = VideoPicture { width: frame.width, height: frame.height, data: frame.data.clone() };
        let samples = self.inner.encode(picture, keyframe).map_err(|error| VideoError::Codec(format!("{}: {error}", self.name)))?;
        samples.into_iter().map(|sample| Ok(EncodedFrame { keyframe: sample.keyframe, data: annex_b(self.codec, sample)? })).collect()
    }

    fn set_bitrate(&mut self, kbps: u32) -> bool {
        self.inner.set_bitrate(kbps)
    }
}

/// An encoded sample as RTP carries it: H.264 from AVCC to Annex B, its parameter sets first on a keyframe.
fn annex_b(codec: VideoCodec, sample: EncodedSample) -> Result<Vec<u8>, VideoError> {
    match codec {
        VideoCodec::H264 => {
            let sets: &[Vec<u8>] = if sample.keyframe { &sample.parameter_sets } else { &[] };
            h264::to_annex_b(&sample.data, 4, sets).ok_or_else(|| VideoError::Codec("an H.264 sample's lengths run past it".to_string()))
        }
        _ => Ok(sample.data),
    }
}

/// A frame as a platform decoder takes it: H.264 from Annex B to AVCC with its parameter sets apart; VP9 as it came,
/// a keyframe's format read from its header.
fn for_platform(codec: VideoCodec, data: &[u8]) -> (Vec<u8>, SampleFormat) {
    match codec {
        VideoCodec::H264 => {
            let (parameter_sets, sample) = h264::to_avcc(data);
            (sample, SampleFormat { parameter_sets, ..SampleFormat::default() })
        }
        VideoCodec::Vp9 => {
            let format = vp9_format(data).map(|format| SampleFormat { parameter_sets: vec![format.vpcc()], width: format.width, height: format.height });
            (data.to_vec(), format.unwrap_or_default())
        }
        _ => (data.to_vec(), SampleFormat::default()),
    }
}

/// A platform decoder as `cera-call` runs it.
struct Decoder {
    codec: VideoCodec,
    inner: Arc<dyn PlatformDecoder>,
    name: String,
    hardware: bool,
}

impl VideoDecode for Decoder {
    fn codec(&self) -> VideoCodec {
        self.codec
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn hardware(&self) -> bool {
        self.hardware
    }

    fn decode(&mut self, data: &[u8]) -> Result<Vec<Picture>, VideoError> {
        let (sample, format) = for_platform(self.codec, data);
        if sample.is_empty() {
            return Ok(Vec::new());
        }
        let pictures = self.inner.decode(sample, format).map_err(|error| VideoError::Codec(format!("{}: {error}", self.name)))?;
        pictures.into_iter().map(|picture| I420Frame::new(picture.width, picture.height, picture.data).map(Picture::I420)).collect()
    }
}

fn encoder(platform: &dyn PlatformVideo, codec: VideoCodec, settings: &EncoderSettings, hardware: bool) -> Option<Box<dyn VideoEncode>> {
    let inner = platform.make_encoder(codec.into(), settings.width, settings.height, settings.bitrate_kbps, settings.fps, hardware)?;
    // A session asked for in hardware that the system made in software is not the hardware rung.
    if hardware && !inner.hardware() {
        return None;
    }
    let (name, hardware) = (inner.name(), inner.hardware());
    Some(Box::new(Encoder { codec, inner, name, hardware }))
}

fn decoder(platform: &dyn PlatformVideo, codec: VideoCodec, hardware: bool) -> Option<Box<dyn VideoDecode>> {
    let inner = platform.make_decoder(codec.into(), hardware)?;
    if hardware && !inner.hardware() {
        return None;
    }
    let (name, hardware) = (inner.name(), inner.hardware());
    Some(Box::new(Decoder { codec, inner, name, hardware }))
}

/// What the probe found: each codec's best rung each way, and its lines for the log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probed {
    pub encoders: Vec<(VideoCodec, Rung)>,
    pub decoders: Vec<(VideoCodec, Rung)>,
    pub lines: Vec<String>,
}

/// Tries each codec the platform offers, in hardware then in software, with the probe's checks; the first rung that
/// works is the codec's. VP8 and VP9 in libvpx are `cera-call`'s own and need no probe.
pub fn run_probe(platform: &dyn PlatformVideo) -> Probed {
    let mut probed = Probed::default();
    let settings = EncoderSettings { width: probe::TEST_WIDTH, height: probe::TEST_HEIGHT, bitrate_kbps: 600, fps: 30 };
    for kind in platform.encoders() {
        let codec = VideoCodec::from(kind);
        let mut tried = Vec::new();
        for rung in [Rung::Hardware, Rung::Software] {
            let outcome = match encoder(platform, codec, &settings, rung == Rung::Hardware) {
                Some(mut made) => probe::check_encoder(made.as_mut()).map(|works| format!("{} ({}): {works}", made.name(), rung_word(rung))),
                None => Err("cannot be made".to_string()),
            };
            match outcome {
                Ok(works) => {
                    probed.encoders.push((codec, rung));
                    tried.push(works);
                    break;
                }
                Err(fails) => tried.push(format!("{}: {fails}", rung_word(rung))),
            }
        }
        probed.lines.push(format!("video: probe: encoding {codec}: {}", tried.join("; ")));
    }
    for kind in platform.decoders() {
        let codec = VideoCodec::from(kind);
        let mut tried = Vec::new();
        for rung in [Rung::Hardware, Rung::Software] {
            let outcome = match decoder(platform, codec, rung == Rung::Hardware) {
                Some(mut made) => probe::check_decoder(made.as_mut()).map(|works| format!("{} ({}): {works}", made.name(), rung_word(rung))),
                None => Err("cannot be made".to_string()),
            };
            match outcome {
                Ok(works) => {
                    probed.decoders.push((codec, rung));
                    tried.push(works);
                    break;
                }
                Err(fails) => tried.push(format!("{}: {fails}", rung_word(rung))),
            }
        }
        probed.lines.push(format!("video: probe: decoding {codec}: {}", tried.join("; ")));
    }
    probed
}

fn rung_word(rung: Rung) -> &'static str {
    match rung {
        Rung::Hardware => "hardware",
        Rung::Software => "software",
    }
}

/// The platform and its probe, once per process.
struct Platform {
    video: Arc<dyn PlatformVideo>,
    /// The probe has been started.
    started: std::sync::atomic::AtomicBool,
    probed: Mutex<Option<Probed>>,
    done: Condvar,
}

static PLATFORM: OnceLock<Platform> = OnceLock::new();

/// Swift hands the platform's video over as the core process starts; the probe waits for the first meeting. Later
/// calls are ignored.
#[uniffi::export]
pub fn set_platform_video(video: Arc<dyn PlatformVideo>) {
    let _ = PLATFORM.set(Platform { video, started: std::sync::atomic::AtomicBool::new(false), probed: Mutex::new(None), done: Condvar::new() });
}

/// Starts the probe on a thread of its own, once per process: a meeting opened its lobby, so a call may follow.
pub(crate) fn start_probe() {
    let Some(platform) = PLATFORM.get() else { return };
    if platform.started.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new().name("cera-video-probe".into()).spawn(|| {
        let Some(platform) = PLATFORM.get() else { return };
        let started = std::time::Instant::now();
        let probed = run_probe(platform.video.as_ref());
        for line in &probed.lines {
            tracing::info!("{line}");
        }
        tracing::info!(ms = started.elapsed().as_millis() as u64, "video: probe done");
        *platform.probed.lock().unwrap_or_else(PoisonError::into_inner) = Some(probed);
        platform.done.notify_all();
    });
    if spawned.is_err() {
        // No thread: libvpx alone.
        *platform.probed.lock().unwrap_or_else(PoisonError::into_inner) = Some(Probed::default());
        platform.done.notify_all();
    }
}

/// The probe's lines, for a check; empty until it is done.
#[uniffi::export]
pub fn video_probe_lines() -> Vec<String> {
    PLATFORM.get().and_then(|platform| platform.probed.lock().ok().and_then(|probed| probed.as_ref().map(|probed| probed.lines.clone()))).unwrap_or_default()
}

/// The platform's factories for a call, once the probe is done (started here where no lobby started it, and waited
/// for); none without a platform, so libvpx alone.
pub(crate) fn codecs() -> cera_meet::media::VideoCodecs {
    let Some(platform) = PLATFORM.get() else { return cera_meet::media::VideoCodecs::default() };
    start_probe();
    let probed = {
        let mut probed = platform.probed.lock().unwrap_or_else(PoisonError::into_inner);
        while probed.is_none() {
            probed = platform.done.wait(probed).unwrap_or_else(PoisonError::into_inner);
        }
        probed.clone().unwrap_or_default()
    };
    factories(Arc::clone(&platform.video), probed)
}

/// The factories for what `probed` found on `platform`.
fn factories(platform: Arc<dyn PlatformVideo>, probed: Probed) -> cera_meet::media::VideoCodecs {
    let (encoding, decoding) = (Arc::clone(&platform), platform);
    let encoders = EncoderFactory::new(probed.encoders, move |codec, rung, settings| encoder(encoding.as_ref(), codec, settings, rung == Rung::Hardware));
    let decoders = DecoderFactory::new(probed.decoders, move |codec, rung| decoder(decoding.as_ref(), codec, rung == Rung::Hardware));
    cera_meet::media::VideoCodecs { encoders: Some(encoders), decoders: Some(decoders) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_call::codecs::MeetCodecs;
    use cera_call::video::{VpxDecoder, VpxEncoder};

    /// libvpx standing in for VideoToolbox: VP8 encoded "in hardware", VP9 encoded in software alone (asked for in
    /// hardware, made in software), VP9 decoded "in hardware" (as the supplemental decoder on a Mac that has it), H.264
    /// refused.
    struct Fake;

    struct FakeEncoder(Mutex<VpxEncoder>, bool);
    struct FakeDecoder(Mutex<VpxDecoder>, bool, Mutex<Vec<SampleFormat>>);

    impl PlatformEncoder for FakeEncoder {
        fn name(&self) -> String {
            "fake".into()
        }
        fn hardware(&self) -> bool {
            self.1
        }
        fn encode(&self, picture: VideoPicture, keyframe: bool) -> Result<Vec<EncodedSample>, VideoFailure> {
            let frame = I420Frame::new(picture.width, picture.height, picture.data).map_err(|error| VideoFailure::Failed { reason: error.to_string() })?;
            let frames = self.0.lock().unwrap().encode(&frame, keyframe).map_err(|error| VideoFailure::Failed { reason: error.to_string() })?;
            Ok(frames.into_iter().map(|frame| EncodedSample { data: frame.data, keyframe: frame.keyframe, parameter_sets: Vec::new() }).collect())
        }
        fn set_bitrate(&self, _kbps: u32) -> bool {
            false
        }
    }

    impl PlatformDecoder for FakeDecoder {
        fn name(&self) -> String {
            "fake".into()
        }
        fn hardware(&self) -> bool {
            self.1
        }
        fn decode(&self, sample: Vec<u8>, format: SampleFormat) -> Result<Vec<VideoPicture>, VideoFailure> {
            self.2.lock().unwrap().push(format);
            let frames = self.0.lock().unwrap().decode(&sample).map_err(|error| VideoFailure::Failed { reason: error.to_string() })?;
            Ok(frames.into_iter().map(|frame| VideoPicture { width: frame.width, height: frame.height, data: frame.data }).collect())
        }
    }

    impl PlatformVideo for Fake {
        fn encoders(&self) -> Vec<VideoKind> {
            vec![VideoKind::H264, VideoKind::Vp8, VideoKind::Vp9]
        }
        fn decoders(&self) -> Vec<VideoKind> {
            vec![VideoKind::Vp9, VideoKind::H264]
        }
        fn make_encoder(&self, codec: VideoKind, width: u32, height: u32, bitrate_kbps: u32, fps: u32, _hardware: bool) -> Option<Arc<dyn PlatformEncoder>> {
            let settings = EncoderSettings { width, height, bitrate_kbps, fps };
            match codec {
                VideoKind::Vp8 => Some(Arc::new(FakeEncoder(Mutex::new(VpxEncoder::new(VideoCodec::Vp8, &settings).ok()?), true))),
                // Asked for in hardware, made in software: not the hardware rung.
                VideoKind::Vp9 => Some(Arc::new(FakeEncoder(Mutex::new(VpxEncoder::new(VideoCodec::Vp9, &settings).ok()?), false))),
                _ => None,
            }
        }
        fn make_decoder(&self, codec: VideoKind, hardware: bool) -> Option<Arc<dyn PlatformDecoder>> {
            match (codec, hardware) {
                (VideoKind::Vp9, true) => Some(Arc::new(FakeDecoder(Mutex::new(VpxDecoder::new(VideoCodec::Vp9).ok()?), true, Mutex::default()))),
                _ => None,
            }
        }
    }

    #[test]
    fn the_probe_takes_the_first_rung_that_works() {
        let probed = run_probe(&Fake);
        assert_eq!(probed.encoders, vec![(VideoCodec::Vp8, Rung::Hardware), (VideoCodec::Vp9, Rung::Software)]);
        assert_eq!(probed.decoders, vec![(VideoCodec::Vp9, Rung::Hardware)]);
        assert!(probed.lines.iter().any(|line| line.starts_with("video: probe: encoding H.264: hardware: cannot be made; software: cannot be made")), "{:?}", probed.lines);
        assert!(probed.lines.iter().any(|line| line.contains("encoding VP9: hardware: cannot be made; fake (software): 20 frames")), "{:?}", probed.lines);
        assert!(probed.lines.iter().any(|line| line.contains("decoding VP9: fake (hardware): a 128x96 picture")), "{:?}", probed.lines);
    }

    /// D-0141: VP9 decoded on the media engine where the probe finds it works; the call then receives it there first,
    /// and the decoder is handed the keyframe's format.
    #[test]
    fn vp9_is_decoded_on_the_media_engine_where_the_probe_finds_it() {
        let platform: Arc<dyn PlatformVideo> = Arc::new(Fake);
        let codecs = factories(Arc::clone(&platform), run_probe(platform.as_ref()));
        let plan = codecs.plan();
        assert_eq!(plan.receive.first(), Some(&VideoCodec::Vp9), "{plan:?}");
        let mut decoder = cera_call::video::FrameDecoder::with_factory(VideoCodec::Vp9, codecs.decoders.as_ref()).unwrap();
        assert_eq!(decoder.decoder(), ("fake", true));
        let mut vpx = VpxEncoder::new(VideoCodec::Vp9, &EncoderSettings { width: 320, height: 240, bitrate_kbps: 300, fps: 30 }).unwrap();
        let keyframe = vpx.encode(&I420Frame::test_pattern(320, 240, 0), true).unwrap().remove(0);
        let frame = cera_call::assemble::ReceivedFrame { codec: VideoCodec::Vp9, data: keyframe.data.into(), keyframe: true, after_loss: false };
        assert_eq!(decoder.push(&frame).len(), 1);
        // No hardware VP9 decoder: libvpx.
        let none = factories(platform, Probed::default());
        assert_eq!(cera_call::video::FrameDecoder::with_factory(VideoCodec::Vp9, none.decoders.as_ref()).unwrap().decoder(), ("libvpx", false));
        let vm = MeetCodecs::choose(&[], &[(VideoCodec::Vp9, Rung::Software)], None);
        assert_eq!(vm.primary, VideoCodec::Vp8, "no hardware encoder: VP8");
    }

    #[test]
    fn a_vp9_keyframe_goes_with_its_format_and_a_delta_frame_without() {
        let mut vpx = VpxEncoder::new(VideoCodec::Vp9, &EncoderSettings { width: 320, height: 240, bitrate_kbps: 300, fps: 30 }).unwrap();
        let keyframe = vpx.encode(&I420Frame::test_pattern(320, 240, 0), true).unwrap().remove(0);
        let delta = vpx.encode(&I420Frame::test_pattern(320, 240, 1), false).unwrap().remove(0);
        let (_, format) = for_platform(VideoCodec::Vp9, &keyframe.data);
        assert_eq!((format.width, format.height, format.parameter_sets.len()), (320, 240, 1));
        assert_eq!(format.parameter_sets[0][..5], [1, 0, 0, 0, 0], "a vpcC record, version 1, profile 0");
        assert_eq!(for_platform(VideoCodec::Vp9, &delta.data).1, SampleFormat::default());
    }

    #[test]
    fn h264_samples_go_out_as_annex_b_with_their_parameter_sets_on_keyframes() {
        let sets = vec![vec![0x67, 0x42], vec![0x68, 0xce]];
        let keyframe = EncodedSample { data: vec![0, 0, 0, 2, 0x65, 0x88], keyframe: true, parameter_sets: sets.clone() };
        assert_eq!(annex_b(VideoCodec::H264, keyframe).unwrap(), [0, 0, 0, 1, 0x67, 0x42, 0, 0, 0, 1, 0x68, 0xce, 0, 0, 0, 1, 0x65, 0x88]);
        let delta = EncodedSample { data: vec![0, 0, 0, 2, 0x41, 0x9a], keyframe: false, parameter_sets: sets.clone() };
        assert_eq!(annex_b(VideoCodec::H264, delta).unwrap(), [0, 0, 0, 1, 0x41, 0x9a]);
        let vp8 = EncodedSample { data: vec![1, 2, 3], keyframe: false, parameter_sets: Vec::new() };
        assert_eq!(annex_b(VideoCodec::Vp8, vp8).unwrap(), [1, 2, 3]);
        // And back, as the decoder takes it: the parameter sets apart, the rest AVCC.
        let (sample, format) = for_platform(VideoCodec::H264, &[0, 0, 0, 1, 0x67, 0x42, 0, 0, 0, 1, 0x68, 0xce, 0, 0, 0, 1, 0x65, 0x88]);
        assert_eq!(format.parameter_sets, sets);
        assert_eq!(sample, [0, 0, 0, 2, 0x65, 0x88]);
    }
}

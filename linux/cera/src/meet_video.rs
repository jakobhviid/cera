//! What this machine does with Meet's video on GNOME (ARCHITECTURE.md, "Proton Meet natively", the codecs): the
//! capability probe, and the GStreamer encoders and decoders it found, given to `cera_meet::media` as its
//! [`VideoCodecs`]. Vox Nubis's `vox_linux::probe`, `encoder` and `video` (MIT, the maintainer's own, revision def56ab;
//! `shared/cera-call/NOTICE.md`), cut to what Cera's media loop takes: pictures come back to memory as I420, since they
//! cross the core's `Pictures` as NV12 for the window (Vox Nubis draws a GPU decoder's dmabufs directly).
//!
//! **The probe** finds, for each codec (VP8, VP9, AV1, H.264) and direction, the best path that works here, tried in
//! order: GStreamer's `va` plugin (Intel through iHD, AMD through Mesa; the low-power encoders first), GStreamer's
//! `nvcodec` (NVIDIA), then software (GStreamer's libvpx, libaom, dav1d, OpenH264 and FFmpeg elements). An element can
//! be installed and still fail (no render node, a driver without that profile), so each is tried: a decoder decodes a
//! tiny keyframe kept in `cera_call::video::probe`, into memory as the media loop takes it; an encoder encodes twenty
//! test pictures as a call would ([`GstEncoder`]) and must make a keyframe first and another when asked. An H.264 encoder
//! must offer constrained baseline. Nothing is chosen by CPU model or vendor. It runs once per process, on a thread of
//! its own from the first meeting opened ([`start`]), and its table goes to Cera's log.
//! `CERA_VIDEO=software` leaves the hardware out, to check the software rungs on a machine that has hardware.
//!
//! **What is used:** every hardware encoder that works (the media loop sends VP9 or H.264 from the GPU, AV1 never, as
//! LiveKit's encryption refuses it), and OpenH264 in software for a forced check; H.264 and AV1 decoded on the GPU
//! where it works, else in software through the system's elements (H.264 is never built in); VP9 decoded on the GPU
//! where a decoder works there (D-0141, the maintainer, 2027-01-02: "VP9 is decoded on the GPU where the probe finds it
//! works"), else by libvpx; VP8 decoded by libvpx, since few GPUs decode it. VP8 is encoded by libvpx always.

use std::ffi::CString;
use std::sync::OnceLock;
use std::time::Duration;

use cera_call::codecs::{Rung, VideoCodec};
use cera_call::video::{DecoderFactory, EncodedFrame, EncoderFactory, EncoderSettings, I420Frame, Picture, VideoDecode, VideoEncode, VideoError};
use cera_meet::media::VideoCodecs;
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;

/// A direction of a codec.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    Decode,
    Encode,
}

impl Direction {
    fn name(self) -> &'static str {
        match self {
            Direction::Decode => "decode",
            Direction::Encode => "encode",
        }
    }
}

/// Where a path runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// VA-API's low-power encoding (Intel's VDEnc): the fixed-function encoder, the cheapest on power.
    VaLowPower,
    /// VA-API: Intel's iHD driver, Mesa's for AMD.
    Va,
    /// NVIDIA's NVDEC and NVENC.
    NvCodec,
    /// The CPU: a GStreamer element, or libvpx linked in.
    Software,
}

impl Backend {
    pub fn is_hardware(self) -> bool {
        self != Backend::Software
    }

    fn name(self) -> &'static str {
        match self {
            Backend::VaLowPower => "va, low power",
            Backend::Va => "va",
            Backend::NvCodec => "nvcodec",
            Backend::Software => "software",
        }
    }
}

/// libvpx, linked in: VP8 both ways, everywhere.
pub const BUILT_IN_VP8: &str = "libvpx";

const CODECS: [VideoCodec; 4] = [VideoCodec::Vp8, VideoCodec::Vp9, VideoCodec::Av1, VideoCodec::H264];

/// The candidates for a codec and direction, best first (Vox Nubis's). VP8's software rung is libvpx itself.
pub fn candidates(codec: VideoCodec, direction: Direction) -> &'static [(&'static str, Backend)] {
    use Backend::*;
    match (codec, direction) {
        (VideoCodec::Vp8, Direction::Decode) => &[("vavp8dec", Va), ("nvvp8dec", NvCodec)],
        (VideoCodec::Vp8, Direction::Encode) => &[],
        (VideoCodec::Vp9, Direction::Decode) => &[("vavp9dec", Va), ("nvvp9dec", NvCodec), ("vp9dec", Software)],
        (VideoCodec::Vp9, Direction::Encode) => &[("vavp9lpenc", VaLowPower), ("vavp9enc", Va), ("vp9enc", Software)],
        (VideoCodec::Av1, Direction::Decode) => &[("vaav1dec", Va), ("nvav1dec", NvCodec), ("dav1ddec", Software), ("av1dec", Software)],
        // Not SVT-AV1: its GStreamer element hangs in low delay with constant bit rate (GStreamer 1.28, SVT-AV1 3.1).
        (VideoCodec::Av1, Direction::Encode) => &[("vaav1lpenc", VaLowPower), ("vaav1enc", Va), ("nvav1enc", NvCodec), ("av1enc", Software), ("rav1enc", Software)],
        // FFmpeg's decoder where there is no OpenH264: the Flatpak's runtime has it (its codecs-extra extension).
        (VideoCodec::H264, Direction::Decode) => &[("vah264dec", Va), ("nvh264dec", NvCodec), ("openh264dec", Software), ("avdec_h264", Software)],
        (VideoCodec::H264, Direction::Encode) => &[("vah264lpenc", VaLowPower), ("vah264enc", Va), ("nvh264enc", NvCodec), ("openh264enc", Software)],
    }
}

/// What trying a candidate showed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not installed.
    Missing,
    /// Left out by `CERA_VIDEO=software`.
    Off,
    /// Decoded or encoded as a call would.
    Works(String),
    /// Installed, and failed on the test frames.
    Fails(String),
}

/// The path a row takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path {
    /// The GStreamer element, or [`BUILT_IN_VP8`].
    pub element: String,
    pub backend: Backend,
    /// An encoder's largest picture, from its pad.
    pub max_size: Option<(u32, u32)>,
}

/// One codec and direction: the best path, the best in software (the rung below), and what each candidate showed.
#[derive(Clone, Debug)]
pub struct Row {
    pub codec: VideoCodec,
    pub direction: Direction,
    pub best: Option<Path>,
    pub software: Option<Path>,
    pub tried: Vec<(String, Outcome)>,
}

/// The probe's result.
#[derive(Clone, Debug)]
pub struct Probe {
    pub rows: Vec<Row>,
    /// Hardware left out (`CERA_VIDEO=software`).
    pub software_only: bool,
}

impl Probe {
    pub fn row(&self, codec: VideoCodec, direction: Direction) -> Option<&Row> {
        self.rows.iter().find(|row| row.codec == codec && row.direction == direction)
    }

    /// A line per row, after one saying the hardware was left out where it was: for the log.
    pub fn summary(&self) -> String {
        let mut lines = Vec::new();
        if self.software_only {
            lines.push("hardware left out (CERA_VIDEO=software)".to_owned());
        }
        for row in &self.rows {
            let best = match &row.best {
                Some(path) => format!("{} ({})", path.element, path.backend.name()),
                None => "none".to_owned(),
            };
            let best = match &row.software {
                Some(software) if row.best.as_ref() != Some(software) => format!("{best}, software {}", software.element),
                _ => best,
            };
            let failed: Vec<String> = row
                .tried
                .iter()
                .filter_map(|(element, outcome)| match outcome {
                    Outcome::Fails(why) => Some(format!("{element} fails: {why}")),
                    Outcome::Off => Some(format!("{element} off")),
                    _ => None,
                })
                .collect();
            let failed = if failed.is_empty() { String::new() } else { format!("; {}", failed.join("; ")) };
            lines.push(format!("{} {}: {best}{failed}", row.codec.name(), row.direction.name()));
        }
        lines.join("\n")
    }

    /// What the media loop takes from it: the encoders and decoders it found, beside libvpx.
    pub fn codecs(&'static self) -> VideoCodecs {
        VideoCodecs { encoders: Some(encoder_factory(self)), decoders: Some(decoder_factory(self)) }
    }
}

static PROBE: OnceLock<Probe> = OnceLock::new();

/// The probe, run on first use (up to a second or two) and kept for the process.
pub fn probe() -> &'static Probe {
    PROBE.get_or_init(|| {
        let software_only = std::env::var("CERA_VIDEO").is_ok_and(|value| value == "software" || value == "cpu");
        let probe = run(software_only);
        for line in probe.summary().lines() {
            tracing::info!("video: {line}");
        }
        probe
    })
}

/// Runs the probe on a thread of its own, so it is ready when a call starts.
pub fn start() {
    let _ = std::thread::Builder::new().name("cera-video-probe".into()).spawn(|| {
        probe();
    });
}

/// The probe, as run; `software_only` leaves hardware out.
pub fn run(software_only: bool) -> Probe {
    let built_in = |codec: VideoCodec, direction: Direction| {
        let best = (codec == VideoCodec::Vp8).then(|| Path { element: BUILT_IN_VP8.to_owned(), backend: Backend::Software, max_size: None });
        Row { codec, direction, software: best.clone(), best, tried: Vec::new() }
    };
    if gst::init().is_err() {
        return Probe { rows: CODECS.iter().flat_map(|codec| [Direction::Decode, Direction::Encode].map(|direction| built_in(*codec, direction))).collect(), software_only };
    }
    let mut rows = Vec::new();
    for codec in CODECS {
        for direction in [Direction::Decode, Direction::Encode] {
            let mut row = built_in(codec, direction);
            let (mut best, mut software): (Option<Path>, Option<Path>) = (None, None);
            for (element, backend) in candidates(codec, direction) {
                let wanted = best.is_none() || (!backend.is_hardware() && software.is_none());
                let mut max_size = None;
                let outcome = if gst::ElementFactory::find(element).is_none() {
                    Outcome::Missing
                } else if software_only && backend.is_hardware() {
                    Outcome::Off
                } else if !wanted {
                    // A better path works already: the rest are not tried, which keeps the probe short.
                    continue;
                } else {
                    match direction {
                        Direction::Decode => try_decoder(codec, element),
                        Direction::Encode => {
                            max_size = largest_input(element);
                            try_encoder(codec, element, backend.is_hardware())
                        }
                    }
                };
                if let Outcome::Works(_) = &outcome {
                    let path = Path { element: (*element).to_owned(), backend: *backend, max_size };
                    if !backend.is_hardware() && software.is_none() {
                        software = Some(path.clone());
                    }
                    if best.is_none() {
                        best = Some(path);
                    }
                }
                row.tried.push(((*element).to_owned(), outcome));
            }
            if best.is_some() {
                row.best = best;
            }
            if software.is_some() {
                row.software = software;
            }
            rows.push(row);
        }
    }
    Probe { rows, software_only }
}

/// How each codec's frames are framed for a decoder, and the parser that reads them (where one is needed).
fn frame_caps(codec: VideoCodec, size: Option<(u32, u32)>) -> (gst::Caps, Option<&'static str>) {
    match codec {
        VideoCodec::Vp8 => {
            let mut caps = gst::Caps::builder("video/x-vp8").field("framerate", gst::Fraction::new(0, 1));
            if let Some((width, height)) = size {
                caps = caps.field("width", width as i32).field("height", height as i32);
            }
            (caps.build(), None)
        }
        VideoCodec::Vp9 => (gst::Caps::builder("video/x-vp9").build(), Some("vp9parse")),
        VideoCodec::Av1 => (gst::Caps::builder("video/x-av1").field("stream-format", "obu-stream").field("alignment", "tu").build(), Some("av1parse")),
        VideoCodec::H264 => (gst::Caps::builder("video/x-h264").field("stream-format", "byte-stream").field("alignment", "au").build(), Some("h264parse")),
    }
}

/// A decoder as the media loop uses it: the codec's test keyframe in, a 128 by 96 picture out in memory.
fn try_decoder(codec: VideoCodec, element: &str) -> Outcome {
    let mut decoder = match GstDecoder::new(codec, element, false) {
        Ok(decoder) => decoder,
        Err(error) => return Outcome::Fails(error),
    };
    match cera_call::video::probe::check_decoder(&mut decoder) {
        Ok(works) => Outcome::Works(works),
        Err(fails) => Outcome::Fails(fails),
    }
}

/// An encoder as a call uses it (`cera_call::video::probe::check_encoder`: twenty frames of 320 by 240, a keyframe asked
/// for at the fifth); an H.264 encoder must offer constrained baseline.
fn try_encoder(codec: VideoCodec, element: &str, hardware: bool) -> Outcome {
    use cera_call::video::probe as checks;
    if codec == VideoCodec::H264 {
        let profiles = profiles(element);
        if !profiles.is_empty() && !profiles.iter().any(|profile| profile == "constrained-baseline") {
            return Outcome::Fails("no constrained baseline profile".into());
        }
    }
    let settings = EncoderSettings { width: checks::TEST_WIDTH, height: checks::TEST_HEIGHT, bitrate_kbps: 600, fps: 30 };
    let mut encoder = match GstEncoder::new(codec, element, hardware, &settings) {
        Ok(encoder) => encoder,
        Err(error) => return Outcome::Fails(error),
    };
    match checks::check_encoder(&mut encoder) {
        Ok(works) => Outcome::Works(works),
        Err(fails) => Outcome::Fails(fails),
    }
}

/// The profiles an encoder's source pad says it writes.
fn profiles(element: &str) -> Vec<String> {
    let Some(factory) = gst::ElementFactory::find(element) else { return Vec::new() };
    let mut profiles = Vec::new();
    for template in factory.static_pad_templates().iter().filter(|template| template.direction() == gst::PadDirection::Src) {
        for structure in template.caps().iter() {
            if let Ok(list) = structure.get::<gst::List>("profile") {
                profiles.extend(list.iter().filter_map(|value| value.get::<String>().ok()));
            } else if let Ok(profile) = structure.get::<String>("profile") {
                profiles.push(profile);
            }
        }
    }
    profiles
}

/// The largest picture an encoder's sink pad takes, where it says.
fn largest_input(element: &str) -> Option<(u32, u32)> {
    let factory = gst::ElementFactory::find(element)?;
    let (mut width, mut height) = (0u32, 0u32);
    for template in factory.static_pad_templates().iter().filter(|template| template.direction() == gst::PadDirection::Sink) {
        for structure in template.caps().iter() {
            let largest = |field: &str| structure.get::<gst::IntRange<i32>>(field).map(|range| range.max() as u32).or_else(|_| structure.get::<i32>(field).map(|value| value as u32)).ok();
            width = width.max(largest("width")?);
            height = height.max(largest("height")?);
        }
    }
    (width > 0 && height > 0).then_some((width, height))
}

/// Sets a property from its text form where the element has it, as `gst-launch` does; an unknown property is left
/// out (elements differ between GStreamer versions).
fn set(element: &gst::Element, name: &str, value: &str) {
    if element.find_property(name).is_none() {
        return;
    }
    let (Ok(name), Ok(value)) = (CString::new(name), CString::new(value)) else { return };
    // SAFETY: a live object, and two NUL-terminated strings that outlive the call.
    unsafe { gst::ffi::gst_util_set_object_arg(element.as_ptr() as *mut gst::glib::gobject_ffi::GObject, name.as_ptr(), value.as_ptr()) }
}

/// The bit rate's property of an element, and how many of its units make a kbit/s.
fn bitrate_property(element: &str) -> (&'static str, u32) {
    match element {
        "openh264enc" | "rav1enc" => ("bitrate", 1000),
        "vp9enc" => ("target-bitrate", 1000),
        "av1enc" => ("target-bitrate", 1),
        _ => ("bitrate", 1),
    }
}

/// Tunes an encoder for calls: constant bit rate, a keyframe at least every two seconds, nothing held back for later
/// frames (no B-frames, one reference), the fastest settings.
fn tune(encoder: &gst::Element, element: &str, kbps: u32, fps: u32) {
    let (bitrate, units) = bitrate_property(element);
    set(encoder, bitrate, &(kbps * units).to_string());
    let gop = (fps * 2).to_string();
    if element.starts_with("va") {
        for (name, value) in [("rate-control", "cbr"), ("key-int-max", gop.as_str()), ("target-usage", "7"), ("ref-frames", "1"), ("b-frames", "0"), ("hierarchical-level", "1"), ("cpb-size", &(kbps / 2).to_string())] {
            set(encoder, name, value);
        }
        // Golden frame groups of one: vavp9enc (GStreamer 1.28, Intel's iHD driver) fails every frame after a few
        // seconds with them on a live stream.
        if element != "vavp9enc" {
            set(encoder, "gf-group-size", "1");
        }
    } else if element.starts_with("nv") {
        // NVIDIA's (untested: no NVIDIA card in the lab).
        for (name, value) in [("rc-mode", "cbr"), ("gop-size", gop.as_str()), ("bframes", "0"), ("b-frames", "0"), ("zerolatency", "true"), ("preset", "p1"), ("tune", "ultra-low-latency")] {
            set(encoder, name, value);
        }
    } else {
        let settings: &[(&str, &str)] = match element {
            "openh264enc" => &[("rate-control", "bitrate"), ("complexity", "low"), ("usage-type", "camera"), ("enable-frame-skip", "false")],
            "rav1enc" => &[("low-latency", "true"), ("speed-preset", "10")],
            "av1enc" => &[("end-usage", "cbr"), ("usage-profile", "realtime"), ("cpu-used", "10"), ("lag-in-frames", "0"), ("row-mt", "true")],
            "vp9enc" => &[("end-usage", "cbr"), ("deadline", "1"), ("cpu-used", "7"), ("lag-in-frames", "0"), ("row-mt", "true")],
            _ => &[],
        };
        for (name, value) in settings {
            set(encoder, name, value);
        }
        for name in ["gop-size", "max-key-frame-interval", "keyframe-max-dist"] {
            set(encoder, name, &gop);
        }
    }
}

/// What comes out of an encoder, as the RTP payloaders take it: AV1 as OBUs a temporal unit at a time; H.264 in Annex
/// B, an access unit at a time, in constrained baseline (what every receiver decodes, and what is offered).
fn encoded_caps(codec: VideoCodec) -> gst::Caps {
    match codec {
        VideoCodec::Vp8 => gst::Caps::builder("video/x-vp8").build(),
        VideoCodec::Vp9 => gst::Caps::builder("video/x-vp9").build(),
        VideoCodec::Av1 => gst::Caps::builder("video/x-av1").field("stream-format", "obu-stream").field("alignment", "tu").build(),
        VideoCodec::H264 => gst::Caps::builder("video/x-h264").field("stream-format", "byte-stream").field("alignment", "au").field("profile", "constrained-baseline").build(),
    }
}

fn bus_error(pipeline: &gst::Pipeline) -> Option<String> {
    let message = pipeline.bus()?.pop_filtered(&[gst::MessageType::Error])?;
    match message.view() {
        gst::MessageView::Error(error) => Some(error.error().to_string()),
        _ => None,
    }
}

/// How long the first frame may take: it starts the encoder (the GPU's context, the software encoder's threads).
const FIRST_FRAME_WAIT: Duration = Duration::from_secs(3);
/// How long a later frame is waited for: an encoder for calls hands each over in a few milliseconds.
const FRAME_WAIT: Duration = Duration::from_millis(40);
/// Frames in a row that gave nothing before the encoder counts as failed.
const SILENT_FRAMES: u32 = 30;
/// Encoders that cannot be asked for a keyframe while running, so are made anew for one: vavp9enc (GStreamer 1.28,
/// Intel's iHD driver) fails every frame from the eighth after a keyframe asked for mid-stream.
const KEYFRAME_BY_RESTART: &[&str] = &["vavp9enc"];

/// A GStreamer encoder as a call's encoder: the frames' I420 in through an `appsrc`, converted to what the encoder
/// takes, encoded for calls, parsed where the codec needs it and taken out of an `appsink`, one frame at a time.
pub struct GstEncoder {
    codec: VideoCodec,
    element: String,
    hardware: bool,
    pipeline: gst::Pipeline,
    source: gst_app::AppSrc,
    sink: gst_app::AppSink,
    encoder: gst::Element,
    /// The bit rate's property and its units, where it changes while running.
    live_bitrate: Option<(&'static str, u32)>,
    width: u32,
    height: u32,
    kbps: u32,
    fps: u32,
    frames: u64,
    silent: u32,
}

impl Drop for GstEncoder {
    fn drop(&mut self) {
        // The end of the stream first, so the encoder lets go of what it holds; an encoder stuck on a frame would hang
        // the stop too, so then the pipeline is stopped on a thread of its own, and the call goes on.
        let ended = self.source.end_of_stream().is_ok()
            && self.pipeline.bus().and_then(|bus| bus.timed_pop_filtered(gst::ClockTime::from_seconds(1), &[gst::MessageType::Eos, gst::MessageType::Error])).is_some();
        if ended {
            let _ = self.pipeline.set_state(gst::State::Null);
        } else {
            let pipeline = self.pipeline.clone();
            std::thread::spawn(move || {
                let _ = pipeline.set_state(gst::State::Null);
            });
        }
    }
}

impl GstEncoder {
    /// An encoder through `element` (`vah264enc`), for frames of `settings`' size.
    pub fn new(codec: VideoCodec, element: &str, hardware: bool, settings: &EncoderSettings) -> Result<Self, String> {
        gst::init().map_err(|error| error.to_string())?;
        let error = |error: &dyn std::fmt::Display| format!("{element}: {error}");
        let raw = gst::Caps::builder("video/x-raw")
            .field("format", "I420")
            .field("width", settings.width as i32)
            .field("height", settings.height as i32)
            .field("framerate", gst::Fraction::new(settings.fps as i32, 1))
            .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
            .field("colorimetry", "bt601")
            .build();
        let pipeline = gst::Pipeline::new();
        let source = gst_app::AppSrc::builder().caps(&raw).format(gst::Format::Time).is_live(true).build();
        let convert = gst::ElementFactory::make("videoconvert").build().map_err(|e| error(&e))?;
        let encoder = gst::ElementFactory::make(element).build().map_err(|e| error(&e))?;
        tune(&encoder, element, settings.bitrate_kbps, settings.fps);
        let filter = gst::ElementFactory::make("capsfilter").property("caps", encoded_caps(codec)).build().map_err(|e| error(&e))?;
        let sink = gst_app::AppSink::builder().sync(false).build();
        let mut chain: Vec<gst::Element> = vec![source.clone().upcast(), convert, encoder.clone()];
        let parser = match codec {
            VideoCodec::Av1 => Some("av1parse"),
            VideoCodec::H264 => Some("h264parse"),
            _ => None,
        };
        if let Some(parser) = parser.filter(|parser| gst::ElementFactory::find(parser).is_some()) {
            chain.push(gst::ElementFactory::make(parser).build().map_err(|e| error(&e))?);
        }
        chain.push(filter);
        chain.push(sink.clone().upcast());
        pipeline.add_many(&chain).map_err(|e| error(&e))?;
        gst::Element::link_many(&chain).map_err(|e| error(&e))?;
        pipeline.set_state(gst::State::Playing).map_err(|e| error(&bus_error(&pipeline).unwrap_or_else(|| e.to_string())))?;
        let (property, units) = bitrate_property(element);
        let live = encoder.find_property(property).is_some_and(|spec| spec.flags().contains(gst::PARAM_FLAG_MUTABLE_PLAYING));
        Ok(Self {
            codec,
            element: element.to_owned(),
            hardware,
            pipeline,
            source,
            sink,
            encoder,
            live_bitrate: live.then_some((property, units)),
            width: settings.width,
            height: settings.height,
            kbps: settings.bitrate_kbps,
            fps: settings.fps,
            frames: 0,
            silent: 0,
        })
    }
}

impl VideoEncode for GstEncoder {
    fn codec(&self) -> VideoCodec {
        self.codec
    }

    fn name(&self) -> &str {
        &self.element
    }

    fn hardware(&self) -> bool {
        self.hardware
    }

    fn encode(&mut self, frame: &I420Frame, keyframe: bool) -> Result<Vec<EncodedFrame>, VideoError> {
        let element = self.element.clone();
        let failure = |why: String| VideoError::Codec(format!("{element}: {why}"));
        if (frame.width, frame.height) != (self.width, self.height) {
            return Err(failure(format!("made for {}x{}, given {}x{}", self.width, self.height, frame.width, frame.height)));
        }
        if keyframe && self.frames > 0 && KEYFRAME_BY_RESTART.contains(&self.element.as_str()) {
            let settings = EncoderSettings { width: self.width, height: self.height, bitrate_kbps: self.kbps, fps: self.fps };
            *self = Self::new(self.codec, &self.element, self.hardware, &settings).map_err(failure)?;
        } else if keyframe {
            let _ = self.source.send_event(gstreamer_video::DownstreamForceKeyUnitEvent::builder().all_headers(true).build());
        }
        let mut buffer = gst::Buffer::from_slice(frame.data.clone());
        if let Some(buffer) = buffer.get_mut() {
            let duration = gst::ClockTime::from_nseconds(1_000_000_000 / u64::from(self.fps.max(1)));
            buffer.set_pts(duration * self.frames);
            buffer.set_duration(duration);
        }
        let first = self.frames == 0;
        self.frames += 1;
        self.source.push_buffer(buffer).map_err(|error| failure(error.to_string()))?;
        let mut frames = Vec::new();
        let mut wait = if first { FIRST_FRAME_WAIT } else { FRAME_WAIT };
        while let Some(sample) = self.sink.try_pull_sample(gst::ClockTime::from_nseconds(wait.as_nanos() as u64)) {
            wait = Duration::ZERO;
            let Some(buffer) = sample.buffer() else { continue };
            let Ok(map) = buffer.map_readable() else { continue };
            frames.push(EncodedFrame { data: map.as_slice().to_vec(), keyframe: !buffer.flags().contains(gst::BufferFlags::DELTA_UNIT) });
        }
        if let Some(error) = bus_error(&self.pipeline) {
            return Err(failure(error));
        }
        if frames.is_empty() {
            self.silent += 1;
            if self.silent >= SILENT_FRAMES {
                return Err(failure(format!("gave nothing for {SILENT_FRAMES} frames")));
            }
        } else {
            self.silent = 0;
        }
        Ok(frames)
    }

    fn set_bitrate(&mut self, kbps: u32) -> bool {
        let Some((property, units)) = self.live_bitrate else { return false };
        set(&self.encoder, property, &(kbps * units).to_string());
        if self.element.starts_with("va") {
            set(&self.encoder, "cpb-size", &(kbps / 2).to_string());
        }
        self.kbps = kbps;
        true
    }
}

/// How long to wait for the decoder's picture after a frame: a few milliseconds; the first, which starts the decoder,
/// a few tens.
const PICTURE_WAIT: Duration = Duration::from_millis(150);
/// Frames in a row that gave no picture before the decoder counts as failed.
const SILENT_PICTURES: u32 = 3;

/// A video decoder through a GStreamer element (`vah264dec`, `openh264dec`), its pictures in memory as I420.
/// Decoding is synchronous: the frame goes in and its picture is waited for, so a failure is known at once. A failed
/// pipeline is made again on the next keyframe.
pub struct GstDecoder {
    codec: VideoCodec,
    element: String,
    hardware: bool,
    running: Option<Decoding>,
    silent: u32,
}

struct Decoding {
    pipeline: gst::Pipeline,
    source: gst_app::AppSrc,
    sink: gst_app::AppSink,
    frames: u64,
}

impl Drop for Decoding {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

impl GstDecoder {
    pub fn new(codec: VideoCodec, element: &str, hardware: bool) -> Result<Self, String> {
        gst::init().map_err(|error| error.to_string())?;
        if gst::ElementFactory::find(element).is_none() {
            return Err(format!("no {element}"));
        }
        Ok(Self { codec, element: element.to_owned(), hardware, running: None, silent: 0 })
    }

    fn start(&self, size: Option<(u32, u32)>) -> Result<Decoding, String> {
        let error = |error: &dyn std::fmt::Display| format!("{}: {error}", self.element);
        let pipeline = gst::Pipeline::new();
        let (caps, parser) = frame_caps(self.codec, size);
        let source = gst_app::AppSrc::builder().caps(&caps).format(gst::Format::Time).is_live(true).build();
        let decoder = gst::ElementFactory::make(&self.element).build().map_err(|e| error(&e))?;
        // dav1d holds frames back for its threads unless told not to, and FFmpeg's decoders do with frame threads.
        if decoder.find_property("max-frame-delay").is_some() {
            decoder.set_property_from_str("max-frame-delay", "1");
        }
        if decoder.find_property("thread-type").is_some() {
            decoder.set_property_from_str("thread-type", "slice");
        }
        let mut chain: Vec<gst::Element> = vec![source.clone().upcast()];
        if let Some(parser) = parser.filter(|parser| gst::ElementFactory::find(parser).is_some()) {
            chain.push(gst::ElementFactory::make(parser).build().map_err(|e| error(&e))?);
        }
        chain.push(decoder);
        chain.push(gst::ElementFactory::make("videoconvert").build().map_err(|e| error(&e))?);
        let sink = gst_app::AppSink::builder().caps(&gst::Caps::builder("video/x-raw").field("format", "I420").build()).sync(false).max_buffers(4).build();
        chain.push(sink.clone().upcast());
        pipeline.add_many(&chain).map_err(|e| error(&e))?;
        gst::Element::link_many(&chain).map_err(|e| error(&e))?;
        pipeline.set_state(gst::State::Playing).map_err(|e| error(&e))?;
        Ok(Decoding { pipeline, source, sink, frames: 0 })
    }

    fn decode_frame(&mut self, frame: &[u8]) -> Result<Vec<Picture>, String> {
        if self.running.is_none() {
            // A decoder starts on a keyframe (and again on one after it failed); VP8's caps carry its size.
            if !self.codec.is_keyframe(frame) {
                return Err("waiting for a keyframe".into());
            }
            let size = (self.codec == VideoCodec::Vp8 && frame.len() >= 10 && frame[3..6] == [0x9d, 0x01, 0x2a])
                .then(|| (u32::from(u16::from_le_bytes([frame[6], frame[7]]) & 0x3fff), u32::from(u16::from_le_bytes([frame[8], frame[9]]) & 0x3fff)));
            self.running = Some(self.start(size)?);
        }
        let Some(running) = self.running.as_mut() else { return Ok(Vec::new()) };
        let mut buffer = gst::Buffer::from_slice(frame.to_vec());
        if let Some(buffer) = buffer.get_mut() {
            buffer.set_pts(gst::ClockTime::from_mseconds(running.frames * 33));
        }
        running.frames += 1;
        let pushed = running.source.push_buffer(buffer);
        if let Some(error) = bus_error(&running.pipeline) {
            self.running = None;
            return Err(error);
        }
        pushed.map_err(|error| error.to_string())?;
        let mut pictures = Vec::new();
        let mut wait = PICTURE_WAIT;
        while let Some(sample) = running.sink.try_pull_sample(gst::ClockTime::from_nseconds(wait.as_nanos() as u64)) {
            wait = Duration::ZERO;
            pictures.extend(i420_from_sample(&sample).map(Picture::I420));
        }
        if let Some(error) = bus_error(&running.pipeline) {
            self.running = None;
            return Err(error);
        }
        if pictures.is_empty() {
            self.silent += 1;
            if self.silent >= SILENT_PICTURES {
                self.silent = 0;
                self.running = None;
                return Err(format!("{} gave no picture for {SILENT_PICTURES} frames", self.element));
            }
        } else {
            self.silent = 0;
        }
        Ok(pictures)
    }
}

impl VideoDecode for GstDecoder {
    fn codec(&self) -> VideoCodec {
        self.codec
    }

    fn name(&self) -> &str {
        &self.element
    }

    fn hardware(&self) -> bool {
        self.hardware
    }

    fn decode(&mut self, data: &[u8]) -> Result<Vec<Picture>, VideoError> {
        self.decode_frame(data).map_err(VideoError::Codec)
    }
}

/// An I420 sample's picture, its planes copied without their padding (even sizes).
fn i420_from_sample(sample: &gst::Sample) -> Option<I420Frame> {
    let caps = sample.caps()?;
    let structure = caps.structure(0)?;
    let (width, height) = (structure.get::<i32>("width").ok()? as u32, structure.get::<i32>("height").ok()? as u32);
    let buffer = sample.buffer()?;
    let map = buffer.map_readable().ok()?;
    let bytes = map.as_slice();
    // GStreamer's default I420 layout: each plane's rows padded to four bytes, the planes one after another.
    let stride = |plane_width: u32| (plane_width as usize).div_ceil(4) * 4;
    let (chroma_width, chroma_height) = (width.div_ceil(2), height.div_ceil(2));
    let layout = [(width, height, stride(width)), (chroma_width, chroma_height, stride(chroma_width)), (chroma_width, chroma_height, stride(chroma_width))];
    let (even_width, even_height) = (width & !1, height & !1);
    let mut data = Vec::with_capacity(I420Frame::byte_len(even_width, even_height));
    let mut offset = 0usize;
    for (plane, (_, plane_height, plane_stride)) in layout.iter().enumerate() {
        let (keep_width, keep_height) = if plane == 0 { (even_width, even_height) } else { (even_width / 2, even_height / 2) };
        for row in 0..keep_height as usize {
            let start = offset + row * plane_stride;
            data.extend_from_slice(bytes.get(start..start + keep_width as usize)?);
        }
        offset += *plane_height as usize * plane_stride;
    }
    Some(I420Frame { width: even_width, height: even_height, data })
}

/// The call's encoders from the probe: each codec's hardware encoder where one works, and OpenH264 or libaom in
/// software (listed as software, so used only where forced; VP8 and VP9 in software are libvpx's).
pub fn encoder_factory(probe: &'static Probe) -> EncoderFactory {
    let mut codecs = Vec::new();
    for codec in [VideoCodec::Av1, VideoCodec::Vp9, VideoCodec::H264] {
        let Some(row) = probe.row(codec, Direction::Encode) else { continue };
        if row.best.as_ref().is_some_and(|path| path.backend.is_hardware()) {
            codecs.push((codec, Rung::Hardware));
        } else if row.software.is_some() && matches!(codec, VideoCodec::Av1 | VideoCodec::H264) {
            codecs.push((codec, Rung::Software));
        }
    }
    EncoderFactory::new(codecs, move |codec, rung, settings| {
        let row = probe.row(codec, Direction::Encode)?;
        let path = match rung {
            Rung::Hardware => row.best.as_ref().filter(|path| path.backend.is_hardware())?,
            Rung::Software => row.software.as_ref()?,
        };
        if path.max_size.is_some_and(|(width, height)| settings.width > width || settings.height > height) {
            return None;
        }
        let encoder = GstEncoder::new(codec, &path.element, path.backend.is_hardware(), settings).ok()?;
        Some(Box::new(encoder) as Box<dyn VideoEncode>)
    })
}

/// The call's decoders from the probe: H.264, AV1 and VP9 on the GPU where a decoder works there (D-0141), else H.264
/// and AV1 in software through the system's elements (OpenH264, FFmpeg's, dav1d, libaom). VP8, and VP9 without a GPU
/// decoder, are libvpx's.
pub fn decoder_factory(probe: &'static Probe) -> DecoderFactory {
    let mut codecs = Vec::new();
    for codec in [VideoCodec::Av1, VideoCodec::Vp9, VideoCodec::H264] {
        let Some(row) = probe.row(codec, Direction::Decode) else { continue };
        if row.best.as_ref().is_some_and(|path| path.backend.is_hardware()) {
            codecs.push((codec, Rung::Hardware));
        } else if row.software.is_some() && codec != VideoCodec::Vp9 {
            codecs.push((codec, Rung::Software));
        }
    }
    DecoderFactory::new(codecs, move |codec, rung| {
        let row = probe.row(codec, Direction::Decode)?;
        let path = match rung {
            Rung::Hardware => row.best.as_ref().filter(|path| path.backend.is_hardware())?,
            Rung::Software => row.software.as_ref().filter(|path| path.element != BUILT_IN_VP8)?,
        };
        let decoder = GstDecoder::new(codec, &path.element, path.backend.is_hardware()).ok()?;
        Some(Box::new(decoder) as Box<dyn VideoDecode>)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the hardware left out, VP8 has libvpx both ways, no hardware element is tried, and every row is logged.
    #[test]
    fn the_software_probe_never_tries_the_hardware() {
        let probe = run(true);
        for direction in [Direction::Decode, Direction::Encode] {
            let best = probe.row(VideoCodec::Vp8, direction).and_then(|row| row.best.clone()).expect("VP8 has a path");
            assert!(!best.backend.is_hardware());
        }
        for row in &probe.rows {
            for (element, outcome) in &row.tried {
                let hardware = candidates(row.codec, row.direction).iter().any(|(name, backend)| name == element && backend.is_hardware());
                if hardware {
                    assert!(matches!(outcome, Outcome::Off | Outcome::Missing), "{element}: {outcome:?}");
                }
            }
        }
        assert_eq!(probe.summary().lines().count(), 9, "a line saying so, and one for each codec both ways");
        // No hardware: nothing listed as hardware, so Meet publishes VP8.
        let factory = encoder_factory(Box::leak(Box::new(probe.clone())));
        assert!(factory.codecs().iter().all(|(_, rung)| *rung == Rung::Software));
        let plan = VideoCodecs { encoders: Some(factory), decoders: None }.plan();
        assert_eq!(plan.primary, VideoCodec::Vp8);
    }

    /// D-0141: VP9 is decoded on the GPU where the probe found a decoder working there, else by libvpx (never by
    /// GStreamer's software `vp9dec`); VP8 stays libvpx's.
    #[test]
    fn vp9_is_decoded_on_the_gpu_where_the_probe_found_it() {
        let path = |element: &str, backend: Backend| Some(Path { element: element.to_owned(), backend, max_size: None });
        let row = |codec: VideoCodec, best: Option<Path>, software: Option<Path>| Row { codec, direction: Direction::Decode, best, software, tried: Vec::new() };
        let gpu = Probe {
            rows: vec![
                row(VideoCodec::Vp8, path(BUILT_IN_VP8, Backend::Software), path(BUILT_IN_VP8, Backend::Software)),
                row(VideoCodec::Vp9, path("vavp9dec", Backend::Va), path("vp9dec", Backend::Software)),
            ],
            software_only: false,
        };
        assert_eq!(decoder_factory(Box::leak(Box::new(gpu))).codecs(), &[(VideoCodec::Vp9, Rung::Hardware)]);
        let cpu = Probe { rows: vec![row(VideoCodec::Vp9, path("vp9dec", Backend::Software), path("vp9dec", Backend::Software))], software_only: false };
        assert!(decoder_factory(Box::leak(Box::new(cpu))).codecs().is_empty(), "libvpx, not vp9dec");
    }

    /// A software decoder the probe found decodes its test keyframe into memory, as the media loop takes it; a missing
    /// element fails plainly.
    #[test]
    fn a_software_decoder_decodes_its_test_frame() {
        if gst::init().is_err() || gst::ElementFactory::find("vp9dec").is_none() {
            return;
        }
        assert!(matches!(try_decoder(VideoCodec::Vp9, "vp9dec"), Outcome::Works(_)), "{:?}", try_decoder(VideoCodec::Vp9, "vp9dec"));
        assert!(matches!(try_decoder(VideoCodec::Vp9, "no-such-decoder"), Outcome::Fails(_)));
    }

    /// Each software encoder the system has encodes as a call would: a keyframe first, and one when asked.
    #[test]
    fn a_software_encoder_makes_keyframes_when_asked() {
        if gst::init().is_err() || gst::ElementFactory::find("vp9enc").is_none() {
            return;
        }
        assert!(matches!(try_encoder(VideoCodec::Vp9, "vp9enc", false), Outcome::Works(_)), "{:?}", try_encoder(VideoCodec::Vp9, "vp9enc", false));
    }
}

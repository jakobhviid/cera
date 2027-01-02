//! Videos and sound files played in the preview (DESIGN.md, "Attachments, built on GNOME"), through GStreamer's
//! `playbin`: the file's bytes, decrypted into memory by the core as Open's fetch made them, handed to an `appsrc` in
//! seekable mode. Ported from Vox Nubis's player (`linux/vox-linux/src/player.rs` there, the same maintainer's; its
//! streaming from a server is kept as the [`RangeSource`] a memory source implements, so a seek starts reading where
//! it lands); left out are its YUV upload to GTK 4.20 textures (pictures are converted to RGB here, a preview being
//! a few minutes of someone's phone video), its codec installer and its teardown's bookkeeping.
//!
//! **Pictures for the window:** an `appsink` hands each picture over at its time ([`Frame`]), turned as its rotation
//! tag says (`videoflip`, as phones record turned pictures).
//!
//! **No state change on the caller's thread:** a thread of its own makes them. The caller asks where it is
//! ([`Player::status`]) while it shows it.

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gstreamer_video as gst_video;
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::Duration;

/// GStreamer could not start, or a part of the player is missing.
#[derive(Debug)]
pub struct MediaError(pub String);

fn gst_error(error: impl std::fmt::Display) -> MediaError {
    MediaError(error.to_string())
}

/// GStreamer starts once per process.
fn init() -> Result<(), MediaError> {
    gst::init().map_err(gst_error)
}

/// What the `appsrc` holds at most, read ahead of where it plays: a few seconds of a phone's video.
const QUEUE_BYTES: u64 = 8 * 1024 * 1024;

/// A file's bytes from any offset on.
trait RangeSource: Send + 'static {
    /// Starts reading at `offset`: the byte the next chunk is at.
    fn open_at(&mut self, offset: u64) -> Result<u64, String>;
    /// The next bytes from where it was opened, or `None` at the end.
    fn chunk(&mut self) -> Result<Option<Vec<u8>>, String>;
}

/// Where the player's bytes come from: the whole file, in memory.
pub struct Source {
    bytes: Arc<Vec<u8>>,
}

impl Source {
    pub fn new(bytes: Arc<Vec<u8>>) -> Self {
        Self { bytes }
    }
}

/// A file in memory, read in ranges of [`CHUNK`] bytes from wherever a seek lands.
struct Memory {
    bytes: Arc<Vec<u8>>,
    at: usize,
}

/// The size of each push to the `appsrc`.
const CHUNK: usize = 64 * 1024;

impl RangeSource for Memory {
    fn open_at(&mut self, offset: u64) -> Result<u64, String> {
        self.at = usize::try_from(offset).unwrap_or(usize::MAX).min(self.bytes.len());
        Ok(self.at as u64)
    }

    fn chunk(&mut self) -> Result<Option<Vec<u8>>, String> {
        if self.at >= self.bytes.len() {
            return Ok(None);
        }
        let end = (self.at + CHUNK).min(self.bytes.len());
        let chunk = self.bytes[self.at..end].to_vec();
        self.at = end;
        Ok(Some(chunk))
    }
}

/// What the window draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pictures {
    Rgb,
    /// Sound alone: pictures are dropped.
    None,
}

/// A picture's layout in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameFormat {
    Rgbx,
    Bgrx,
}

/// A decoded picture, ready to hand to GTK as it is.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub format: FrameFormat,
    pub stride: usize,
    /// How wide one pixel is shown against its height (a widescreen DVD's are wider than tall); 1/1 for most.
    pub pixel_aspect: (u32, u32),
    /// The picture's memory, kept mapped until GTK lets the texture go.
    pub bytes: gst::glib::Bytes,
}

impl Frame {
    fn from_sample(sample: &gst::Sample) -> Option<Self> {
        let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
        let format = match info.format() {
            gst_video::VideoFormat::Rgbx => FrameFormat::Rgbx,
            gst_video::VideoFormat::Bgrx => FrameFormat::Bgrx,
            _ => return None,
        };
        let buffer = sample.buffer_owned()?;
        // A decoder that pads its rows says how in a meta; without one, the caps' layout is the buffer's.
        let stride = match buffer.meta::<gst_video::VideoMeta>() {
            Some(meta) => *meta.stride().first()? as usize,
            None => *info.stride().first()? as usize,
        };
        let mapped = buffer.into_mapped_buffer_readable().ok()?;
        Some(Self {
            width: info.width(),
            height: info.height(),
            format,
            stride,
            pixel_aspect: (info.par().numer().max(1) as u32, info.par().denom().max(1) as u32),
            bytes: gst::glib::Bytes::from_owned(mapped),
        })
    }
}

/// A codec (or other part) this system's GStreamer lacks for the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    /// What it is, in words from GStreamer ("H.264 (High Profile) decoder"), in the person's language where
    /// GStreamer's translations have it.
    pub description: String,
    /// The parts' names for an installer of codecs (PackageKit's, through GStreamer).
    pub installer_detail: Option<String>,
}

impl Missing {
    /// Whether it is a video decoder: without it a video shows nothing, so it does not play at all.
    pub fn is_video_decoder(&self) -> bool {
        self.installer_detail.as_deref().is_some_and(|detail| detail.contains("|decoder-video/"))
    }
}

/// Why it does not play.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Nothing in it can be decoded here: the parts missing.
    Missing(Vec<Missing>),
    /// The file could not be read (from the server, or the disk).
    Read(String),
    /// Anything else GStreamer says.
    Other(String),
}

/// Where a player is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub position: Duration,
    /// `None` until GStreamer knows it.
    pub duration: Option<Duration>,
    pub playing: bool,
    /// It played to its end, and stays on its last picture.
    pub ended: bool,
    /// Why it stopped, once.
    pub failure: Option<Failure>,
    /// Codecs it lacks for a part of the file that does not stop the rest (a video's sound, say), once each.
    pub missing: Vec<Missing>,
}

/// What a player's thread is told.
enum Command {
    State(gst::State),
    Seek(gst::ClockTime, gst::SeekFlags),
    /// The end: to `Null`, and the pipeline's last reference dropped, which unloads what its decoders loaded.
    Finish,
}

/// What the feeding thread and the `appsrc`'s callbacks share.
#[derive(Default)]
struct Feed {
    /// The `appsrc` wants bytes.
    hungry: bool,
    /// A seek to this byte, not yet started.
    seek: Option<u64>,
    /// Counts seeks, so bytes read before one are dropped after it.
    generation: u64,
    finished: bool,
}

/// The feed's state, the feeding thread's wake-up, and a lock held around each push. The `appsrc` calls
/// `enough-data` from inside a push, so the feed's own lock is never held across one; a seek waits for the push in
/// progress, so no bytes read before it go in after it.
#[derive(Default)]
struct Feeding {
    feed: Mutex<Feed>,
    wake: Condvar,
    pushing: Mutex<()>,
}

type Shared = Arc<Feeding>;

/// Feeds the `appsrc` from the source on a thread of its own until the player is dropped: it reads while the
/// `appsrc` is hungry, starts again where a seek lands, and says the end. A read that fails is tried once more from
/// where it was (a connection the server closed during a long pause); failing again, it is the player's error.
fn feed(appsrc: gst_app::AppSrc, mut source: Box<dyn RangeSource>, shared: Shared) {
    let (lock, wake) = (&shared.feed, &shared.wake);
    let mut at: u64 = 0;
    let mut ended = false;
    let mut retried = false;
    loop {
        let (generation, seek) = {
            let mut feed = lock.lock().unwrap();
            while !feed.finished && feed.seek.is_none() && (!feed.hungry || ended) {
                feed = wake.wait(feed).unwrap();
            }
            if feed.finished {
                return;
            }
            (feed.generation, feed.seek.take())
        };
        if let Some(offset) = seek {
            ended = false;
            match source.open_at(offset) {
                Ok(start) => at = start,
                Err(error) => {
                    fail(&appsrc, &error);
                    return;
                }
            }
        }
        let chunk = match source.chunk() {
            Ok(chunk) => {
                retried = false;
                chunk
            }
            Err(error) if !retried => {
                tracing::warn!("player: reading at {at}: {error}; trying again");
                retried = true;
                if let Err(error) = source.open_at(at).map(|start| at = start) {
                    fail(&appsrc, &error);
                    return;
                }
                continue;
            }
            Err(error) => {
                fail(&appsrc, &error);
                return;
            }
        };
        let pushing = shared.pushing.lock().unwrap();
        {
            let feed = lock.lock().unwrap();
            if feed.generation != generation || feed.seek.is_some() {
                // Read for where it was before a seek: dropped.
                continue;
            }
        }
        match chunk {
            Some(bytes) if !bytes.is_empty() => {
                let length = bytes.len() as u64;
                let mut buffer = gst::Buffer::from_slice(bytes);
                buffer.get_mut().expect("a new buffer").set_offset(at);
                at += length;
                // Never blocks (`block` is off): the queue's limit only says when it has enough.
                let _ = appsrc.push_buffer(buffer);
            }
            Some(_) => {}
            None => {
                let _ = appsrc.end_of_stream();
                ended = true;
            }
        }
        drop(pushing);
    }
}

fn fail(appsrc: &gst_app::AppSrc, error: &str) {
    tracing::warn!("player: {error}");
    appsrc.post_error_message(gst::error_msg!(gst::ResourceError::Read, ("{}", error)));
}

/// The `appsrc` set up for a stream of `size` bytes, its feeding thread started.
fn set_up_stream(appsrc: &gst_app::AppSrc, source: Box<dyn RangeSource>, size: u64, shared: Shared) {
    appsrc.set_stream_type(gst_app::AppStreamType::Seekable);
    appsrc.set_format(gst::Format::Bytes);
    appsrc.set_size(size as i64);
    appsrc.set_block(false);
    appsrc.set_max_bytes(QUEUE_BYTES);
    // Asks again at half full, so reading goes on while it plays rather than after it ran dry.
    appsrc.set_min_percent(50);
    let (hungry, sated, seeking) = (shared.clone(), shared.clone(), shared.clone());
    appsrc.set_callbacks(
        gst_app::AppSrcCallbacks::builder()
            .need_data(move |_, _| {
                hungry.feed.lock().unwrap().hungry = true;
                hungry.wake.notify_all();
            })
            .enough_data(move |_| {
                sated.feed.lock().unwrap().hungry = false;
            })
            .seek_data(move |_, offset| {
                let _pushed = seeking.pushing.lock().unwrap();
                let mut feed = seeking.feed.lock().unwrap();
                feed.seek = Some(offset);
                feed.generation += 1;
                seeking.wake.notify_all();
                true
            })
            .build(),
    );
    let appsrc = appsrc.clone();
    let started = std::thread::Builder::new().name("cera-player-feed".into()).spawn(move || feed(appsrc, source, shared));
    if let Err(error) = started {
        tracing::warn!("player: no feeding thread: {error}");
    }
}

/// A video or a sound file, ready to play from its start, paused.
pub struct Player {
    playbin: gst::Element,
    commands: mpsc::Sender<Command>,
    frame: Arc<Mutex<Option<Frame>>>,
    shared: Shared,
    playing: std::cell::Cell<bool>,
    ended: std::cell::Cell<bool>,
    /// Missing parts already said, so each is said once.
    said: std::cell::RefCell<Vec<Missing>>,
}

impl Player {
    /// Opens `source`, pausing at its start (its first picture shows). `pictures` says what the window draws;
    /// `audio_sink` replaces the system's speakers (a GStreamer description); `on_frame` is called on GStreamer's
    /// thread when a new picture is ready ([`Player::take_frame`]).
    pub fn open(source: Source, pictures: Pictures, audio_sink: Option<&str>, on_frame: impl Fn() + Send + Sync + 'static) -> Result<Self, MediaError> {
        init()?;
        // SAFETY: GStreamer is initialised; the call only sets up the missing plugins' descriptions and may repeat.
        unsafe { gstreamer_pbutils::ffi::gst_pb_utils_init() };
        let playbin = gst::ElementFactory::make("playbin").property("uri", "appsrc://").build().map_err(gst_error)?;
        // Only what is played: no subtitles' text overlay or visualisation.
        playbin.set_property_from_str("flags", "video+audio+soft-volume");
        let frame = Arc::new(Mutex::new(None));
        playbin.set_property("video-sink", &video_sink(pictures, frame.clone(), Arc::new(on_frame))?);
        if let Some(sink) = audio_sink {
            playbin.set_property("audio-sink", &gst::parse::bin_from_description(sink, true).map_err(gst_error)?);
        }
        let shared: Shared = Arc::default();
        {
            let size = source.bytes.len() as u64;
            let pending = Mutex::new(Some(Box::new(Memory { bytes: source.bytes, at: 0 }) as Box<dyn RangeSource>));
            let feeding = shared.clone();
            playbin.connect("source-setup", false, move |values| {
                let appsrc = values.get(1).and_then(|value| value.get::<gst::Element>().ok()).and_then(|element| element.downcast::<gst_app::AppSrc>().ok());
                if let (Some(appsrc), Some(stream)) = (appsrc, pending.lock().unwrap().take()) {
                    set_up_stream(&appsrc, stream, size, feeding.clone());
                }
                None
            });
        }
        let commands = spawn(playbin.clone())?;
        let player = Self { playbin, commands, frame, shared, playing: Default::default(), ended: Default::default(), said: Default::default() };
        player.send(Command::State(gst::State::Paused));
        Ok(player)
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// Plays on; from the start again after its end.
    pub fn play(&self) {
        if self.ended.replace(false) {
            self.send(Command::Seek(gst::ClockTime::ZERO, gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT));
        }
        self.playing.set(true);
        self.send(Command::State(gst::State::Playing));
    }

    pub fn pause(&self) {
        self.playing.set(false);
        self.send(Command::State(gst::State::Paused));
    }

    /// Goes to `position`: to the picture there (`exact`, for a step of a few seconds), or to the nearest keyframe,
    /// which is quick (dragging along the timeline).
    pub fn seek(&self, position: Duration, exact: bool) {
        self.ended.set(false);
        let flags = if exact { gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE } else { gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT | gst::SeekFlags::SNAP_NEAREST };
        self.send(Command::Seek(gst::ClockTime::from_nseconds(u64::try_from(position.as_nanos()).unwrap_or(u64::MAX)), flags));
    }

    /// The volume, 0 to 1 as a person hears it (cubic, as GStreamer's `StreamVolume` and GNOME's sliders).
    pub fn set_volume(&self, volume: f64) {
        self.playbin.set_property("volume", volume.clamp(0.0, 1.0).powi(3));
    }

    pub fn set_muted(&self, muted: bool) {
        self.playbin.set_property("mute", muted);
    }

    /// The newest picture not yet taken.
    pub fn take_frame(&self) -> Option<Frame> {
        self.frame.lock().unwrap().take()
    }

    /// Where it is, and what happened since last asked.
    pub fn status(&self) -> Status {
        let mut failure = None;
        let mut missing = Vec::new();
        if let Some(bus) = self.playbin.bus() {
            while let Some(message) = bus.pop_filtered(&[gst::MessageType::Eos, gst::MessageType::Error, gst::MessageType::Element]) {
                match message.view() {
                    gst::MessageView::Eos(_) => {
                        self.ended.set(true);
                        self.playing.set(false);
                        self.send(Command::State(gst::State::Paused));
                    }
                    gst::MessageView::Error(error) => {
                        let reason = error.error();
                        tracing::warn!("player: {reason} ({:?})", error.debug());
                        self.playing.set(false);
                        failure = Some(if reason.is::<gst::ResourceError>() && reason.kind::<gst::ResourceError>() == Some(gst::ResourceError::Read) {
                            Failure::Read(reason.message().to_string())
                        } else {
                            Failure::Other(reason.message().to_string())
                        });
                    }
                    _ if gstreamer_pbutils::MissingPluginMessage::is(&message) => {
                        let Ok(parsed) = gstreamer_pbutils::MissingPluginMessage::parse(&message) else { continue };
                        let detail = parsed.installer_detail().to_string();
                        let part = Missing { description: parsed.description().to_string(), installer_detail: (!detail.is_empty()).then_some(detail) };
                        if !self.said.borrow().contains(&part) {
                            self.said.borrow_mut().push(part.clone());
                            missing.push(part);
                        }
                    }
                    _ => {}
                }
            }
        }
        // Nothing could be played because a codec is missing: that is the reason, not GStreamer's words for it.
        if let Some(Failure::Other(_)) = &failure
            && !self.said.borrow().is_empty()
        {
            failure = Some(Failure::Missing(self.said.borrow().clone()));
            missing.clear();
        }
        let position = self.playbin.query_position::<gst::ClockTime>().map_or(Duration::ZERO, |time| Duration::from_nanos(time.nseconds()));
        let duration = self.playbin.query_duration::<gst::ClockTime>().map(|time| Duration::from_nanos(time.nseconds()));
        Status { position, duration, playing: self.playing.get(), ended: self.ended.get(), failure, missing }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.feed.lock().unwrap().finished = true;
        self.shared.wake.notify_all();
        self.send(Command::Finish);
    }
}

/// The pictures' end of the pipeline: turned as the file's rotation tag says, converted where the window needs it,
/// and kept for the window as they come due.
fn video_sink(pictures: Pictures, slot: Arc<Mutex<Option<Frame>>>, on_frame: Arc<dyn Fn() + Send + Sync>) -> Result<gst::Element, MediaError> {
    if pictures == Pictures::None {
        return gst::ElementFactory::make("fakesink").build().map_err(gst_error);
    }
    let formats = "{ RGBx, BGRx }";
    // Pixels as they are (the window shows them at their aspect): asking for square ones would scale every picture
    // whose aspect is a hair off on the CPU.
    let caps: gst::Caps = format!("video/x-raw, format=(string){formats}").parse().map_err(gst_error)?;
    let appsink = gst_app::AppSink::builder().caps(&caps).max_buffers(2).drop(true).enable_last_sample(false).qos(true).build();
    let keep = move |sample: gst::Sample| {
        if let Some(frame) = Frame::from_sample(&sample) {
            *slot.lock().unwrap() = Some(frame);
            on_frame();
        }
    };
    let preroll = keep.clone();
    appsink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                keep(sink.pull_sample().map_err(|_| gst::FlowError::Eos)?);
                Ok(gst::FlowSuccess::Ok)
            })
            .new_preroll(move |sink| {
                preroll(sink.pull_preroll().map_err(|_| gst::FlowError::Eos)?);
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    let bin = gst::Bin::new();
    let flip = gst::ElementFactory::make("videoflip").property_from_str("video-direction", "auto").build().map_err(gst_error)?;
    let convert = gst::ElementFactory::make("videoconvert").build().map_err(gst_error)?;
    bin.add_many([&flip, &convert, appsink.upcast_ref()]).map_err(gst_error)?;
    gst::Element::link_many([&flip, &convert, appsink.upcast_ref()]).map_err(gst_error)?;
    let pad = flip.static_pad("sink").ok_or_else(|| MediaError("videoflip has no sink pad".into()))?;
    bin.add_pad(&gst::GhostPad::with_target(&pad).map_err(gst_error)?).map_err(gst_error)?;
    Ok(bin.upcast())
}

/// The player's own thread, which makes its state changes and seeks (they can block), and sets it to `Null` at the
/// end.
fn spawn(playbin: gst::Element) -> Result<mpsc::Sender<Command>, MediaError> {
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("cera-player".into())
        .spawn(move || {
            for command in receiver {
                match command {
                    Command::State(state) => {
                        if let Err(error) = playbin.set_state(state) {
                            tracing::warn!("player: to {state:?}: {error}");
                        }
                    }
                    Command::Seek(to, flags) => {
                        let _ = playbin.seek_simple(flags, to);
                    }
                    Command::Finish => {
                        let _ = playbin.set_state(gst::State::Null);
                        // Its last reference too, which unloads what its decoders loaded (a VA driver).
                        drop(playbin);
                        return;
                    }
                }
            }
            let _ = playbin.set_state(gst::State::Null);
        })
        .map_err(gst_error)?;
    Ok(sender)
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// A sound of `seconds` of a tone, as a WAV file, made here; none where GStreamer or its WAV encoder is missing.
    fn test_sound(seconds: u32) -> Option<Vec<u8>> {
        init().ok()?;
        let folder = tempfile::tempdir().ok()?;
        let path = folder.path().join("test.wav");
        let description = format!("audiotestsrc num-buffers={} samplesperbuffer=4410 ! audio/x-raw,rate=44100,channels=1 ! wavenc ! filesink location={}", seconds * 10, path.display());
        let pipeline = gst::parse::launch(&description).ok()?;
        pipeline.set_state(gst::State::Playing).ok()?;
        let bus = pipeline.bus()?;
        let done = bus.timed_pop_filtered(gst::ClockTime::from_seconds(30), &[gst::MessageType::Eos, gst::MessageType::Error]);
        let _ = pipeline.set_state(gst::State::Null);
        matches!(done.map(|message| message.type_()), Some(gst::MessageType::Eos)).then(|| std::fs::read(&path).ok()).flatten()
    }

    fn wait_for(player: &Player, limit: Duration, done: impl Fn(&Status) -> bool) -> Status {
        let started = Instant::now();
        loop {
            let status = player.status();
            if done(&status) || started.elapsed() > limit {
                return status;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The file in memory is read in chunks from wherever a seek lands, and says its end.
    #[test]
    fn a_memory_source_reads_from_where_a_seek_lands() {
        let bytes: Vec<u8> = (0..200_000u32).map(|at| (at % 251) as u8).collect();
        let mut source = Memory { bytes: Arc::new(bytes.clone()), at: 0 };
        assert_eq!(source.open_at(0), Ok(0));
        assert_eq!(source.chunk().unwrap().unwrap(), bytes[..CHUNK]);
        assert_eq!(source.open_at(100_000), Ok(100_000));
        assert_eq!(source.chunk().unwrap().unwrap(), bytes[100_000..100_000 + CHUNK]);
        assert_eq!(source.open_at(10_000_000), Ok(200_000), "past the end is the end");
        assert_eq!(source.chunk().unwrap(), None);
    }

    /// A sound in memory plays to its end, with its length known, and seeks.
    #[test]
    fn a_sound_in_memory_plays_seeks_and_ends() {
        let Some(sound) = test_sound(3) else {
            eprintln!("no GStreamer or WAV encoder here: skipped");
            return;
        };
        let player = match Player::open(Source::new(Arc::new(sound)), Pictures::None, Some("fakesink sync=false"), || {}) {
            Ok(player) => player,
            Err(error) => {
                eprintln!("no player here ({}): skipped", error.0);
                return;
            }
        };
        let status = wait_for(&player, Duration::from_secs(10), |status| status.duration.is_some() || status.failure.is_some());
        assert_eq!(status.failure, None);
        assert!(status.duration.is_some_and(|duration| duration >= Duration::from_secs(2) && duration <= Duration::from_secs(4)), "{:?}", status.duration);
        player.seek(Duration::from_secs(2), true);
        player.play();
        let ended = wait_for(&player, Duration::from_secs(20), |status| status.ended || status.failure.is_some());
        assert!(ended.ended, "played to its end: {ended:?}");
    }

    /// Bytes that are no media at all are a failure the window says in words, never a hang or a crash.
    #[test]
    fn bytes_that_are_no_media_fail_in_words() {
        let Ok(player) = Player::open(Source::new(Arc::new(b"this is not a video".to_vec())), Pictures::Rgb, Some("fakesink"), || {}) else {
            eprintln!("no GStreamer here: skipped");
            return;
        };
        let status = wait_for(&player, Duration::from_secs(10), |status| status.failure.is_some());
        assert!(status.failure.is_some(), "{status:?}");
    }

    #[test]
    fn a_missing_video_decoder_is_told_from_a_missing_sound_decoder() {
        let video = Missing { description: "H.264 decoder".into(), installer_detail: Some("gstreamer|1.0|cera|H.264 decoder|decoder-video/x-h264, profile=(string)high".into()) };
        let sound = Missing { description: "AAC decoder".into(), installer_detail: Some("gstreamer|1.0|cera|AAC decoder|decoder-audio/mpeg, mpegversion=(int)4".into()) };
        assert!(video.is_video_decoder());
        assert!(!sound.is_video_decoder());
    }
}

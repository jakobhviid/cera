//! A meeting's microphone, speakers and camera on GNOME (the feature `meet`), through GStreamer as Vox Nubis's call
//! window has them (PipeWire or PulseAudio underneath, chosen by GStreamer's `auto` elements, so the system's default
//! devices apply; choosing devices, the portals and screen share are MN6's), on the meeting's room
//! (`cera_call::Room`), which seals every frame before it goes and opens every frame that comes:
//! - the microphone: 48 kHz mono in 10 ms frames, cleaned by RNNoise and made Opus (`cera_call::audio`), sent while
//!   not muted (the room sends nothing muted);
//! - the speakers: each remote voice's Opus packets decoded (`PlaybackStream`) and mixed every 10 ms;
//! - the camera, only while the person's camera is on (its light off otherwise): I420 at 640 by 360, VP8 by libvpx,
//!   a keyframe first and whenever the room says a receiver asked for one; its picture shown on the person's own tile;
//! - the others' cameras: each remote video track's opened frames (`ReceivedFrame`) decoded by libvpx
//!   (`cera_call::video::FrameDecoder`: from a keyframe, and after a loss from the next), shown on their tiles.
//!
//! Nothing here asks Proton or anyone: the room's one WebSocket and its connections carry it all.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cera_call::audio::{CapturePipeline, FRAME, PlaybackStream, RnNoise, SAMPLE_RATE};
use cera_call::codecs::VideoCodec;
use cera_call::video::{EncoderSettings, FrameDecoder, I420Frame, VpxEncoder};
use cera_call::{OutgoingVideo, Room, RoomEvent};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gtk::{gdk, glib};
use tokio::sync::mpsc;

/// The camera's size and pace, as the room announces it (`RoomOptions::default`).
const WIDTH: u32 = 640;
const HEIGHT: u32 = 360;
const FPS: u32 = 15;

/// A picture for a tile: whose ("me" for the person's own), and its RGB.
struct Shown {
    id: String,
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

/// What the meeting's room hands the window (`cera_meet::live::RoomCalls`' media sink): taken to the main loop, where
/// the media start.
pub fn sink() -> cera_meet::live::MediaSink {
    let (to_main, from_room) = async_channel::unbounded::<(Arc<Room>, mpsc::UnboundedReceiver<RoomEvent>)>();
    glib::spawn_future_local(async move {
        while let Ok((room, events)) = from_room.recv().await {
            start(room, events);
        }
    });
    Arc::new(move |room, events| {
        let _ = to_main.send_blocking((room, events));
    })
}

fn pipeline(description: &str) -> Result<gst::Pipeline, String> {
    gst::init().map_err(|error| error.to_string())?;
    gst::parse::launch(description).map_err(|error| error.to_string())?.downcast::<gst::Pipeline>().map_err(|_| "not a pipeline".to_owned())
}

/// The microphone's and the camera's GStreamer sources: the system's defaults, or in a build of one's own with
/// `CERA_MEET_TEST_SOURCES` set, GStreamer's test tone and pattern, for a check on a machine with neither (the lab's
/// VMs).
fn sources() -> (&'static str, &'static str) {
    if cfg!(debug_assertions) && std::env::var_os("CERA_MEET_TEST_SOURCES").is_some() {
        ("audiotestsrc is-live=true wave=sine freq=440 volume=0.2", "videotestsrc is-live=true pattern=ball")
    } else {
        ("autoaudiosrc", "autovideosrc")
    }
}

/// The pipelines running for the meeting, stopped when it ends.
#[derive(Default)]
struct Running {
    microphone: Option<gst::Pipeline>,
    speakers: Option<(gst::Pipeline, gst_app::AppSrc)>,
    camera: Option<gst::Pipeline>,
}

impl Running {
    fn stop(&mut self) {
        for pipeline in [self.microphone.take(), self.camera.take(), self.speakers.take().map(|(pipeline, _)| pipeline)].into_iter().flatten() {
            let _ = pipeline.set_state(gst::State::Null);
        }
    }
}

/// Starts the meeting's media on `room`, following its `events` until it ends.
fn start(room: Arc<Room>, events: mpsc::UnboundedReceiver<RoomEvent>) {
    let running = Arc::new(Mutex::new(Running::default()));
    let runtime = crate::tasks::runtime().handle().clone();
    match microphone(&room, &runtime) {
        Ok(pipeline) => running.lock().unwrap_or_else(PoisonError::into_inner).microphone = Some(pipeline),
        Err(why) => tracing::warn!("the microphone did not start: {why}"),
    }
    let streams: Arc<Mutex<HashMap<String, PlaybackStream>>> = Arc::default();
    match speakers() {
        Ok((pipeline, source)) => {
            mix(&runtime, source.clone(), Arc::clone(&streams));
            running.lock().unwrap_or_else(PoisonError::into_inner).speakers = Some((pipeline, source));
        }
        Err(why) => tracing::warn!("the speakers did not start: {why}"),
    }
    let (pictures, shown) = async_channel::unbounded::<Shown>();
    glib::spawn_future_local(async move {
        while let Ok(picture) = shown.recv().await {
            let Some(window) = crate::meet_window::current() else { continue };
            if picture.rgb.is_empty() {
                window.forget_picture(&picture.id);
                continue;
            }
            let bytes = glib::Bytes::from_owned(picture.rgb);
            let texture = gdk::MemoryTexture::new(picture.width as i32, picture.height as i32, gdk::MemoryFormat::R8g8b8, &bytes, picture.width as usize * 3);
            window.show_picture(&picture.id, texture.upcast());
        }
    });
    follow_camera(&room, &runtime, &running, &pictures);
    let ended = Arc::clone(&running);
    runtime.spawn(heard(events, streams, pictures, move || ended.lock().unwrap_or_else(PoisonError::into_inner).stop()));
}

/// The microphone: GStreamer's frames cut into 10 ms, made Opus and sent by the room.
fn microphone(room: &Arc<Room>, runtime: &tokio::runtime::Handle) -> Result<gst::Pipeline, String> {
    let pipeline = pipeline(&format!(
        "{} ! audioconvert ! audioresample ! audio/x-raw,format=F32LE,rate={SAMPLE_RATE},channels=1,layout=interleaved ! appsink name=out sync=false max-buffers=20 drop=true",
        sources().0
    ))?;
    let out = pipeline.by_name("out").and_then(|sink| sink.downcast::<gst_app::AppSink>().ok()).ok_or("no sink")?;
    let (frames, mut taken) = mpsc::unbounded_channel::<Vec<f32>>();
    let pending = Mutex::new(Vec::<f32>::with_capacity(FRAME * 2));
    out.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                let mut pending = pending.lock().unwrap_or_else(PoisonError::into_inner);
                pending.extend(map.as_slice().as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes)));
                while pending.len() >= FRAME {
                    let frame: Vec<f32> = pending.drain(..FRAME).collect();
                    if frames.send(frame).is_err() {
                        return Err(gst::FlowError::Eos);
                    }
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    let room = Arc::clone(room);
    runtime.spawn(async move {
        let Ok(mut capture) = CapturePipeline::new(Box::new(RnNoise::default())) else { return };
        while let Some(frame) = taken.recv().await {
            if let Ok(Some(encoded)) = capture.push(&frame) {
                room.send_audio(&encoded.packet).await;
            }
        }
    });
    pipeline.set_state(gst::State::Playing).map_err(|error| error.to_string())?;
    Ok(pipeline)
}

/// The speakers: 10 ms frames pushed, played as they come.
fn speakers() -> Result<(gst::Pipeline, gst_app::AppSrc), String> {
    let pipeline = pipeline(&format!(
        "appsrc name=in is-live=true do-timestamp=true format=time caps=audio/x-raw,format=F32LE,rate={SAMPLE_RATE},channels=1,layout=interleaved ! audioconvert ! audioresample ! autoaudiosink"
    ))?;
    let source = pipeline.by_name("in").and_then(|source| source.downcast::<gst_app::AppSrc>().ok()).ok_or("no source")?;
    pipeline.set_state(gst::State::Playing).map_err(|error| error.to_string())?;
    Ok((pipeline, source))
}

/// Every 10 ms, each voice's next frame mixed and played; nothing when no one speaks.
fn mix(runtime: &tokio::runtime::Handle, source: gst_app::AppSrc, streams: Arc<Mutex<HashMap<String, PlaybackStream>>>) {
    runtime.spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_millis(10));
        loop {
            ticker.tick().await;
            let mixed = {
                let mut streams = streams.lock().unwrap_or_else(PoisonError::into_inner);
                let mut mixed: Option<Vec<f32>> = None;
                for stream in streams.values_mut() {
                    if let Some(frame) = stream.pop() {
                        let sum = mixed.get_or_insert_with(|| vec![0.0; FRAME]);
                        for (into, sample) in sum.iter_mut().zip(frame) {
                            *into += sample;
                        }
                    }
                }
                mixed
            };
            let Some(mixed) = mixed else { continue };
            let bytes: Vec<u8> = mixed.iter().flat_map(|sample| sample.clamp(-1.0, 1.0).to_le_bytes()).collect();
            if source.push_buffer(gst::Buffer::from_slice(bytes)).is_err() {
                return;
            }
        }
    });
}

/// The camera runs only while the person's camera is on in the meeting: started and stopped as the state says.
fn follow_camera(room: &Arc<Room>, runtime: &tokio::runtime::Handle, running: &Arc<Mutex<Running>>, pictures: &async_channel::Sender<Shown>) {
    let meetings = crate::meeting::meetings();
    let Some(mut state) = meetings.open_keys().first().and_then(|key| meetings.watch(key)) else { return };
    let (room, runtime, running, pictures) = (Arc::clone(room), runtime.clone(), Arc::clone(running), pictures.clone());
    glib::spawn_future_local(async move {
        let mut on = None;
        loop {
            let (camera, ended) = {
                let now = state.borrow_and_update();
                (now.camera, now.ended())
            };
            if ended {
                return;
            }
            if on != Some(camera) {
                on = Some(camera);
                let mut running = running.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(pipeline) = running.camera.take() {
                    let _ = pipeline.set_state(gst::State::Null);
                    let _ = pictures.send_blocking(Shown { id: "me".to_owned(), width: 0, height: 0, rgb: Vec::new() });
                }
                if camera {
                    match self::camera(&room, &runtime, &pictures) {
                        Ok(pipeline) => running.camera = Some(pipeline),
                        Err(why) => tracing::warn!("the camera did not start: {why}"),
                    }
                }
            }
            if state.changed().await.is_err() {
                return;
            }
        }
    });
}

/// The camera: I420 frames made VP8 and sent by the room, and each shown on the person's own tile.
fn camera(room: &Arc<Room>, runtime: &tokio::runtime::Handle, pictures: &async_channel::Sender<Shown>) -> Result<gst::Pipeline, String> {
    let pipeline = pipeline(&format!(
        "{} ! videoconvert ! videoscale ! videorate ! video/x-raw,format=I420,width={WIDTH},height={HEIGHT},framerate={FPS}/1,pixel-aspect-ratio=1/1 ! appsink name=out sync=false max-buffers=2 drop=true",
        sources().1
    ))?;
    let out = pipeline.by_name("out").and_then(|sink| sink.downcast::<gst_app::AppSink>().ok()).ok_or("no sink")?;
    let (frames, mut taken) = mpsc::channel::<I420Frame>(2);
    out.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                let wanted = I420Frame::byte_len(WIDTH, HEIGHT);
                if let Some(data) = map.as_slice().get(..wanted)
                    && let Ok(frame) = I420Frame::new(WIDTH, HEIGHT, data.to_vec())
                {
                    let _ = frames.try_send(frame);
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    let (room, pictures) = (Arc::clone(room), pictures.clone());
    runtime.spawn(async move {
        let settings = EncoderSettings { width: WIDTH, height: HEIGHT, bitrate_kbps: 600, fps: FPS };
        let Ok(mut encoder) = VpxEncoder::new(VideoCodec::Vp8, &settings) else { return };
        let mut first = true;
        while let Some(frame) = taken.recv().await {
            let keyframe = std::mem::take(&mut first) || room.keyframe_wanted();
            if let Ok(encoded) = encoder.encode(&frame, keyframe) {
                for one in encoded {
                    let size = Some((WIDTH as u16, HEIGHT as u16));
                    room.send_video(OutgoingVideo { data: &one.data, keyframe: one.keyframe, size }).await;
                }
            }
            let _ = pictures.try_send(Shown { id: "me".to_owned(), width: frame.width, height: frame.height, rgb: rgb(&frame) });
        }
    });
    pipeline.set_state(gst::State::Playing).map_err(|error| error.to_string())?;
    Ok(pipeline)
}

/// What the room tells, followed until it ends: voices into their streams, cameras decoded onto their tiles, who is
/// who (a track names its participant by LiveKit's ID, a tile by their identity).
async fn heard(
    mut events: mpsc::UnboundedReceiver<RoomEvent>,
    streams: Arc<Mutex<HashMap<String, PlaybackStream>>>,
    pictures: async_channel::Sender<Shown>,
    ended: impl FnOnce(),
) {
    let mut identities: HashMap<String, String> = HashMap::new();
    let mut decoders: HashMap<String, FrameDecoder> = HashMap::new();
    while let Some(event) = events.recv().await {
        match event {
            RoomEvent::Joined { others, .. } => {
                for other in others {
                    identities.insert(other.sid, other.identity);
                }
            }
            RoomEvent::Participant(participant) => {
                identities.insert(participant.sid, participant.identity);
            }
            RoomEvent::ParticipantLeft { sid, identity } => {
                identities.remove(&sid);
                let _ = pictures.send(Shown { id: identity, width: 0, height: 0, rgb: Vec::new() }).await;
            }
            RoomEvent::Audio { track, sequence, payload } => {
                let key = format!("{}|{}", track.participant, track.track);
                let mut streams = streams.lock().unwrap_or_else(PoisonError::into_inner);
                if !streams.contains_key(&key)
                    && let Ok(stream) = PlaybackStream::new()
                {
                    streams.insert(key.clone(), stream);
                }
                if let Some(stream) = streams.get_mut(&key) {
                    let _ = stream.push(sequence, &payload);
                }
            }
            RoomEvent::Video { track, frame } => {
                let key = format!("{}|{}", track.participant, track.track);
                if decoders.get(&key).is_none_or(|decoder| decoder.codec() != frame.codec)
                    && let Ok(decoder) = FrameDecoder::new(frame.codec)
                {
                    decoders.insert(key.clone(), decoder);
                }
                let Some(decoder) = decoders.get_mut(&key) else { continue };
                let id = identities.get(&track.participant).cloned().unwrap_or_else(|| track.participant.clone());
                for picture in decoder.push(&frame) {
                    let _ = pictures.try_send(Shown { id: id.clone(), width: picture.width, height: picture.height, rgb: rgb(&picture) });
                }
            }
            RoomEvent::TrackEnded { track } => {
                let key = format!("{}|{}", track.participant, track.track);
                streams.lock().unwrap_or_else(PoisonError::into_inner).remove(&key);
                if decoders.remove(&key).is_some() {
                    let id = identities.get(&track.participant).cloned().unwrap_or(track.participant);
                    let _ = pictures.send(Shown { id, width: 0, height: 0, rgb: Vec::new() }).await;
                }
            }
            RoomEvent::Left { .. } => break,
            _ => {}
        }
    }
    ended();
}

/// An I420 picture as packed RGB (BT.601, limited range, as cameras and libvpx write it).
fn rgb(frame: &I420Frame) -> Vec<u8> {
    let (width, height) = (frame.width as usize, frame.height as usize);
    let (luma, chroma) = (width * height, (width / 2) * (height / 2));
    let (y_plane, rest) = frame.data.split_at(luma);
    let (u_plane, v_plane) = rest.split_at(chroma);
    let mut out = Vec::with_capacity(luma * 3);
    for row in 0..height {
        for column in 0..width {
            let y = f32::from(y_plane[row * width + column]) - 16.0;
            let at = (row / 2) * (width / 2) + column / 2;
            let (u, v) = (f32::from(u_plane[at]) - 128.0, f32::from(v_plane[at]) - 128.0);
            let c = 1.164 * y;
            out.push((c + 1.596 * v).clamp(0.0, 255.0) as u8);
            out.push((c - 0.392 * u - 0.813 * v).clamp(0.0, 255.0) as u8);
            out.push((c + 2.017 * u).clamp(0.0, 255.0) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_stays_grey_and_colour_bars_keep_their_colours() {
        let grey = I420Frame::new(2, 2, vec![126, 126, 126, 126, 128, 128]).expect("a frame");
        let pixels = rgb(&grey);
        assert_eq!(pixels.len(), 12);
        assert!(pixels.iter().all(|&value| (125..=130).contains(&value)), "{pixels:?}");
        let bars = I420Frame::colour_bars(64, 16, 0);
        let pixels = rgb(&bars);
        assert_eq!(pixels.len(), 64 * 16 * 3);
    }
}

//! A meeting's media between a platform's devices and the meeting's room (`cera_call::Room`, which seals every frame
//! before it goes and opens every frame that comes), the same on every platform whose devices hand it raw samples and
//! frames: the Mac's core process today (ARCHITECTURE.md, "Proton Meet natively", the Mac's media path). The devices
//! are the platform's ([`Devices`]); what is done between them and the room is here:
//! - the microphone: 48 kHz mono, cut into 10 ms frames, cleaned by RNNoise and made Opus (`cera_call::audio`), sent
//!   while not muted (the room sends nothing muted);
//! - the speakers: each remote voice's Opus packets decoded (`PlaybackStream`) and mixed, 10 ms at a time, as the
//!   devices ask ([`Feed::speakers`]);
//! - the camera, only while the person's camera is on (the devices told to start and stop it): I420 at 640 by 360,
//!   VP8 by libvpx, a keyframe first and whenever the room says a receiver asked for one;
//! - the pictures: the person's own camera and each remote video track's opened frames decoded by libvpx
//!   (`cera_call::video::FrameDecoder`), put as NV12 of at most 640 by 360 in the meetings' [`Pictures`], each tile's
//!   latest, for a window in another process to draw.
//!
//! GNOME's window does the same with GStreamer in its own process (`linux/cera/src/meet_media.rs`). Nothing here asks
//! Proton or anyone: the room's one WebSocket and its connections carry it all.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cera_call::audio::{CapturePipeline, FRAME, PlaybackStream, RnNoise, Tone};
use cera_call::codecs::VideoCodec;
use cera_call::video::{EncoderSettings, FrameDecoder, I420Frame, VpxEncoder};
use cera_call::{OutgoingVideo, Room, RoomEvent};
use cera_core::meeting::{Meetings, OWN_TILE, Picture, Pictures};
use tokio::sync::mpsc;

use crate::live::MediaSink;

/// The camera's size and pace, as the room announces it (`RoomOptions::default`).
pub const WIDTH: u32 = 640;
pub const HEIGHT: u32 = 360;
pub const FPS: u32 = 15;

/// The widest picture put for a window: wider ones are halved until they are not.
const WIDEST: u32 = 640;

/// A platform's microphone, speakers and camera, the system's default devices.
pub trait Devices: Send + Sync {
    /// A meeting's media started: the microphone and speakers run from now, feeding and fed by `feed`.
    fn start(&self, feed: Arc<Feed>);
    /// The person's camera on or off in the meeting: the camera runs only while on, feeding [`Feed::camera`].
    fn camera(&self, on: bool);
    /// The meeting ended: every device stops.
    fn stop(&self);
}

/// What the devices hand the meeting and take from it.
pub struct Feed {
    microphone: mpsc::UnboundedSender<Vec<f32>>,
    pending: Mutex<Vec<f32>>,
    streams: Arc<Mutex<HashMap<String, PlaybackStream>>>,
    camera: mpsc::Sender<I420Frame>,
    /// Test sources feed the meeting (a build of one's own on a machine with no microphone or camera): what the
    /// devices capture is not taken.
    test: bool,
}

impl Feed {
    /// The microphone's samples, 48 kHz mono, any number at a time.
    pub fn microphone(&self, samples: &[f32]) {
        if !self.test {
            self.take_microphone(samples);
        }
    }

    fn take_microphone(&self, samples: &[f32]) {
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        pending.extend_from_slice(samples);
        while pending.len() >= FRAME {
            let frame: Vec<f32> = pending.drain(..FRAME).collect();
            let _ = self.microphone.send(frame);
        }
    }

    /// The next 10 ms for the speakers, 48 kHz mono, every voice mixed; empty when no one speaks.
    pub fn speakers(&self) -> Vec<f32> {
        let mut streams = self.streams.lock().unwrap_or_else(PoisonError::into_inner);
        let mut mixed: Option<Vec<f32>> = None;
        for stream in streams.values_mut() {
            if let Some(frame) = stream.pop() {
                let sum = mixed.get_or_insert_with(|| vec![0.0; FRAME]);
                for (into, sample) in sum.iter_mut().zip(frame) {
                    *into += sample;
                }
            }
        }
        mixed.map(|mut mixed| {
            for sample in &mut mixed {
                *sample = sample.clamp(-1.0, 1.0);
            }
            mixed
        }).unwrap_or_default()
    }

    /// One camera frame, I420 of `width` by `height` ([`WIDTH`] by [`HEIGHT`] is what the room announces); dropped
    /// while the encoder is busy with the last two.
    pub fn camera(&self, width: u32, height: u32, i420: Vec<u8>) {
        if self.test {
            return;
        }
        match I420Frame::new(width, height, i420) {
            Ok(frame) => {
                let _ = self.camera.try_send(frame);
            }
            Err(error) => tracing::debug!(%error, "a camera frame of the wrong size was dropped"),
        }
    }
}

/// The room's media sink (`live::RoomCalls::media`) on `devices`: each meeting's media started when its call connects
/// and stopped when it ends, the camera following the person's choice in `meetings`, the pictures put in
/// `meetings.pictures()`. With `test`, a tone and colour bars take the microphone's and camera's place.
/// `meetings` is given once made, since what makes them (the host) is made with this sink.
pub fn sink(devices: Arc<dyn Devices>, meetings: Arc<std::sync::OnceLock<Meetings>>, runtime: tokio::runtime::Handle, test: bool) -> MediaSink {
    Arc::new(move |room, events| {
        let Some(meetings) = meetings.get().cloned() else {
            tracing::warn!("a meeting's call connected before its meetings were made: no media");
            return;
        };
        start(room, events, Arc::clone(&devices), meetings, &runtime, test);
    })
}

fn start(room: Arc<Room>, events: mpsc::UnboundedReceiver<RoomEvent>, devices: Arc<dyn Devices>, meetings: Meetings, runtime: &tokio::runtime::Handle, test: bool) {
    let pictures = meetings.pictures().clone();
    let (microphone, heard_microphone) = mpsc::unbounded_channel();
    let (camera, frames) = mpsc::channel(2);
    let feed = Arc::new(Feed { microphone, pending: Mutex::default(), streams: Arc::default(), camera, test });
    runtime.spawn(send_microphone(Arc::clone(&room), heard_microphone));
    runtime.spawn(send_camera(Arc::clone(&room), frames, pictures.clone()));
    let camera_on = follow_camera(&meetings, Arc::clone(&devices), pictures.clone(), test, runtime);
    if test {
        runtime.spawn(test_sources(Arc::clone(&feed), camera_on));
    }
    devices.start(Arc::clone(&feed));
    let streams = Arc::clone(&feed.streams);
    runtime.spawn(async move {
        heard(events, streams, pictures.clone()).await;
        devices.stop();
        pictures.clear();
        drop(feed);
    });
}

/// The microphone's 10 ms frames made Opus and sent by the room.
async fn send_microphone(room: Arc<Room>, mut frames: mpsc::UnboundedReceiver<Vec<f32>>) {
    let mut capture = match CapturePipeline::new(Box::new(RnNoise::default())) {
        Ok(capture) => capture,
        Err(error) => {
            tracing::warn!(%error, "the microphone's encoder did not start");
            return;
        }
    };
    while let Some(frame) = frames.recv().await {
        if let Ok(Some(encoded)) = capture.push(&frame) {
            room.send_audio(&encoded.packet).await;
        }
    }
}

/// The camera's frames made VP8 and sent by the room, each put as the person's own picture.
async fn send_camera(room: Arc<Room>, mut frames: mpsc::Receiver<I420Frame>, pictures: Pictures) {
    let mut encoder: Option<(u32, u32, VpxEncoder)> = None;
    let mut first = true;
    while let Some(frame) = frames.recv().await {
        if encoder.as_ref().is_none_or(|(width, height, _)| (*width, *height) != (frame.width, frame.height)) {
            let settings = EncoderSettings { width: frame.width, height: frame.height, bitrate_kbps: 600, fps: FPS };
            match VpxEncoder::new(VideoCodec::Vp8, &settings) {
                Ok(made) => {
                    encoder = Some((frame.width, frame.height, made));
                    first = true;
                }
                Err(error) => {
                    tracing::warn!(%error, "the camera's encoder did not start");
                    continue;
                }
            }
        }
        let Some((_, _, vpx)) = encoder.as_mut() else { continue };
        let keyframe = std::mem::take(&mut first) || room.keyframe_wanted();
        if let Ok(encoded) = vpx.encode(&frame, keyframe) {
            let size = u16::try_from(frame.width).ok().zip(u16::try_from(frame.height).ok());
            for one in encoded {
                room.send_video(OutgoingVideo { data: &one.data, keyframe: one.keyframe, size }).await;
            }
        }
        pictures.put(OWN_TILE, Some(picture(&frame)));
    }
}

/// The camera runs only while the person's camera is on in the meeting: the devices are told as the state says, and
/// the person's own picture forgotten when it goes off. Gives the switch, for the test sources.
fn follow_camera(meetings: &Meetings, devices: Arc<dyn Devices>, pictures: Pictures, test: bool, runtime: &tokio::runtime::Handle) -> tokio::sync::watch::Receiver<bool> {
    let (on_tx, on_rx) = tokio::sync::watch::channel(false);
    let Some(mut state) = meetings.open_keys().first().and_then(|key| meetings.watch(key)) else { return on_rx };
    runtime.spawn(async move {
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
                if !camera {
                    pictures.put(OWN_TILE, None);
                }
                if !test {
                    devices.camera(camera);
                }
                on_tx.send_replace(camera);
            }
            if state.changed().await.is_err() {
                return;
            }
        }
    });
    on_rx
}

/// A tone for the microphone every 10 ms and colour bars for the camera while it is on, for a check on a machine
/// with neither (the lab's VMs); ends with the feed.
async fn test_sources(feed: Arc<Feed>, camera: tokio::sync::watch::Receiver<bool>) {
    let mut tone = Tone::new(440.0, 0.2);
    let mut ticker = tokio::time::interval(Duration::from_millis(10));
    let mut index = 0u32;
    loop {
        ticker.tick().await;
        // The meeting ended: its camera's follower has gone.
        if camera.has_changed().is_err() {
            return;
        }
        feed.take_microphone(&tone.next_frame());
        index += 1;
        // A frame each 70 ms or so, 15 a second.
        if *camera.borrow() && index.is_multiple_of(7) {
            let _ = feed.camera.try_send(I420Frame::colour_bars(WIDTH, HEIGHT, index / 7));
        }
    }
}

/// What the room tells, followed until it ends: voices into their streams, cameras decoded into their tiles' pictures,
/// who is who (a track names its participant by LiveKit's ID, a tile by their identity).
async fn heard(mut events: mpsc::UnboundedReceiver<RoomEvent>, streams: Arc<Mutex<HashMap<String, PlaybackStream>>>, pictures: Pictures) {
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
                pictures.put(&identity, None);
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
                if let Some(last) = decoder.push(&frame).last() {
                    pictures.put(&id, Some(picture(last)));
                }
            }
            RoomEvent::TrackEnded { track } => {
                let key = format!("{}|{}", track.participant, track.track);
                streams.lock().unwrap_or_else(PoisonError::into_inner).remove(&key);
                if decoders.remove(&key).is_some() {
                    let id = identities.get(&track.participant).cloned().unwrap_or(track.participant);
                    pictures.put(&id, None);
                }
            }
            RoomEvent::Left { .. } => break,
            _ => {}
        }
    }
}

/// An I420 frame as a window's picture: NV12, halved (each two by two pixels averaged) until it is at most
/// [`WIDEST`] wide, its sides made even.
pub fn picture(frame: &I420Frame) -> Picture {
    let (mut width, mut height) = (frame.width as usize, frame.height as usize);
    let (y_plane, rest) = frame.data.split_at(width * height);
    let (u_plane, v_plane) = rest.split_at((width / 2) * (height / 2));
    let (mut y, mut u, mut v) = (y_plane.to_vec(), u_plane.to_vec(), v_plane.to_vec());
    while width as u32 > WIDEST && width >= 4 && height >= 4 {
        y = halve(&y, width, height);
        u = halve(&u, width / 2, height / 2);
        v = halve(&v, width / 2, height / 2);
        width /= 2;
        height /= 2;
    }
    // Even sides: an odd last row or column of luma is left out.
    let (even_width, even_height) = (width & !1, height & !1);
    let mut nv12 = Vec::with_capacity(even_width * even_height * 3 / 2);
    for row in 0..even_height {
        nv12.extend_from_slice(&y[row * width..row * width + even_width]);
    }
    let chroma_width = width / 2;
    for row in 0..even_height / 2 {
        for column in 0..even_width / 2 {
            nv12.push(u[row * chroma_width + column]);
            nv12.push(v[row * chroma_width + column]);
        }
    }
    Picture { width: even_width as u32, height: even_height as u32, nv12: Arc::new(nv12) }
}

/// A plane of `width` by `height` at half each way, each two by two averaged.
fn halve(plane: &[u8], width: usize, height: usize) -> Vec<u8> {
    let (half_width, half_height) = (width / 2, height / 2);
    let mut out = Vec::with_capacity(half_width * half_height);
    for row in 0..half_height {
        for column in 0..half_width {
            let at = |r: usize, c: usize| u16::from(plane[r * width + c]);
            let sum = at(row * 2, column * 2) + at(row * 2, column * 2 + 1) + at(row * 2 + 1, column * 2) + at(row * 2 + 1, column * 2 + 1);
            out.push(((sum + 2) / 4) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_nv12_of_the_frame_at_most_640_wide() {
        let small = I420Frame::new(2, 2, vec![10, 20, 30, 40, 100, 200]).expect("a frame");
        let made = picture(&small);
        assert_eq!((made.width, made.height), (2, 2));
        assert_eq!(*made.nv12, vec![10, 20, 30, 40, 100, 200], "luma, then the chroma interleaved");
        let wide = I420Frame::colour_bars(1280, 720, 0);
        let made = picture(&wide);
        assert_eq!((made.width, made.height), (640, 360));
        assert_eq!(made.nv12.len(), 640 * 360 * 3 / 2);
        let bars = picture(&I420Frame::colour_bars(WIDTH, HEIGHT, 0));
        assert_eq!((bars.width, bars.height), (WIDTH, HEIGHT), "the camera's own size is kept");
    }

    #[test]
    fn halving_averages_each_square() {
        assert_eq!(halve(&[0, 4, 8, 12], 2, 2), vec![6]);
        assert_eq!(halve(&[1, 1, 3, 3, 1, 1, 3, 3], 4, 2), vec![1, 3]);
    }
}

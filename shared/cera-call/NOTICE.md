# Where this crate comes from

Its engine is a copy of Vox Nubis's `shared/vox-call` (github.com/jakobhviid/vox-nubis), revision `76c9a3d`
(vox-call's last change there `4875ca2`, 2026-12-26), taken on 2026-12-31 for native Proton Meet (ROADMAP.md, "Proton
Meet inside Cera", MN3). MIT licensed, as Vox Nubis is; its notice is in THIRD-PARTY-NOTICES.md, "Vox Nubis". Cera as
a whole is AGPL-3.0-only, which may include MIT code. "ARCHITECTURE.md" in the copied files' comments is Vox Nubis's.

A copy, not a dependency: Cera builds from its own tree alone, and Vox Nubis is never changed from here. A fix on
either side is carried over by hand, and noted here with the revision it came from.

| File | From vox-call | Changed |
|---|---|---|
| `src/audio.rs` | `src/audio.rs` | Unchanged |
| `src/video.rs`, `src/video/probe.rs`, `src/video/sender.rs` | the same | Built only with the feature `video` (the system's libvpx). `FrameDecoder` (Cera's) takes the platform's `DecoderFactory`, hardware first, libvpx or the platform's software decoder after three failures, as Vox's `VideoReceiver` does; `VideoSource::with_fps`, its encoders made for the source's own frame rate (Cera's camera 15, screen 10). Otherwise unchanged |
| `src/codecs.rs` | `src/codecs.rs` | The VP9 payloader packetizes a frame as its encoder described it (`FrameInfo`, `Vp9Payloader::frame`, `VideoPayloader`), since a sealed VP9 frame shows nothing of itself; the bitstream is still read where nothing is given. A test of it. `MeetCodecs` (Cera's): Meet's choice on `CodecPlan`, AV1 left out, VP8 as LiveKit's backup, and `CERA_VIDEO_CODECS` for checks |
| `src/engine.rs` | `src/engine.rs` | The screen's second sender made general (W27P1): lanes, video senders added by name with codecs of their own (`add_lane`, `send_lane_frame`, `take_lane_feedback`, `remove_lane`; the feedback interceptor follows each lane's SSRC), and the camera's codecs fewer than the link's where asked (`LinkConfig::camera_codecs`), for LiveKit's backup codec. Before that: Talk's types out (`PeerKey`, `Candidate`, `IceServer` are the engine's own); Talk's `status` channel replaced by data channels the caller names, binary and text (`LinkConfig::data_channels`, `PeerLink::send_data`, `LinkEvent::Data`); the answering DTLS role a setting (`DtlsRole`); the tracks' names the caller's (`TrackNames`); a link with no receivers of its own (`no_receivers`); each remote track told with its IDs before its packets, its media carrying its number, its end told (`LinkEvent::Track`, `TrackEnded`); a keyframe asked of one track (`request_keyframe_of`); a frame sent with what its encoder said (`send_video_frame`); a second video sender for a screen share on the publisher, its frames and keyframe feedback of their own (`add_screen`, `send_screen_frame`, `take_screen_feedback`, the feedback interceptor following a second SSRC; MN6). Vox's tests kept, the status channel's made a data channel's, two added (the DTLS role, a link's tracks' names) |

Not copied: `src/call.rs` and `src/controller.rs` (Talk's mesh and media server, its signalling and its runtime), whose
place the LiveKit room takes (`src/room.rs`, Cera's own), and `tests/`, `examples/` (Talk's contract and audio
measurements). `src/frames.rs`, `src/assemble.rs` and `src/room.rs` are Cera's, from MN1's live try
(`tools/meet-try`).

## LiveKit's H.264 frame encryption (W27P1)

`src/frames.rs`'s `h264` module follows livekit-client 2.25.0's `src/e2ee/worker/FrameCryptor.ts` and
`src/e2ee/worker/naluUtils.ts` and `src/e2ee/utils.ts` (Apache-2.0, by LiveKit): where a frame's NAL units begin (`findNALUIndices`), how
much stays clear, the start codes made four bytes, the IV drawn again until an IDR slice's PPS ID reads true
(`MAX_PPS_ID_ENCRYPT_ATTEMPTS`), and the RBSP escaping either way (`writeRbsp`, `parseRbsp`, `needsRbspUnescaping`).
It is a rewrite in Rust to Cera's `FrameKey`, not a copy; its tests use LiveKit's own vectors. Apache-2.0 allows it
in Cera's AGPL-3.0 with this notice.

## The SPS's VUI, as libwebrtc writes it (W27P2)

`src/frames.rs`'s `h264::with_vui` follows libwebrtc's `common_video/h264/sps_vui_rewriter.cc` (BSD-3-Clause, the
WebRTC project authors; THIRD-PARTY-NOTICES.md, "WebRTC"): an SPS with no VUI is given `ParseAndRewriteSps`'s VUI
(bitstream restriction only, no reordering, `max_dec_frame_buffering` the SPS's `max_num_ref_frames`), the rest of its
bits copied after it, so Chrome's depacketizer, which rewrites an incoming SPS that lacks it, leaves a sealed keyframe's
clear bytes as they were sealed. A rewrite in Rust, not a copy.

## The GNOME app's encoders and decoders (W27P1)

`linux/cera/src/meet_video.rs` follows Vox Nubis's `linux/vox-linux/src/probe.rs`, `encoder.rs` and `video.rs` at
revision `def56ab`, the same MIT code: the candidates in their order (VA-API low-power, VA-API, NVIDIA, software),
each element tried with a real picture through `cera_call::video::probe`, an H.264 encoder checked for constrained
baseline, the encoders' bitrate and keyframe properties, and the GStreamer encoder and decoder behind
`cera_call::video`'s traits. Cut to Meet's codecs: no dmabuf import (hardware decodes to memory), VP8 decoded by
libvpx, and VP9 by the GPU where the probe found a decoder working there, else by libvpx (W27P2, D-0141). A fix on
either side is carried over by hand.

## The Mac's encoders and decoders (W27P2)

`shared/cera-bridge/src/video.rs` follows Vox Nubis's `shared/vox-bridge/src/video.rs`, and
`mac/Core/Meet/VideoToolboxCoders.swift`, `MeetVideo.swift` and `mac/Tests/VideoChecks.swift` its
`mac/VoxNubis/App/VideoToolboxCoders.swift` and `mac/Tests/VideoChecks.swift`, the same MIT code, taken 2027-01-02
(`mac/Core/Meet/NOTICE.md` lists what changed): the platform's encoders and decoders as UniFFI foreign traits, the
probe of each in hardware then in software through `cera_call::video::probe`, H.264 between Annex B and AVCC, and
VideoToolbox's sessions. Added: VP9 decoded on the media engine where the Mac has VideoToolbox's supplemental VP9
decoder, the stream's `vpcC` record read from its keyframe (`codecs::vp9_format`, Cera's); the probe started by the
first meeting's lobby rather than at launch. A fix on either side is carried over by hand.

## The GNOME app's devices and screen share (MN6)

`linux/cera/src/meet_devices.rs` and `linux/cera/src/meet_screen.rs` follow Vox Nubis's `linux/vox-linux/src/media.rs`
at revision `d29886d` (2026-12-31), the same MIT code: the device monitor's classes and the speaker monitor left out of
the microphones, a microphone or speakers opened by their PipeWire node's name through `pulsesrc` and `pulsesink`, the
Camera portal's remote and a device provider of its own listing the cameras on another remote, the ScreenCast portal's
session held by a task until the share is dropped or the system ends it, and the screen's pixels made square. They are
Cera's own files rewritten to Cera's core (the core orders, words and keeps; these tell it what exists); a fix on
either side is carried over by hand.

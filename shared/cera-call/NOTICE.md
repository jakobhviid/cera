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
| `src/video.rs`, `src/video/probe.rs`, `src/video/sender.rs` | the same | Unchanged; built only with the feature `video` (the system's libvpx), which nothing builds before Meet's window |
| `src/codecs.rs` | `src/codecs.rs` | The VP9 payloader packetizes a frame as its encoder described it (`FrameInfo`, `Vp9Payloader::frame`, `VideoPayloader`), since a sealed VP9 frame shows nothing of itself; the bitstream is still read where nothing is given. A test of it |
| `src/engine.rs` | `src/engine.rs` | Talk's types out (`PeerKey`, `Candidate`, `IceServer` are the engine's own); Talk's `status` channel replaced by data channels the caller names, binary and text (`LinkConfig::data_channels`, `PeerLink::send_data`, `LinkEvent::Data`); the answering DTLS role a setting (`DtlsRole`); the tracks' names the caller's (`TrackNames`); a link with no receivers of its own (`no_receivers`); each remote track told with its IDs before its packets, its media carrying its number, its end told (`LinkEvent::Track`, `TrackEnded`); a keyframe asked of one track (`request_keyframe_of`); a frame sent with what its encoder said (`send_video_frame`). Vox's tests kept, the status channel's made a data channel's, two added (the DTLS role, a link's tracks' names) |

Not copied: `src/call.rs` and `src/controller.rs` (Talk's mesh and media server, its signalling and its runtime), whose
place the LiveKit room takes (`src/room.rs`, Cera's own), and `tests/`, `examples/` (Talk's contract and audio
measurements). `src/frames.rs`, `src/assemble.rs` and `src/room.rs` are Cera's, from MN1's live try
(`tools/meet-try`).

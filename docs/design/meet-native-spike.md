# Proton Meet natively: what the second spike found

The spike ROADMAP.md asks for in "Proton Meet inside Cera", "The order", step 2 (MT-native), read on 2026-12-31. The
question: could Cera join Proton Meet natively in Rust, on Vox Nubis's call engine (`vox-call`: webrtc-rs, Opus, VP8
and VP9, calls through a media server), instead of Proton's web client in a window (`docs/design/meet-spike.md`)?
What was read: Meet's web client in `../proton-ref/WebClients` (321ec530, 2026-12-25), its history on GitHub, Proton's
Meet repositories on GitHub (`ProtonMeet/mobile-app` at 094c1b85, 2026-10-23; `meet-client`, `meet-common`,
`meet-type`), `livekit-client` 2.25.0 (the version Meet pins) and the `livekit-signaling` 0.4.3 crate, and Vox Nubis
at 76c9a3d. Everything was read in `~/scratch/meet-native/` and nothing of it was run.

**The live try was not made.** It needs Proton's Meet core built natively, which runs the build scripts of its
dependencies (Proton's crates and several git repositories). Auto mode refused that build as running downloaded code,
so it waits for the maintainer's yes. No meeting was made or joined, no session was forked, and no VM lock was taken.
The answers below come from source, not from a call.

## The answers in short

| Question | Answer |
|---|---|
| 1. `@proton-meet/proton-meet-core` | **Rust built to WebAssembly** (wasm-bindgen), published only on Proton's own npm registry. **Its source is public**: crate `proton-meet-core`, GPL-3.0, in `ProtonMeet/mobile-app` under `rust/crates/meet-core`. It builds natively as well, and Proton's mobile apps use it so. Keys: **MLS** (RFC 9420, `mls-rs`), with the meeting password as a pre-shared key, over Proton's own MLS delivery service. |
| 2. LiveKit's frame encryption | **AES-GCM-128 over each encoded frame**, a few header bytes left in the clear, and the IV and key index in a trailer. Vox's engine packetizes frames itself, so encrypting before packetizing is a hook in two places. |
| 3. LiveKit's signalling from Rust | **LiveKit's own Rust crate `livekit-signaling`** (Apache-2.0, tokio, no libwebrtc) speaks the protobuf over the WebSocket. Unlike Talk: one subscriber connection carries every remote track, tracks are announced before they are published, and data goes as LiveKit's packets. **Simulcast is optional**, and Vox's single layer is accepted. |
| 4. Meet's own API | Joining is the link's info, an SRP proof of the meeting password, a LiveKit access token, then the MLS join (session token, group info, join, a WebSocket). The lobby is MLS join requests. Chat is MLS-encrypted LiveKit data. **`proton-meet-core` changed about 60 times in 16 months**, and the public Rust mirror is about three months behind the web client. |
| 5. What is taken from Vox | Taken as it is: the media (Opus, libvpx, the audio pipeline, codecs, capture), the layout and call basics, and most of both call windows. Changed: the signalling and the connection model, the encryption added, and Meet's layer on top. **Native: about 9 packages for both platforms (7 for GNOME alone)**, against **2 to 3** for the web route. |

## 1. Proton's Meet core

**Read.** The public npm package of that name (versions 1.0.0 to 3.0.0) is not Proton's: it is a
dependency-confusion placeholder by a bug-bounty researcher, whose `preinstall` prints a notice and fails. WebClients'
`.npmrc` takes `@proton-meet` from `pkg.protontech.ch/npm/meet-npm/`, which did not answer from here (a timeout,
so it is likely closed to the public). The web client imports `index_bg.wasm` and wasm-bindgen's `App` class
(`applications/meet/src/app/wasm/`), and runs it in a Web Worker.

**The source.** `ProtonMeet/mobile-app` (GPL-3.0, Flutter with a Rust workspace through flutter_rust_bridge) holds
`rust/crates/meet-core`, package `proton-meet-core`, 47,000 lines, `crate-type = ["rlib", "cdylib"]`, with
wasm-bindgen behind `cfg(target_arch = "wasm32")` and tokio, rusqlite and tokio-tungstenite natively. That is the
npm package's source. Beside it: `meet-mls`, `meet-crypto`, `meet-chat` and **`meet-cli`, a terminal program that
joins a meeting's MLS group natively** (as a guest, from a link and its password) and prints the group key. Its
other dependencies are public: `meet-client`, `meet-common` and `meet-type` on GitHub (GPL-3.0); muon 4.0.0,
proton-crypto and proton-srp on Proton's public Rust registry (`rust-registry.proton.me`, which Cera's SDK already
uses); `mls-rs` and `mimi-rs` from the nexun-foundation forks on GitHub. Only the mobile app's submodule
`vendor/client` points at Proton's internal GitLab, and `ProtonMeet/meet-client` stands in for it. GPL-3.0 goes with
Cera's AGPL-3.0, as Proton's WebClients already do.

**How keys are exchanged.** Each meeting is an MLS group (`mls-rs` with Proton's credentials, SD-CWT by
`esdicawt`). Proton's security model says the meeting password, from the link's `#pwd-…` fragment and never sent to
Proton, is the group's pre-shared key, so only holders of the link derive the keys. The delivery service is
Proton's: `https://meet.proton.me/meet/api/v1/{session, groupInfo, join, joinRequest, ws, …}`, authorized by a
short-lived SD-CWT token from `v1/session`. Each commit (someone joining or leaving) is a new epoch. The client asks
the core for the epoch's key (`getGroupKey`: a base64 secret and the epoch number) and hands it to LiveKit (question
2). Display names, chat and the whiteboard are encrypted with keys from the same group or the password.

**What it means.** Cera does not have to write MLS or reverse anything: it can build Proton's own core natively, as
Proton's mobile apps do. Two limits:
- **One binary cannot hold both.** `proton-meet-core` pins `rusqlite =0.39` (libsqlite3-sys 0.37), while Cera's
  store is libsqlite3-sys 0.36 with SQLCipher, and Cargo links one `sqlite3` per binary. So Meet runs in a helper
  process of Cera's own (`cera-meet`), which also keeps a crash in a call out of the store. Patching the pin would
  be the other way.
- **The public source lags.** The web client pins 1.4.3 (2026-12-11), while the public mirror has 1.3.11 (pinned by
  the web client from 2026-09-21). Proton's mobile apps in the stores run the mirror's version, though, so Proton's
  servers must keep accepting it for as long as they support those apps.

## 2. LiveKit's frame encryption

**Read.** `livekit-client` 2.25.0, `src/e2ee/` (`FrameCryptor.ts`, `utils.ts`, `constants.ts`), and Meet's key
provider (`applications/meet/src/app/utils/ProtonMeetKeyProvider.ts`, and the mobile app's
`lib/helper/extension/proton.meet.key.extension.dart`, which says it must match the web).

**The format, as Meet uses it:**
- **The key:** one shared key for the whole meeting (`sharedKey: true`, no ratchet, `ratchetWindowSize: 0`). The
  epoch's secret is imported as PBKDF2 material and derived to **AES-GCM-128 with PBKDF2-SHA-256, salt
  `LKFrameEncryptionKey`, 100,000 iterations**. Meet's comment says it uses PBKDF2 because the native WebRTC
  library supports only that, and its mobile apps decrypt the web's frames with it.
- **The key index** is `epoch % 256` (a key ring of 256). A receiver keeps earlier epochs' keys by index, so frames
  from a sender still on the old key decrypt during a rotation.
- **Each encoded frame** (before packetizing) becomes `header ‖ AES-GCM(payload, iv, aad = header) ‖ iv(12) ‖ 12 ‖
  key index`. The clear header is 10 bytes of a VP8 keyframe and 3 of a delta frame, the Opus TOC byte (1) for
  audio, nothing for VP9, and up to the slice header for H.264 (with emulation prevention bytes added after
  encrypting). The IV is the SSRC, the RTP timestamp and a counter. A receiver takes it from the trailer, so the
  sender only has to keep it unique. AV1 is not supported by LiveKit's encryption.
- **Server-injected frames:** LiveKit may insert frames ending in a trailer given at joining (`sif_trailer`), which
  a receiver drops rather than decrypts.
- With encryption on, LiveKit's client turns RED (redundant audio) off. Tracks are announced with `encryption: GCM`.

**Vox's engine.** `vox_call::engine` takes an encoded frame in `send_video` and an Opus packet in `send_audio`,
and packetizes them itself (`codecs::payloader`). Received frames come out of webrtc-rs's sample builder before the
decoder. So encryption sits exactly where it must, in two places:
- **Sending:** after the encoder, before the payloader.
- **Receiving:** after depacketizing, before the decoder.
The one change in the engine: Vox's own VP9 payloader reads keyframe and size from the frame (`vp9_header`), which an
encrypted VP9 frame no longer shows, so the encoder passes them along. VP8's keyframe test still works on the clear
bytes. The PBKDF2 derivation (100,000 rounds, tens of milliseconds) runs off the media thread, once per epoch.
Proton's mobile apps show that a native stack interoperates: Flutter's WebRTC with libwebrtc's frame cryptor.
Proton's Flutter app turns encryption off on Linux (`createE2EEOptions`: `if (linux) return null`), since that
stack has no frame cryptor there, so a native Linux client with encryption would be a first.

## 3. LiveKit's signalling, and what the media server expects

**Read.** `livekit-signaling` 0.4.3 (crates.io, Apache-2.0: tokio and tungstenite, prost types from
`livekit-protocol`, no libwebrtc), `livekit-client`'s `SignalClient` and `LocalParticipant`, and Meet's room options
(`WrappedProtonMeetContainer.tsx`).

**Signalling.** A WebSocket to the URL the access token comes with, `/rtc` (a publisher and a subscriber
connection) or `/rtc/v1` (one connection, protocol 18). The crate speaks both, with pings, joining and resuming.
Cera would use it as it is, in place of `talk_api::signaling` and `talk_api::hpb`.

**What LiveKit expects that Talk's calls do not:**
- **The subscriber connection carries every remote track.** The server offers and renegotiates it as tracks come
  and go, and a track is mapped to its participant by its stream ID and `TrackInfo`. Vox has one connection per
  remote publisher (Janus), so this is the engine's main change.
- **Tracks are announced before they are sent** (`AddTrackRequest`: source, kind, size, codec, encryption). The
  screen is a second video track on the publisher's connection, not a connection of its own as in Vox.
- **Data goes as LiveKit's `DataPacket`s** on the `_reliable` and `_lossy` channels: chat, reactions, raised hands.
  Talk's status channel's JSON does not apply.
- **Muting and speaking go through the signalling:** `MuteTrackRequest` out, `SpeakersChanged` in (from the audio
  level header extension, which the audio must carry).
- **Simulcast, dynacast and adaptive stream** are Meet's flags (`MeetSimulcast`, `MeetDynacast`,
  `MeetAdaptiveStream`). A publisher of one layer is valid LiveKit. Vox sends one layer, and already asks a media
  server for a received layer's size (`Receive::Layer`), which maps to `UpdateTrackSettings`. Sending three layers
  would only spare bandwidth in large meetings.
- **Codecs:** Meet publishes VP8 by default, VP9 behind a flag (with a VP8 backup), and H.264 behind another. Vox
  sends VP8 and VP9, and decodes VP8 and VP9 with libvpx and H.264 with the platform's decoder.

Vox's engine runs on webrtc-rs, a Rust port of Pion, and LiveKit's server is built on Pion, which suits
interoperation. Nothing here was tried against Proton's server.

## 4. Meet's own API, and how often it changes

**Read.** `proton-meet-core`'s `infra/meeting_api.rs`, `infra/mls_api.rs`, `infra/ws_client.rs`, `app/join.rs`,
`app/meetings.rs` and `meet-cli`, against the web client's hooks.

- **Joining** (a guest, as `meet-cli` does): `GET meet/v1/meetings/links/{name}/info`, the SRP proof of the
  meeting password (`…/auth`), `…/access-tokens` (LiveKit's token and URL), then MLS: `.well-known/external-sender`,
  `.well-known/cks`, `v1/session`, `v1/groupInfo`, `v1/join`, and the WebSocket `v1/ws`. A signed-in join adds the
  session fork the first spike made (1 request, and 1 ending it with `Child=1`), and the user's keys to read the
  Personal room's password (`core/v4/users`, `addresses`, `keys/salts`).
- **The lobby** is the waiting room: a guest's `v1/joinRequest/{name}` to the MLS service, and the host's admit (an
  MLS welcome) or reject. Locking, removing a participant and ending the meeting are `meet/v1` calls.
- **Participants** come from LiveKit's participant updates and `meet/v1/…/participants`, with names encrypted.
- **Chat, reactions and raised hands** are LiveKit data packets, chat encrypted by the core
  (`composeChatMessage`, `decodeChat`, MIMI content).
- **Requests:** the core polls nothing itself. The app polls Meet's and the core's events (the first spike measured
  6 a minute in a call in the browser), and the MLS WebSocket pings. A native client could keep to fewer.

**How often it changed.** From the web client's history on GitHub (184 commits to Meet's `package.json` since
2025-09-05), the pinned `proton-meet-core` went from 0.2.3 to 1.4.3 in about 60 steps, every week or two, with a
1.0 in January 2026, and `livekit-client` from Proton's fork to 2.25.0. The mobile mirror (533 commits) is published
in batches; its last push was 2026-10-23. A native Cera would follow the mirror, as `follow-proton` follows the SDK,
and would break where Proton changes the MLS service faster than its own mobile apps.

## 5. What of Vox Nubis is taken, what changes, and the cost

Vox Nubis is MIT and the maintainer's own: its code is copied with its notice.

**Taken as it is:** `vox_call::audio` (Opus, noise suppression, echo cancellation), `codecs` and `video` (libvpx,
the platform's encoders and decoders), the media side of `engine` (tracks, RTP, RTCP, PLI); `vox_core::call_layout`,
`mini_call` and most of `call_basics`; Linux's capture and playback (`vox_linux::media`, `video`, `encoder`,
`playback`, the portals); and most of the call windows: GNOME's `call_window.rs` (3,900 lines) and the Mac's
`CallModel`, `CallWindow`, `CallVideo`, `CallAudio` and `ScreenShare` (about 3,100 lines of Swift).

**Changed:** `controller` and `call` (Talk's mesh and Janus give way to LiveKit's two connections, or one), the
signalling (`livekit-signaling`), data channels, the encryption hooks and VP9 payloader, and what is Talk's in the
windows (the conversation's chat beside the call, breakout rooms, recording consent).
**Added:** Meet's layer (the helper process on `proton-meet-core`), the lobby and the host's admit, Meet's chat and
participants, and the meeting's security code (the MLS epoch's display code).

**The estimate, in Cera's packages:**

| Route | Packages | What they are |
|---|---|---|
| Native, shared | 5 | Meet's core in a `cera-meet` helper on `proton-meet-core`, recorded in `third_party/upstream.toml`, with the fork, the Personal room, joining and the lobby, and a budget test on the fake Proton (2). Calls on LiveKit: `vox-call` taken in, LiveKit's signalling and connections, data, muting, resuming (2). Frame encryption and a lab check against Proton's web client, as Vox's `call-interop.sh` (1). |
| Native, GNOME | 2 | Vox's call window and Linux media made Meet's: lobby, tiles, controls, screen share, compact view, chat, participants, reactions, admit. |
| Native, Mac | 2 | The bridge and Vox's Swift call window, in the process mac-process-model.md gives the call. |
| Web, Mac (MT1b) | 1 | The WKWebView window on `meet/web-window-parked`, whose core is built. |
| Web, GNOME (MT2) | 1 to 2 | The Electron helper, an optional download. |

So **native is about 9 packages for both platforms, or 7 for GNOME alone, against 2 to 3 for the web route.**
Native also adds upkeep: following `proton-meet-core` and LiveKit's protocol. The web route's upkeep is Electron's
security releases on GNOME, while Proton keeps its page current.

## The Flatpak

- **Native:** no Chromium. The same finish arguments Vox Nubis's Flatpak has: the camera (PipeWire's camera portal,
  or `--device=all`), `--socket=pulseaudio`, and screen share through the ScreenCast portal. libvpx and Opus come
  from the GNOME runtime or are built in, and Go is needed at build time for proton-crypto, as Cera's SDK already
  needs it. The `cera-meet` helper adds a few megabytes, against about 120 MB for Electron.
- **Web, GNOME:** as `meet-spike.md` says: Electron under zypak, an optional download of about 120 MB.

## Recommendation for the maintainer

1. **The Mac: the web window, MT1b.** It works today with end-to-end encryption, costs 1 package on a branch whose
   core is built, and runs Proton's current client, so Proton's changes cost Cera nothing. Native would add 7
   packages and give the Mac nothing it lacks. Revisit only once a native GNOME call has proved itself, at 2
   packages more then.
2. **GNOME: native, if the live try works; otherwise MT2.** Native costs about 7 packages against MT2's 1 to 2.
   For that it gives:
   - the seamless window by construction, in Cera's own GTK and Vox's call window;
   - no 120 MB Chromium, and no Cera release for each Chromium security fix;
   - an engine the family already keeps.
   Its risks are interoperation with Proton's LiveKit (not tried) and following a public source months behind the
   web, since only the versions Proton's own apps run are certain to stay accepted. The live try decides: one lab
   account in its own Personal room, from a small Rust program on `proton-meet-core` and Vox's engine, against
   Proton's web client on a GNOME VM, every request counted. Either way, all Meet work comes after the first
   release's packages.
3. **To allow the live try:** build `proton-meet-core` and its git dependencies natively in the toolbox (Proton's
   `meet-cli` first, then the try). That is the step auto mode refused.

## MN1: the copy, the build and the live try (2026-12-31)

The first native package (ROADMAP.md, "Proton Meet inside Cera", step 4), on the branch `meet/mn1-core`.

**The copy.** Proton's Meet core and every git dependency it builds on, in `third_party/proton-meet/`, only the paths
Cera builds (each crate's manifest and sources, the workspace roots, the licences), each at the revision Proton's
`rust/Cargo.lock` pins: `ProtonMeet/mobile-app` 094c1b85 (the core 1.3.11, still the mirror's newest on
2026-12-31), its submodule `vendor/client` from `ProtonMeet/meet-client` e613e48 (the mirror leaves the submodule's
pointer out; e613e48 is the last commit before the mirror's, and its crates' dependencies are those the mirror's
lock lists), `meet-common`, `meet-type`, `esdicawt`, nexun's `mls-rs` and `mimi-rs`, OtaK's `mls-spec`, beltram's
`ciborium` and `coset`. 806 files, 8 MB, in a commit of its own; recorded in `third_party/upstream.toml` (ten
sources, one use). Layout and patches: third_party/README.md, "proton-meet".

**The patches,** fourteen, each checked to apply in order to a fresh export of the import and give the tree: the
trimmed workspaces' members; the core's store on Cera's SQLCipher under a key (`rusqlite` 0.38, the SDK's, without
the core's own bundled SQLite, so **one binary holds both and no helper process is needed**); the core as a library
alone; beltram's `ciborium` named by path in Meet's crates alone; Proton's crypto at the SDK's versions and on its
Rust OpenPGP; a request observer before each request the core sends, so Cera counts and guards them; and mls-rs's
async flag set by each crate's `build.rs`.

**The build.** With the maintainer's yes to building Proton's copied code in the toolbox (2026-12-31), the core
builds into `shared/cera-meet` behind the feature `meet`. Four things stopped the first builds, each now a patch or a
pin: `email_address` 0.2.10 breaks `meet-identifiers` (pinned at Proton's 0.2.9); the default gopenpgp backend wants
Go and libclang (Rust OpenPGP instead, as the SDK); `rusqlite` 0.38's value conversion cannot fail where 0.39's can
(one line); and the core's default feature, muon's `unsealed`, is needed for `Environment::new_custom`.

**The glue.** `shared/cera-meet` (feature `meet`) makes the core for one account and nothing more yet:
`Identity::cera` (`linux-mail-cera@<version>`, the user agent `Cera/<version> (linux)`); `Meet::open` (Cera's
identity, the stores under a key, the key passphrase in memory alone, rustls's provider chosen, every request asked
of a count first); `Meet::take_fork` and `Meet::end_fork` (`DELETE core/v4/auth?Child=1`, never `App::logout`);
and `Requests`, the count each request is asked of through patch `meet/0006`, which stops at its limits
(`Limits::JOIN`: 40 a minute, 80 in all) and stays stopped. Without the feature the crate is the identity and the
count, and builds nothing of Proton's.

**The live try** (`tools/meet-try`, its own workspace, so webrtc-rs and Vox's engine stay out of Cera's lock; its
header says how to build and run it). Lab A, on `cera-dev`'s kept session, joined its own Personal room natively on
2026-12-31: Cera's core opened the account; a fork of its session for `linux-mail-cera` went to Meet's core; the
core read the user, found the Personal room among the upcoming meetings, proved the link's password, got LiveKit's
token, made its MLS session and joined the group; Vox's engine (`PeerLink`, VP8 and Opus, no libvpx: the media were
encoded beforehand with ffmpeg) joined the LiveKit room on its own signalling (`livekit-protocol` over a WebSocket,
not LiveKit's crate, which asks its own region and validate requests) and sent a test pattern and a tone,
encrypted with the epoch's frame key (PBKDF2 over the group key, as `frames.rs` has it). Then it left the room, left
the group over the MLS socket, and ended the fork.

Proton's web client checked it, on the GNOME VM `ind-cera-gnome-1` in an Electron window with fake devices (as the
first spike's), joined as a guest from the room's link: it showed the native tile "Jane Doe (Cera)" decrypted, with
Meet's shield, and two participants (review/cera/mn1-c.png, mn1-d.png); its log said end-to-end encryption on for
each, and no frame it could not open. The native side opened the web's frames: in two minutes it sent 6050 audio and
1834 video frames and opened 5823 and 2313 of the web's, 14 failing (most likely the web's first frames at epoch 2,
before the native side had that key; not looked into), none with a key index it did not hold. The group moved from epoch 1 to 2 as the web joined,
and the native key followed. After the native side left, the web was alone in the room and showed "Reconnected" once
(mn1-e.png; its cause not in its log).

Every request of the native run with the web (`--stage media --seconds 120`):

| Who | Requests |
|---|---|
| Cera's core, opening the account and its event loop for the run's two minutes (its guard) | `GET core/v4/features` ×2, `GET feature/v2/frontend`, `POST data/v1/stats/multiple`, `GET core/v6/events/{id}`, `mail/v6/events/{id}`, `contacts/v6/events/{id}` ×5 each: 19 |
| The try, on the account's session (auth paths, which Cera's guard does not count) | `POST auth/v4/sessions/forks`: 1 |
| Meet's core through muon (all at `mail-api.proton.me`) | `GET auth/v4/sessions/forks/{selector}`, `GET core/v4/users`, `GET core/v4/addresses`, `GET meet/v1/meetings/upcoming`, `GET meet/v1/meetings/links/{link}/info`, `POST .../links/{link}/auth`, `GET .../links/{link}`, `POST .../links/{link}/access-tokens`, and at the end `DELETE core/v4/auth?Child=1`: 9 |
| Meet's core to the MLS service (`meet.proton.me/meet/api`) | `POST v1/session`, `GET .well-known/cks`, `GET v1/groupInfo`, `POST v1/groupInfo`, and the MLS WebSocket `v1/ws`: 5 |
| Vox's engine | LiveKit's signalling WebSocket: 1 (then ICE and media to LiveKit's server, no HTTP) |

muon made no request of its own (no token refresh in two minutes); its wire list and the observer's agree. Leaving
sent nothing over HTTP. The web guest, for comparison, made 53 in about seven minutes, among them `GET
meet/api/v1/groupInfo` ×18 (it polls), `POST meet/api/v1/metrics` ×8 and `GET tests/ping` ×6: Meet's own apps ask
more than the native join.

Eight runs in all, each its own fork of lab A's session: the first stopped on rustls's two providers after its fork
was made, before it was taken, so that fork lapsed unused; the seven after each took their fork and ended it with
`Child=1`, and lab A's own session stayed signed in throughout. Two read the API alone (`--stage api`, 5 requests
of the core); three joined and met LiveKit's DTLS trap (the subscriber link never connected and LiveKit sent `Leave`,
reason 14, a third of a second after the publisher connected); the last two joined with both links connected, the
last with the web check.

**Traps met** (ARCHITECTURE.md, "Using the SDK"): rustls's two providers once the core is in the build (`Meet::open`
chooses aws-lc-rs); LiveKit's ICE-lite server wants the client `active` in DTLS where webrtc-rs answers `passive`
(the try puts `a=setup:passive` in LiveKit's offer, for the engine's package to make a setting); the core's
`JoinRequestChange` looked private, so the try told a waiting room's request by its name (it admits at most two; the
Personal room had no waiting room). It is public (`proton_meet_core::domain::room::JoinRequestChange`, through
`pub use models::*`), so MN2 tells it by its kind with no patch.

## MN3: the call engine (2026-12-31)

The second native package, on the branch `meet/mn3-call-engine`: `shared/cera-call`, Vox Nubis's `vox-call` at
76c9a3d (its engine, codecs, audio and video, copied with their notice, `shared/cera-call/NOTICE.md`; Talk's runtime
left out) joined to a LiveKit room of Cera's own (`cera_call::Room`; ARCHITECTURE.md, "Proton Meet natively"). The
room is what Meet's layer (MN2) drives: keys in per epoch, this client's media and data out, the others' media opened
and their data in, as events. Behind the feature `engine`, built and tested by two lines of the gate.

**What the try's two open questions turned out to be:**
- **The DTLS role.** webrtc-rs answers an offer that leaves the role open as the DTLS client, as browsers do, except
  an ICE-lite offer, which it answers as the server; LiveKit's media server is ICE-lite and completes DTLS only as
  the server. So the engine's answering role is a setting (`DtlsRole`), set to the client for LiveKit, which the
  offer's `a=ice-lite` does not override; the offer is no longer edited.
- **The 14 frames that did not open.** Not the key change: the try joined a video frame's RTP packets by timestamp
  as they came, so a frame with a packet lost or reordered was opened broken. The room rebuilds frames with
  webrtc-rs's sample builder, in order, and never opens one missing a packet (`cera_call::assemble`); what does not
  open is counted by why (lost, no key yet, failed, malformed), so a sender ahead in a key change is told apart from a
  broken frame.

**Tested** on a fake LiveKit on loopback (`shared/cera-call/tests/room.rs`), the engine's own links standing in for
the media server: one WebSocket and nothing else, the ICE-lite subscriber offer answered as the DTLS client, both
tracks announced and published, one remote participant's microphone and camera on the one subscriber connection told
by their IDs, frames opened both ways across a key change with none failing, a server-injected frame dropped, data
packets both ways, muting and leaving told to LiveKit; and LiveKit ending the room.

**The live check** (2026-12-31, one run, `tools/meet-try` on `cera_call::Room`, `--seconds 150`): lab A joined its
own Personal room natively as in MN1, and Proton's web client joined as a guest on `ind-cera-gnome-1` (Electron
43.8.12, fake camera and microphone, under the VM's lock). Both links connected at once, the subscriber as the DTLS
client with LiveKit's offer unedited; the web showed the native tile "Jane Doe (Cera)" decrypted with Meet's shield
(review/cera/mn3-a.png), and its log said end-to-end encryption on for each and no frame it could not open. The
group moved from epoch 1 to 2 as the web joined and the native key followed within 0.1 s. In the 89 s the web was
there the native side opened 4426 audio and 1760 video frames of its tracks, with none lost, none without a key,
none failed and no keyframe asked; it sent 6051 audio and 1794 video frames in its 120 s. A chat line typed in the
web (mn3-b.png) reached the engine as one data packet (reading it is MN2's); the web showed the native participant
leaving (mn3-c.png).

Every request of the run:

| Who | Requests |
|---|---|
| Cera's core, opening the account and its event loop for the run (its guard) | `GET core/v4/features` ×2, `GET feature/v2/frontend`, `POST data/v1/stats/multiple`, `GET core/v4/settings`, `GET mail/v4/settings`, `GET mail/v4/conversations`, `GET mail/v4/conversations/count`, `GET mail/v4/messages`, `GET mail/v4/messages/count`, `GET core/v6/events/{id}`, `mail/v6/events/{id}`, `contacts/v6/events/{id}` ×6 each: 28 (the mail reads are the core's own refresh of a store last opened hours before) |
| The try, on the account's session | `POST auth/v4/sessions/forks`: 1 |
| Meet's core through muon | the same 9 as MN1's run, `DELETE core/v4/auth?Child=1` last; the wire list and the observer's agree |
| Meet's core to the MLS service | `POST v1/session`, `GET .well-known/cks`, `GET v1/groupInfo`, `POST v1/groupInfo`, the MLS WebSocket: 5 |
| `cera_call::Room` | LiveKit's signalling WebSocket: 1 (then ICE and media, no HTTP) |

The web guest made 41 in about two and a half minutes, `GET meet/api/v1/groupInfo` ×11 among them. Lab A's own
session stayed signed in; the VM's Electron and the link were removed after.

## MN2: the meeting in the core (2026-12-31)

The third native package, on the branch `meet/mn2-meeting-core`: the meeting as Cera's core's state, run on Meet's
core and `cera_call::Room`, and on the wire for the Mac (ARCHITECTURE.md, "Proton Meet natively" and "The wire",
protocol 29). No window shows it yet (MN4, MN5).

**What is built:**
- `cera_core::meeting`: one meeting at a time, its state, the person's acts, and the rows and words a window draws
  (the lobby, the waiting room, the people, the chat, each ending), built always; `remote::meeting` serves them as
  `View::Meeting` and `ToCore::Meeting`.
- `cera_meet::meeting::run`: the join (the link's password proved, the lobby, Join or a waiting room's request, the
  MLS group, the call with its key in first), the meeting (each epoch's key, the host's Admit and Deny, chat both
  ways in the web client's envelope, the people named by Meet's list) and its end (the call, the group, the fork,
  always), on two traits, so the budget tests run it on fakes.
- `cera_meet::live` (feature `meet`): the traits on Proton's core and `cera_call::Room`, and `MeetHost`, which forks
  the account's session for each meeting (`OpenAccount::meet_fork`) and keeps the core's store under a key of its
  own, removed at the end.
- Waiting rooms: a guest asks and waits, the host is told each request by its kind and admits or denies. Tested on
  the fakes only: the lab's Personal room has no waiting room.

**Budgets** (`shared/cera-meet/tests/budget.rs`, the fake core's requests in the shapes the live runs listed;
`shared/cera-core/tests/core/guard.rs` for the fork and the view): joining alone and leaving, 13 of Meet's core and 1
fork of Cera's core, against MN1's 14 and 1 (the upcoming meetings, read by the try to find the Personal room, are not
needed when a link names the meeting); one LiveKit WebSocket; a minute in a meeting, only the names of who comes in,
one request for a newcomer told twice; leaving from the lobby 8; another name at join 4 more; past the limits
(`Limits::MEETING`, 40 a minute and 200 in all) the meeting stops and still ends its fork. **Only the live check
covers** the MLS service's requests and socket as Proton serves them, the waiting room's requests (no lab room has
one), and the order the core sends them in.

**The live check** (2026-12-31, lab A on `cera-dev`'s kept session, its Personal room, `tools/meet-try --join-link`,
which joins through `Meetings`, `MeetHost` and `meeting::run` as a window will, sending a test pattern and a tone
through the host's media sink). The link came from one `--stage api` run (the fork, the user, its addresses, the
upcoming meetings, the fork's end: 5 of Meet's core). Proton's web client joined as a guest, "Web check", on
`ind-cera-gnome-1` (Electron 43.8.12, fake camera and microphone, under the VM's lock; removed after).
- *Run 1* (Cera first, the web 30 s later): the core's state went Opening, Lobby, Joining, In; the web's guest came in
  as a person and was named "Web check" from Meet's list, lab A as host; the web showed the tile "Jane Doe (Cera)"
  decrypted with Meet's shield (review/cera/mn2-a.png). A line typed in the web reached the core's chat from "Web
  check", and Cera's "Hello from Cera (MN2)" showed in the web from "Jane Doe (Cera)" (mn2-b.png). Cera left after
  two minutes, the web saying it left. It showed two things fixed before run 2: two names requests for the one
  guest (LiveKit told of it twice), and 16 frames not sent because the key went into the call just after the
  publisher connected.
- *Run 2* (the web already in): one names request, the person's own name from the start, no frame held back for a
  key; chat both ways again (mn2-c.png), and the web saw Cera leave (mn2-d.png). Joining after the web, Cera opened
  4415 audio and 1765 video frames of the web's, with 168 counted `no_key` (the web's frames under the epoch before
  Cera's join, which Cera never holds, until the web moved to the new one), one lost and none failed.

Every request of each run:

| Who | Run 1 (150 s asked, 120 s in) | Run 2 (90 s in) |
|---|---|---|
| Cera's core, its event loop while the run lasted (its guard) | `GET core/v4/features` ×2, `GET feature/v2/frontend`, `GET core/v6/events/{id}`, `mail/v6/events/{id}`, `contacts/v6/events/{id}` ×5 each: 18 | the same, the events ×4 each: 15 |
| Cera's core, the fork (counted by its guard) | `POST auth/v4/sessions/forks`: 1 | 1 |
| Meet's core through muon | `GET auth/v4/sessions/forks/{selector}`, `GET core/v4/users`, `GET core/v4/addresses`, `GET meet/v1/meetings/links/{link}/info`, `POST .../auth`, `GET .../links/{link}`, `POST .../access-tokens`, `GET .../participants` ×2, `DELETE core/v4/auth?Child=1`: 10 | the same with `GET .../participants` once: 9 |
| Meet's core to the MLS service | `POST v1/session`, `GET .well-known/cks`, `GET v1/groupInfo`, `POST v1/groupInfo`, the MLS WebSocket: 5 | 5 |
| `cera_call::Room` | LiveKit's signalling WebSocket: 1 | 1 |

muon's wire list and the observer's agree in both; muon made none of its own. Each fork was ended with `Child=1` and
lab A's own session stayed signed in (run 2 and the `--stage api` run each began on it). The web guest made 80 in
about six minutes, among them `GET meet/api/v1/groupInfo` ×33, `POST meet/api/v1/metrics` ×13 and `GET tests/ping`
×11, and `GET .../participants` twice, once for each time Cera came in.


## MN6: devices, screen share and the clear name (2027-01-02)

Checked on `ind-cera-gnome-1` with lab A's Cera window and lab B's `meet-try` in B's own Personal room, both joined
after the clear display name was taken out of the access-token request (patch `meet/0007`; the web client sends only
the sealed one).

- *Second share on real LiveKit.* B's report showed Cera's participant with Microphone, Camera and ScreenShare tracks
  (629 frames opened); after Stop Sharing and Share Screen again, a new ScreenShare track (203 frames). Lost 0, no key
  0, failed 0, malformed 0, keyframes asked 0.
- *Requests.* The core's event loop kept its two requests per kind a minute before, during and after the meeting and
  the shares; the only addition was the fork at opening, `POST auth/v4/sessions/forks`. Choosing a device and sharing
  ask Proton nothing (`tests/core/requests.rs`).
- *Found.* A Meet store left by an app killed mid-meeting made the next open fail ("Database Error: out of memory");
  fixed by removing a leftover store before making one. A PipeWire source made while the lobby was open was not
  reported by the device monitor; fixed with the five-second rescan, seen to update the picker.

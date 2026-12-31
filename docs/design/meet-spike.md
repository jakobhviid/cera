# Proton Meet inside Cera: what the spike found

The spike ROADMAP.md asked for in "Proton Meet inside Cera: a spike first" (maintainer, 2026-12-30), tried on
2026-12-31 with the two lab accounts (free plans), on the GNOME VM `ind-cera-gnome-1` (Fedora 44, GNOME 50) and Mac
test VM 2 (macOS 27.2.1). What was built to try it is on the branch `spike/meet-window` and is never merged:
`spike/meet/meet_window.py` (a WebKitGTK 6 window), `spike/meet/electron/main.js` (an Electron window cut from Proton's
meet-desktop), `spike/meet/mac/MeetWindow.swift` (a WKWebView window), and `cera-dev meet-fork`, `meet-sessions`,
`meet-revoke`, `meet-confirm` (`tools/cera-dev/src/meet.rs`). Screenshots: `review/cera/meet-spike-*.png`.

## The answers in short

| Question | Answer |
|---|---|
| 1. WebKitGTK runs a Meet call? | **No.** Fedora's WebKitGTK and the GNOME runtime's are built without WebRTC, and Meet refuses the browser. **WKWebView on the Mac: yes**, with end-to-end encryption, microphone and screen share. |
| 2. No second sign-in? | **Yes.** A session fork from the kept session: 1 request from Cera, the window signed in at once, and 1 request at close ends the fork. It must be ended with `Child=1`, or the kept session ends with it. |
| 3. Permissions granted without asking? | **Yes, for meet.proton.me only.** The desktop still asks once for each device: GNOME's screen-cast portal for each share, macOS's microphone question once per app, and its share picker for each share. |
| 4. Taking over links? | **Inside Cera: yes**, since Cera already reads Meet links (`cera_calendar::conference`). **From outside: by `proton-meet:`.** Registering that scheme works on GNOME and on the Mac. Plain `https://meet.proton.me` links stay with the browser on both. |
| 5. A stripped Chromium? | **Yes.** Electron 43.8.12, the version Proton's meet-desktop pins, ran the full call on the VM. It costs about 127 MB to download (317 MB unpacked), and Chromium's security updates become Cera's. |

## 1. Does WebKitGTK run a Meet call?

**Tried.** A WebKitGTK 6 window on the VM with `enable-webrtc` and `enable-media-stream` on, WebKit's mock camera
and microphone, and a script at document start reporting what the page has.

**Found.** Fedora 44's WebKitGTK 2.54.3 has no `RTCPeerConnection`, even with `enable-webrtc` on. It does have
`getUserMedia`, `getDisplayMedia`, WebAssembly and workers. The library links no GstWebRTC or GstSDP and contains no
`webrtcbin`, so it was built with WebRTC off. The GNOME Flatpak runtime 51's WebKitGTK reads the same: the same
missing strings, and no GstWebRTC link, although the runtime ships GstWebRTC and libnice for other apps. I read the
runtime's library only, not a live window. Meet's own code decides the rest: `WrappedProtonMeetContainer` shows
`E2eeUnsupportedPage` when LiveKit's `isE2EESupported()` is false, and `useJoinFlow` refuses without
`RTCPeerConnection`. The window signed in by the fork, showed Meet's home page, and on Join showed "Can't join from
this browser: this browser doesn't support the end-to-end encryption Proton Meet uses"
(`meet-spike-webkitgtk-forked-home.png`, `meet-spike-webkitgtk-refused.png`).

**Why.** WebKitGTK's WebRTC through GStreamer is a build option that distributions and the GNOME runtime leave off,
and LiveKit's E2EE needs encoded frame transforms (`RTCRtpScriptTransform`) on top of it. A WebKitGTK built by Cera
with WebRTC on was not tried. It would make Cera ship and patch its own WebKit, which costs more than question 5's
Chromium, and whether the GStreamer backend's script transforms satisfy LiveKit is unknown.

**The Mac, WKWebView.** A one-file WKWebView app (ad-hoc signed, with camera and microphone usage strings), forked
into lab A's Personal meeting room. It has `RTCPeerConnection`, `RTCRtpScriptTransform` and `getDisplayMedia`. Lab A
started the meeting in it, and lab B joined from Electron on the GNOME VM with a fake camera. WKWebView showed B's
end-to-end encrypted video (`meet-spike-wkwebview-call.png`), and A's screen share from WKWebView reached B on Linux
(`meet-spike-wkwebview-share-seen-on-linux.png`). The microphone was granted: macOS asked once, then Meet used the
VM's virtual sound device. The camera was not tried, since the VM has none. Meet's picture-in-picture failed in
WKWebView ("Picture-in-picture failed"), a small gap. The window gave a Safari-like user agent
(`applicationNameForUserAgent = "Version/26.0 Safari/605.1.15"`).

## 2. No second sign-in: the session fork

**Tried.** `cera-dev meet-fork` does what Proton's account page does in `produceFork`. It seals the key password with
a new AES-256-GCM key in the fork's context (payload version 3) and sends `POST auth/v4/sessions/forks` with
`ChildClientID: web-meet` and `Independent: 0`. The window then opens
`https://meet.proton.me/login#selector=…&sk=…&v=2&pv=3&pt=default&state=…&returnUrl=/join/…`. The SDK already has
`Session::fork` and `expose_key_secret`; only the payload had to be added, since `Session::fork` sends none.

**Found.**
- Proton accepted a fork from Cera's own session (`linux-mail-cera`) to `web-meet`. Meet consumed it in WebKitGTK,
  Electron and WKWebView alike, signed in as the account, with no password and no question.
- `returnUrl` in the fragment works: the window lands straight on the meeting's join page, so Join on an event opens
  the meeting itself.
- **Ending the fork must send `DELETE core/v4/auth?Child=1`.** The first try ended the window's session with Meet's
  sign-out call, `DELETE core/v4/auth` without `Child=1`. For a dependent fork that ends the whole session family, and
  it ended cera-dev's kept session for lab A. Proton's web code uses `revoke({ Child: 1 })` exactly when it drops a
  fork it does not keep (`fork/consume.ts`). With `Child=1` the fork ended (200) five times, and the kept sessions
  answered afterwards. The lost kept session was signed in again five minutes later, with no password, by confirming
  cera-dev's device code from lab A's own Cera session on the VM (`cera-dev meet-confirm`, one request, as Proton's
  "sign in with another device" does).
- A forked session is not in `GET auth/v4/sessions`, and the page keeps its token in memory only. A window closed
  without ending its session leaves a fork that nothing can end until the parent session ends. The window must
  therefore end its session itself, before closing, from the page's own cookies.
- Proton's web code does not take a fork in a page whose user agent says `Electron/`: the fork pull answered 422
  three times. With Chrome's user agent it worked at once. Proton's web code treats an "Electron" user agent as one of
  Proton's own desktop apps.
- The window must let `account.proton.me/storage.html` load as a frame (Proton's storage helper) but never navigate
  there.

**Requests.** From Cera, per meeting: **1 at joining** (`POST auth/v4/sessions/forks`) and **1 at closing**
(`DELETE core/v4/auth?Child=1`), both under `auth/`, which Cera's guard does not count today. The Meet page itself,
which is Proton's web client and asks what it asks in any browser: about 20 requests to reach the lobby (the fork's
pull, the user, its key and cookies, features, settings, addresses, events, entitlements, telemetry), about 28 in the
first minute with joining (the link's info and auth, access tokens, participants), then **6 a minute** in the call
(core and Meet events about every 30 s, a ping, stats). It never climbed during the 10 minutes watched. cera-dev's own
opening of an account added 5 per run (features, settings, events, flags), which the running app would already have
made.

## 3. Permissions granted without asking, for meet.proton.me only

**Found.** Each engine lets the window decide per origin, and each try granted camera, microphone and display for
`https://meet.proton.me` and refused anything else:
- **WebKitGTK:** `permission-request` with `UserMediaPermissionRequest`, by the view's origin.
- **Electron:** `setPermissionRequestHandler` and `setPermissionCheckHandler`. The check handler gets an origin with
  a trailing slash, and comparing it as a string refused the devices, so Meet said "Camera and microphone are blocked"
  until it compared origins. Screen share went through `setDisplayMediaRequestHandler` and `desktopCapturer`.
- **WKWebView:** `webView(_:requestMediaCapturePermissionFor:…)` returns `.grant` for meet.proton.me.

**What still asks.** On GNOME, each share shows the screen-cast portal's Share Screen dialog
(`meet-spike-electron-portal.png`). It could be asked once and kept with the portal's restore token, which the
Electron helper would have to support. The camera portal was not reached, since Electron used its fake device. On
the Mac, macOS asked once for the microphone ("Allow MeetWindow to access your microphone",
`meet-spike-wkwebview-tcc-microphone.png`), which Cera's bundle would ask once in its own name, and each share shows
macOS's picker (`meet-spike-wkwebview-share-picker.png`). No Screen Recording question came. Meet itself asks in the
page first ("Allow camera and microphone"), once per device.

**Navigation.** All three windows stayed on meet.proton.me. Every other navigation and new window went to the
default browser (on the VM, to its stand-in handler).

## 4. Taking over links

- **Inside Cera:** `cera_calendar::conference` already recognises `meet.proton.me/join/id-…#pwd-…` links (Join on an
  event, Copy Link). The same match can send Join, a Meet link in a message and the invitation card's link to the Meet
  window instead of the browser, with the fork's `returnUrl` set to the link's path and fragment.
- **From outside, `proton-meet:`:** Meet's web join page offers "Join from Proton Meet app", which opens
  `proton-meet://meet.proton.me/join/…#pwd-…` (`desktopAppDetector.ts`, `tryOpenInDesktopApp`). It can remember the
  choice, and has an "open on load" mode behind a feature flag, off in Safari and Firefox. On the VM, a desktop entry
  with `MimeType=x-scheme-handler/proton-meet` set as the default by `gio mime` received
  `proton-meet://meet.proton.me/join/…#pwd-…` whole from `gio open`. Cera adds it to its desktop file's `MimeType`
  line, and on the Mac to `CFBundleURLTypes`. If Proton's Meet desktop app is installed too, the desktop picks one
  default, and the person chooses.
- **Plain https links from other apps** go to the browser on Linux and to the default browser on the Mac. GNOME has no
  handler by host. On the Mac, only an app named in Proton's `apple-app-site-association` (Proton's own) can claim
  meet.proton.me as a universal link. Without a browser extension, the path is Meet's own "Join from Proton Meet app"
  button, which works once `proton-meet:` is Cera's.

## 5. A stripped Chromium: Electron, as Proton's meet-desktop

**Tried.** Electron 43.8.12 (`electron-v43.8.12-linux-x64.zip`), the version meet-desktop pins (`catalog:legacy`),
with a 140-line `main.js`. It has meet-desktop's rules cut to one window: a partition of its own, the permission
handlers above, a navigation filter, and the session ended on close. It ran on Wayland in the VM's headless GNOME,
with Chromium's sandbox on.

**Found.** Lab A started its Personal meeting room and lab B joined: each window showed the other's decrypted video,
and LiveKit logged "updated e2ee enabled status … true" for both participants (`meet-spike-electron-call.png`). B's
screen share, through the GNOME portal, reached A (`meet-spike-electron-screenshare.png`). The microphone was granted
and published (Chromium's fake device), but the call's sound was not listened to. With two Electron windows, the VM
(2 vCPU, 4 GB) held about 2.5 GB in use and a load of 3.5.

**Cost.**
- **Size:** 127 MB to download, 317 MB unpacked, beside Cera's own build.
- **Security:** Chromium's fixes come every week or two, and each Electron patch release would be a Cera release.
  Following meet-desktop's pin (moving to Electron 45, INWEB-1584) keeps Cera on the version Proton tests Meet with.
- **Licence:** meet-desktop is GPL-3.0, compatible with Cera's AGPL. Electron is MIT, Chromium BSD and others.
- **Code:** a helper process, about 200 lines of JavaScript, started by Cera with the fork's address. Window state,
  links and ending the session stay in Cera's core, and the helper never sees the kept session.

## The Flatpak

- **WebKitGTK:** nothing to gain. The GNOME runtime's WebKitGTK has no WebRTC, so a Meet window in it fails as on
  Fedora.
- **Electron helper:** built on `org.electronjs.Electron2.BaseApp` with `zypak`, so Chromium's sandbox runs inside
  Flatpak's. It needs the camera (`--device=all`, or PipeWire's camera portal), sound (`--socket=pulseaudio`) and
  screen share through the ScreenCast portal (no permission). About +120 MB to the bundle, or a separate download for
  people who want Meet.
- **`proton-meet:`:** a `MimeType` entry in the exported desktop file, which Flatpak allows.
- **The fork:** no change. Requests go from the core as now, and the helper is given an address.

## Free accounts

Both lab accounts are free. Each has a Personal meeting room, made by Proton, and can create meetings and rooms;
Meet's banner offers "Unlock unlimited meeting", so free meetings are limited. The call held two participants for
about 10 minutes, and no limit showed. The spike used lab A's existing Personal meeting room, so **it made no
meetings**, and none are left to delete.

## Recommendation for the maintainer

1. **The Mac: build it with WKWebView.** It works today: E2EE, the microphone, screen share, the fork and per-origin
   grants. Cost: one window type in the Mac app; the fork and the `Child=1` ending in the core; camera and microphone
   usage strings and entitlements in the bundle; `proton-meet:` in `CFBundleURLTypes`. Picture-in-picture would
   wait. The camera needs one check on real hardware.
2. **GNOME: decide between two.** WebKitGTK cannot do it, and will not until distributions and the GNOME runtime
   build it with WebRTC.
   - **(a) An Electron helper, as an optional part** (recommended if Meet inside Cera is wanted on Linux now). It ran
     the whole call. Cost: about 120 MB, a release with each Electron security patch, and zypak in the Flatpak.
   - **(b) The browser, signed in by the fork:** open the same `meet.proton.me/login#selector=…&returnUrl=…` address
     in the person's browser. There is still no second sign-in, it costs nothing, and it works in any browser that
     runs Meet. But it is a browser tab, and Cera cannot end the fork when the tab closes, so each meeting leaves a
     session until the kept session ends. Ending it a few hours later from the core would need the fork's UID, which
     only the page learns.
3. **Either way,** register `proton-meet:` and route Cera's own Meet links to the Meet window. Add the two fork
   requests to the guard's counted kinds and to a request-budget test against the fake Proton (`tests/core/guard.rs`).
   Write down in ARCHITECTURE.md, "Using the SDK", the traps found: `Child=1` when ending a fork, the 422 under an
   Electron user agent, the fork missing from the session list, and the storage frame.

## What the spike changed on the lab accounts

- **Forked sessions:** eleven forks were made (lab A nine, lab B two). Five were ended with `Child=1`, by the window
  closing (200 each). Lab A's first two ended with the kept session they were forked from. One was refused, since its
  parent had ended. For three made under Electron's user agent, the page's fork pull answered 422. If an earlier pull
  that the page cut short made a session there, it was a child of lab A's new kept session that the page never held,
  and it ends with that session.
- **The kept sessions:** cera-dev's lab A session ended once by the spike (see 2) and was signed in again from the
  VM's own lab A session, with no password and no CAPTCHA. Lab B's, and both labs' sessions on the VMs, were never
  touched.
- **Left on the VMs:** nothing of the spike on the GNOME VM (the window, Electron, the `proton-meet:` handler and
  cera-dev removed). On Mac test VM 2, a microphone grant for the spike's bundle ID, `dev.hviid.Cera.MeetSpike`, stays
  in macOS's privacy database: `tccutil` could not find the removed app, and SSH cannot open the database. It names
  an app that no longer exists.

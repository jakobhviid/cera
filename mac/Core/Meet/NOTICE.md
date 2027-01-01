# Where this folder comes from

`MeetDevices.swift` adapts Vox Nubis's Mac call media (github.com/jakobhviid/vox-nubis, `mac/VoxNubis/App/`), taken on
2027-01-02 for Cera's Meet window on the Mac (ROADMAP.md, "Proton Meet inside Cera", MN5). MIT licensed, as Vox Nubis
is; its notice is in THIRD-PARTY-NOTICES.md, "Vox Nubis" (the same copy `shared/cera-call/NOTICE.md` names).

| Here | From Vox Nubis | Changed |
|---|---|---|
| `MeetAudio`, `SampleRing` | `CallAudio.swift` | The system's default devices only (no device choice, no test tone, no level meter, no restart on a device's change: MN6's); the pump feeds `CallFeed` (cera-bridge) in place of Vox's `CallSession` |
| `MeetCamera` | `CallVideo.swift`, `CameraCapture` | The system's default camera only, no test source (the bridge's own takes its place), no own tile drawn here: each frame goes to the meeting as I420, whose picture comes back to Cera Mail over the wire |

Not taken: `CallModel.swift` and `CallWindow.swift` (Talk's call, drawn by Cera Mail from the core's rows instead,
`mac/Mail/Meet/`), `VideoToolboxCoders.swift` (H.264; Meet's calls are VP8 through libvpx in the bridge) and
`ScreenShare.swift` (MN6).

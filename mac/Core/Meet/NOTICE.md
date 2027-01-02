# Where this folder comes from

`MeetDevices.swift`, `MeetScreen.swift`, `MeetVideo.swift` and `VideoToolboxCoders.swift` adapt Vox Nubis's Mac call media (github.com/jakobhviid/vox-nubis,
`mac/VoxNubis/App/`), taken on 2027-01-02 for Cera's Meet window on the Mac (ROADMAP.md, "Proton Meet inside Cera",
MN5, and MN8 for the devices' choice and the screen). MIT licensed, as Vox Nubis is; its notice is in
THIRD-PARTY-NOTICES.md, "Vox Nubis" (the same copy `shared/cera-call/NOTICE.md` names).

| Here | From Vox Nubis | Changed |
|---|---|---|
| `MeetAudio`, `SampleRing` | `CallAudio.swift` | The devices the core says (set on the engine's input and output before it starts, the engine opened again when they change or the system's configuration does), the microphone asked of the person first and a refusal leaving the speakers working, what goes wrong told to the meeting; no test tone, no level meter, Vox's names of devices (the unique IDs of Core Audio instead); the pump feeds `CallFeed` (cera-bridge) in place of Vox's `CallSession` |
| `MeetCamera` | `CallVideo.swift`, `CameraCapture` | The camera the core says (the system's preferred one where none), asked of the person when it first turns on, what goes wrong told to the meeting; no test source (the bridge's own takes its place), no own tile drawn here: each frame goes to the meeting as I420, whose picture comes back to Cera Mail over the wire |
| `MeetListing`, `MeetCoreAudio` | `Devices.swift` | What the Mac has of microphones, cameras and speakers told to the meeting by the system's own IDs and names, and again when one comes or goes (`AVCaptureDevice`'s notifications, a Core Audio listener); the settings' pages, the level meter, the preview and the test sound left out, the names Vox keeps replaced by IDs |
| `MeetScreen` | `ScreenShare.swift` | The system's picker and the ScreenCaptureKit stream as Vox has them, at most 1280 by 720 and 10 frames a second (Proton's web client's share); each frame handed to the meeting's core (`CallFeed.screen`), which puts it in 1280 by 720, makes it VP8 and repeats the last while nothing changes (Vox repeats it in Swift), and what came of the share told to the meeting for the core to word; no own-share preview here (the core makes it), no exclusion of Cera's own windows |
| `ToolboxEncoder`, `ToolboxDecoder`, `PixelBuffers` (`VideoToolboxCoders.swift`) and `MeetVideo`, `MeetEncoder`, `MeetDecoder` (`MeetVideo.swift`), taken 2027-01-02 for W27P2 | `VideoToolboxCoders.swift` | Split in two: the sessions and pictures with types of their own (so `mac/check.py` compiles them alone with `Tests/VideoChecks.swift`, from Vox Nubis's `VideoChecks.swift`), and the adapter to cera-bridge's `PlatformVideo`; a VP9 decoder added, on the media engine alone (VideoToolbox's supplemental VP9 decoder, the stream's format from its keyframe's `vpcC` record and size, which the bridge reads), D-0141 |

Not taken: `CallModel.swift` and `CallWindow.swift` (Talk's call, drawn by Cera Mail from the core's rows instead,
`mac/Mail/Meet/`).

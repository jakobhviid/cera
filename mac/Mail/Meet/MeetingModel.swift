// A Proton Meet meeting in Cera Mail's Meet window (DESIGN.md, "Proton Meet in Cera"; ARCHITECTURE.md, "Proton Meet
// natively", the Mac's media path): the meeting opened in the core from its link, its rows as the core words them
// (`View::Meeting`), its pictures as the core's media decode them (`ToCore::Pictures`), and the person's acts sent
// back. Nothing here decides: every word, what shows and in which order is the core's; the call, the camera and the
// microphone run in the core process.
import AppKit
import CeraClientBridge
import Observation

/// Opens Meet windows: a link's meeting opened in the core, then its window (SwiftUI's `openWindow`, given by Mail's
/// main window); the meeting's own window brought forward where it is open.
@MainActor
final class MeetWindows {
    static let shared = MeetWindows()
    /// The windows' scene.
    static let id = "meeting"
    /// Opens the window of a meeting by its key.
    var openWindow: ((String) -> Void)? {
        didSet { if openWindow != nil { pending.forEach(openWindow!); pending = [] } }
    }
    private var pending: [String] = []
    /// The models of the windows open, by the meeting's key.
    private(set) var models: [String: MeetingModel] = [:]

    /// The meeting `href` names, joined with `account` (none: the core's choice): opened in the core, refused in its
    /// words (another meeting open, no account, not a Meet link).
    func open(_ href: String, account: String?) {
        guard let client = ClientModel.shared.client else { return }
        Task {
            switch await client.meeting(request: .open(account: account, href: href)) {
            case .opened(let meeting):
                if let openWindow { openWindow(meeting) } else { pending.append(meeting) }
            case .refused(let words):
                ClientModel.shared.say(words)
            case .done:
                break
            }
        }
    }

    func model(_ key: String) -> MeetingModel {
        if let model = models[key] { return model }
        let model = MeetingModel(key: key)
        models[key] = model
        return model
    }

    /// The window closed: the meeting is left, its rows and pictures no longer followed.
    func closed(_ key: String) {
        models.removeValue(forKey: key)?.close()
    }
}

/// One meeting's rows and pictures, for its window.
@MainActor
@Observable
final class MeetingModel {
    let key: String
    private(set) var head = MeetingHead(title: "", beta: "", status: "", joined: false, leave: nil, chat: "", chatPlaceholder: "",
                                        microphone: "", camera: "", microphoneOn: false, cameraOn: false,
                                        share: "", shareOn: false, shareBusy: false)
    private(set) var lobby: Lobby?
    private(set) var waiting: CeraClientBridge.Waiting?
    private(set) var note: MeetingNote?
    private(set) var asking: [Asking] = []
    private(set) var people: [MeetingPerson] = []
    /// The screens being shared, each a tile of its own before the people.
    private(set) var screens: [MeetingScreen] = []
    /// The choices of microphone, camera and speakers, as the core words them (the lobby's rows, the meeting's menus).
    private(set) var devices: [DevicePicker] = []
    /// What is wrong with a device or the share, in the core's words.
    private(set) var problems: [Problem] = []
    private(set) var lines: [ChatLine] = []
    /// The rows have come once.
    private(set) var ready = false
    /// The name typed in the lobby, and the two switches, as the person set them (the lobby's first words until then).
    var name: String?
    var microphone = true
    var camera = true
    /// The chat pane is shown.
    var chatShown = false
    /// The tiles with a picture now ("me" for one's own).
    private(set) var pictured: Set<String> = []
    /// What is being typed in the chat's field.
    var typed = ""
    @ObservationIgnored private var view: OpenView?
    @ObservationIgnored private var listening: MeetingListening?
    @ObservationIgnored let pictures = MeetingPictures()
    @ObservationIgnored private var closing = false

    init(key: String) {
        self.key = key
    }

    func start() {
        guard view == nil, let client = ClientModel.shared.client else { return }
        let listening = MeetingListening(model: self)
        self.listening = listening
        view = client.openMeeting(meeting: key, listener: listening)
        pictures.changed = { [weak self] tile, has in
            if has { self?.pictured.insert(tile) } else { self?.pictured.remove(tile) }
        }
        client.followPictures(meeting: key, listener: pictures)
    }

    func told(_ rows: [MeetingRow]) {
        var lobby: Lobby?, waiting: CeraClientBridge.Waiting?, note: MeetingNote?
        var asking: [Asking] = [], people: [MeetingPerson] = [], lines: [ChatLine] = []
        var screens: [MeetingScreen] = [], devices: [DevicePicker] = [], problems: [Problem] = []
        for row in rows {
            switch row {
            case .head(let row): head = row
            case .lobby(let row): lobby = row
            case .waiting(let row): waiting = row
            case .note(let row): note = row
            case .asking(let row): asking.append(row)
            case .person(let row): people.append(row)
            case .screen(let row): screens.append(row)
            case .device(let row): devices.append(row)
            case .problem(let row): problems.append(row)
            case .line(let row): lines.append(row)
            }
        }
        // The lobby's first showing: the name and the two switches start as the core has them.
        if let lobby, self.lobby == nil {
            if name == nil { name = lobby.name }
            (microphone, camera) = (head.microphoneOn, head.cameraOn)
        }
        (self.lobby, self.waiting, self.note, self.asking, self.people, self.lines) = (lobby, waiting, note, asking, people, lines)
        (self.screens, self.devices, self.problems) = (screens, devices, problems)
        ready = true
    }

    private func send(_ request: MeetingRequest) {
        guard let client = ClientModel.shared.client else { return }
        Task {
            if case .refused(let words) = await client.meeting(request: request) { ClientModel.shared.say(words) }
        }
    }

    /// The lobby's Join (or Ask to Join), as the person named themselves and set the devices.
    func join() {
        send(.join(meeting: key, name: name ?? lobby?.name ?? "", microphone: microphone, camera: camera))
    }

    func admit(_ row: Asking) { send(.admit(meeting: key, request: row.request)) }
    func deny(_ row: Asking) { send(.deny(meeting: key, request: row.request)) }

    func say() {
        let text = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        typed = ""
        send(.say(meeting: key, text: text))
    }

    func toggleMicrophone() { send(.mute(meeting: key, device: .microphone, muted: head.microphoneOn)) }
    func toggleCamera() { send(.mute(meeting: key, device: .camera, muted: head.cameraOn)) }

    /// Share Screen, which opens the system's picker in the core process, or Stop Sharing while it is on.
    func toggleShare() { send(.share(meeting: key, sharing: !head.shareOn)) }

    /// Stop Sharing on the tile of one's own screen.
    func stopSharing() { send(.share(meeting: key, sharing: false)) }

    /// The picker of `kind`, where the core process has told of one.
    func device(_ kind: DeviceKind) -> DevicePicker? { devices.first { $0.kind == kind } }

    /// Uses the device `id` of `picker`'s kind (none: the system's default); the core keeps the choice.
    func choose(_ picker: DevicePicker, id: String?) {
        guard picker.choices.first(where: { $0.current })?.id != id else { return }
        send(.choose(meeting: key, kind: picker.kind, id: id))
    }
    /// Leave, or Cancel in the waiting room.
    func leave() { send(.leave(meeting: key)) }

    /// The window closed: the meeting is left (closing the window leaves it), nothing more followed.
    func close() {
        guard !closing else { return }
        closing = true
        if let client = ClientModel.shared.client {
            client.stopPictures(meeting: key)
            if note == nil {
                let key = key
                Task { _ = await client.meeting(request: .leave(meeting: key)) }
            }
        }
        view?.close()
        view = nil
        pictures.forgetAll()
    }
}

/// What cera-client says of a meeting's view, taken to the main actor in the order it came.
private final class MeetingListening: ViewListener, @unchecked Sendable {
    private weak var model: MeetingModel?

    @MainActor init(model: MeetingModel) { self.model = model }

    func rows(rows: ViewRows) {
        guard case .meeting(let rows) = rows else { return }
        onMain { [weak self] in self?.model?.told(rows) }
    }

    func selected(selection: Selection) {}
    func follow(key: String, select: Bool) {}
}

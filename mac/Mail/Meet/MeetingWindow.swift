// Cera Mail's Meet window (DESIGN.md, "Proton Meet in Cera", the Mac): GNOME's Meet window in the Mac's way, drawn
// from the core's rows (`cera_core::meeting::rows`). The meeting's name is the title and where it stands the subtitle,
// with the Beta capsule; one page at a time (opening, the lobby, waiting, the meeting, its end); Chat an inspector
// beside the grid, Leave in the toolbar. Closing the window leaves the meeting.
import AppKit
import CeraClientBridge
import SwiftUI

struct MeetingWindow: View {
    let key: String
    @State private var model: MeetingModel
    @Environment(\.dismissWindow) private var dismissWindow

    init(key: String) {
        self.key = key
        _model = State(initialValue: MeetWindows.shared.model(key))
    }

    var body: some View {
        page
            .frame(minWidth: 560, minHeight: 420)
            .navigationTitle(model.head.title)
            .navigationSubtitle(model.head.status)
            .toolbar { toolbar }
            .inspector(isPresented: $model.chatShown) {
                MeetingChat(model: model)
                    .inspectorColumnWidth(min: 240, ideal: 300, max: 420)
            }
            .onAppear { model.start() }
            .onDisappear { MeetWindows.shared.closed(key) }
    }

    @ViewBuilder private var page: some View {
        if let note = model.note {
            MeetingEnded(note: note) { dismissWindow(id: MeetWindows.id, value: key) }
        } else if let lobby = model.lobby {
            MeetingLobby(model: model, lobby: lobby)
        } else if let waiting = model.waiting {
            MeetingWaiting(waiting: waiting) { model.leave() }
        } else if model.head.joined {
            MeetingGrid(model: model)
        } else {
            VStack(spacing: 12) {
                ProgressView()
                Text(model.head.status).foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .navigation) {
            if !model.head.beta.isEmpty {
                Text(model.head.beta)
                    .font(.caption.weight(.semibold))
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Capsule().fill(Color.accentColor.opacity(0.18)))
                    .foregroundStyle(Color.accentColor)
            }
        }
        if model.head.joined {
            ToolbarItem(placement: .primaryAction) {
                Toggle(isOn: $model.chatShown) {
                    Label(model.head.chat, systemImage: "bubble.left.and.bubble.right")
                }
                .help(model.head.chat)
            }
        }
        if let leave = model.head.leave, model.head.joined {
            ToolbarItem(placement: .primaryAction) {
                Button(role: .destructive) { model.leave() } label: {
                    Text(leave)
                }
                .buttonStyle(.borderedProminent)
                .tint(.red)
                .help(leave)
            }
        }
    }
}

/// The Meet icon, in the look chosen under App Icon (MN4's image sets in Mail's assets, the look's name as the app's).
struct MeetIcon: View {
    var body: some View {
        let name = ClientModel.shared.shownIcon.replacingOccurrences(of: "AppIconImage", with: "MeetIconImage")
        if let image = NSImage(named: name) {
            Image(nsImage: image).resizable().frame(width: 64, height: 64).accessibilityHidden(true)
        }
    }
}

/// The lobby: the meeting's name, who is in it, the waiting room's and the lock's notes, the name to join as, the two
/// switches, Join Meeting (or Ask to Join), and the encryption's line.
private struct MeetingLobby: View {
    @Bindable var model: MeetingModel
    let lobby: Lobby

    var body: some View {
        VStack(spacing: 14) {
            MeetIcon()
            Text(model.head.title).font(.title2.weight(.semibold)).multilineTextAlignment(.center)
            Text(lobby.who).foregroundStyle(.secondary)
            if let room = lobby.waitingRoom { Text(room).font(.callout).foregroundStyle(.secondary) }
            if let locked = lobby.locked { Text(locked).font(.callout).foregroundStyle(.secondary) }
            Form {
                TextField(lobby.nameLabel, text: Binding(get: { model.name ?? lobby.name }, set: { model.name = $0 }))
                Toggle(lobby.microphone, isOn: $model.microphone)
                Toggle(lobby.camera, isOn: $model.camera)
            }
            .formStyle(.grouped)
            .frame(maxWidth: 380)
            .fixedSize(horizontal: false, vertical: true)
            Button(lobby.join) { model.join() }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .keyboardShortcut(.defaultAction)
            Label(lobby.encrypted, systemImage: "lock.fill")
                .font(.callout)
                .foregroundStyle(.secondary)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// Waiting for the host, with Cancel.
private struct MeetingWaiting: View {
    let waiting: CeraClientBridge.Waiting
    let cancel: () -> Void

    var body: some View {
        VStack(spacing: 14) {
            ProgressView()
            Text(waiting.words).font(.title3)
            Button(waiting.cancel, action: cancel)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// Why the meeting is over, with Close.
private struct MeetingEnded: View {
    let note: MeetingNote
    let close: () -> Void

    var body: some View {
        VStack(spacing: 10) {
            MeetIcon()
            Text(note.title).font(.title2.weight(.semibold)).multilineTextAlignment(.center)
            if !note.words.isEmpty { Text(note.words).foregroundStyle(.secondary).multilineTextAlignment(.center) }
            Button(note.close, action: close).keyboardShortcut(.defaultAction).padding(.top, 6)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// The meeting: those asking to come in (the host's Admit and Deny), the grid of people, you first, and the microphone
/// and camera under it.
private struct MeetingGrid: View {
    @Bindable var model: MeetingModel

    var body: some View {
        VStack(spacing: 0) {
            ForEach(model.asking, id: \.key) { row in
                HStack {
                    Text(row.words)
                    Spacer()
                    Button(row.deny) { model.deny(row) }.accessibilityLabel(row.denySpoken)
                    Button(row.admit) { model.admit(row) }.buttonStyle(.borderedProminent).accessibilityLabel(row.admitSpoken)
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
                .background(.bar)
            }
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 220), spacing: 12)], spacing: 12) {
                    ForEach(model.people, id: \.key) { person in
                        MeetingTile(person: person, model: model)
                    }
                }
                .padding(16)
            }
            HStack(spacing: 16) {
                Button { model.toggleMicrophone() } label: {
                    Image(systemName: model.head.microphoneOn ? "mic.fill" : "mic.slash.fill").frame(width: 28, height: 20)
                }
                .help(model.head.microphone)
                .accessibilityLabel(model.head.microphone)
                Button { model.toggleCamera() } label: {
                    Image(systemName: model.head.cameraOn ? "video.fill" : "video.slash.fill").frame(width: 28, height: 20)
                }
                .help(model.head.camera)
                .accessibilityLabel(model.head.camera)
            }
            .controlSize(.large)
            .buttonStyle(.bordered)
            .padding(12)
        }
    }
}

/// A person: their picture while their camera sends, else their initials; their name and tag under it, a muted
/// microphone's mark, an accent outline while they speak. VoiceOver reads the core's words for it.
private struct MeetingTile: View {
    let person: MeetingPerson
    let model: MeetingModel

    var body: some View {
        let tile = person.me ? MeetingPictures.own : person.id
        let pictured = person.cameraOn && model.pictured.contains(tile)
        VStack(spacing: 6) {
            ZStack {
                RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.15))
                if pictured {
                    MeetingTilePicture(tile: tile, pictures: model.pictures, mirrored: person.me)
                        .clipShape(RoundedRectangle(cornerRadius: 10))
                } else {
                    Text(initials(person.name))
                        .font(.title.weight(.semibold))
                        .foregroundStyle(.white)
                        .frame(width: 64, height: 64)
                        .background(Circle().fill(Color.accentColor))
                }
            }
            .aspectRatio(16 / 9, contentMode: .fit)
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color.accentColor, lineWidth: person.speaking ? 3 : 0))
            HStack(spacing: 4) {
                if !person.microphoneOn { Image(systemName: "mic.slash.fill").foregroundStyle(.secondary) }
                Text(person.name).lineLimit(1)
                if !person.tag.isEmpty { Text(person.tag).foregroundStyle(.secondary).lineLimit(1) }
            }
            .font(.callout)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(person.spoken)
    }

    private func initials(_ name: String) -> String {
        name.split(separator: " ").prefix(2).compactMap(\.first).map(String.init).joined().uppercased()
    }
}

/// Chat: the meeting's messages, each with its sender and time, and the field below.
private struct MeetingChat: View {
    @Bindable var model: MeetingModel

    var body: some View {
        VStack(spacing: 0) {
            ScrollViewReader { scroller in
                List(model.lines, id: \.key) { line in
                    VStack(alignment: .leading, spacing: 2) {
                        HStack {
                            Text(line.from).font(.callout.weight(.semibold))
                            Text(line.time).font(.caption).foregroundStyle(.secondary)
                        }
                        Text(line.text).textSelection(.enabled)
                        if let state = line.state { Text(state).font(.caption).foregroundStyle(.secondary) }
                    }
                    .id(line.key)
                }
                .onChange(of: model.lines.last?.key) { _, last in
                    if let last { scroller.scrollTo(last, anchor: .bottom) }
                }
            }
            TextField(model.head.chatPlaceholder, text: $model.typed)
                .textFieldStyle(.roundedBorder)
                .onSubmit { model.say() }
                .padding(10)
        }
        // No title of its own: an inspector's title would replace the window's, the meeting's name.
        .accessibilityLabel(model.head.chat)
    }
}

/// Mail's Meet windows, one per meeting, by the meeting's key; never restored at launch, since a meeting does not
/// outlive the app that opened it.
struct MeetingScene: Scene {
    var body: some Scene {
        WindowGroup(id: MeetWindows.id, for: String.self) { $key in
            if let key { MeetingWindow(key: key) }
        }
        .restorationBehavior(.disabled)
        .defaultSize(width: 900, height: 620)
    }
}

/// Gives Meet's windows their opener from the window it is on (SwiftUI gives `openWindow` to views only).
struct MeetingOpener: ViewModifier {
    @Environment(\.openWindow) private var openWindow

    func body(content: Content) -> some View {
        content.onAppear {
            let open = openWindow
            MeetWindows.shared.openWindow = { open(id: MeetWindows.id, value: $0) }
        }
    }
}

extension View {
    func meetingOpener() -> some View { modifier(MeetingOpener()) }
}

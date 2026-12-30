// An app's connection to the core (mac-process-model.md, sections 3 and 5): connect to core.sock in the group's
// container; where nothing answers, ask Launch Services to open the core from this tree, not brought forward, and try
// again for ten seconds; check the core's signature; say hello; follow what the core routes here. A placeholder until
// cera-client is bridged (ROADMAP.md, M3, 8B).
#if !CERA_CORE
import AppKit
import Foundation
import Observation

@MainActor
@Observable
final class Connection {
    enum State: Equatable {
        case starting
        case connected(String)
        case reconnecting
        case failed(String)
        case moveToApplications
    }

    static let shared = Connection()

    let tree = Tree.current
    private(set) var state = State.starting
    /// What happened, newest last, for the window.
    private(set) var events: [String] = []
    private var socket: LineSocket?
    private var started = false

    func start() {
        guard !started else { return }
        started = true
        note("\(tree.name(of: tree.kind)) \(tree.version) (build \(tree.build)) from \(tree.root.path)")
        NotificationCenter.default.addObserver(
            forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main
        ) { _ in
            MainActor.assumeIsolated { Connection.shared.note("became active, in front") }
        }
        if tree.isTransient {
            // Section 7: run from the disk image or Downloads, the tree goes away; no core is started from there.
            state = .moveToApplications
            note("run from \(tree.root.path), a place that goes away: no core started")
            return
        }
        connect()
    }

    func tryAgain() {
        state = .starting
        connect()
    }

    private func connect() {
        let tree = self.tree
        Thread.detachNewThread {
            let outcome = Connection.reach(tree)
            Task { @MainActor in Connection.shared.reached(outcome) }
        }
    }

    /// On a thread of its own: the socket, the core opened where nothing answers, the core's signature checked.
    nonisolated private static func reach(_ tree: Tree) -> Result<(LineSocket, String), PeerRefusal> {
        guard let path = tree.coreSocketPath else {
            return .failure(PeerRefusal("no container for the App Group \(tree.appGroup)"))
        }
        let deadline = Date().addingTimeInterval(10)
        var opened = false
        var lastError = ""
        while true {
            do {
                let socket = try LineSocket.connect(path: path)
                switch PeerCheck.check(socket, team: tree.team, identifiers: [tree.identifier(of: .core)]) {
                case .success(let identifier):
                    return .success((socket, identifier))
                case .failure(let refusal):
                    socket.close()
                    return .failure(PeerRefusal("the core at \(path) did not pass the peer check: \(refusal)"))
                }
            } catch {
                lastError = "\(error)"
            }
            if !opened {
                opened = true
                let core = tree.bundleURL(of: .core)
                tree.log.notice("nothing answers on core.sock (\(lastError, privacy: .public)): opening \(core.path, privacy: .public)")
                let configuration = NSWorkspace.OpenConfiguration()
                configuration.activates = false
                configuration.addsToRecentItems = false
                NSWorkspace.shared.openApplication(at: core, configuration: configuration) { _, error in
                    if let error { tree.log.error("the core did not open: \(error.localizedDescription, privacy: .public)") }
                }
            }
            if Date() > deadline {
                return .failure(PeerRefusal("Cera's background part did not start. (\(lastError))"))
            }
            usleep(200_000)
        }
    }

    private func reached(_ outcome: Result<(LineSocket, String), PeerRefusal>) {
        switch outcome {
        case .failure(let refusal):
            state = .failed(refusal.description)
            note(refusal.description)
        case .success(let (socket, identifier)):
            self.socket = socket
            note("connected to core.sock; the core's signature checked: \(identifier)")
            var hello = Message(type: "hello")
            hello.kind = tree.kind
            hello.version = tree.version
            hello.build = tree.build
            hello.tree = tree.root.path
            hello.process = getpid()
            do { try socket.send(hello) } catch { note("hello not sent: \(error)") }
            let tree = self.tree
            Thread.detachNewThread {
                while let message = socket.receive() {
                    Task { @MainActor in Connection.shared.received(message) }
                }
                tree.log.notice("the core closed the connection")
                Task { @MainActor in Connection.shared.closed(socket) }
            }
        }
    }

    private func received(_ message: Message) {
        switch message.type {
        case "welcome":
            let text = "Hello from \(message.text ?? "Cera") (process \(message.process ?? 0)), build \(message.build ?? "?"); it checked this app as \(message.peer ?? "?")"
            state = .connected(text)
            note(text)
        case "refused":
            state = .failed(message.text ?? "refused")
            note("the core refused this app: \(message.text ?? "")")
        case "route":
            note("routed here: \(message.what ?? "?")")
            switch message.what {
            case "present":
                NSApp.activate()
                if let window = NSApp.windows.first(where: { $0.canBecomeMain }) {
                    window.makeKeyAndOrderFront(nil)
                } else {
                    note("no window to present")
                }
            case "quit":
                NSApp.terminate(nil)
            default: break
            }
        case "answer":
            note("the core answers: \(message.text ?? "")")
        default:
            note("an unknown message: \(message.type)")
        }
    }

    private func closed(_ closing: LineSocket) {
        guard socket === closing else { return }
        closing.close()
        socket = nil
        // Section 5: keep what was drawn with "Reconnecting…", open the core again; no command is replayed.
        state = .reconnecting
        note("Reconnecting…")
        connect()
    }

    func send(_ what: String, to: Kind? = nil, text: String? = nil) {
        guard let socket else {
            note("not connected: \(what) not sent")
            return
        }
        var command = Message(type: "command")
        command.what = what
        command.to = to
        command.text = text
        do { try socket.send(command) } catch { note("\(what) not sent: \(error)") }
    }

    /// Go To's way to another app (section 4): the app in front yields its activation to the other and opens it; the
    /// core carries the command, held for that app's hello if it is not running.
    func show(_ kind: Kind) {
        let identifier = tree.identifier(of: kind)
        NSApp.yieldActivation(toApplicationWithBundleIdentifier: identifier)
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        configuration.addsToRecentItems = false
        NSWorkspace.shared.openApplication(at: tree.bundleURL(of: kind), configuration: configuration) { _, error in
            if let error {
                Task { @MainActor in Connection.shared.note("\(identifier) did not open: \(error.localizedDescription)") }
            }
        }
        send("route", to: kind, text: "present")
        note("asked to show \(tree.name(of: kind))")
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
            MainActor.assumeIsolated {
                let front = NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? "nothing"
                Connection.shared.note("in front two seconds later: \(front)")
            }
        }
    }

    /// Section 6: the core's Keychain item asked for from an app, which holds no Keychain entitlement.
    func askForTheCoresItem() {
        let (byGroup, _) = KeptItem.read(tree, group: tree.keychainGroup)
        note("the core's item asked for by its group \(tree.keychainGroup): \(describe(byGroup))")
        let (byDefault, _) = KeptItem.read(tree, group: nil)
        note("the core's item asked for in this app's own groups: \(describe(byDefault))")
        let written = KeptItem.write(tree, group: tree.keychainGroup, text: "an app's")
        note("an item written into the core's group: \(describe(written))")
    }

    func note(_ text: String) {
        events.append(text)
        if events.count > 40 { events.removeFirst(events.count - 40) }
        tree.log.notice("\(text, privacy: .public)")
    }
}
#endif

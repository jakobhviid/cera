// An app's connection to the core (mac-process-model.md, sections 3 and 5): connect to core.sock in the group's
// container; where nothing answers, ask Launch Services to open the core from this tree, not brought forward, and try
// again for ten seconds; check the core's signature; say the wire's hello (Wire.swift); follow what the core routes
// here, show the core's page while it is not open, and sign an account in through Proton's page. A hand-written stub
// of the wire until cera-client is bridged through UniFFI (ROADMAP.md, M3, 8B).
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
        /// The core is not open (held after three unclean ends, the Keychain locked): its page, in the window's place.
        case holding(WirePage)
        case moveToApplications
    }

    /// An account's sign-in through Proton's page: the code to match there while the person signs in.
    private(set) var signingIn: (ask: UInt64, code: String?)?

    static let shared = Connection()

    let tree = Tree.current
    private(set) var state = State.starting
    /// What happened, newest last, for the window.
    private(set) var events: [String] = []
    private var socket: UnixSocket?
    private var started = false
    private var asked: UInt64 = 0
    private var asking: [UInt64: String] = [:]

    func start() {
        guard !started else { return }
        started = true
        note("\(tree.name(of: tree.kind)) \(tree.version) (build \(tree.build)) from \(tree.root.path)")
        NotificationCenter.default.addObserver(
            forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main
        ) { _ in
            MainActor.assumeIsolated { Connection.shared.note("became active, in front") }
        }
        if tree.isTransient || !tree.inApplications {
            // Section 7: run from the disk image or Downloads, the tree goes away; and outside /Applications the
            // processes cannot check each other's code (section 3). No core is started from there.
            state = .moveToApplications
            note("run from \(tree.root.path), outside /Applications: no core started")
            return
        }
        connect()
    }

    func tryAgain() {
        refused = false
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
    nonisolated private static func reach(_ tree: Tree) -> Result<(UnixSocket, String), PeerRefusal> {
        guard let path = tree.coreSocketPath else {
            return .failure(PeerRefusal("no container for the App Group \(tree.appGroup)"))
        }
        let deadline = Date().addingTimeInterval(10)
        var opened = false
        var lastError = ""
        while true {
            do {
                let socket = try UnixSocket.connect(path: path)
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

    private func reached(_ outcome: Result<(UnixSocket, String), PeerRefusal>) {
        switch outcome {
        case .failure(let refusal):
            state = .failed(refusal.description)
            note(refusal.description)
        case .success(let (socket, identifier)):
            self.socket = socket
            note("connected to core.sock; the core's signature checked: \(identifier)")
            let hello = Hello(
                protocolNumber: Wire.protocolNumber, app: WireApp(tree.kind) ?? .tool, version: tree.version,
                build: tree.coreBuild.isEmpty ? nil : tree.coreBuild, tree: tree.root.path)
            do { try socket.send(hello) } catch { note("hello not sent: \(error)") }
            let tree = self.tree
            Thread.detachNewThread {
                // The core's answer to hello first, then what it sends after.
                var welcomed = false
                if let frame = socket.receiveFrame() {
                    let answer = frame.message(HelloAnswer.self)
                    welcomed = answer?.answer == "welcome"
                    let core = socket.peerProcess
                    Task { @MainActor in Connection.shared.answered(answer, core: core, identifier: identifier) }
                    while welcomed, let frame = socket.receiveFrame() {
                        let message = frame.message(FromCore.self)
                        Task { @MainActor in Connection.shared.received(message) }
                    }
                }
                tree.log.notice("the core closed the connection")
                Task { @MainActor in Connection.shared.closed(socket, welcomed: welcomed) }
            }
        }
    }

    private var refused = false

    private func answered(_ answer: HelloAnswer?, core: pid_t, identifier: String) {
        guard let answer else {
            note("the core's first frame is not an answer to hello")
            return
        }
        if answer.answer == "welcome" {
            let text = "Hello from \(tree.name(of: .core)) (process \(core), \(identifier)): welcome, protocol \(answer.protocolNumber), build \(answer.build ?? "none")"
            state = .connected(text)
            note(text)
        } else {
            // Another tree is named and nothing restarts; another build restarts this app once (8B), not here.
            refused = true
            state = .failed(answer.words ?? "refused")
            note("the core refused this app (\(answer.why ?? "?")): \(answer.words ?? "")")
        }
    }

    private func received(_ message: FromCore?) {
        guard let message else {
            note("a frame that is not the wire's")
            return
        }
        switch message.type {
        case "routed":
            let route = message.route?.route ?? "?"
            note("routed here: \(route)")
            if route == "present" {
                NSApp.activate()
                if let window = NSApp.windows.first(where: { $0.canBecomeMain }) {
                    window.makeKeyAndOrderFront(nil)
                } else {
                    note("no window to present")
                }
            }
            if route == "quit" { NSApp.terminate(nil) }
        case "look":
            // An AI agent looks at this app's windows (Shared/Looking/): answered on the wire at once.
            guard let ask = message.ask, let look = message.look, let socket else { return }
            Looking.answer(ask: ask, look: look, over: socket, in: tree.kind)
        case "holding":
            guard let page = message.holding else { return }
            state = .holding(page)
            note("the core is not open: \(page.title ?? "") \(page.words)")
        case "sign-in-page":
            guard let ask = message.ask, let address = message.address, let url = URL(string: address) else { return }
            signingIn = (ask, message.code)
            // From the front, as the person just asked for it (section 3, "What crosses", Sign-in).
            NSWorkspace.shared.open(url)
            note("Proton's sign-in page opened in the browser; the code to match there: \(message.code ?? "?")")
        case "sign-in-ended":
            signingIn = nil
            let end = message.end
            note("the sign-in ended: \(end?.end ?? "?")\(end?.words.map { ", \($0)" } ?? "")")
        case "answer":
            let name = message.ask.flatMap { asking.removeValue(forKey: $0) } ?? "?"
            let outcome = message.outcome
            note("the core answers \(name): \(outcome?.result ?? "?")\(outcome?.words.map { ", \($0)" } ?? "")")
        default:
            note("the core sent \(message.type), not read here")
        }
    }

    private func closed(_ closing: UnixSocket, welcomed: Bool) {
        guard socket === closing else { return }
        closing.close()
        socket = nil
        // A refused app stays as it is: another tree is not reached again, and nothing restarts (section 3).
        guard !refused else { return }
        // A core that closes before it answers hello refused this app's code (its peer check, section 3) or could not
        // read it: connecting again would be refused again, at once and without end. Try Again is the person's.
        guard welcomed else {
            state = .failed("Cera's background part closed the connection without answering.")
            note("the core closed the connection before answering hello: not connecting again until Try Again")
            return
        }
        // Section 5: keep what was drawn with "Reconnecting…", open the core again; no command is replayed.
        state = .reconnecting
        note("Reconnecting…")
        connect()
    }

    /// Sign In…: the core begins the fork and gives Proton's page and its code (`sign-in-page`).
    func signIn() {
        asked += 1
        signingIn = (asked, nil)
        send(.signIn(ask: asked), what: "sign-in")
    }

    func cancelSignIn() {
        guard let ask = signingIn?.ask else { return }
        send(.cancelSignIn(ask: ask), what: "cancel-sign-in")
    }

    /// An offer of the core's page: its command where it has one (Try Again, Remove Account…), else Copy
    /// Troubleshooting Information, what happened, onto the pasteboard.
    func choose(_ offer: WireOffer) {
        guard let command = offer.command else {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(events.joined(separator: "\n"), forType: .string)
            note("the troubleshooting information copied")
            return
        }
        if offer.destructive == true {
            // Asked in the app first (keyring_page's confirmation; 8B's window has its words).
            let alert = NSAlert()
            alert.messageText = "Remove the accounts from this Mac?"
            alert.informativeText = "Nothing at Proton is deleted: sign in again to add each back."
            alert.addButton(withTitle: "Remove")
            alert.addButton(withTitle: "Cancel")
            alert.buttons[0].hasDestructiveAction = true
            guard alert.runModal() == .alertFirstButtonReturn else { return }
        }
        self.command(command)
    }

    /// One of the core process's own commands (cera_wire's Command, by name).
    func command(_ name: String) {
        asked += 1
        asking[asked] = name
        send(.command(name, ask: asked), what: name)
    }

    private func send(_ message: ToCore, what: String) {
        guard let socket else {
            note("not connected: \(what) not sent")
            return
        }
        do { try socket.send(message) } catch { note("\(what) not sent: \(error)") }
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
        if let app = WireApp(kind) { send(.route(.present, to: app), what: "present") }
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

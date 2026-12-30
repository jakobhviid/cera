// The core's side of the socket (mac-process-model.md, section 3): core.sock for the three apps, mcp.sock for the
// stdio tool, each peer checked before it is answered. On core.sock the wire's frames (Wire.swift): hello answered as
// cera_core::remote answers it, then routes carried to the app whose window it is, held for that app's hello when it
// is not running (section 4), and the core process's own commands. A Swift stub until cera_core::remote serves the
// socket in the core process (ROADMAP.md, M3, 8A).
import AppKit
import Foundation

final class Server: @unchecked Sendable {
    let tree: Tree
    private let lock = NSLock()
    private var apps: [Kind: UnixSocket] = [:]
    private var held: [Kind: [WireRoute]] = [:]
    /// A command of the core process's own (post-test-notification, quit-cera), by its name.
    let onCommand: @Sendable (String) -> Void

    init(tree: Tree, onCommand: @escaping @Sendable (String) -> Void) {
        self.tree = tree
        self.onCommand = onCommand
    }

    func serve(path: String, mcp: Bool) throws {
        let listener = try listenUnix(path: path)
        tree.log.notice("listening on \(path, privacy: .public) (\(path.utf8.count) bytes)")
        Thread.detachNewThread { [self] in
            while true {
                guard let socket = try? UnixSocket.accept(on: listener) else { continue }
                Thread.detachNewThread { [self] in
                    if mcp { self.serveTool(socket) } else { self.serveApp(socket) }
                }
            }
        }
    }

    private func serveApp(_ socket: UnixSocket) {
        let process = socket.peerProcess
        let allowed = Kind.apps.map { tree.identifier(of: $0) }
        let peer: String
        switch PeerCheck.check(socket, team: tree.team, identifiers: allowed) {
        case .success(let identifier): peer = identifier
        case .failure(let refusal):
            tree.log.error("core.sock: process \(process) closed unanswered: \(refusal.description, privacy: .public)")
            socket.close()
            return
        }
        tree.log.notice("core.sock: process \(process) passed the peer check as \(peer, privacy: .public)")
        // A first frame that is not a hello is closed unanswered, as is a hello of another app than the peer is.
        guard let hello = socket.receiveFrame()?.message(Hello.self), let kind = hello.app.kind,
            tree.identifier(of: kind) == peer
        else {
            tree.log.error("core.sock: \(peer, privacy: .public) sent no hello of its own app: closed")
            socket.close()
            return
        }
        let answer = answer(hello)
        try? socket.send(answer)
        guard answer.answer == "welcome" else {
            tree.log.notice("core.sock: refused \(peer, privacy: .public): \(answer.words ?? "", privacy: .public)")
            socket.close()
            return
        }
        lock.lock()
        apps[kind]?.close()
        apps[kind] = socket
        let waiting = held.removeValue(forKey: kind) ?? []
        lock.unlock()
        tree.log.notice(
            "hello from \(peer, privacy: .public), process \(process), protocol \(hello.protocolNumber), build \(hello.build ?? "none", privacy: .public); \(waiting.count) held for it"
        )
        for route in waiting { try? socket.send(FromCore.routed(route)) }
        while let frame = socket.receiveFrame() {
            guard let message = frame.message(ToCore.self) else {
                tree.log.error("\(kind.rawValue, privacy: .public) sent a frame that is not the wire's")
                continue
            }
            switch message.type {
            case "route":
                guard let to = message.to?.kind, let route = message.route else { continue }
                tree.log.notice("\(kind.rawValue, privacy: .public) routes \(route.route, privacy: .public) to \(to.rawValue, privacy: .public)")
                self.route(route, to: to)
            case "command":
                guard let ask = message.ask, let command = message.command else { continue }
                tree.log.notice("\(kind.rawValue, privacy: .public) asks: \(command.name, privacy: .public)")
                if ["post-test-notification", "quit-cera"].contains(command.name) {
                    try? socket.send(FromCore.answer(ask, .done))
                    onCommand(command.name)
                } else {
                    let words = "\(command.name) is not served to the apps yet."
                    try? socket.send(FromCore.answer(ask, WireOutcome(result: "refused", words: words)))
                }
            default:
                tree.log.notice("\(kind.rawValue, privacy: .public) sent \(message.type, privacy: .public), not served")
            }
        }
        lock.lock()
        if apps[kind] === socket { apps[kind] = nil }
        lock.unlock()
        socket.close()
        tree.log.notice("\(kind.rawValue, privacy: .public) closed its connection")
    }

    /// cera_core::remote's answer to a hello: another tree named by its folder's name, another build or protocol told
    /// that Cera was updated, the same build of the same tree welcome.
    private func answer(_ hello: Hello) -> HelloAnswer {
        let ours = tree.root.path
        let build: String? = tree.build.isEmpty ? nil : tree.build
        var refused = HelloAnswer(
            answer: "refused", protocolNumber: Wire.protocolNumber, version: tree.version, build: build, tree: ours)
        if let theirs = hello.tree, theirs != ours {
            refused.why = "other-tree"
            refused.words = "Another copy of Cera is running from \(tree.root.deletingLastPathComponent().lastPathComponent). Quit Cera there first."
            return refused
        }
        if hello.protocolNumber != Wire.protocolNumber || hello.build != build {
            refused.why = "other-build"
            refused.words = "Cera was updated; this app restarts."
            return refused
        }
        return .welcome(version: tree.version, build: build)
    }

    /// Delivers `route` to the app whose window it is, or holds it for that app's hello.
    func route(_ route: WireRoute, to kind: Kind) {
        lock.lock()
        let socket = apps[kind]
        if socket == nil { held[kind, default: []].append(route) }
        lock.unlock()
        if let socket {
            try? socket.send(FromCore.routed(route))
            tree.log.notice("routed \(route.route, privacy: .public) to \(kind.rawValue, privacy: .public)")
        } else {
            tree.log.notice("\(route.route, privacy: .public) held for \(kind.rawValue, privacy: .public)'s hello")
        }
    }

    /// Quit Cera: every app told to quit (the frame's own message, Wire.swift).
    func quitApps() {
        lock.lock()
        let sockets = Array(apps.values)
        lock.unlock()
        for socket in sockets { try? socket.send(FromCore.quit) }
    }

    /// Every app connected, for Quit Cera.
    var connected: [Kind] {
        lock.lock()
        defer { lock.unlock() }
        return Array(apps.keys)
    }

    /// mcp.sock: the stdio tool, which is the core's own binary run with --mcp, so it must be signed as the core is.
    /// A placeholder for the MCP server of ROADMAP.md, M3, 8C, which answers an agent's lines in turn (as
    /// `cera_core::mcp::server`): this one echoes each line.
    private func serveTool(_ socket: UnixSocket) {
        let process = socket.peerProcess
        switch PeerCheck.check(socket, team: tree.team, identifiers: [tree.identifier(of: .core)]) {
        case .success(let identifier):
            tree.log.notice("mcp.sock: process \(process) passed the peer check as \(identifier, privacy: .public)")
        case .failure(let refusal):
            tree.log.error("mcp.sock: process \(process) closed unanswered: \(refusal.description, privacy: .public)")
            socket.close()
            return
        }
        while var line = socket.readLine() {
            line.append(0x0A)
            try? socket.write(line)
        }
        socket.close()
    }
}

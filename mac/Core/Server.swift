// The core's side of the socket (mac-process-model.md, section 3): core.sock for the three apps, mcp.sock for the
// stdio tool, each peer checked before it is answered, hello and its build, and the commands routed to the app whose
// window it is, held for that app's hello when it is not running (section 4). A placeholder until cera_core::remote is
// bridged (ROADMAP.md, M3, 8A).
import AppKit
import Foundation

final class Server: @unchecked Sendable {
    let tree: Tree
    private let lock = NSLock()
    private var apps: [Kind: LineSocket] = [:]
    private var held: [Kind: [Message]] = [:]
    /// What the core is asked to do that is the core process's own (a notification posted, Quit Cera).
    let onCommand: @Sendable (Message) -> Void

    init(tree: Tree, onCommand: @escaping @Sendable (Message) -> Void) {
        self.tree = tree
        self.onCommand = onCommand
    }

    func serve(path: String, mcp: Bool) throws {
        let listener = try listenUnix(path: path)
        tree.log.notice("listening on \(path, privacy: .public) (\(path.utf8.count) bytes)")
        Thread.detachNewThread { [self] in
            while true {
                guard let socket = try? LineSocket.accept(on: listener) else { continue }
                Thread.detachNewThread { [self] in
                    if mcp { self.serveTool(socket) } else { self.serveApp(socket) }
                }
            }
        }
    }

    private func serveApp(_ socket: LineSocket) {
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
        guard let hello = socket.receive(), hello.type == "hello", let kind = hello.kind,
            tree.identifier(of: kind) == peer
        else {
            tree.log.error("core.sock: \(peer, privacy: .public) sent no hello of its own kind")
            socket.close()
            return
        }
        // The same build at both ends, and the same tree (section 3, "What crosses", Hello).
        if hello.tree != tree.root.path || hello.build != tree.build {
            var refused = Message(type: "refused")
            refused.text = hello.tree != tree.root.path
                ? "Another copy of Cera is running from \(tree.root.deletingLastPathComponent().path). Quit Cera there first."
                : "Cera was updated; this app restarts"
            try? socket.send(refused)
            tree.log.notice("core.sock: refused \(peer, privacy: .public): \(refused.text ?? "", privacy: .public)")
            socket.close()
            return
        }
        var welcome = Message(type: "welcome")
        welcome.text = tree.name(of: .core)
        welcome.version = tree.version
        welcome.build = tree.build
        welcome.process = getpid()
        welcome.peer = peer
        try? socket.send(welcome)
        lock.lock()
        apps[kind]?.close()
        apps[kind] = socket
        let waiting = held.removeValue(forKey: kind) ?? []
        lock.unlock()
        tree.log.notice("hello from \(peer, privacy: .public), process \(hello.process ?? 0); \(waiting.count) held for it")
        for message in waiting { try? socket.send(message) }
        while let message = socket.receive() {
            guard message.type == "command" else { continue }
            tree.log.notice("\(kind.rawValue, privacy: .public) asks: \(message.what ?? "?", privacy: .public)")
            if message.what == "route", let to = message.to {
                route(to: to, what: message.text ?? "present")
            } else {
                onCommand(message)
            }
        }
        lock.lock()
        if apps[kind] === socket { apps[kind] = nil }
        lock.unlock()
        socket.close()
        tree.log.notice("\(kind.rawValue, privacy: .public) closed its connection")
    }

    /// Delivers to the app whose window it is, or holds it for that app's hello.
    func route(to kind: Kind, what: String) {
        var message = Message(type: "route")
        message.what = what
        lock.lock()
        let socket = apps[kind]
        if socket == nil { held[kind, default: []].append(message) }
        lock.unlock()
        if let socket {
            try? socket.send(message)
            tree.log.notice("routed \(what, privacy: .public) to \(kind.rawValue, privacy: .public)")
        } else {
            tree.log.notice("\(what, privacy: .public) held for \(kind.rawValue, privacy: .public)'s hello")
        }
    }

    /// Every app connected, for Quit Cera.
    var connected: [Kind] {
        lock.lock()
        defer { lock.unlock() }
        return Array(apps.keys)
    }

    /// mcp.sock: the stdio tool, which is the core's own binary run with --mcp, so it must be signed as the core is.
    /// A placeholder for the MCP server of ROADMAP.md, M3, 8C: it answers hello and echoes each line.
    private func serveTool(_ socket: LineSocket) {
        let process = socket.peerProcess
        switch PeerCheck.check(socket, team: tree.team, identifiers: [tree.identifier(of: .core)]) {
        case .success(let identifier):
            tree.log.notice("mcp.sock: process \(process) passed the peer check as \(identifier, privacy: .public)")
        case .failure(let refusal):
            tree.log.error("mcp.sock: process \(process) closed unanswered: \(refusal.description, privacy: .public)")
            socket.close()
            return
        }
        var welcome = Message(type: "welcome")
        welcome.text = "\(tree.name(of: .core))'s MCP socket, a placeholder until the MCP server is served here"
        welcome.process = getpid()
        try? socket.send(welcome)
        while let message = socket.receive() {
            var answer = Message(type: "answer")
            answer.text = message.text
            try? socket.send(answer)
        }
        socket.close()
    }
}

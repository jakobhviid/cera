// The stdio tool an AI agent starts (ARCHITECTURE.md, "Cera for AI agents"): the core's own signed binary run with
// --mcp, as Verso's, which reaches mcp.sock in the group's container, where the core's MCP server (cera_core::mcp::server)
// answers, and carries stdin and stdout across it. It takes no lock and opens nothing of the core's, and holds no
// account and no state. Lines both ways. Where nothing answers and Allow AI Agents is on, it asks Launch Services to
// open the core (not brought forward, as an app does) and waits for the socket; with the switch off it says where to
// turn it on. Its check is mac-process-model.md, section 11, row 12.
import AppKit
import Darwin
import Foundation

enum MCPTool {
    /// How long the tool waits for a core it has just started to serve: the core opens every account first.
    static let patience: TimeInterval = 20

    static func run() -> Never {
        let tree = Tree.current
        let standardError = FileHandle.standardError
        func fail(_ text: String) -> Never {
            standardError.write(Data("cera --mcp: \(text)\n".utf8))
            exit(1)
        }
        guard let path = tree.mcpSocketPath else { fail("no container for the App Group \(tree.appGroup)") }
        let socket: UnixSocket
        if let connected = try? UnixSocket.connect(path: path) {
            socket = connected
        } else if !allowsAgents() {
            fail("Cera's server for AI agents is off. Turn on Allow AI Agents in Cera's menu bar item, choose the accounts an agent sees, then start this command again.")
        } else {
            startCore(tree)
            guard let connected = connect(path, within: patience) else {
                fail("Cera did not start serving AI agents within \(Int(patience)) seconds (\(path)).")
            }
            socket = connected
        }
        switch PeerCheck.check(socket, team: tree.team, identifiers: [tree.identifier(of: .core)]) {
        case .success: break
        case .failure(let refusal): fail("the core did not pass the peer check: \(refusal)")
        }
        // Standard output is the agent's protocol alone; what the tool says of itself goes to standard error.
        standardError.write(Data("cera --mcp: connected to \(path), the core's process \(socket.peerProcess)\n".utf8))
        Thread.detachNewThread {
            while let line = readLine() {
                try? socket.write(Data((line + "\n").utf8))
            }
            shutdown(socket.fd, SHUT_WR)
        }
        while let line = socket.readLine() {
            FileHandle.standardOutput.write(line + Data([0x0A]))
        }
        exit(0)
    }

    /// Allow AI Agents as the core keeps it (`Preferences::ai_agents`, `aiAgents` in settings.json in the core's
    /// container, which this binary shares with the core: the same bundle). Off where the file is missing.
    private static func allowsAgents() -> Bool {
        let folder = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        guard let data = try? Data(contentsOf: folder.appendingPathComponent("settings.json")),
            let settings = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return false }
        return settings["aiAgents"] as? Bool ?? false
    }

    /// The core opened from this tree through Launch Services, not brought forward: it has no window, and an agent's
    /// tool is no click of the person's.
    private static func startCore(_ tree: Tree) {
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = false
        configuration.addsToRecentItems = false
        let opened = DispatchSemaphore(value: 0)
        NSWorkspace.shared.openApplication(at: tree.bundleURL(of: .core), configuration: configuration) { _, error in
            if let error {
                FileHandle.standardError.write(Data("cera --mcp: the core did not open: \(error.localizedDescription)\n".utf8))
            }
            opened.signal()
        }
        _ = opened.wait(timeout: .now() + 10)
    }

    private static func connect(_ path: String, within seconds: TimeInterval) -> UnixSocket? {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if let socket = try? UnixSocket.connect(path: path) { return socket }
            usleep(200_000)
        }
        return nil
    }
}

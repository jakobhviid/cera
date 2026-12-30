// The stdio tool an AI agent starts (ARCHITECTURE.md, "Cera for AI agents"): the core's own signed binary run with
// --mcp, as Verso's, which reaches mcp.sock in the group's container and carries stdin and stdout across it. It takes
// no lock and opens nothing of the core's. Lines both ways, as
// `cera_core::mcp::server` reads them. A placeholder for the MCP server of ROADMAP.md, M3, 8C; its check is
// mac-process-model.md, section 11, row 12.
import Darwin
import Foundation

enum MCPTool {
    static func run() -> Never {
        let tree = Tree.current
        let standardError = FileHandle.standardError
        func fail(_ text: String) -> Never {
            standardError.write(Data("cera --mcp: \(text)\n".utf8))
            exit(1)
        }
        guard let path = tree.mcpSocketPath else { fail("no container for the App Group \(tree.appGroup)") }
        let socket: UnixSocket
        do { socket = try UnixSocket.connect(path: path) } catch { fail("Cera is not running (\(path): \(error))") }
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
}

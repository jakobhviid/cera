// mcp.sock, for the stdio tool (MCPTool.swift), each peer checked before it is answered. A placeholder for the MCP
// server of ROADMAP.md, M3, 8C, which answers an agent's lines in turn (as `cera_core::mcp::server`): this one echoes
// each line. core.sock is cera-core's (`remote::Service`, through cera-bridge).
import Foundation

final class Server: @unchecked Sendable {
    let tree: Tree

    init(tree: Tree) {
        self.tree = tree
    }

    func serve(path: String) throws {
        let listener = try listenUnix(path: path)
        tree.log.notice("listening on \(path, privacy: .public) (\(path.utf8.count) bytes)")
        Thread.detachNewThread { [self] in
            while true {
                guard let socket = try? UnixSocket.accept(on: listener) else { continue }
                Thread.detachNewThread { [self] in self.serveTool(socket) }
            }
        }
    }

    /// The tool is the core's own binary run with --mcp, so it must be signed as the core is.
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

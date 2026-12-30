// The stdio tool an AI agent starts (ARCHITECTURE.md, "Cera for AI agents"): the core's own signed binary run with
// --mcp, as Verso's, which reaches mcp.sock in the group's container and carries stdin and stdout across it. It takes
// no lock and opens nothing of the core's. A placeholder for the MCP server of ROADMAP.md, M3, 8C; its check is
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
        let socket: LineSocket
        do { socket = try LineSocket.connect(path: path) } catch { fail("Cera is not running (\(path): \(error))") }
        switch PeerCheck.check(socket, team: tree.team, identifiers: [tree.identifier(of: .core)]) {
        case .success: break
        case .failure(let refusal): fail("the core did not pass the peer check: \(refusal)")
        }
        guard let welcome = socket.receive() else { fail("the core closed the connection unanswered") }
        print("{\"connected\":\"\(path)\",\"core\":\(welcome.process ?? 0),\"says\":\"\(welcome.text ?? "")\"}")
        fflush(stdout)
        Thread.detachNewThread {
            while let line = readLine() {
                var message = Message(type: "line")
                message.text = line
                try? socket.send(message)
            }
            shutdown(socket.fd, SHUT_WR)
        }
        while let answer = socket.receive() {
            print(answer.text ?? "")
            fflush(stdout)
        }
        exit(0)
    }
}

// A Unix socket carrying one JSON message a line: the placeholder of the wire (cera-wire's frames replace it with 8B).
// The path may be longer than sockaddr_un's 104 bytes: macOS takes an address up to 255 bytes long, its length in
// sun_len (mac-process-model.md, section 6, "A socket's path is short on the Mac").
import Darwin
import Foundation

enum SocketError: Error, CustomStringConvertible {
    case system(String, Int32)
    case pathTooLong(Int)  // past 252 bytes: sun_len is a byte, and the address holds sun_len, sun_family and the NUL

    var description: String {
        switch self {
        case .system(let call, let code): "\(call): \(String(cString: strerror(code))) (errno \(code))"
        case .pathTooLong(let length): "a socket path of \(length) bytes is longer than an address holds (252)"
        }
    }
}

/// The largest address the kernel takes (SOCK_MAXADDRLEN), whose length sun_len holds in a byte.
let largestSocketAddress = 255

/// A sockaddr_un for `path`, of the length the path needs, which may pass sizeof(sockaddr_un).
func unixAddress(_ path: String) throws -> [UInt8] {
    let bytes = Array(path.utf8)
    let length = 2 + bytes.count + 1  // sun_len, sun_family, the path and its NUL
    guard length <= largestSocketAddress else { throw SocketError.pathTooLong(bytes.count) }
    var address = [UInt8](repeating: 0, count: max(length, MemoryLayout<sockaddr_un>.size))
    address[0] = UInt8(length)
    address[1] = UInt8(AF_UNIX)
    address.replaceSubrange(2..<(2 + bytes.count), with: bytes)
    return Array(address[0..<length])
}

private func withAddress<T>(_ address: [UInt8], _ body: (UnsafePointer<sockaddr>, socklen_t) -> T) -> T {
    address.withUnsafeBytes { raw in
        body(raw.baseAddress!.assumingMemoryBound(to: sockaddr.self), socklen_t(address.count))
    }
}

private func newSocket() throws -> Int32 {
    let fd = socket(AF_UNIX, SOCK_STREAM, 0)
    guard fd >= 0 else { throw SocketError.system("socket", errno) }
    var on: Int32 = 1
    setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
    return fd
}

/// Listens on `path` (0600). A socket file left by a process that ended is taken over; one a live process serves is
/// not (the MCP server's rule, section 5).
func listenUnix(path: String) throws -> Int32 {
    let address = try unixAddress(path)
    if FileManager.default.fileExists(atPath: path) {
        if let live = try? LineSocket.connect(path: path) {
            live.close()
            throw SocketError.system("bind (a live process serves \(path))", EADDRINUSE)
        }
        unlink(path)
    }
    let fd = try newSocket()
    let bound = withAddress(address) { bind(fd, $0, $1) }
    guard bound == 0 else {
        let code = errno
        Darwin.close(fd)
        throw SocketError.system("bind", code)
    }
    chmod(path, 0o600)
    guard listen(fd, 16) == 0 else {
        let code = errno
        Darwin.close(fd)
        throw SocketError.system("listen", code)
    }
    return fd
}

/// One connection, read a line at a time on the thread that calls `readLine`.
final class LineSocket: @unchecked Sendable {
    let fd: Int32
    private var buffer = Data()
    private let writing = NSLock()

    init(fd: Int32) { self.fd = fd }

    static func connect(path: String) throws -> LineSocket {
        let address = try unixAddress(path)
        let fd = try newSocket()
        let connected = withAddress(address) { Darwin.connect(fd, $0, $1) }
        guard connected == 0 else {
            let code = errno
            Darwin.close(fd)
            throw SocketError.system("connect", code)
        }
        return LineSocket(fd: fd)
    }

    static func accept(on listener: Int32) throws -> LineSocket {
        let fd = Darwin.accept(listener, nil, nil)
        guard fd >= 0 else { throw SocketError.system("accept", errno) }
        var on: Int32 = 1
        setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
        return LineSocket(fd: fd)
    }

    func send(_ message: Message) throws {
        var data = try JSONEncoder().encode(message)
        data.append(0x0A)
        writing.lock()
        defer { writing.unlock() }
        try data.withUnsafeBytes { raw in
            var sent = 0
            while sent < raw.count {
                let n = write(fd, raw.baseAddress! + sent, raw.count - sent)
                if n < 0 {
                    if errno == EINTR { continue }
                    throw SocketError.system("write", errno)
                }
                sent += n
            }
        }
    }

    /// The next message, or nil at the end of the connection (or a line that is not one).
    func receive() -> Message? {
        while true {
            if let end = buffer.firstIndex(of: 0x0A) {
                let line = buffer[buffer.startIndex..<end]
                buffer.removeSubrange(buffer.startIndex...end)
                return try? JSONDecoder().decode(Message.self, from: line)
            }
            var chunk = [UInt8](repeating: 0, count: 4096)
            let n = read(fd, &chunk, chunk.count)
            if n < 0 && errno == EINTR { continue }
            if n <= 0 { return nil }
            buffer.append(contentsOf: chunk[0..<n])
        }
    }

    /// The peer's process, as the kernel says (LOCAL_PEERPID).
    var peerProcess: pid_t {
        var pid: pid_t = 0
        var length = socklen_t(MemoryLayout<pid_t>.size)
        getsockopt(fd, 0 /* SOL_LOCAL */, 0x002 /* LOCAL_PEERPID */, &pid, &length)
        return pid
    }

    func close() {
        shutdown(fd, SHUT_RDWR)
        Darwin.close(fd)
    }
}

/// What crosses, for now: one kind of message with the fields each use needs. cera-wire's frames replace it.
struct Message: Codable, Sendable {
    /// hello, welcome, refused, command, route, answer
    var type: String
    var kind: Kind?
    var version: String?
    var build: String?
    var tree: String?
    var process: Int32?
    /// What the peer check found of the other end.
    var peer: String?
    var to: Kind?
    /// A command's or a route's name: present, quit, quit-cera, post-notification.
    var what: String?
    var text: String?

    init(type: String) { self.type = type }
}

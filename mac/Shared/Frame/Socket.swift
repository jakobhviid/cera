// A Unix socket for the core's MCP server and the tool, whose lines cross mcp.sock (core.sock is cera-client's and
// cera-bridge's, in Rust). The path may be longer than sockaddr_un's 104 bytes: macOS takes an address up to 255 bytes
// long, its length in sun_len (mac-process-model.md, section 6, "A socket's path is short on the Mac").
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
        if let live = try? UnixSocket.connect(path: path) {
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
final class UnixSocket: @unchecked Sendable {
    let fd: Int32
    private var buffer = Data()
    private let writing = NSLock()

    init(fd: Int32) { self.fd = fd }

    static func connect(path: String) throws -> UnixSocket {
        let address = try unixAddress(path)
        let fd = try newSocket()
        let connected = withAddress(address) { Darwin.connect(fd, $0, $1) }
        guard connected == 0 else {
            let code = errno
            Darwin.close(fd)
            throw SocketError.system("connect", code)
        }
        return UnixSocket(fd: fd)
    }

    static func accept(on listener: Int32) throws -> UnixSocket {
        let fd = Darwin.accept(listener, nil, nil)
        guard fd >= 0 else { throw SocketError.system("accept", errno) }
        var on: Int32 = 1
        setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
        return UnixSocket(fd: fd)
    }

    /// Writes every byte of `data`, whole, before another write starts.
    func write(_ data: Data) throws {
        writing.lock()
        defer { writing.unlock() }
        try data.withUnsafeBytes { raw in
            guard let base = raw.baseAddress else { return }
            var sent = 0
            while sent < raw.count {
                let n = Darwin.write(fd, base + sent, raw.count - sent)
                if n < 0 {
                    if errno == EINTR { continue }
                    throw SocketError.system("write", errno)
                }
                sent += n
            }
        }
    }

    /// Reads into the buffer until it holds `count` bytes; false at the end of the connection.
    private func fill(_ count: Int) -> Bool {
        while buffer.count < count {
            var chunk = [UInt8](repeating: 0, count: 65536)
            let n = Darwin.read(fd, &chunk, chunk.count)
            if n < 0 && errno == EINTR { continue }
            if n <= 0 { return false }
            buffer.append(contentsOf: chunk[0..<n])
        }
        return true
    }

    /// The next `count` bytes, or nil where the connection ends first.
    func read(exactly count: Int) -> Data? {
        guard fill(count) else { return nil }
        let bytes = Data(buffer.prefix(count))
        buffer.removeFirst(count)
        return bytes
    }

    /// The next line without its newline, or nil at the end of the connection or past `longest` bytes.
    func readLine(longest: Int = 1 << 20) -> Data? {
        while true {
            if let end = buffer.firstIndex(of: 0x0A) {
                let line = Data(buffer[buffer.startIndex..<end])
                buffer.removeSubrange(buffer.startIndex...end)
                return line
            }
            guard buffer.count <= longest, fill(buffer.count + 1) else { return nil }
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

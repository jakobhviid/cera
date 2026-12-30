// The wire's frame and hello (ARCHITECTURE.md, "The wire"; shared/cera-wire), written by hand for the empty apps: a
// frame is eight bytes, the head's length and the tail's, each a big-endian u32, then the head (JSON) and the tail
// (raw bytes). Hello is cera_wire::hello's, its shape fixed for good; after it the frame sends the wire's Route and
// Command as cera_wire::messages has them, and one message of its own (Quit, below). cera-client through UniFFI
// replaces all of this (ROADMAP.md, M3, 8B), and with it every message after hello.
import Foundation

enum Wire {
    /// cera_wire::PROTOCOL.
    static let protocolNumber: UInt32 = 1
    /// cera_wire::frame's LONGEST_HEAD and LONGEST_TAIL: a frame past either ends the connection unread.
    static let longestHead = 16 << 20
    static let longestTail = 64 << 20

    /// The eight bytes of lengths, the head and the tail.
    static func frame(head: Data, tail: Data = Data()) -> Data {
        var bytes = Data(capacity: 8 + head.count + tail.count)
        for length in [UInt32(head.count), UInt32(tail.count)] {
            withUnsafeBytes(of: length.bigEndian) { bytes.append(contentsOf: $0) }
        }
        bytes.append(head)
        bytes.append(tail)
        return bytes
    }

    /// The two lengths of a frame's first eight bytes.
    static func lengths(_ start: Data) -> (head: Int, tail: Int) {
        let bytes = [UInt8](start)
        func length(_ at: Int) -> Int {
            Int(UInt32(bytes[at]) << 24 | UInt32(bytes[at + 1]) << 16 | UInt32(bytes[at + 2]) << 8 | UInt32(bytes[at + 3]))
        }
        return (length(0), length(4))
    }
}

/// One frame as read.
struct Frame {
    var head: Data
    var tail: Data

    func message<T: Decodable>(_ type: T.Type) -> T? { try? JSONDecoder().decode(type, from: head) }
}

extension UnixSocket {
    /// Sends `message` as a frame's head, with `tail`.
    func send<T: Encodable>(_ message: T, tail: Data = Data()) throws {
        try write(Wire.frame(head: try JSONEncoder().encode(message), tail: tail))
    }

    /// The next frame; nil at the end of the connection, or where a length passes the wire's longest.
    func receiveFrame() -> Frame? {
        guard let start = read(exactly: 8) else { return nil }
        let (head, tail) = Wire.lengths(start)
        guard head <= Wire.longestHead, tail <= Wire.longestTail,
            let headBytes = read(exactly: head), let tailBytes = read(exactly: tail)
        else { return nil }
        return Frame(head: headBytes, tail: tailBytes)
    }
}

/// cera_wire::hello::App.
enum WireApp: String, Codable, Sendable {
    case mail, calendar, contacts, tool

    init?(_ kind: Kind) {
        switch kind {
        case .mail: self = .mail
        case .calendar: self = .calendar
        case .contacts: self = .contacts
        case .core: return nil
        }
    }

    var kind: Kind? {
        switch self {
        case .mail: .mail
        case .calendar: .calendar
        case .contacts: .contacts
        case .tool: nil
        }
    }
}

/// cera_wire::hello::Hello: the app's first frame, `build` and `tree` written as null where there are none.
struct Hello: Codable, Sendable {
    var protocolNumber: UInt32
    var app: WireApp
    var version: String
    var build: String?
    var tree: String?

    enum CodingKeys: String, CodingKey {
        case protocolNumber = "protocol", app, version, build, tree
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(protocolNumber, forKey: .protocolNumber)
        try container.encode(app, forKey: .app)
        try container.encode(version, forKey: .version)
        try container.encode(build, forKey: .build)
        try container.encode(tree, forKey: .tree)
    }
}

/// cera_wire::hello::Answer: welcome, or refused with why ("other-build", "other-tree") and the core's words.
struct HelloAnswer: Codable, Sendable {
    var answer: String
    var why: String?
    var words: String?
    var protocolNumber: UInt32
    var version: String
    var build: String?
    var tree: String?

    enum CodingKeys: String, CodingKey {
        case answer, why, words, protocolNumber = "protocol", version, build, tree
    }

    static func welcome(version: String, build: String?) -> HelloAnswer {
        HelloAnswer(answer: "welcome", protocolNumber: Wire.protocolNumber, version: version, build: build)
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(answer, forKey: .answer)
        try container.encode(protocolNumber, forKey: .protocolNumber)
        try container.encode(version, forKey: .version)
        try container.encode(build, forKey: .build)
        if answer == "refused" {
            try container.encode(why, forKey: .why)
            try container.encode(words, forKey: .words)
            try container.encode(tree, forKey: .tree)
        }
    }
}

/// cera_wire::messages::Route's one route so far, `{"route": "present"}`.
struct WireRoute: Codable, Sendable {
    var route: String
    static let present = WireRoute(route: "present")
}

/// cera_wire::messages::Command, with only its name: the frame's commands are the core process's own (a test
/// notification, Quit Cera), not the core's tables', and take no account or rows.
struct WireCommand: Codable, Sendable {
    var name: String
}

/// What an app sends after hello (cera_wire::messages::ToCore): `route` (to, route) or `command` (ask, command).
struct ToCore: Codable, Sendable {
    var type: String
    var to: WireApp?
    var route: WireRoute?
    var ask: UInt64?
    var command: WireCommand?

    static func route(_ route: WireRoute, to: WireApp) -> ToCore { ToCore(type: "route", to: to, route: route) }
    static func command(_ name: String, ask: UInt64) -> ToCore {
        ToCore(type: "command", ask: ask, command: WireCommand(name: name))
    }
}

/// cera_wire::messages::Outcome: `done` with the rows changed, or `refused` with the core's words.
struct WireOutcome: Codable, Sendable {
    var result: String
    var changed: [UInt64]?
    var words: String?

    static let done = WireOutcome(result: "done", changed: [])
}

/// What the core sends after hello (cera_wire::messages::FromCore): `routed` (route) and `answer` (ask, outcome) as
/// the wire has them, and `quit`, the frame's own: Quit Cera ends every app before the core, since an app whose core
/// went away starts it again (mac-process-model.md, section 5). The wire has no message for it yet (8B).
struct FromCore: Codable, Sendable {
    var type: String
    var route: WireRoute?
    var ask: UInt64?
    var outcome: WireOutcome?

    static func routed(_ route: WireRoute) -> FromCore { FromCore(type: "routed", route: route) }
    static func answer(_ ask: UInt64, _ outcome: WireOutcome) -> FromCore {
        FromCore(type: "answer", ask: ask, outcome: outcome)
    }
    static let quit = FromCore(type: "quit")
}

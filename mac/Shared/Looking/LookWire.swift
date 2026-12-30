// What an AI agent's look and the app's answer are on the wire (cera_wire::messages: `Look`, `Window`, `Drawn`, and the
// `shown` and `drawn` messages an app sends back), written by hand until cera-client is bridged (ROADMAP.md, M3, 8B).
import Foundation

/// cera_wire::messages::Look: `windows` (with the accounts the agent sees) or `picture` (of the window named).
struct WireLook: Codable, Sendable {
    var look: String
    var seen: [String]?
    var window: String?
}

/// cera_wire::messages::Window.
struct WireWindow: Codable, Sendable {
    var window: String
    var width: Int
    var height: Int
    var front: Bool
    var shows: [String: String]
}

/// cera_wire::messages::Drawn: `picture` (the kind, the size in points; the PNG is the frame's tail) or `nothing`.
struct WireDrawn: Codable, Sendable {
    var drawn: String
    var window: String?
    var width: Int?
    var height: Int?
    var words: String?
}

/// What the app sends back for a look: `shown` (ask, windows) and `drawn` (ask, drawn, the PNG as the tail).
struct LookAnswer: Codable, Sendable {
    var type: String
    var ask: UInt64
    var windows: [WireWindow]?
    var drawn: WireDrawn?
}

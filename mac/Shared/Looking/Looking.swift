// What an AI agent sees of this app (ARCHITECTURE.md, "Cera for AI agents", Interface): the MCP server is the core's and
// the windows are the app's, so the core asks over the wire (cera_wire::messages::Look) and the app answers for its own
// windows, which it draws itself with AppKit: no screen recording, no osascript, and nothing else on the screen in
// the picture. `get_state` is the windows' kinds, sizes and which is in front; `screenshot` is one window as a PNG in
// the answer's tail. It reads what the windows already show and asks nothing of the core or Proton.
//
// A window says what it shows through `Looking.shows` (a window's package adds its own: Mail's place and message, the
// Calendar's view and days), naming only the accounts the agent sees.
#if !CERA_CORE
import AppKit
import WebKit

@MainActor
enum Looking {
    /// What a window shows, in its own words, for `get_state`: set by the window's package, never naming an account
    /// that is not in `seen`. Nothing until a window has something to say.
    static var shows: (NSWindow, _ seen: [String]) -> [String: String] = { _, _ in [:] }

    /// Which of the app's windows `window` is: `preferences` for its Settings window, `composer` and `viewer` for
    /// those a package adds through `classify`, else the app's own kind. Panels, sheets and the like are none.
    static var classify: (NSWindow, Kind) -> String? = { window, app in
        if window is NSPanel || window.isSheet || window.level != .normal || !window.canBecomeMain { return nil }
        let identifier = window.identifier?.rawValue.lowercased() ?? ""
        if identifier.contains("settings") || window.title.hasSuffix("Settings") { return "preferences" }
        return app.rawValue
    }

    private struct Shown {
        var window: NSWindow
        var kind: String
    }

    private static func shown(in app: Kind) -> [Shown] {
        NSApp.windows.compactMap { window in
            guard window.isVisible, let kind = classify(window, app) else { return nil }
            return Shown(window: window, kind: kind)
        }
    }

    /// This app is in front, and `window` is its key window.
    private static func isFront(_ window: NSWindow) -> Bool { NSApp.isActive && window.isKeyWindow }

    static func windows(in app: Kind, seen: [String]) -> [WireWindow] {
        shown(in: app).map { shown in
            let size = shown.window.frame.size
            return WireWindow(
                window: shown.kind, width: Int(size.width), height: Int(size.height),
                front: isFront(shown.window), shows: Self.shows(shown.window, seen))
        }
    }

    /// The window `which` names: `front` (this app's key window, while it is in front), `first` (this app's first
    /// window, when no app is in front), or a kind.
    private static func window(_ which: String, in app: Kind) -> Shown? {
        let all = shown(in: app)
        switch which {
        case "front": return all.first(where: { isFront($0.window) })
        case "first": return all.first
        default: return all.first(where: { $0.kind == which })
        }
    }

    /// Answers the core's look `ask` over `socket`.
    static func answer(ask: UInt64, look: WireLook, over socket: UnixSocket, in app: Kind) {
        switch look.look {
        case "windows":
            let answer = LookAnswer(type: "shown", ask: ask, windows: windows(in: app, seen: look.seen ?? []))
            try? socket.send(answer)
        case "picture":
            let which = look.window ?? "front"
            Task { @MainActor in
                var answer = LookAnswer(type: "drawn", ask: ask)
                var png = Data()
                if let found = window(which, in: app) {
                    if let drawn = await draw(found.window) {
                        let size = found.window.frame.size
                        answer.drawn = WireDrawn(drawn: "picture", window: found.kind, width: Int(size.width), height: Int(size.height))
                        png = drawn
                    } else {
                        answer.drawn = WireDrawn(drawn: "nothing", words: "The window could not be drawn.")
                    }
                } else {
                    answer.drawn = WireDrawn(drawn: "nothing", words: "No \(which) window here.")
                }
                try? socket.send(answer, tail: png)
            }
        default:
            break
        }
    }

    /// The window as AppKit draws it now, with its title bar, as a PNG; nothing else on the screen is in it. A web view
    /// is drawn by WebKit's own snapshot, since AppKit's `cacheDisplay` leaves it blank.
    static func draw(_ window: NSWindow) async -> Data? {
        guard let frame = window.contentView?.superview ?? window.contentView else { return nil }
        let bounds = frame.bounds
        guard bounds.width > 0, bounds.height > 0, let drawn = frame.bitmapImageRepForCachingDisplay(in: bounds) else {
            return nil
        }
        frame.cacheDisplay(in: bounds, to: drawn)
        var pictures: [(NSRect, NSImage)] = []
        for web in webViews(in: frame) where !web.isHidden {
            if let snapshot = try? await web.takeSnapshot(configuration: nil) {
                pictures.append((frame.convert(web.bounds, from: web), snapshot))
            }
        }
        let flipped = frame.isFlipped
        let image = NSImage(size: bounds.size, flipped: false) { rectangle in
            drawn.draw(in: rectangle)
            for (place, snapshot) in pictures {
                let y = flipped ? bounds.height - place.maxY : place.minY
                snapshot.draw(in: NSRect(x: place.minX, y: y, width: place.width, height: place.height))
            }
            return true
        }
        guard let tiff = image.tiffRepresentation, let bitmap = NSBitmapImageRep(data: tiff) else { return nil }
        return bitmap.representation(using: .png, properties: [:])
    }

    private static func webViews(in view: NSView) -> [WKWebView] {
        var found: [WKWebView] = []
        if let web = view as? WKWebView { found.append(web) }
        for sub in view.subviews { found += webViews(in: sub) }
        return found
    }
}
#endif

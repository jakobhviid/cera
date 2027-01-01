// What an app's frame says outside its windows' content (cera_core::remote::frame, cera_wire `View::Frame`; DESIGN.md,
// "Refresh", "States"; docs/design/mac-process-model.md, "The Dock"): "Updating…" in every window's title bar while
// the core is asking Proton afresh, the unread count on Cera Mail's Dock tile, the invitations waiting on Cera
// Calendar's, and today's date drawn in Calendar's. Every word, count and rule is the core's; this draws them where
// only the Mac can: AppKit's Dock tile and a title bar accessory.
#if !CERA_CORE
import AppKit
import CeraClientBridge

@MainActor
final class AppFrame {
    static let shared = AppFrame()

    private var updating = false
    private var watching = false
    private var accessories: [ObjectIdentifier: NSTitlebarAccessoryViewController] = [:]

    /// The badge and the date as the core last said them: a tile set while the app is still starting is dropped by the
    /// Dock, so they are put again once the app is active.
    private var badge: String?
    private var date: (day: String, weekday: String)?
    private var tileWatched = false

    /// The core's frame rows, as it last said them.
    func told(_ rows: [FrameRow]) {
        for row in rows {
            switch row.key {
            case "updating": setUpdating(row.on)
            case "badge":
                let said = row.on ? row.text : nil
                if said != badge { ClientModel.shared.note("Dock badge: \(said ?? "none")") }
                badge = said
            case "date":
                date = row.on ? (day: row.text, weekday: row.words) : nil
            default: break
            }
        }
        drawTile()
        guard !tileWatched else { return }
        tileWatched = true
        for name in [NSApplication.didFinishLaunchingNotification, NSApplication.didBecomeActiveNotification] {
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { AppFrame.shared.drawTile() }
            }
        }
    }

    /// The Dock tile: the count on the icon, and Calendar's date drawn over it.
    private func drawTile() {
        NSApp?.dockTile.badgeLabel = badge
        DockDate.show(date)
    }

    // MARK: Updating…

    private func setUpdating(_ on: Bool) {
        guard on != updating else { return }
        updating = on
        ClientModel.shared.note("Updating: \(on ? "shown" : "gone")")
        watchWindows()
        for window in NSApp?.windows ?? [] { place(on: window) }
    }

    /// Every window of the app's own kind carries the indicator, shown while the core says so, including one opened
    /// while it does.
    private func watchWindows() {
        guard !watching else { return }
        watching = true
        NotificationCenter.default.addObserver(forName: NSWindow.didBecomeMainNotification, object: nil, queue: .main) { note in
            guard let window = note.object as? NSWindow else { return }
            MainActor.assumeIsolated { AppFrame.shared.place(on: window) }
        }
    }

    /// Whether `window` is the app's own window (not a viewer, a sheet or a panel).
    func isOurs(_ window: NSWindow) -> Bool {
        let kind = Tree.current.kind
        return Looking.classify(window, kind) == kind.rawValue
    }

    /// The indicator on `window`: made once, its visibility following the core.
    private func place(on window: NSWindow) {
        guard isOurs(window) else { return }
        let key = ObjectIdentifier(window)
        if let shown = accessories[key] {
            shown.isHidden = !updating
            return
        }
        guard updating else { return }
        let accessory = NSTitlebarAccessoryViewController()
        accessory.layoutAttribute = .trailing
        accessory.view = UpdatingView()
        accessories[key] = accessory
        window.addTitlebarAccessoryViewController(accessory)
    }
}

/// A small spinner with "Updating…" in its tooltip and for VoiceOver: nothing in the content moves while it spins.
private final class UpdatingView: NSView {
    private let spinner = NSProgressIndicator()

    override init(frame: NSRect) {
        super.init(frame: NSRect(x: 0, y: 0, width: 36, height: 28))
        spinner.style = .spinning
        spinner.controlSize = .small
        spinner.isIndeterminate = true
        spinner.translatesAutoresizingMaskIntoConstraints = false
        addSubview(spinner)
        NSLayoutConstraint.activate([
            spinner.centerXAnchor.constraint(equalTo: centerXAnchor),
            spinner.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        toolTip = "Updating…"
        setAccessibilityLabel("Updating")
        setAccessibilityRole(.progressIndicator)
        spinner.startAnimation(nil)
    }

    required init?(coder: NSCoder) { nil }

    override var intrinsicContentSize: NSSize { NSSize(width: 36, height: 28) }
}

/// Cera Calendar's Dock icon with today's date: the app's icon with the weekday and the day of the month over its lower
/// half, drawn while the app runs; the Dock's own tile plug-in (mac/DockTile/) draws the same with the app not running.
@MainActor
enum DockDate {
    static func show(_ date: (day: String, weekday: String)?) {
        guard let tile = NSApp?.dockTile else { return }
        guard let date else {
            tile.contentView = nil
            tile.display()
            return
        }
        let view = DockDateView(day: date.day, weekday: date.weekday, icon: NSApp.applicationIconImage)
        view.frame = NSRect(x: 0, y: 0, width: 128, height: 128)
        tile.contentView = view
        tile.display()
    }
}
#endif

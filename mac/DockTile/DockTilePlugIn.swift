// Cera Calendar's Dock tile while the app is not running (docs/design/mac-process-model.md, "The Dock"; docs/parity.md,
// "Dock icon with no window"): a Dock tile plug-in, which the Dock itself loads from Cera Calendar's bundle, draws
// today's date over the icon, as the running app does. The Dock's process has no connection to the core, so the date is
// the system calendar's and the weekday the system's own short name for it; it changes at midnight and when the clock,
// the time zone or the language is changed. It holds no data and reads none of Cera's.
import AppKit
import os

@objc(CeraCalendarDockTile)
final class DockTilePlugIn: NSObject, NSDockTilePlugIn {
    private var tile: NSDockTile?
    private var timer: Timer?
    private var observers: [NSObjectProtocol] = []

    func setDockTile(_ dockTile: NSDockTile?) {
        timer?.invalidate()
        observers.forEach { NotificationCenter.default.removeObserver($0) }
        observers = []
        tile = dockTile
        Logger(subsystem: "dev.hviid.Cera.DockTile", category: "docktile").notice("the Dock tile plug-in was loaded")
        guard dockTile != nil else { return }
        draw()
        for name in [NSNotification.Name.NSCalendarDayChanged, .NSSystemTimeZoneDidChange, .NSSystemClockDidChange, NSLocale.currentLocaleDidChangeNotification] {
            observers.append(NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                self?.draw()
            })
        }
        // The day changed while the Mac slept, or a notification was missed: looked at again each minute.
        timer = Timer.scheduledTimer(withTimeInterval: 60, repeats: true) { [weak self] _ in self?.draw() }
    }

    private func draw() {
        guard let tile else { return }
        let now = Date()
        let formatter = DateFormatter()
        formatter.locale = Locale.preferredLanguages.first.map { Locale(identifier: $0) } ?? .current
        formatter.setLocalizedDateFormatFromTemplate("EEE")
        let day = String(Calendar.current.component(.day, from: now))
        // Cera Calendar's own icon: the app this plug-in is in (Contents/PlugIns/X.docktileplugin, three folders up).
        let app = Bundle(for: DockTilePlugIn.self).bundleURL.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let view = DockDateView(day: day, weekday: formatter.string(from: now), icon: NSWorkspace.shared.icon(forFile: app.path))
        view.frame = NSRect(x: 0, y: 0, width: 128, height: 128)
        tile.contentView = view
        tile.display()
    }
}

// Today's date drawn over Cera Calendar's icon (docs/design/mac-process-model.md, "The Dock"): the weekday small and red
// over the day large, in a white plate, as Calendar.app's tile reads. The running app draws it from the core's frame
// rows (AppFrame.swift); the Dock tile plug-in (mac/DockTile/) draws the same while the app is not running, from the
// system's own calendar, since the Dock's process has no connection to the core. One drawing, so the two look alike.
import AppKit

final class DockDateView: NSView {
    let day: String
    let weekday: String
    let icon: NSImage

    init(day: String, weekday: String, icon: NSImage) {
        self.day = day
        self.weekday = weekday
        self.icon = icon
        super.init(frame: .zero)
    }

    required init?(coder: NSCoder) { nil }

    override func draw(_ dirtyRect: NSRect) {
        icon.draw(in: bounds)
        // The date sits in a white plate over the icon's lower part: the weekday small and red over the day large and dark.
        let plate = NSRect(x: bounds.width * 0.2, y: bounds.height * 0.14, width: bounds.width * 0.6, height: bounds.height * 0.54)
        let path = NSBezierPath(roundedRect: plate, xRadius: 10, yRadius: 10)
        NSColor.white.withAlphaComponent(0.94).setFill()
        path.fill()
        let weekdayText = NSAttributedString(
            string: weekday.uppercased(),
            attributes: [.font: NSFont.systemFont(ofSize: 12, weight: .semibold), .foregroundColor: NSColor.systemRed])
        let dayText = NSAttributedString(
            string: day, attributes: [.font: NSFont.systemFont(ofSize: 34, weight: .light), .foregroundColor: NSColor.black])
        let weekdaySize = weekdayText.size()
        let daySize = dayText.size()
        weekdayText.draw(at: NSPoint(x: plate.midX - weekdaySize.width / 2, y: plate.maxY - weekdaySize.height - 3))
        dayText.draw(at: NSPoint(x: plate.midX - daySize.width / 2, y: plate.minY + 3))
    }
}

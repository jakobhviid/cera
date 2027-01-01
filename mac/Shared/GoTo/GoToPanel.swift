// Go To from anywhere (DESIGN.md, "Go To from anywhere"): the key the person set in Settings was pressed with no Cera
// window in front, so the card shows in a panel of its own in the upper part of the screen under the pointer, the way
// Spotlight's does. It is the same card over the same core session as ⌘K's (GoToCardView, GoToModel), so **Go To opened
// from anywhere is the same Go To, under the same rules** (DESIGN.md, "What Go To is for, and its rules"): a list, the
// field, Return does the row's one thing, Escape goes back a level and then closes. The panel only holds the card and
// goes away with it; where the card's Return leads is the core's route (`GoToDone.show`).
#if !CERA_CORE
import AppKit
import SwiftUI

@MainActor
final class GoToPanel {
    static let shared = GoToPanel()

    private var panel: NSPanel?
    private var resigned: NSObjectProtocol?

    /// The card's width with its padding, and the height the panel keeps for the card and nine rows.
    private let size = CGSize(width: 660, height: 620)

    func show(model: GoToModel) {
        let panel = self.panel ?? make(model: model)
        self.panel = panel
        place(panel)
        panel.makeKeyAndOrderFront(nil)
    }

    func hide() {
        guard let panel, panel.isVisible else { return }
        panel.orderOut(nil)
    }

    private func make(model: GoToModel) -> NSPanel {
        let panel = Panel(contentRect: NSRect(origin: .zero, size: size), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.level = .floating
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        panel.isReleasedWhenClosed = false
        panel.hidesOnDeactivate = false
        panel.title = "Go To"
        panel.setAccessibilityLabel("Go To")
        panel.contentView = NSHostingView(rootView: GoToCardView(model: model))
        // The person went elsewhere: the card closes, as ⌘K's does when a click lands outside it.
        resigned = NotificationCenter.default.addObserver(forName: NSWindow.didResignKeyNotification, object: panel, queue: .main) { _ in
            MainActor.assumeIsolated { GoToModel.shared.closeOutside() }
        }
        return panel
    }

    /// The upper part of the screen the pointer is on, centred.
    private func place(_ panel: NSPanel) {
        let pointer = NSEvent.mouseLocation
        let screen = NSScreen.screens.first { $0.frame.contains(pointer) } ?? NSScreen.main
        guard let area = screen?.visibleFrame else { return }
        let x = area.midX - size.width / 2
        let top = area.maxY - area.height * 0.16
        panel.setFrame(NSRect(x: x, y: top - size.height, width: size.width, height: size.height), display: true)
    }

    /// A borderless panel takes the keys only where it says so.
    private final class Panel: NSPanel {
        override var canBecomeKey: Bool { true }
        override var canBecomeMain: Bool { false }
    }
}
#endif

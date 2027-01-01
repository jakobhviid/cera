// An event's context menu in Cera Calendar (DESIGN.md, "The event's popover"; docs/design/mac-revamp.md, "Cera
// Calendar"): a right click (or Control-click) on a tile, an all-day bar or a bar of Month selects the event and shows
// the core's menu for it (cera_core::one_list::event_menu, in its groups), only what applies, as the Context menus
// guidelines ask; every item is also in the menu bar's Event menu. The words and the order are the core's.
#if !CERA_CORE
import AppKit
import CeraClientBridge

@MainActor
enum EventMenu {
    private static var monitor: Any?

    /// Listens for right clicks in Cera Calendar's windows, once.
    static func install() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.rightMouseDown, .leftMouseDown]) { event in
            guard event.type == .rightMouseDown || event.modifierFlags.contains(.control) else { return event }
            return MainActor.assumeIsolated { EventMenu.clicked(event) } ? nil : event
        }
    }

    /// A right click on an event: it is selected, and its menu shows where the click was once the core has read it.
    private static func clicked(_ event: NSEvent) -> Bool {
        guard let (key, view, point) = CardPopover.hit(event) else { return false }
        CardPopover.close()
        EventModel.shared.open(key) { pane in
            guard EventModel.shared.paneKey == key, view.window != nil else { return }
            menu(for: pane).popUp(positioning: nil, at: point, in: view)
        }
        return true
    }

    /// The core's menu for the event: its groups, the items served, a separator between groups.
    static func menu(for pane: EventPane) -> NSMenu {
        let menu = NSMenu()
        for group in pane.menu {
            let served = group.filter(\.served)
            guard !served.isEmpty else { continue }
            if !menu.items.isEmpty { menu.addItem(.separator()) }
            for item in served { menu.addItem(Item(item)) }
        }
        return menu
    }

    @MainActor
    private final class Item: NSMenuItem {
        private let act: String

        init(_ item: PaneAct) {
            act = item.act
            super.init(title: item.title, action: #selector(chosen), keyEquivalent: "")
            target = self
        }

        required init(coder: NSCoder) { fatalError("not from a nib") }

        @objc private func chosen() {
            EventModel.shared.act(act)
        }
    }
}
#endif

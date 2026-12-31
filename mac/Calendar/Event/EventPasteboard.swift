// Copy and Paste of events (docs/shortcuts.md, "Copy, Paste an event"; cera_core::calendar_commands::GRID_KEYS): the
// system's Copy and Paste keys on the Calendar window and an event's card copy the event open and paste the event
// copied, after a text field's own, as GNOME's window puts them after a field's. What is copied, where it is pasted and
// what is said are the core's (`remote::calendar_edit`); this only routes the keys.
#if !CERA_CORE
import AppKit

@MainActor
enum EventPasteboard {
    private static var monitor: Any?

    static func install() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            guard event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command,
                  let key = event.charactersIgnoringModifiers?.lowercased(), key == "c" || key == "v",
                  let window = event.window, takes(window)
            else { return event }
            if key == "c" { return EventModel.shared.copyEvent() ? nil : event }
            EventModel.shared.pasteEvent()
            return nil
        }
    }

    /// The keys are the event's in the Calendar window (its scene's id, `main`) and an event's card (a popover), unless
    /// a text field has them or a sheet is over the window.
    private static func takes(_ window: NSWindow) -> Bool {
        if window.firstResponder is NSText { return false }
        if window.attachedSheet != nil || window.sheetParent != nil { return false }
        return window.identifier?.rawValue.hasPrefix("main") == true || String(describing: type(of: window)).contains("Popover")
    }
}
#endif

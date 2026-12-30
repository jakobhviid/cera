// How this app's windows stand, told to the core process (cera_wire's `ToCore::Windows`), which paces Proton's event
// loop, the calendars' checks and the content fill by the most in use of its apps' (ARCHITECTURE.md, "The event loop
// slows when no window is open"): in use while one is on screen, behind while each is minimized or covered, closed
// with none open, as GNOME's windows are read (`calendar::windows_of`). Followed from AppKit's notifications; asks
// nothing of its own.
#if !CERA_CORE
import AppKit
import CeraClientBridge

@MainActor
enum WindowsShown {
    private static var said: Windows?
    private static var watching: [NSObjectProtocol] = []

    /// Follows the app's windows for `client`, saying how they stand now and each time that changes.
    static func follow(_ client: AppClient) {
        guard watching.isEmpty else { return }
        let center = NotificationCenter.default
        let names: [Notification.Name] = [
            NSWindow.didChangeOcclusionStateNotification, NSWindow.didMiniaturizeNotification,
            NSWindow.didDeminiaturizeNotification, NSWindow.willCloseNotification, NSWindow.didBecomeKeyNotification,
            NSApplication.didHideNotification, NSApplication.didUnhideNotification,
            NSApplication.didBecomeActiveNotification, NSApplication.didResignActiveNotification,
        ]
        for name in names {
            watching.append(center.addObserver(forName: name, object: nil, queue: .main) { _ in
                // After the change has settled: a window closing is still listed while its notification is sent.
                DispatchQueue.main.async { MainActor.assumeIsolated { tell(client) } }
            })
        }
        tell(client)
    }

    private static func tell(_ client: AppClient) {
        let now = standing()
        guard now != said else { return }
        said = now
        client.windows(windows: now)
    }

    /// The app's windows now: one on screen, shown but each minimized or covered, or none.
    private static func standing() -> Windows {
        let open = NSApp.windows.filter { window in
            !(window is NSPanel) && window.canBecomeMain && (window.isVisible || window.isMiniaturized)
        }
        if open.isEmpty { return .closed }
        let onScreen = !NSApp.isHidden && open.contains { !$0.isMiniaturized && $0.occlusionState.contains(.visible) }
        return onScreen ? .inUse : .behind
    }
}
#endif

// Where the person was in an app's window, kept by the core and given back at the next opening (cera_core::windows,
// cera_core::remote::kept; DESIGN.md, "Where the windows were is kept"). AppKit keeps each window's frame; the place
// inside (Mail's list and conversation, the Calendar's view and day, Contacts' group and contact) is the core's, so the
// restart after an update and a plain start both put the person back. This only says where the window is, when that
// changes, and takes the routes the core gives back as it takes any route the core carries: the window already does.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import Observation

@MainActor
final class KeptPlace {
    static let shared = KeptPlace()

    /// What says where the app's window is now, set by the app at its start (its model's place and selection).
    private var read: (@MainActor () -> KeptRequest?)?
    /// The window was put back, or there was nothing to put back: from here its place is said.
    private var keeping = false
    private var restoring = false
    private var pending: Task<Void, Never>?
    private var observers: [NSObjectProtocol] = []
    /// The window is closing or closed: its model empties itself as it goes, and that is not where the person was.
    private var closing = false

    /// The app names what its window's place is made of: read each time it changes, said to the core a moment after.
    func follow(_ read: @escaping @MainActor () -> KeptRequest?) {
        self.read = read
        let center = NotificationCenter.default
        observers = [
            center.addObserver(forName: NSWindow.willCloseNotification, object: nil, queue: .main) { note in
                guard let window = note.object as? NSWindow else { return }
                MainActor.assumeIsolated { KeptPlace.shared.closed(window) }
            },
            center.addObserver(forName: NSWindow.didBecomeMainNotification, object: nil, queue: .main) { note in
                guard let window = note.object as? NSWindow else { return }
                MainActor.assumeIsolated { KeptPlace.shared.opened(window) }
            },
        ]
    }

    /// The window goes: what was kept stays, and what its model does as it empties is not said.
    private func closed(_ window: NSWindow) {
        guard AppFrame.shared.isOurs(window) else { return }
        closing = true
        pending?.cancel()
    }

    /// A window is back: its place is said from here (after the core's routes, which `connected` waits for).
    private func opened(_ window: NSWindow) {
        guard closing, AppFrame.shared.isOurs(window) else { return }
        closing = false
        changed()
    }

    /// The connection is the core's: the window is put back where it was, once in this run, unless something was
    /// carried to it already (a notification's click, Go To): that is where the person asked to be.
    func connected(_ client: AppClient) {
        guard read != nil, !restoring, !keeping else { return }
        restoring = true
        Task { @MainActor in
            let routes = await client.restore()
            if ClientModel.shared.place == nil {
                for route in routes {
                    ClientModel.shared.place = route
                    await Self.taken()
                }
            }
            keeping = true
            restoring = false
            arm()
        }
    }

    /// Waits until the window has taken the route it was given (it sets `ClientModel.place` to none), at most a while:
    /// a window that is not there yet takes it once it is, and the next route waits its turn either way.
    private static func taken() async {
        for _ in 0..<60 {
            if ClientModel.shared.place == nil { return }
            try? await Task.sleep(for: .milliseconds(50))
        }
    }

    /// Looks at what the place is made of, and says so when it changes.
    private func arm() {
        guard keeping, let read else { return }
        withObservationTracking {
            _ = read()
        } onChange: {
            Task { @MainActor in KeptPlace.shared.changed() }
        }
    }

    private func changed() {
        pending?.cancel()
        pending = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(500))
            if Task.isCancelled { return }
            send()
        }
    }

    private func send() {
        defer { arm() }
        guard keeping, !closing, let client = ClientModel.shared.client, let request = read?() else { return }
        client.keep(request: request)
    }
}
#endif

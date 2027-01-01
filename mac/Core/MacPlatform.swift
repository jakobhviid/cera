// What only the Mac knows, for the core process (cera-bridge's `Platform`): the person's clock, the check of each
// app's code at the socket's other end (PeerCheck.swift), whether the background holds back, Open at Login, and the end.
import CeraCoreBridge
import AppKit
import Foundation
import Network

final class MacPlatform: Platform, @unchecked Sendable {
    private let tree: Tree
    private let monitor = NWPathMonitor()
    private let lock = NSLock()
    private var constrained = false
    /// Told on the main actor once the core process has ended.
    private let onEnded: @Sendable () -> Void

    init(tree: Tree, onEnded: @escaping @Sendable () -> Void) {
        self.tree = tree
        self.onEnded = onEnded
        monitor.pathUpdateHandler = { [weak self] path in
            guard let self else { return }
            self.lock.lock()
            self.constrained = path.isConstrained || path.isExpensive
            self.lock.unlock()
        }
        monitor.start(queue: DispatchQueue(label: "cera.network"))
    }

    func timeWords(unix: Int64) -> String {
        Date(timeIntervalSince1970: TimeInterval(unix)).formatted(date: .omitted, time: .shortened)
    }

    /// The month and weekday names of the person's language, as the Mac's date formatter writes them (Monday first):
    /// the Calendar's titles and spoken dates are made of them (`cera_calendar::view::DateNames`), and the Dock tile
    /// plug-in's weekday with the app not running.
    func dateWords() -> DateWords {
        // The names' one source, which the Dock tile plug-in reads too (mac/Shared/Frame/DateSymbols.swift).
        let formatter = DateSymbols.formatter()
        return DateWords(
            months: formatter.monthSymbols ?? [],
            shortMonths: formatter.shortMonthSymbols ?? [],
            shortWeekdays: DateSymbols.mondayFirst(formatter.shortWeekdaySymbols ?? []),
            weekdays: DateSymbols.mondayFirst(formatter.weekdaySymbols ?? []))
    }

    func checkPeer(fd: Int32) -> PeerAnswer {
        let allowed = Kind.apps.map { tree.identifier(of: $0) }
        switch PeerCheck.check(fd: fd, team: tree.team, identifiers: allowed) {
        case .success(let identifier):
            tree.log.notice("core.sock: an app passed the peer check as \(identifier, privacy: .public)")
            return .passed(identifier: identifier)
        case .failure(let refusal):
            tree.log.error("core.sock: a peer closed unanswered: \(refusal.description, privacy: .public)")
            return .refused(why: refusal.description)
        }
    }

    /// mcp.sock: the stdio tool is the core's own binary run with --mcp, so it must be signed as the core is.
    func checkAgent(fd: Int32) -> PeerAnswer {
        switch PeerCheck.check(fd: fd, team: tree.team, identifiers: [tree.identifier(of: .core)]) {
        case .success(let identifier):
            tree.log.notice("mcp.sock: the stdio tool passed the peer check as \(identifier, privacy: .public)")
            return .passed(identifier: identifier)
        case .failure(let refusal):
            tree.log.error("mcp.sock: a peer closed unanswered: \(refusal.description, privacy: .public)")
            return .refused(why: refusal.description)
        }
    }

    /// Low Power Mode, or Low Data Mode or an expensive network (a phone's hotspot): GNOME's metered connection.
    func heldBack() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return constrained || ProcessInfo.processInfo.isLowPowerModeEnabled
    }

    /// Open at Login as `SMAppService.mainApp` reads it now.
    func loginStatus() -> LoginStatus { CoreDelegate.currentLoginStatus }

    /// The Settings window's Open at Login (and the offer's), through the same registration the menu bar item uses.
    func setLogin(on: Bool) -> LoginStatus { CoreDelegate.registerAtLogin(on, log: tree.log) }

    func ended() {
        monitor.cancel()
        onEnded()
    }

    /// Sparkle's window (Updates/Updates.swift), on the main actor.
    func checkForUpdates() {
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                guard let updates = Updates.shared else {
                    Tree.current.log.notice("updates: Check for Updates… asked, and this build has no feed")
                    return
                }
                updates.check()
            }
        }
    }

    /// The core has quit the apps for the update: Sparkle installs.
    func installUpdate() {
        DispatchQueue.main.async { MainActor.assumeIsolated { Updates.shared?.install() } }
    }

    /// The key of Go To from anywhere the core kept (empty: none), registered with the system.
    func setGoToKey(key: String) {
        DispatchQueue.main.async { MainActor.assumeIsolated { CoreDelegate.shared?.setGoToKey(key) } }
    }

    /// The key was pressed with none of Cera's apps running: the app opens with no window, for the card alone.
    func openForGoTo(app: AppKind) {
        DispatchQueue.main.async { MainActor.assumeIsolated { CoreDelegate.shared?.openForGoTo(Kind(app)) } }
    }

    /// Proton's Meet app for Open Meet Links In: the first app the system says opens `proton-meet:` links that is not
    /// one of Cera's (every build of Cera registers the scheme too), wherever it was installed from.
    func meetApp() -> FoundApp? {
        guard let probe = URL(string: "proton-meet://meet.proton.me/") else { return nil }
        for url in NSWorkspace.shared.urlsForApplications(toOpen: probe) {
            if Bundle(url: url)?.bundleIdentifier?.hasPrefix("dev.hviid.Cera") ?? false { continue }
            let name = FileManager.default.displayName(atPath: url.path)
            return FoundApp(path: url.path, name: name.hasSuffix(".app") ? String(name.dropLast(4)) : name)
        }
        return nil
    }

    /// The apps shown before the restart, opened again without coming forward.
    func reopen(apps: [AppKind]) {
        DispatchQueue.main.async { MainActor.assumeIsolated { CoreDelegate.shared?.reopen(apps.map(Kind.init)) } }
    }
}

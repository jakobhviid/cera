// The core process, "Cera" (docs/design/mac-process-model.md, section 2): an app with no Dock icon, started through
// Launch Services by whatever needs it. Empty for now of everything but the frame: the lock, the socket, the Keychain
// item, a notification with buttons, the menu bar item and Open at Login, each the check of section 11 named beside
// it. The real core joins it with cera-bridge (ROADMAP.md, M3, 8A).
//
// Launch arguments, for the checks on the test VM (each also in the menu bar item where a person would find it):
//   -postTestNotification YES      a notification posted at the start
//   -openAtLogin on|off            Open at Login switched, through SMAppService.mainApp
//   -probeLongPaths YES            sockets bound at the lengths a 31-character account name and longer give
import AppKit
import ServiceManagement
import SwiftUI
import UserNotifications

struct CoreApp: App {
    @NSApplicationDelegateAdaptor(CoreDelegate.self) private var delegate

    var body: some Scene {
        MenuBarExtra(Tree.current.name(of: .core), systemImage: "tray.full") {
            CoreMenu()
        }
    }
}

struct CoreMenu: View {
    var body: some View {
        let tree = Tree.current
        ForEach(Kind.apps, id: \.self) { kind in
            Button(tree.name(of: kind)) { CoreDelegate.shared?.open(kind, why: "the menu bar item") }
        }
        Divider()
        Button("Post a Test Notification") { CoreDelegate.shared?.postTestNotification() }
        Button("Open at Login: \(CoreDelegate.loginStatus)") { CoreDelegate.shared?.toggleOpenAtLogin() }
        Divider()
        Button("About Cera") {
            NSApp.activate()
            NSApp.orderFrontStandardAboutPanel(options: [.credits: NSAttributedString(string: unofficialNotice)])
        }
        Button("Quit Cera") { CoreDelegate.shared?.quitCera() }
    }
}

@MainActor
final class CoreDelegate: NSObject, NSApplicationDelegate, UNUserNotificationCenterDelegate {
    static private(set) var shared: CoreDelegate?
    let tree = Tree.current
    private var server: Server?
    private var lockDescriptor: Int32 = -1
    private let started = Date()
    private var posted = 0

    override init() {
        super.init()
        CoreDelegate.shared = self
    }

    func applicationWillFinishLaunching(_ notification: Notification) {
        // A login item's start says so in its open event (section 5: the login start, with no app and no window).
        let event = NSAppleEventManager.shared().currentAppleEvent
        let atLogin = event?.paramDescriptor(forKeyword: keyAEPropData)?.enumCodeValue == keyAELaunchedAsLogInItem
        tree.log.notice(
            "the core starts: process \(getpid()), \(self.tree.version, privacy: .public) (build \(self.tree.build, privacy: .public)), from \(self.tree.root.path, privacy: .public)\(atLogin ? ", opened at login" : "", privacy: .public)"
        )
        // Before launching ends, so a click on a notification that started the core reaches it.
        UNUserNotificationCenter.current().delegate = self
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        if tree.isTransient {
            tree.log.notice("the tree runs from \(self.tree.root.path, privacy: .public), a place that goes away: ending")
            exit(0)
        }
        guard takeLock() else {
            // Section 5: a core that finds the lock held ends at once, having opened nothing.
            tree.log.notice("core.lock is held by another core: ending, having opened nothing")
            exit(0)
        }
        keepTheItem()
        serve()
        if UserDefaults.standard.bool(forKey: "probeLongPaths") { probeLongPaths() }
        setUpNotifications()
        if let wanted = UserDefaults.standard.string(forKey: "openAtLogin") { setOpenAtLogin(wanted == "on") }
        tree.log.notice("Open at Login: \(CoreDelegate.loginStatus, privacy: .public)")
        if UserDefaults.standard.bool(forKey: "postTestNotification") { postTestNotification() }
    }

    func applicationWillTerminate(_ notification: Notification) {
        for path in [tree.coreSocketPath, tree.mcpSocketPath].compactMap({ $0 }) { unlink(path) }
        tree.log.notice("the core ends")
    }

    // MARK: One core (section 11, row 2)

    private func takeLock() -> Bool {
        let folder = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let path = folder.appendingPathComponent("core.lock").path
        lockDescriptor = Darwin.open(path, O_RDWR | O_CREAT | O_CLOEXEC, 0o600)
        guard lockDescriptor >= 0 else {
            tree.log.error("core.lock did not open at \(path, privacy: .public): errno \(errno)")
            return false
        }
        guard flock(lockDescriptor, LOCK_EX | LOCK_NB) == 0 else { return false }
        tree.log.notice("took core.lock at \(path, privacy: .public)")
        return true
    }

    // MARK: The socket (rows 1, 3 and 12)

    private func serve() {
        let server = Server(tree: tree) { message in
            Task { @MainActor in CoreDelegate.shared?.command(message) }
        }
        self.server = server
        guard let core = tree.coreSocketPath, let mcp = tree.mcpSocketPath else {
            tree.log.error("no container for the App Group \(self.tree.appGroup, privacy: .public)")
            return
        }
        do {
            try server.serve(path: core, mcp: false)
            try server.serve(path: mcp, mcp: true)
        } catch {
            tree.log.error("the socket did not open: \(String(describing: error), privacy: .public)")
        }
    }

    private func command(_ message: Message) {
        switch message.what {
        case "post-notification": postTestNotification()
        case "quit-cera": quitCera()
        default: tree.log.notice("an unknown command: \(message.what ?? "?", privacy: .public)")
        }
    }

    /// Section 6: the path a 31-character account name gives, and longer, bound and connected to.
    private func probeLongPaths() {
        guard let container = tree.groupContainer, let core = tree.coreSocketPath else { return }
        let account = NSUserName().utf8.count
        let longest = core.utf8.count + (31 - account)
        tree.log.notice("core.sock is \(core.utf8.count) bytes for this account (\(account) characters); a 31-character one gives \(longest)")
        for length in [longest, 104, 140, 200, 252] {
            let base = container.path + "/p"
            let padding = length - base.utf8.count - "/s.sock".utf8.count
            guard padding > 0 else { continue }
            let folder = base + String(repeating: "x", count: padding)
            let path = folder + "/s.sock"
            try? FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
            var outcome: String
            do {
                let listener = try listenUnix(path: path)
                do {
                    let client = try LineSocket.connect(path: path)
                    outcome = "bound and connected"
                    client.close()
                } catch {
                    outcome = "bound, not connected: \(error)"
                }
                Darwin.close(listener)
            } catch {
                outcome = "not bound: \(error)"
            }
            unlink(path)
            try? FileManager.default.removeItem(atPath: folder)
            tree.log.notice("a socket path of \(path.utf8.count) bytes: \(outcome, privacy: .public)")
        }
    }

    // MARK: The Keychain (row 4)

    private func keepTheItem() {
        let (status, text) = KeptItem.read(tree, group: tree.keychainGroup)
        if status == errSecSuccess {
            tree.log.notice("the Keychain item in \(self.tree.keychainGroup, privacy: .public) read: kept since \(text ?? "?", privacy: .public)")
        } else if status == errSecItemNotFound {
            let now = ISO8601DateFormatter().string(from: Date())
            let written = KeptItem.write(tree, group: tree.keychainGroup, text: now)
            tree.log.notice("no Keychain item kept; one written in \(self.tree.keychainGroup, privacy: .public): \(describe(written), privacy: .public)")
        } else {
            tree.log.error("the Keychain item did not read: \(describe(status), privacy: .public)")
        }
    }

    // MARK: Opening an app (row 5)

    /// The person has just clicked something of the core's (the menu bar item, a notification), which is what lets
    /// it bring an app forward (section 4).
    func open(_ kind: Kind, why: String) {
        let identifier = tree.identifier(of: kind)
        NSApp.yieldActivation(toApplicationWithBundleIdentifier: identifier)
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        configuration.addsToRecentItems = false
        let tree = self.tree
        NSWorkspace.shared.openApplication(at: tree.bundleURL(of: kind), configuration: configuration) { _, error in
            if let error { tree.log.error("\(identifier, privacy: .public) did not open: \(error.localizedDescription, privacy: .public)") }
        }
        server?.route(to: kind, what: "present")
        tree.log.notice("opening \(identifier, privacy: .public) for \(why, privacy: .public)")
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
            let front = NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? "nothing"
            tree.log.notice("in front two seconds later: \(front, privacy: .public)")
        }
    }

    // MARK: Notifications (row 5)

    private func setUpNotifications() {
        let center = UNUserNotificationCenter.current()
        let archive = UNNotificationAction(identifier: "archive", title: "Archive")
        let read = UNNotificationAction(identifier: "read", title: "Mark as Read")
        center.setNotificationCategories([
            UNNotificationCategory(identifier: "message", actions: [archive, read], intentIdentifiers: [])
        ])
        let tree = self.tree
        center.requestAuthorization(options: [.alert, .sound, .badge]) { granted, error in
            tree.log.notice("notifications allowed: \(granted)\(error.map { " (\($0.localizedDescription))" } ?? "", privacy: .public)")
        }
    }

    func postTestNotification() {
        posted += 1
        let content = UNMutableNotificationContent()
        content.title = "A test message"
        let time = Date().formatted(date: .omitted, time: .standard)
        content.body = "Posted by \(tree.name(of: .core)) at \(time). Click it to open \(tree.name(of: .mail))."
        content.categoryIdentifier = "message"
        content.userInfo = ["route": Kind.mail.rawValue]
        let identifier = "mail/frame-check/\(getpid())-\(posted)"
        let request = UNNotificationRequest(identifier: identifier, content: content, trigger: nil)
        let tree = self.tree
        UNUserNotificationCenter.current().add(request) { error in
            tree.log.notice("posted \(identifier, privacy: .public)\(error.map { ": \($0.localizedDescription)" } ?? "", privacy: .public)")
        }
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        [.banner, .list]
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
    ) async {
        let action = response.actionIdentifier
        let identifier = response.notification.request.identifier
        let route = response.notification.request.content.userInfo["route"] as? String
        await MainActor.run {
            let age = Date().timeIntervalSince(self.started)
            self.tree.log.notice(
                "notification \(identifier, privacy: .public) answered with \(action, privacy: .public), the core running for \(String(format: "%.1f", age), privacy: .public) s"
            )
            if action == UNNotificationDefaultActionIdentifier, let route, let kind = Kind(rawValue: route) {
                self.open(kind, why: "a notification's click")
            }
        }
    }

    // MARK: Open at Login (row 6)

    static var loginStatus: String {
        switch SMAppService.mainApp.status {
        case .enabled: "on"
        case .notRegistered: "off"
        case .requiresApproval: "waiting for approval"
        case .notFound: "not found"
        @unknown default: "unknown"
        }
    }

    /// Off when it is on, and when the person switched Cera off under Background App Activity in System Settings,
    /// where the status reads "requires approval" (section 11, row 6); before the first registration it reads "not
    /// found", which is off.
    func toggleOpenAtLogin() {
        let status = SMAppService.mainApp.status
        setOpenAtLogin(!(status == .enabled || status == .requiresApproval))
    }

    private func setOpenAtLogin(_ on: Bool) {
        do {
            if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
            tree.log.notice("Open at Login switched \(on ? "on" : "off", privacy: .public): \(CoreDelegate.loginStatus, privacy: .public)")
        } catch {
            tree.log.error("Open at Login not switched \(on ? "on" : "off", privacy: .public): \(error.localizedDescription, privacy: .public)")
        }
    }

    // MARK: Quit Cera (section 5)

    func quitCera() {
        let apps = server?.connected ?? []
        tree.log.notice("Quit Cera: asking \(apps.count) apps to quit")
        for kind in apps { server?.route(to: kind, what: "quit") }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { NSApp.terminate(nil) }
    }
}

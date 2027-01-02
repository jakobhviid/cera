// The core process, "Cera" (docs/design/mac-process-model.md, sections 2 and 5): an app with no Dock icon, started
// through Launch Services by whatever needs it, which runs cera-core's core process (`remote::Process`) through
// cera-bridge: `core.lock` taken first (a second core ends at once, having opened nothing), the stores in its own
// container, the key in its own Keychain group, `core.sock` in the App Group's container, the start held after three
// unclean ends, Try Again and Quit Cera from the apps, the background work, and the end once the last app quits with
// Keep Running in the Background off. Swift holds what is the Mac's alone: the menu bar item, notifications, Open at
// Login, and the Keychain and the peer check the bridge calls (CoreKeychain.swift, MacPlatform.swift).
//
// Launch arguments, for the checks on the test VM (each also in the menu bar item where a person would find it):
//   -postTestNotification YES      a notification posted at the start
//   -openAtLogin on|off            Open at Login switched, through SMAppService.mainApp
//   -showInMenuBar on|off          Show in Menu Bar switched (the core's setting; Settings, 9A, draws its row)
//   -showNextEvent on|off          Show Next Event in Menu Bar switched (the same)
//   -probeLongPaths YES            sockets bound at the lengths a 31-character account name and longer give
import AppKit
import CeraCoreBridge
import CoreSpotlight
import Observation
import OSLog
import ServiceManagement
import SwiftUI
import UserNotifications

struct CoreApp: App {
    @NSApplicationDelegateAdaptor(CoreDelegate.self) private var delegate

    var body: some Scene {
        MenuBarItem()
    }
}

@MainActor
final class CoreDelegate: NSObject, NSApplicationDelegate, UNUserNotificationCenterDelegate {
    static private(set) var shared: CoreDelegate?
    let tree = Tree.current
    private(set) var core: CoreProcess?
    /// The core's notifications, posted for it (Notifications/CoreNotifications.swift).
    private lazy var notifications = CoreNotifications(tree: tree)
    private var ended = false
    /// macOS asked to terminate, and waits for the core's end (`.terminateLater`).
    private var terminating = false
    private let started = Date()
    private var posted = 0
    private var startedAtLogin = false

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
        if atLogin { startedAtLogin = true }
        // A restart or a shutdown ends the apps too: what was open then is kept, not what the system closes after it.
        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.willPowerOffNotification, object: nil, queue: .main
        ) { _ in
            MainActor.assumeIsolated { CoreDelegate.shared?.core?.poweringOff() }
        }
        // Before launching ends, so a click on a notification that started the core reaches it.
        UNUserNotificationCenter.current().delegate = self
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        if !runsFromApplications(path: tree.root.path, readOnly: tree.isReadOnly) {
            // Sections 3 and 7, the bridge's rule (cera_wire::tree): a place that goes away, or one outside
            // /Applications, where no process can check another's code. The apps say Move to Applications.
            tree.log.notice("the tree runs from \(self.tree.root.path, privacy: .public), outside /Applications: ending")
            exit(0)
        }
        guard startCore() else { exit(0) }
        if startedAtLogin { core?.startedAtLogin() }
        if let core { setGoToKey(core.goToKey()) }
        if let core { Updates.start(core: core, tree: tree) }
        if UserDefaults.standard.bool(forKey: "probeLongPaths") { probeLongPaths() }
        setUpNotifications()
        if let wanted = UserDefaults.standard.string(forKey: "openAtLogin") { _ = CoreDelegate.registerAtLogin(wanted == "on", log: tree.log) }
        startMenuBar()
        tree.log.notice("Open at Login: \(CoreDelegate.loginStatus, privacy: .public)")
        if UserDefaults.standard.bool(forKey: "postTestNotification") { postTestNotification() }
    }

    /// Quit Cera however it comes (the menu bar item, an app's Quit Cera, a logout): the core asks every app to quit,
    /// waits for them, closes and notes a clean end; the core process then ends (`coreEnded`).
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard let core, !ended else { return .terminateNow }
        terminating = true
        core.quitCera()
        return .terminateLater
    }

    func applicationWillTerminate(_ notification: Notification) {
        tree.log.notice("the core ends")
    }

    // MARK: The core (sections 5 and 6)

    /// The core's own container: its stores and its log, which no app reads.
    private var folders: Folders? {
        let files = FileManager.default
        guard let group = tree.groupContainer else {
            tree.log.error("no container for the App Group \(self.tree.appGroup, privacy: .public)")
            return nil
        }
        let data = files.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let cache = files.urls(for: .cachesDirectory, in: .userDomainMask)[0]
        return Folders(data: data.path, cache: cache.path, group: group.path)
    }

    private func startCore() -> Bool {
        guard let folders else { return false }
        let platform = MacPlatform(tree: tree) {
            Task { @MainActor in CoreDelegate.shared?.coreEnded() }
        }
        // Meet's video coders (VideoToolbox's), which the bridge probes as the first meeting opens.
        setPlatformVideo(video: MeetVideo())
        do {
            let reminders = SystemReminders(tree: tree)
            let core = try CoreProcess(
                folders: folders, tree: tree.root.path, keychain: CoreKeychain(tree: tree), platform: platform,
                notifications: notifications, spotlight: SpotlightIndex(tree: tree),
                systemContacts: SystemContacts(tree: tree), systemCalendars: SystemCalendars(tree: tree),
                systemReminders: reminders, agentCommand: agentCommand, callDevices: MeetDevices(tree: tree))
            // EventKit's store changed (Reminders, a sync): the Calendar windows read the reminders again (D-0082).
            reminders.changed = { [weak core] in core?.remindersChanged() }
            self.core = core
            listenForMenuBar(core)
            tree.log.notice("took core.lock in \(folders.data, privacy: .public); the core opens, its log in \(folders.cache, privacy: .public)/logs")
            core.start()
            return true
        } catch BridgeError.AnotherCore {
            // Section 5: a core that finds the lock held ends at once, having opened nothing.
            tree.log.notice("core.lock is held by another core: ending, having opened nothing")
            return false
        } catch {
            tree.log.error("the core did not start: \(error.localizedDescription, privacy: .public)")
            return false
        }
    }

    /// What an AI agent's configuration runs to reach Cera: the core's own binary with --mcp (the AI Agents page's Copy).
    private var agentCommand: String? {
        guard let path = Bundle.main.executableURL?.path else { return nil }
        return (path.contains(" ") ? "'\(path)'" : path) + " --mcp"
    }

    /// The core process has ended (Quit Cera, or the last app gone with Keep Running in the Background off): so does
    /// this app.
    private func coreEnded() {
        ended = true
        tree.log.notice("the core process has ended")
        if terminating {
            NSApp.reply(toApplicationShouldTerminate: true)
        } else {
            NSApp.terminate(nil)
        }
    }

    /// Section 6: the path a 31-character account name gives, and longer, bound and connected to. The core's own
    /// sockets past 103 bytes are bound by cera-core (`mcp::server::bind`); this measures Swift's.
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
                    let client = try UnixSocket.connect(path: path)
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

    // MARK: Opening an app (section 4)

    /// The person has just clicked something of the core's (the menu bar item, a notification), which is what lets
    /// it bring an app forward (section 4). `presenting` carries the app a present; the core has carried a place to it already for the
    /// menu bar item's rows and a notification's click (the message, the event).
    func open(_ kind: Kind, why: String, presenting: Bool = true) {
        let identifier = tree.identifier(of: kind)
        NSApp.yieldActivation(toApplicationWithBundleIdentifier: identifier)
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        configuration.addsToRecentItems = false
        let tree = self.tree
        NSWorkspace.shared.openApplication(at: tree.bundleURL(of: kind), configuration: configuration) { _, error in
            if let error { tree.log.error("\(identifier, privacy: .public) did not open: \(error.localizedDescription, privacy: .public)") }
        }
        // Presented unless the core has carried a place to it already (the menu bar item's rows).
        if presenting, let app = AppKind(kind) { core?.present(app: app) }
        tree.log.notice("opening \(identifier, privacy: .public) for \(why, privacy: .public)")
    }

    // MARK: Go To from anywhere

    /// The key the person set in Settings (empty: none), registered with the system; what it does is the core's.
    func setGoToKey(_ key: String) {
        GoToHotkey.shared.set(key) { [weak self] in self?.goToPressed() }
        tree.log.notice("Go To from anywhere: \(key.isEmpty ? "no key" : "a key", privacy: .public)")
    }

    /// The key was pressed: the core is told which of Cera's apps is in front (none where another is), and shows Go To.
    private func goToPressed() {
        let front = NSWorkspace.shared.frontmostApplication?.bundleIdentifier
        let app = Kind.apps.first { tree.identifier(of: $0) == front }.flatMap { AppKind($0) }
        core?.goToPressed(front: app)
    }

    /// An app opened for the card alone, with no window, and not brought forward: the card is its panel's.
    func openForGoTo(_ kind: Kind) {
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = false
        configuration.addsToRecentItems = false
        // Launch Services passes this app no argument (seen on test VM 2), so a marker in the App Group's container says
        // it is opened for the card alone (`GoToModel.startedForGoTo`).
        if let folder = tree.groupContainer {
            FileManager.default.createFile(atPath: folder.appendingPathComponent("go-to-only-\(kind.rawValue)").path, contents: Data())
        }
        let identifier = tree.identifier(of: kind)
        let tree = self.tree
        NSWorkspace.shared.openApplication(at: tree.bundleURL(of: kind), configuration: configuration) { _, error in
            if let error { tree.log.error("\(identifier, privacy: .public) did not open for Go To: \(error.localizedDescription, privacy: .public)") }
        }
        tree.log.notice("opening \(identifier, privacy: .public) for Go To from anywhere")
    }

    /// After a restart for an update (section 7): the apps that had a window shown, opened again as the bundle on
    /// disk now is, without coming forward; each opens its windows as at any start, Mail its composers on their drafts.
    func reopen(_ kinds: [Kind]) {
        for kind in kinds {
            let configuration = NSWorkspace.OpenConfiguration()
            configuration.activates = false
            configuration.addsToRecentItems = false
            let identifier = tree.identifier(of: kind)
            let tree = self.tree
            NSWorkspace.shared.openApplication(at: tree.bundleURL(of: kind), configuration: configuration) { _, error in
                if let error { tree.log.error("\(identifier, privacy: .public) did not open again: \(error.localizedDescription, privacy: .public)") }
            }
            tree.log.notice("opening \(identifier, privacy: .public) again after the update")
        }
    }

    // MARK: Proton Meet's links from outside

    /// A link where the core's route sends it: with the app it names (Proton's Meet app, by its bundle's path, never
    /// the scheme's default, which may be Cera), else in the browser; or Cera's Meet window, which is Cera Mail's, the
    /// core having carried the meeting to it. False where it did not open.
    @discardableResult
    static func open(_ routed: Routed) -> Bool {
        if routed.meeting {
            shared?.open(.mail, why: "a Proton Meet link", presenting: false)
            return true
        }
        guard let url = URL(string: routed.href) else { return false }
        guard let app = routed.app else { return NSWorkspace.shared.open(url) }
        NSWorkspace.shared.open([url], withApplicationAt: URL(fileURLWithPath: app), configuration: NSWorkspace.OpenConfiguration())
        return true
    }

    /// A `proton-meet:` link (Meet's "Join from Proton Meet app"), which this bundle registers: opened where the core's
    /// route for Meet links says (cera_core::meet::route): the browser at Meet's own address, Proton's Meet app, or
    /// Cera Mail's Meet window. Any other address the system hands the core is not its to open.
    func application(_ application: NSApplication, open urls: [URL]) {
        for url in urls where url.scheme == "proton-meet" {
            guard let core else {
                tree.log.error("a Meet link came before the core was made: not opened")
                continue
            }
            CoreDelegate.open(core.linkRoute(href: url.absoluteString))
            tree.log.notice("a proton-meet: link opened where the core's route says")
        }
    }

    // MARK: Spotlight (Spotlight/SpotlightIndex.swift writes the index)

    /// A click on a result of Spotlight's that the core wrote: the core says which app it opens and carries the place
    /// (the message, the event, the card) to it; the app is opened, as a notification's click opens one. Nothing is
    /// read from anywhere: the item's identifier says what it opens.
    func application(_ application: NSApplication, continue userActivity: NSUserActivity, restorationHandler: @escaping ([any NSUserActivityRestoring]) -> Void) -> Bool {
        guard userActivity.activityType == CSSearchableItemActionType,
              let id = userActivity.userInfo?[CSSearchableItemActivityIdentifier] as? String, let core else { return false }
        guard let app = core.spotlightOpened(id: id) else {
            tree.log.notice("a Spotlight result the core does not know: nothing opened")
            return true
        }
        open(Kind(app), why: "a Spotlight result", presenting: false)
        return true
    }

    // MARK: Notifications (section 6; Notifications/CoreNotifications.swift posts them)

    private func setUpNotifications() {
        // The person's leave is asked later, by the core, once an account is there (CoreNotifications.allow).
        CoreNotifications.register()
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
        let content = response.notification.request.content
        let route = content.userInfo["route"] as? String
        let answers = content.userInfo[CoreNotifications.answersKey] as? String
        let kind = content.categoryIdentifier
        await MainActor.run {
            let age = Date().timeIntervalSince(self.started)
            self.tree.log.notice(
                "a \(kind, privacy: .public) notification answered with \(action, privacy: .public), the core running for \(String(format: "%.1f", age), privacy: .public) s"
            )
            if let answers {
                self.answered(answers, key: action == UNNotificationDefaultActionIdentifier ? clickKey() : action)
            } else if action == UNNotificationDefaultActionIdentifier, let route, let kind = Kind(rawValue: route) {
                // The frame's test notification (Post a Test Notification).
                self.open(kind, why: "a notification's click")
            }
        }
    }

    /// A notification's click or button: the core says what to bring forward or open now, and does the rest itself
    /// (the route to the app, Archive, Mark as Read, Snooze, the answers), once it is open.
    private func answered(_ answers: String, key: String) {
        guard let core else {
            tree.log.error("a notification answered before the core was made: nothing done")
            return
        }
        let answering = core.answer(answers: answers, key: key)
        if let app = answering.open { open(Kind(app), why: "a notification's \(key)", presenting: false) }
        if let link = answering.link {
            CoreDelegate.open(link)
            tree.log.notice("opened a notification's link")
        }
    }

    // MARK: Open at Login (section 11, row 6)

    /// Open at Login as the bridge reads SMAppService's status (`open_at_login`): "requires approval", where the
    /// person switched Cera off under Background App Activity in System Settings (section 11, row 6), is off, as System
    /// Settings shows it; never registered is off.
    static var loginSwitch: LoginSwitch { openAtLogin(status: currentLoginStatus) }

    nonisolated static var currentLoginStatus: LoginStatus {
        switch SMAppService.mainApp.status {
        case .enabled: .enabled
        case .requiresApproval: .requiresApproval
        case .notFound: .notFound
        default: .notRegistered
        }
    }

    static var loginStatus: String { loginSwitch.words }

    /// Registers the core as a login item or unregisters it, and says how `SMAppService` reads afterwards (a failure is
    /// the status it was). The Settings window's switch reaches it through the platform (MacPlatform.setLogin).
    nonisolated static func registerAtLogin(_ on: Bool, log: Logger) -> LoginStatus {
        do {
            if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
            log.notice("Open at Login switched \(on ? "on" : "off", privacy: .public): \(openAtLogin(status: currentLoginStatus).words, privacy: .public)")
        } catch {
            log.error("Open at Login not switched \(on ? "on" : "off", privacy: .public): \(error.localizedDescription, privacy: .public)")
        }
        return currentLoginStatus
    }

    // MARK: Quit Cera (section 5)

    func quitCera() {
        tree.log.notice("Quit Cera: the core asks every app to quit, then ends")
        NSApp.terminate(nil)
    }
}

extension AppKind {
    init?(_ kind: Kind) {
        switch kind {
        case .mail: self = .mail
        case .calendar: self = .calendar
        case .contacts: self = .contacts
        case .core: return nil
        }
    }
}

// Updates with Sparkle, in the core process (docs/design/mac-process-model.md, 7, "Sparkle"; ARCHITECTURE.md, "Updates
// with Sparkle"), after Vox Nubis's Updates.swift. Sparkle reads Cera's appcast, checks each update against Cera's own
// Ed25519 key (`SUPublicEDKey`) and replaces the whole bundle tree in place through its installer service, which works
// from inside the sandbox (`SUEnableInstallerLauncherService`, the `-spks` and `-spki` names of the outer bundle's
// identifier). The host Sparkle updates is the outer Cera Mail.app, replaced whole; the application it quits and opens
// again is this core, nested in it (Sparkle's "updating bundles").
//
// What is said and when is the core's (cera_core::updates, through the bridge): an update found by the scheduled check
// is said, not sprung (a notice in the apps' windows and the menu bar item's Update Cera…, Sparkle's gentle reminder,
// since the core has no Dock icon and its window would open behind), and Sparkle's window opens when the person asks.
// An update ready to install restarts every app as the new version by the core's rules (`update_restart`): the core
// quits the apps, keeps what to open again, and only then is Sparkle let install and relaunch the core.
//
// A release run from /Applications reads the feed in Cera Mail's Info.plist (`SUFeedURL`); a Dev build reads only a
// feed given on its command line, so no release ever replaces it:
//   -updateFeed URL                the feed to read (a Dev build's only way to one)
//   -checkForUpdates YES           a check now, as Check for Updates… does, with Sparkle's window
//   -checkForUpdates background    a check now as the scheduled one does: an update found is said in the apps
//   -checkForUpdates download      the same, downloading and installing on its own (automatic downloads turned on, and
//                                  kept so): the path where an update restarts every app with no one asking
import AppKit
import CeraCoreBridge
import Sparkle

@MainActor
final class Updates {
    static private(set) var shared: Updates?

    let updater: SPUUpdater
    private let tree: Tree
    /// Kept here: Sparkle holds its delegates weakly.
    private let delegate: UpdateDelegate
    private let driverDelegate: UserDriverDelegate

    /// Starts Sparkle for the core `core` of `tree`, where there is a feed: a release's from Applications, or the
    /// one on a Dev build's command line. Nothing otherwise, and Check for Updates… says so.
    static func start(core: CoreProcess, tree: Tree) {
        guard shared == nil, let feed = feed(of: tree) else {
            tree.log.notice("updates: no feed for this build; Sparkle is not started")
            return
        }
        guard let host = Bundle(url: tree.root) else {
            tree.log.error("updates: the tree \(tree.root.path, privacy: .public) is not a bundle")
            return
        }
        let updates = Updates(core: core, tree: tree, host: host, feed: feed)
        do {
            try updates.updater.start()
        } catch {
            tree.log.error("updates: Sparkle did not start: \(error.localizedDescription, privacy: .public)")
            return
        }
        shared = updates
        tree.log.notice("updates: from \(feed.absoluteString, privacy: .public), host \(host.bundleURL.lastPathComponent, privacy: .public)")
        updates.fromCommandLine()
    }

    private init(core: CoreProcess, tree: Tree, host: Bundle, feed: URL) {
        self.tree = tree
        delegate = UpdateDelegate(core: core, tree: tree, feed: feed)
        driverDelegate = UserDriverDelegate(core: core, tree: tree)
        let driver = SPUStandardUserDriver(hostBundle: host, delegate: driverDelegate)
        updater = SPUUpdater(hostBundle: host, applicationBundle: .main, userDriver: driver, delegate: delegate)
    }

    /// The feed: a Dev build's from its command line alone; a release's from Cera Mail's Info.plist, run from
    /// /Applications (the tree's place the core already holds to, `runs_from_applications`).
    private static func feed(of tree: Tree) -> URL? {
        if let given = UserDefaults.standard.string(forKey: "updateFeed") { return URL(string: given) }
        #if DEBUG
        return nil
        #else
        guard let host = Bundle(url: tree.root), let feed = host.object(forInfoDictionaryKey: "SUFeedURL") as? String else { return nil }
        return URL(string: feed)
        #endif
    }

    private func fromCommandLine() {
        switch UserDefaults.standard.string(forKey: "checkForUpdates") {
        case "YES", "yes", "1": check()
        case "background":
            updater.checkForUpdatesInBackground()
            tree.log.notice("updates: a background check, as the scheduled one")
        case "download":
            updater.automaticallyDownloadsUpdates = true
            updater.checkForUpdatesInBackground()
            tree.log.notice("updates: a background check, downloading and installing on its own")
        default:
            // Get Beta Versions undecided: the feed is read once, showing nothing, so its default is decided.
            if CoreDelegate.shared?.core?.getBetaVersions() == nil, !updater.sessionInProgress {
                updater.checkForUpdateInformation()
            }
        }
    }

    /// Sparkle's window (Check for Updates…, Update Cera…): the core comes forward, as an app has yielded its
    /// activation to it, and the window shows the update found or checks now.
    func check() {
        NSApp.activate()
        updater.checkForUpdates()
        tree.log.notice("updates: Sparkle's window asked for")
    }

    /// The core's restart is ready: Sparkle installs now and opens the new core.
    func install() { delegate.install() }
}

/// The feed and its channels, and an update ready to install handed to the core's restart.
final class UpdateDelegate: NSObject, SPUUpdaterDelegate, @unchecked Sendable {
    private let core: CoreProcess
    private let tree: Tree
    private let feed: URL
    /// What lets Sparkle go on once the core has quit the apps: the install of an update downloaded on its own, or the
    /// relaunch Install and Relaunch asked for.
    private var installing: (() -> Void)?
    /// The core has quit the apps for this install: the relaunch goes on unheld.
    private var ready = false

    init(core: CoreProcess, tree: Tree, feed: URL) {
        self.core = core
        self.tree = tree
        self.feed = feed
    }

    func feedURLString(for updater: SPUUpdater) -> String? { feed.absoluteString }

    /// The releases, and the betas where Get Beta Versions is on (the core's setting).
    func allowedChannels(for updater: SPUUpdater) -> Set<String> { Set(core.updateChannels()) }

    /// The whole feed, before Sparkle filters it by channel: Get Beta Versions' default is the core's to decide the
    /// first time, in time for the check that read it.
    func updater(_ updater: SPUUpdater, didFinishLoading appcast: SUAppcast) {
        let running = Bundle(url: tree.root)?.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? tree.build
        let items = appcast.items.map { FeedItem(build: $0.versionString, channel: $0.channel) }
        let on = core.feedRead(running: running, items: items)
        tree.log.notice("updates: the feed read, \(items.count) item(s); Get Beta Versions \(on ? "on" : "off", privacy: .public)")
    }

    /// An update downloaded on its own is ready, and Sparkle would install it when the core quits, which may be days
    /// away: the core restarts every app as the new version now, or once what is in flight is done.
    func updater(_ updater: SPUUpdater, willInstallUpdateOnQuit item: SUAppcastItem,
                 immediateInstallationBlock immediateInstallHandler: @escaping () -> Void) -> Bool {
        tree.log.notice("updates: \(item.displayVersionString, privacy: .public) (build \(item.versionString, privacy: .public)) is ready to install")
        installing = immediateInstallHandler
        core.restartForUpdate()
        return true
    }

    /// Install and Relaunch, in Sparkle's window: held until the core has quit the apps by its rules.
    func updater(_ updater: SPUUpdater, shouldPostponeRelaunchForUpdate item: SUAppcastItem,
                 untilInvokingBlock installHandler: @escaping () -> Void) -> Bool {
        if ready { return false }
        tree.log.notice("updates: the relaunch for \(item.versionString, privacy: .public) waits for the apps to quit")
        installing = installHandler
        core.restartForUpdate()
        return true
    }

    func install() {
        ready = true
        guard let installing else {
            tree.log.error("updates: the core is ready to restart, but Sparkle has no install waiting")
            return
        }
        self.installing = nil
        tree.log.notice("updates: the apps have quit; Sparkle installs and relaunches the core")
        installing()
    }

    func updaterWillRelaunchApplication(_ updater: SPUUpdater) {
        tree.log.notice("updates: Sparkle relaunches the core")
    }

    func updater(_ updater: SPUUpdater, didAbortWithError error: any Error) {
        tree.log.error("updates: \(error.localizedDescription, privacy: .public)")
    }

    func updaterDidNotFindUpdate(_ updater: SPUUpdater) {
        tree.log.notice("updates: no update in the feed")
    }
}

/// Sparkle's window: the gentle reminder handed to the core, and the versions with their build numbers. The
/// protocol's requirements are the main actor's but one, which touches no state.
final class UserDriverDelegate: NSObject, SPUStandardUserDriverDelegate {
    private let core: CoreProcess
    private let tree: Tree

    init(core: CoreProcess, tree: Tree) {
        self.core = core
        self.tree = tree
    }

    var supportsGentleScheduledUpdateReminders: Bool { true }

    /// A scheduled check's update is said by the core, never sprung as a window behind the person's.
    func standardUserDriverShouldHandleShowingScheduledUpdate(_ update: SUAppcastItem, andInImmediateFocus immediateFocus: Bool) -> Bool {
        false
    }

    func standardUserDriverWillHandleShowingUpdate(_ handleShowingUpdate: Bool, forUpdate update: SUAppcastItem, state: SPUUserUpdateState) {
        guard !state.userInitiated else { return }
        tree.log.notice("updates: \(update.versionString, privacy: .public) found by the scheduled check; the apps say so")
        core.updateFound(version: update.displayVersionString, build: update.versionString)
    }

    /// The session ended (installed, skipped, later): the apps and the menu bar item say it no more.
    func standardUserDriverWillFinishUpdateSession() {
        core.updateGone()
    }

    nonisolated func standardUserDriverRequestsVersionDisplayer() -> (any SUVersionDisplay)? {
        VersionDisplay()
    }
}

/// The versions in Sparkle's window, each with its build number beside it, as About shows the running copy's: two
/// builds of one version (a beta and the build after it) differ only there. An update's version is the feed's
/// `sparkle:shortVersionString` and its build `sparkle:version` (site/build.py).
final class VersionDisplay: NSObject, SUVersionDisplay {
    func formatUpdateVersion(fromUpdate update: SUAppcastItem,
                             andBundleDisplayVersion inOutBundleDisplayVersion: AutoreleasingUnsafeMutablePointer<NSString>,
                             withBundleVersion bundleVersion: String) -> String {
        inOutBundleDisplayVersion.pointee = VersionDisplay.shown(inOutBundleDisplayVersion.pointee as String, bundleVersion) as NSString
        return VersionDisplay.shown(update.displayVersionString, update.versionString)
    }

    func formatBundleDisplayVersion(_ bundleDisplayVersion: String, withBundleVersion bundleVersion: String,
                                    matchingUpdate: SUAppcastItem?) -> String {
        VersionDisplay.shown(bundleDisplayVersion, bundleVersion)
    }

    /// In the core's words (`updates::Found::shown`).
    private static func shown(_ version: String, _ build: String) -> String {
        updateShown(version: version, build: build)
    }
}

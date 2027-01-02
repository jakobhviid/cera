// An app's model of Cera's core process (docs/design/mac-process-model.md, 3 and 5): cera-client's (AppClient,
// shared/cera-client/src/app.rs) drawn on the main actor. The connection, starting the core, hello, "Starting Cera…",
// "Reconnecting…", the build refused and the restart, another copy named, Move to Applications: every rule and every
// word is the Rust's, which tells this model where things stand; the model keeps the views' rows as the core last
// said them and does what only the Mac can (open the core through Launch Services, check its code, restart, open a
// window). Nothing here decides.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import Observation
import ServiceManagement
import SwiftUI

@MainActor
@Observable
final class ClientModel {
    static let shared = ClientModel()

    let tree = Tree.current
    /// Where the connection stands; none said before the start.
    private(set) var connection: Connection?
    /// The accounts, as the core last said them; none before its first snapshot.
    private(set) var accounts: [AccountRow]?
    /// The window-level pages and notices, by key (`sign-in`, `signed-out`, `notice`).
    private(set) var pages: [String: Page] = [:]
    /// The menus, by key (`app`, `file`, … and `dock`), and their order.
    private(set) var menus: [String: MenuRow] = [:]
    /// The Settings window's rows (Cera's own settings, Proton's of each account, the accounts, the AI agents), while
    /// the window is open (mac/Shared/Settings/).
    private(set) var settings: [SettingsRow] = []
    /// Cera's own settings alone, always: what follows them outside the window (the style, Open at Login's offer).
    private(set) var preferences: [SettingsRow] = []
    /// The icon the Dock shows now, and what watches the system's style for the look chosen for it.
    private(set) var shownIcon = ""
    private var iconWatch: NSKeyValueObservation?
    /// Words the core said once, to the window in use (the request guard stopped a kind of request), shown over the
    /// window until dismissed.
    var said: String?
    /// What happened, newest last, for Copy Troubleshooting Information.
    private(set) var notes: [String] = []
    /// The account the window shows (Show Account after An account already in Cera).
    var selected: String?
    /// The place the core last carried here, for the window that draws it to show (a message, an event, a new item,
    /// Settings): none once shown.
    var place: Route?
    /// Cera Mail was opened for a composer alone: its main window, which the system opens at a launch, closes again
    /// once the composer is up (`composerAlone`).
    var hideMailOnceComposerIsUp = false
    let signIn = SignInModel()

    private(set) var client: AppClient?
    private var views: [OpenView] = []
    private var host: ClientHost?
    private var settingsView: OpenView?
    /// Opens a scene's window by its id, or brings it forward: SwiftUI's `openWindow`, given by the first window.
    var openWindow: ((String) -> Void)?
    var dismissWindow: ((String) -> Void)?
    /// Opens the Settings window: SwiftUI's `openSettings`, given by the first window. Called through `showSettings`.
    var openSettings: (() -> Void)?

    /// The page the Settings window shows (its key, `general`, `mail`…; empty: the first), and the setting Go To named,
    /// brought into view once: the core's `page|setting|account` (`cera_core::settings_page::go_to_target`).
    var settingsPage = ""
    var settingsTarget: SettingsTarget?
    /// The Mail Rules form shown over the Settings window, where one is (mac/Shared/Settings/MailRules/).
    var rulesTarget: RulesTarget?

    /// The page Settings opens at when nothing named one: the app's own (Mail's, Calendar's, Sync for Contacts), as
    /// GNOME's Preferences opens at its window's page (DESIGN.md, "Settings and Preferences"), else the first. Kept for
    /// the run after that, so the page last shown comes back (HIG, Settings).
    func ownPage(among pages: [String]) -> String {
        let own = switch kind {
        case .mail: "mail"
        case .calendar: "calendar"
        case .contacts: "sync"
        }
        return pages.contains(own) ? own : (pages.first ?? "")
    }

    /// Settings forward at the row Go To chose (`target`, as the core says it), or as it was where there is none.
    func showSettings(at target: String) {
        showSetting(at: target)
        showSettings()
    }

    /// The Settings window's page and row at `target`, the core's `page|setting|account` (a page alone where the setting
    /// is empty): Go To's result, and the search field's.
    func showSetting(at target: String) {
        let parts = target.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
        guard parts.count == 3, !parts[0].isEmpty else { return }
        settingsPage = parts[0]
        settingsTarget = parts[1].isEmpty ? nil : SettingsTarget(setting: parts[1], account: parts[2].isEmpty ? nil : parts[2])
    }

    /// The Settings window forward, each time it is asked: an open one is brought forward as it is, a closed one opened
    /// by SwiftUI's action, and AppKit's own Settings action after it where SwiftUI's left none showing (Calendar's
    /// ⌘, opened it once and not again).
    func showSettings() {
        NSApp.activate()
        // Asked from Go To over another app's window (Go To from anywhere), the activation may not be granted: the
        // window is put in front of the other app's all the same, as a composer is (`Composers.comeForward`).
        if let shown = Self.settingsWindow, shown.isVisible {
            shown.makeKeyAndOrderFront(nil)
            shown.orderFrontRegardless()
            return
        }
        openSettings?()
        DispatchQueue.main.async {
            if Self.settingsWindow?.isVisible != true {
                NSApp.sendAction(Selector(("showSettingsWindow:")), to: nil, from: nil)
            }
            Self.settingsWindow?.makeKeyAndOrderFront(nil)
            Self.settingsWindow?.orderFrontRegardless()
        }
    }

    private static var settingsWindow: NSWindow? {
        NSApp.windows.first { $0.identifier?.rawValue == "com_apple_SwiftUI_Settings_window" }
    }

    var kind: AppKind {
        switch tree.kind {
        case .calendar: .calendar
        case .contacts: .contacts
        default: .mail
        }
    }

    func start() {
        guard client == nil else { return }
        Looking.sayAccounts()
        let host = ClientHost()
        let client = AppClient(
            app: kind, name: tree.name(of: tree.kind), tree: tree.root.path, readOnly: tree.isReadOnly,
            socket: tree.coreSocketPath, restarted: UserDefaults.standard.bool(forKey: "ceraRestarted"), host: host)
        self.client = client
        signIn.client = client
        note("\(tree.name(of: tree.kind)) \(tree.version) (build \(tree.build)) from \(tree.root.path)")
        self.host = host
        views = [ViewKind.accounts, .pages, .menus, .preferences, .frame].map { client.open(what: $0, listener: host) }
        WindowsShown.follow(client)
        client.start()
    }

    // MARK: What the Rust says

    func told(_ now: Connection) {
        connection = now
        Outside.shared.flush()
        if case .connected = now, let client { KeptPlace.shared.connected(client) }
    }

    func told(_ rows: ViewRows) {
        switch rows {
        case .accounts(let rows): accounts = rows
        case .pages(let rows): pages = Dictionary(rows.map { ($0.key, $0.page) }, uniquingKeysWith: { first, _ in first })
        case .menus(let rows): menus = Dictionary(rows.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        case .settings(let rows): settings = rows
        case .preferences(let rows):
            preferences = rows
            applyStyle()
            applyIcon()
        // "Updating…", the Dock's badge and the Dock's date (mac/Shared/Frame/AppFrame.swift).
        case .frame(let rows): AppFrame.shared.told(rows)
        case .places, .mailbox, .conversation: break
        // The Contacts app's views are opened by its own model, each with a listener of its own (mac/Contacts/).
        case .contactsSidebar, .contacts, .card: break
        // And the Calendar app's (mac/Calendar/).
        case .calendarSidebar, .calendarPeriod, .calendarSearch: break
        // And a Proton Meet meeting's, by the meeting's window when one is built (MN5).
        case .meeting: break
        // Settings' search field has its own listener (mac/Shared/Settings/SettingsSearch.swift).
        case .settingsSearch: break
        }
    }

    /// Opens `kind` for a window of the app, its rows given to `listener` until it is closed or the connection ends
    /// (the core's views, one listener each, so a window can tell which of its views a row set is from).
    func open(_ kind: ViewKind, listener: ViewListener) -> OpenView? {
        client?.open(what: kind, listener: listener)
    }

    /// Does a menu command in the app's own window, where it has one that does it: set by the window (the Contacts
    /// app's), asked before the core is, and true where it did the command.
    var windowCommand: ((String) -> Bool)?

    /// The Settings window opens its view while it shows, as GNOME's Preferences reads when it opens, and closes it.
    func settingsShown(_ shown: Bool) {
        if shown {
            guard settingsView == nil, let client, let host else { return }
            settingsView = client.open(what: .settings, listener: host)
        } else {
            settingsView?.close()
            settingsView = nil
            settings = []
        }
    }

    /// A switch of Cera's own settings as the core says it now (`reply-in-window`, `newest-first`), by its name; `none`
    /// before the core has said.
    func switchOn(_ setting: String) -> Bool? {
        guard let row = preferences.first(where: { $0.setting == setting }),
              case .switch(let on, _)? = row.slots.first?.control else { return nil }
        return on
    }

    /// Style (Follow System, Light, Dark) as the core's Preferences say it; the Mac's way of showing each.
    private func applyStyle() {
        guard let row = preferences.first(where: { $0.setting == "style" }),
              case .choice(_, let selected)? = row.slots.first?.control else { return }
        let appearance: NSAppearance? = switch selected {
        case "light": NSAppearance(named: .aqua)
        case "dark": NSAppearance(named: .darkAqua)
        default: nil
        }
        if NSApp.appearance != appearance { NSApp.appearance = appearance }
    }

    /// The Dock's and the app switcher's icon while the app runs: the look chosen for the system's style (App Icon in
    /// the Light Style, in the Dark Style), the picture the core names from the app's assets.
    func applyIcon() {
        let dark = NSApp.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        guard let row = preferences.first(where: { $0.setting == (dark ? "app-icon-dark" : "app-icon-light") }),
              case .pictures(let options, let selected)? = row.slots.first?.control,
              let option = options.first(where: { $0.key == selected }) else { return }
        let name = Tree.current.nameSuffix.isEmpty ? option.image : option.devImage
        if shownIcon != name, let image = NSImage(named: name) {
            shownIcon = name
            NSApp.applicationIconImage = image
        }
        if iconWatch == nil {
            iconWatch = NSApp.observe(\.effectiveAppearance) { [weak self] _, _ in
                Task { @MainActor in self?.applyIcon() }
            }
        }
    }

    /// The core said something once: the request guard stopped a kind of request.
    func told(said words: String) {
        note("the core said something to the window in use")
        said = words
    }

    // MARK: Settings

    /// One setting changed, by the name the row carries; Proton's refusal or the core's said where it is refused, the
    /// setting as it was.
    func change(_ setting: String, account: String? = nil, to value: Value) {
        enqueue(setting, account: account, to: value)
    }

    /// The changes made, one after another in the order they were made (a text left, then Save pressed), so the core
    /// has them in that order.
    private var changing: Task<Bool, Never>?

    @discardableResult
    func enqueue(_ setting: String, account: String? = nil, to value: Value) -> Task<Bool, Never> {
        let before = changing
        let task = Task { @MainActor () -> Bool in
            _ = await before?.value
            return await ClientModel.shared.changed(setting, account: account, to: value)
        }
        changing = task
        return task
    }

    /// Returns once every change enqueued so far has been answered (a form is left only after what was typed in it
    /// reached the core).
    func settled() async {
        _ = await changing?.value
    }

    /// [`change`], saying whether the core did it (the Mail Rules forms close after a Save it did).
    @discardableResult
    func changed(_ setting: String, account: String? = nil, to value: Value) async -> Bool {
        guard let client else { return false }
        note("changed: \(setting)")
        switch await client.change(change: SettingChange(setting: setting, account: account, value: value)) {
        case .done: return true
        case .refused(let words), .lost(let words):
            note("\(setting): \(words)")
            say(words)
            return false
        }
    }

    /// A button of the Settings window: the act it names, or a press of its row's setting, asking first where the
    /// core says to.
    func press(_ row: SettingsRow, _ slot: Slot) {
        guard case .button(_, let act, let url, let words, let destructive, let asks) = slot.control else { return }
        if let asks, !confirm(asks, noDefault: true, destructive: destructive) { return }
        guard let act else {
            change(row.setting, account: slot.account, to: .press)
            return
        }
        switch act {
        case "open-url":
            if let url, let address = URL(string: url) { NSWorkspace.shared.open(address) }
        // A password (Serve to Other Apps) is copied the same way and never drawn (SettingsView).
        case "copy-command", "copy-secret":
            if let words {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(words, forType: .string)
            }
        case "open-login-items": SMAppService.openSystemSettingsLoginItems()
        default:
            // A Mail Rules form the row opens (`open:rules:auto-reply`), over the Settings window.
            if let account = slot.account, let form = RulesTarget.of(act: act, account: account) {
                rulesTarget = form
            } else {
                perform(act, account: slot.account)
            }
        }
    }

    /// Open at Login's offer, once, after a sign-in (the core's row is there while it is due), saying why.
    func offerLogin() {
        guard let offer = preferences.first(where: { $0.setting == "open-at-login-offer" }) else { return }
        let alert = NSAlert()
        alert.messageText = offer.title
        alert.informativeText = offer.meaning
        // The core lists the answers with yes last; the alert's first button is its default, on the right.
        let acts = offer.slots.reversed().compactMap { slot -> (String, String)? in
            guard case .button(let title, let act, _, _, _, _) = slot.control, let act else { return nil }
            return (title, act)
        }
        for (title, _) in acts { alert.addButton(withTitle: title) }
        NSApp.activate()
        let at = alert.runModal().rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
        guard acts.indices.contains(at) else { return }
        change(offer.setting, to: .choice(acts[at].1))
    }

    /// An event or a contact being edited in this app (an event's card, the new event's, a contact's form), counted as
    /// each opens and closes: the core holds a restart for an update until none is (`ToCore::Editing`).
    private var editors = 0

    func editor(open: Bool) {
        editors = max(0, editors + (open ? 1 : -1))
        client?.editing(editing: editors > 0)
    }

    func routed(_ route: Route, needs: Needs = .window) {
        // A meeting's link carries its password (`#pwd-…`), which no log keeps.
        if case .meeting = route { note("routed here: a meeting") } else { note("routed here: \(route)") }
        tree.log.notice("routed here: \(String(describing: route).prefix(while: { $0 != "(" }), privacy: .public)")
        switch route {
        case .present: present()
        case .quit: NSApp.terminate(nil)
        // A sign-in notification's Sign In… (9C): its page begins at once.
        case .signIn:
            place = route
            present()
            signIn.begin()
        case .settings:
            // The menu bar item's Settings…: this app comes forward and draws the one Settings window.
            showSettings()
        case .goTo(let outside):
            // The key set in Settings: this app's window in front has its own Go To; none in front, Go To alone.
            if outside { GoToModel.shared.openOutside() } else { GoToModel.shared.open() }
        case .meeting(let account, let href):
            // A Proton Meet link for Cera's Meet window, Mail's alone (mac/Mail/Meet/).
            #if CERA_MAIL
            NSApp.activate()
            MeetWindows.shared.open(href, account: account)
            #else
            show(.mail, route: route)
            #endif
        default:
            // What the core says the route needs (`cera_core::one_list::needs`): a composer alone leaves the Mail window
            // as it was, hidden where it was not open; anything else is a window showing the place.
            #if CERA_MAIL
            if needs == .composer {
                composerAlone(route)
                return
            }
            #endif
            // A place in a window (the menu bar item's rows, a notification's click, Go To's "Go to Inbox" in another
            // app): this app comes forward, and the window that draws the place (10A to 10F) takes it from `place`.
            place = route
            present()
        }
    }

    func failed(_ words: String) {
        note("Proton refused a change: \(words)")
        say(words)
    }

    func note(_ line: String) {
        tree.log.notice("\(line, privacy: .public)")
        notes.append(line)
        if notes.count > 60 { notes.removeFirst(notes.count - 60) }
    }

    /// Cera was updated: this app opens anew as the bundle on disk now is, saying it restarted, and quits.
    func restart() {
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.createsNewApplicationInstance = true
        configuration.arguments = ["-ceraRestarted", "YES"]
        NSWorkspace.shared.openApplication(at: tree.bundleURL, configuration: configuration) { _, error in
            let failed = error?.localizedDescription
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    if let failed { ClientModel.shared.note("this app did not open again: \(failed)") }
                    NSApp.terminate(nil)
                }
            }
        }
    }

    // MARK: What the person does

    /// One of the core's commands by its name, its answer said where it refuses.
    func command(_ name: String, account: String? = nil) {
        guard let client else { return }
        note("asked: \(name)")
        let command = Command(
            name: name, account: account, ids: [], threads: false, place: nil, rows: [], view: nil, to: nil)
        Task {
            let answer = await client.command(command: command)
            switch answer {
            case .done: ClientModel.shared.note("done: \(name)")
            case .refused(let words), .lost(let words):
                ClientModel.shared.note("\(name): \(words)")
                ClientModel.shared.say(words)
            }
        }
    }

    /// An offer of a page: the core's command, asked first where it asks, or the act the app does itself.
    func choose(_ offer: Offer) {
        if let command = offer.command {
            if let question = offer.asks, !confirm(question) { return }
            self.command(command)
            return
        }
        guard let act = offer.act else { return }
        perform(act, account: nil)
    }

    /// A menu item: the core's command where it is served, else the app's own act.
    func choose(_ item: MenuItem) {
        if let command = item.command {
            // Search Messages and the search field: Mail's field, or message mode (mac/Shared/GoTo/FindModel.swift).
            if FindModel.current().command(command) { return }
            // The window's own first: it may do a command the core does not serve over the wire (Mail's New Message).
            if windowCommand?(command) == true { return }
            if item.served { self.command(command, account: item.account) }
            return
        }
        if let act = item.act { perform(act, account: item.account) }
    }

    /// The acts the core's pages and menus name (cera_core::sign_in_page::act, cera_core::mac_menus::act,
    /// cera_client::words::act): each the Mac's way of doing what the name says.
    func perform(_ act: String, account: String?) {
        switch act {
        case "sign-in": signIn.begin()
        case "open-page": signIn.openPage()
        case "copy-link": signIn.copyLink()
        case "cancel-sign-in": signIn.cancel()
        case "show-account": signIn.showAccount()
        case "close": signIn.close()
        case "add-account", "sign-in-again":
            signIn.reset()
            openWindow?("signin")
        case "about":
            NSApp.activate()
            NSApp.orderFrontStandardAboutPanel(options: [.credits: NSAttributedString(string: aboutNotice())])
        case "quit-cera": command("quit-cera")
        case "check-for-updates":
            // Sparkle's window is the core's (mac-process-model.md, 7): this app yields its activation to it, as Go To
            // does to another app, and the core shows the window.
            NSApp.yieldActivation(toApplicationWithBundleIdentifier: tree.identifier(of: .core))
            command("check-for-updates")
        case "settings": showSettings()
        case "show-mail": show(.mail)
        case "show-calendar": show(.calendar)
        case "show-contacts": show(.contacts)
        case "try-again": client?.tryAgain()
        case "copy-troubleshooting":
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(notes.joined(separator: "\n"), forType: .string)
        case "reveal": NSWorkspace.shared.activateFileViewerSelecting([tree.root])
        case "go-to": GoToModel.shared.toggle()
        case "keyboard-shortcuts":
            NSApp.activate()
            openWindow?("shortcuts")
        case "customize-toolbar":
            // The toolbar palette of the window in front (Cera Mail's toolbar is customizable, D-0067).
            guard let toolbar = NSApp.keyWindow?.toolbar else {
                note("customize-toolbar: the window in front has no toolbar")
                break
            }
            // AppKit raises on customizing a toolbar with no identifier (CustomizableToolbar), so one is needed first.
            guard !toolbar.identifier.isEmpty else {
                note("customize-toolbar: the window in front has a toolbar with no identifier")
                break
            }
            toolbar.allowsUserCustomization = true
            toolbar.runCustomizationPalette(nil)
        case "quit": NSApp.terminate(nil)
        default: note("an act this build does not know: \(act)")
        }
    }

    /// This app's window brought forward, opened where none is.
    func present() {
        NSApp.activate()
        if let openWindow {
            openWindow("main")
        } else {
            // Opened for Go To from anywhere, no window yet (`GoToModel.startedForGoTo`): no window has given this its
            // `openWindow`, so the system's own reopen of the app opens the main window.
            let configuration = NSWorkspace.OpenConfiguration()
            configuration.activates = true
            NSWorkspace.shared.openApplication(at: tree.bundleURL, configuration: configuration) { _, _ in }
        }
    }

    /// Another app of Cera's (section 4): this app yields its activation and opens it, the core carrying `route`
    /// (the present, or what Go To chose there); this one's own window brought forward, or `route` done here.
    func show(_ kind: Kind, route: Route = .present, needs given: Needs? = nil) {
        // What the route needs on the screen: the row's word where Go To chose it, else the core's for the route's kind.
        let needs = given ?? routeNeeds(route: route)
        guard kind != tree.kind else {
            routed(route, needs: needs)
            return
        }
        // A composer alone (`needs`): where that app is running its composer opens by itself and comes forward, so it is
        // not asked to open (which would show its main window, as a click on its Dock icon does); not running, it is
        // opened, and hides its main window again once the composer is up (`composerAlone`).
        let running = !NSRunningApplication.runningApplications(withBundleIdentifier: tree.identifier(of: kind)).isEmpty
        if needs == .composer, running {
            NSApp.yieldActivation(toApplicationWithBundleIdentifier: tree.identifier(of: kind))
            client?.route(to: .mail, route: route, needs: needs)
            return
        }
        NSApp.yieldActivation(toApplicationWithBundleIdentifier: tree.identifier(of: kind))
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        configuration.addsToRecentItems = false
        NSWorkspace.shared.openApplication(at: tree.bundleURL(of: kind), configuration: configuration) { _, _ in }
        let to: AppKind = kind == .calendar ? .calendar : kind == .contacts ? .contacts : .mail
        client?.route(to: to, route: route, needs: needs)
    }

    // MARK: Asking and saying

    /// The core's question, its first button doing it and the second (the default) not; with `noDefault` neither is
    /// the default (Sign Out: a Return never signs an account out, nor answers for the person), Escape cancelling.
    /// The first button takes the destructive look (red) only where the act destroys something, as Apple's guidelines
    /// say: the core says so where it knows (a Settings button's `destructive`); a question that does not say keeps the
    /// look it always had.
    func confirm(_ question: Question, noDefault: Bool = false, destructive: Bool = true) -> Bool {
        let alert = NSAlert()
        alert.messageText = question.title
        alert.informativeText = question.words
        alert.addButton(withTitle: question.confirm)
        alert.addButton(withTitle: question.cancel)
        alert.buttons[0].hasDestructiveAction = destructive
        alert.buttons[0].keyEquivalent = ""
        alert.buttons[1].keyEquivalent = noDefault ? "\u{1b}" : "\r"
        return alert.runModal() == .alertFirstButtonReturn
    }

    /// A link that is not in a message's body (an event's Join, Go To's Join Meeting): where it goes is the core's, by
    /// its one route for Proton Meet links (cera_core::meet::route), and the app opens what it says. Where the core
    /// cannot be asked, the link as it is.
    func openLink(_ href: String, account: String? = nil) {
        guard let client else {
            if let url = URL(string: href) { NSWorkspace.shared.open(url) }
            return
        }
        Task {
            switch await client.link(account: account, href: href) {
            case .open(let href, let failed):
                if let url = URL(string: href), !NSWorkspace.shared.open(url) { say(failed) }
            case .openWith(let href, let app, _):
                openWith(href, app: app)
            case .refused(_, let words, _):
                say(words)
            case .meeting(let account, let href):
                openMeeting(href, account: account)
            case .ask:
                note("a link the core asks about outside a message: not opened")
            }
        }
    }

    /// A Proton Meet link in Cera's Meet window (Open Meet Links In: Cera), which is Cera Mail's: this app's own where
    /// it is Mail, else Mail opened and the meeting carried to it by the core.
    func openMeeting(_ href: String, account: String?) {
        show(.mail, route: .meeting(account: account, href: href))
    }

    /// A link opened with the app the core's route names (Proton's Meet app, by its bundle's path), never the address's
    /// default app, which may be Cera.
    func openWith(_ href: String, app: String) {
        guard let url = URL(string: href) else { return }
        NSWorkspace.shared.open([url], withApplicationAt: URL(fileURLWithPath: app), configuration: NSWorkspace.OpenConfiguration())
    }

    /// The core's words where a command it was asked came to nothing.
    func say(_ words: String) {
        let alert = NSAlert()
        alert.messageText = words
        alert.runModal()
    }
}

/// What cera-client tells the model, taken to the main actor in the order it came.
final class ClientHost: AppHost, ViewListener {
    func checkCore(fd: Int32) -> CoreCheck {
        let tree = Tree.current
        switch PeerCheck.check(fd: fd, team: tree.team, identifiers: [tree.identifier(of: .core)]) {
        case .success(let identifier): return .passed(identifier: identifier)
        case .failure(let refusal): return .refused(why: refusal.description)
        }
    }

    func openCore() {
        let tree = Tree.current
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = false
        configuration.addsToRecentItems = false
        NSWorkspace.shared.openApplication(at: tree.bundleURL(of: .core), configuration: configuration) { _, error in
            if let error { tree.log.error("the core did not open: \(error.localizedDescription, privacy: .public)") }
        }
    }

    func restart() { onMain { ClientModel.shared.restart() } }
    func connection(now: Connection) { onMain { ClientModel.shared.told(now) } }
    func routed(route: Route, needs: Needs) { onMain { ClientModel.shared.routed(route, needs: needs) } }
    func failed(ask: UInt64, words: String) { onMain { ClientModel.shared.failed(words) } }

    func note(line: String) {
        onMain { ClientModel.shared.note(line) }
    }

    func rows(rows: ViewRows) { onMain { ClientModel.shared.told(rows) } }
    /// A mailbox's, which its window listens for itself (mac/Mail/Viewer/).
    func selected(selection: Selection) {}
    func follow(key: String, select: Bool) {}
    func said(words: String) { onMain { ClientModel.shared.told(said: words) } }

    /// An AI agent looks at this app's windows (mac/Shared/Looking/).
    func look(ask: UInt64, look: Look) {
        onMain {
            guard let client = ClientModel.shared.client else { return }
            Looking.answer(ask: ask, look: look, through: client, in: Tree.current.kind)
        }
    }
}

/// `work` on the main actor, after what was sent there before it.
func onMain(_ work: @escaping @MainActor @Sendable () -> Void) {
    DispatchQueue.main.async { MainActor.assumeIsolated(work) }
}

/// A setting Go To named, for the Settings window to bring into view (`ClientModel.settingsTarget`).
struct SettingsTarget: Equatable {
    let setting: String
    let account: String?
}
#endif

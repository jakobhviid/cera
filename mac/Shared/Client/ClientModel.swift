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
    /// What happened, newest last, for Copy Troubleshooting Information.
    private(set) var notes: [String] = []
    /// The account the window shows (Show Account after An account already in Cera).
    var selected: String?
    /// The place the core last carried here, for the window that draws it to show (a message, an event, a new item,
    /// Settings): none once shown.
    var place: Route?
    let signIn = SignInModel()

    private(set) var client: AppClient?
    private var views: [OpenView] = []
    /// Opens a scene's window by its id, or brings it forward: SwiftUI's `openWindow`, given by the first window.
    var openWindow: ((String) -> Void)?
    var dismissWindow: ((String) -> Void)?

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
        views = [ViewKind.accounts, .pages, .menus].map { client.open(what: $0, listener: host) }
        client.start()
    }

    // MARK: What the Rust says

    func told(_ now: Connection) { connection = now }

    func told(_ rows: ViewRows) {
        switch rows {
        case .accounts(let rows): accounts = rows
        case .pages(let rows): pages = Dictionary(rows.map { ($0.key, $0.page) }, uniquingKeysWith: { first, _ in first })
        case .menus(let rows): menus = Dictionary(rows.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        case .places: break
        }
    }

    func routed(_ route: Route) {
        note("routed here: \(route)")
        tree.log.notice("routed here: \(String(describing: route).prefix(while: { $0 != "(" }), privacy: .public)")
        switch route {
        case .present: present()
        case .quit: NSApp.terminate(nil)
        // A sign-in notification's Sign In… (9C): its page begins at once.
        case .signIn:
            place = route
            present()
            signIn.begin()
        default:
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
        let command = Command(name: name, account: account, ids: [], threads: false, place: nil)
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
            NSApp.orderFrontStandardAboutPanel(options: [.credits: NSAttributedString(string: unofficialNotice)])
        case "quit-cera": command("quit-cera")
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
        case "quit": NSApp.terminate(nil)
        default: note("an act this build does not know: \(act)")
        }
    }

    /// This app's window brought forward, opened where none is.
    func present() {
        NSApp.activate()
        openWindow?("main")
    }

    /// Another app of Cera's (section 4): this app yields its activation and opens it, the core carrying `route`
    /// (the present, or what Go To chose there); this one's own window brought forward, or `route` done here.
    func show(_ kind: Kind, route: Route = .present) {
        guard kind != tree.kind else {
            routed(route)
            return
        }
        NSApp.yieldActivation(toApplicationWithBundleIdentifier: tree.identifier(of: kind))
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        configuration.addsToRecentItems = false
        NSWorkspace.shared.openApplication(at: tree.bundleURL(of: kind), configuration: configuration) { _, _ in }
        let to: AppKind = kind == .calendar ? .calendar : kind == .contacts ? .contacts : .mail
        client?.route(to: to, route: route)
    }

    // MARK: Asking and saying

    /// The core's question, its first button doing it and the second (the default) not.
    private func confirm(_ question: Question) -> Bool {
        let alert = NSAlert()
        alert.messageText = question.title
        alert.informativeText = question.words
        alert.addButton(withTitle: question.confirm)
        alert.addButton(withTitle: question.cancel)
        alert.buttons[0].hasDestructiveAction = true
        alert.buttons[0].keyEquivalent = ""
        alert.buttons[1].keyEquivalent = "\r"
        return alert.runModal() == .alertFirstButtonReturn
    }

    /// The core's words where a command it was asked came to nothing.
    private func say(_ words: String) {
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
    func routed(route: Route) { onMain { ClientModel.shared.routed(route) } }
    func failed(ask: UInt64, words: String) { onMain { ClientModel.shared.failed(words) } }

    func note(line: String) {
        Tree.current.log.notice("\(line, privacy: .public)")
        onMain { ClientModel.shared.note(line) }
    }

    func rows(rows: ViewRows) { onMain { ClientModel.shared.told(rows) } }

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
#endif

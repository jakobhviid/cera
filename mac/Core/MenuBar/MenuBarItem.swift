// The menu bar item (docs/design/mac.md, 3.5; mac-process-model.md, 6, "The menu bar item"): in the core process, so it
// is there with every app quit. It draws what the core says (cera_core::remote::menu_bar, through the bridge's
// `MenuBarView`): the rows, their order and their words, the icon's state, the tooltip and, where the person asked, the
// next event beside the icon. A row chosen is handed back to the core by its key; the core carries its place to the
// app that acts and answers which app to open (the app is opened here, from the click, which is what lets the core
// bring it forward, section 4), or an address to open, or Quit Cera. Nothing here decides.
//
// The menu makes no request: the core reads the store alone (`tests/core/guard.rs`, the menu bar's reading).
import AppKit
import CeraCoreBridge
import Observation
import SwiftUI

/// What the core said the item is now, kept on the main actor for SwiftUI to draw.
@MainActor @Observable
final class MenuBarModel {
    static let shared = MenuBarModel()
    /// None before the core has started.
    var view: MenuBarView?
}

/// The core's word on the item, told on one of the bridge's threads.
final class MenuBarHost: MenuBarListener, @unchecked Sendable {
    func changed(view: MenuBarView) {
        DispatchQueue.main.async { MainActor.assumeIsolated { MenuBarModel.shared.view = view } }
    }
}

/// The scene: a menu, as the family's menu bar items are (`MenuBarExtra` with the menu style), in the menu bar while the
/// core says it is shown (Settings, General: Show in Menu Bar).
struct MenuBarItem: Scene {
    var body: some Scene {
        // Read here, so a change of what the core says draws the scene again.
        let shown = MenuBarModel.shared.view?.shown ?? true
        // Never written back: SwiftUI writes the state it is in while the core's word comes (the launch argument's,
        // Settings'), which is never the person's choice. A Command-drag out of the bar is the system's own, kept by it.
        MenuBarExtra(isInserted: Binding(get: { shown }, set: { _ in })) {
            MenuBarMenu()
        } label: {
            MenuBarLabel()
        }
        .menuBarExtraStyle(.menu)
    }
}

/// The template image of the icon's state (mac/Icons/Core/, drawn in the menu bar's own colour), and beside it the next
/// event's words where Show Next Event in Menu Bar is on.
private struct MenuBarLabel: View {
    var body: some View {
        let view = MenuBarModel.shared.view
        HStack(spacing: 4) {
            Image(name(of: view?.badge ?? .none))
            if let title = view?.title { Text(title) }
        }
        .help(view?.tooltip ?? "")
        .accessibilityLabel(view?.tooltip ?? "Cera")
    }

    private func name(of badge: MenuBadge) -> String {
        switch badge {
        case .none: "MenuBarIcon"
        case .unread: "MenuBarIconUnread"
        case .signIn: "MenuBarIconSignIn"
        case .offline: "MenuBarIconOffline"
        }
    }
}

private struct MenuBarMenu: View {
    var body: some View {
        if let view = MenuBarModel.shared.view {
            ForEach(Array(view.rows.enumerated()), id: \.offset) { _, row in
                switch row {
                case .action(let key, let title, let mark):
                    Button {
                        CoreDelegate.shared?.chooseMenuItem(key)
                    } label: {
                        if let mark { Label(title, systemImage: symbol(of: mark)) } else { Text(title) }
                    }
                case .note(let title): Text(title)
                case .separator: Divider()
                }
            }
        } else {
            Text("Starting Cera…")
        }
        // The rows the core's catalog does not yet draw anywhere (Settings, 9A): to be dropped once it does.
        MenuBarChecks()
    }

    /// The symbols the Mac draws the core's two marks with.
    private func symbol(of mark: MenuMark) -> String {
        switch mark {
        case .warning: "exclamationmark.triangle"
        case .camera: "video"
        }
    }
}

extension CoreDelegate {
    /// A row chosen: the core carries its place to the app it opens, and says what to do here.
    func chooseMenuItem(_ key: String) {
        guard let core else { return }
        let chosen = core.chooseMenuItem(key: key)
        // The kind of row and what came of it, never its key (an account, a message, a meeting's link).
        let kind = key.split(separator: ":").first.map(String.init) ?? ""
        let did = switch chosen {
        case .open(let app): "open \(app)"
        case .link: "a link"
        case .quit: "quit"
        case .update: "update"
        case .nothing: "nothing"
        }
        tree.log.notice("the menu bar item's \(kind, privacy: .public) row chosen: \(did, privacy: .public)")
        switch chosen {
        case .open(let app): open(Kind(app), why: "the menu bar item", presenting: false)
        case .link(let url):
            if let url = URL(string: url) { NSWorkspace.shared.open(url) }
        case .quit: quitCera()
        // Update Cera…: Sparkle's window, from the core, which the click lets come forward.
        case .update: Updates.shared?.check()
        case .nothing: break
        }
    }

    /// Show in Menu Bar, the core's setting (`Preferences::show_in_top_bar`); Settings, General draws its row (9A).
    func setShowInMenuBar(_ on: Bool) {
        guard on != (core?.showInMenuBar() ?? true) else { return }
        do {
            try core?.setShowInMenuBar(on: on)
            tree.log.notice("Show in Menu Bar switched \(on ? "on" : "off", privacy: .public)")
        } catch {
            tree.log.error("Show in Menu Bar not switched: \(error.localizedDescription, privacy: .public)")
        }
    }

    var showNextEventInMenuBar: Bool { core?.nextEventInMenuBar() ?? false }

    func setShowNextEventInMenuBar(_ on: Bool) {
        do {
            try core?.setNextEventInMenuBar(on: on)
            tree.log.notice("Show Next Event in Menu Bar switched \(on ? "on" : "off", privacy: .public)")
        } catch {
            tree.log.error("Show Next Event in Menu Bar not switched: \(error.localizedDescription, privacy: .public)")
        }
    }

    /// Before the core starts: told the core's words as they change, with the ones it has said already.
    func listenForMenuBar(_ core: CoreProcess) {
        core.setMenuBarListener(listener: MenuBarHost())
        MenuBarModel.shared.view = core.menuBar()
    }

    /// After the core has started: the launch arguments of the checks on the test VM, and the app last in front.
    func startMenuBar() {
        let defaults = UserDefaults.standard
        if let wanted = defaults.string(forKey: "showInMenuBar") { setShowInMenuBar(wanted == "on") }
        if let wanted = defaults.string(forKey: "showNextEvent") { setShowNextEventInMenuBar(wanted == "on") }
        // The rows that go "to the app in front" (Settings…, an account to sign in again) go to the one last in front.
        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main
        ) { [weak self] note in
            let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
            MainActor.assumeIsolated {
                guard let self, let identifier = app?.bundleIdentifier,
                    let kind = Kind.apps.first(where: { self.tree.identifier(of: $0) == identifier }),
                    let front = AppKind(kind)
                else { return }
                self.core?.setAppInFront(app: front)
            }
        }
    }
}

extension Kind {
    init(_ app: AppKind) {
        switch app {
        case .mail: self = .mail
        case .calendar: self = .calendar
        case .contacts: self = .contacts
        }
    }
}

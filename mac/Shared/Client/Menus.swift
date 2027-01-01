// The menu bar and the Dock menu (docs/design/mac.md, "The menu bar", "The Dock and the app's life"), as the core
// makes them from its command tables (cera_core::mac_menus, View::Menus): every title, key and order is the core's.
// An item whose command no window serves yet is dimmed, never hidden; the system's own menus (Edit, Window's
// Minimize, Help's search) are SwiftUI's.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

/// A key as the core writes it (`⇧⌘N`, `⌘Return`, `⌃⌥←`, `⌫`) as SwiftUI takes it; none where it reads as no key.
func shortcut(_ text: String?) -> KeyboardShortcut? {
    guard var rest = text, !rest.isEmpty else { return nil }
    var modifiers: EventModifiers = []
    let marks: [(Character, EventModifiers)] = [("⌃", .control), ("⌥", .option), ("⇧", .shift), ("⌘", .command)]
    while let first = rest.first, rest.count > 1, let mark = marks.first(where: { $0.0 == first }) {
        modifiers.insert(mark.1)
        rest.removeFirst()
    }
    let key: KeyEquivalent
    switch rest {
    case "Return": key = .return
    case "Escape": key = .escape
    case "Tab": key = .tab
    case "Space": key = .space
    case "⌫": key = .delete
    case "⌦": key = .deleteForward
    case "←": key = .leftArrow
    case "→": key = .rightArrow
    case "↑": key = .upArrow
    case "↓": key = .downArrow
    case "−": key = "-"
    default:
        guard rest.count == 1, let character = rest.lowercased().first else { return nil }
        key = KeyEquivalent(character)
    }
    return KeyboardShortcut(key, modifiers: modifiers)
}

/// A menu's items, split at its separators.
func groups(_ items: [MenuItem]) -> [[MenuItem]] {
    items.split(whereSeparator: \.separator).map(Array.init)
}

/// A window's say over the menu items its selection names (Mail's list, mac/Mail/Viewer/): whether each shows and is
/// on, as the core said for the selection. Set by the window's package; doing it is `ClientModel.windowCommand`.
@MainActor
enum MenuServing {
    static var stands: ((MenuItem) -> (shown: Bool, enabled: Bool)?)?
    /// The title the core words an item with for the window's state ("Zoom In to 10 Hours"), where the menu's own is its
    /// fixed one.
    static var title: ((MenuItem) -> String?)?
}

/// One item of a menu: the core's title and key, dimmed until its command is served, or as the window's selection
/// says (MenuServing).
struct MenuEntry: View {
    let item: MenuItem

    var body: some View {
        let stands = MenuServing.stands?(item)
        if stands?.shown != false {
            let button = Button(MenuServing.title?(item) ?? item.title) { ClientModel.shared.choose(item) }
                .disabled(!(stands?.enabled ?? (item.command == nil || item.served)))
            if let key = shortcut(item.key) { button.keyboardShortcut(key) } else { button }
        }
    }
}

/// A menu's items with its separators.
struct MenuEntries: View {
    let items: [MenuItem]

    var body: some View {
        ForEach(Array(items.enumerated()), id: \.offset) { _, item in
            if item.separator { Divider() } else { MenuEntry(item: item) }
        }
    }
}

/// The menus every app has, in the places the system keeps for them: the app menu's About, Settings and Add
/// Account… and Quit Cera after the app's own Quit, File's items for New, View's above the toolbar's, the Window
/// menu's apps above the open windows, and Help's.
struct CoreMenus: Commands {
    let model: ClientModel

    var body: some Commands {
        let app = groups(model.menus["app"]?.items ?? [])
        CommandGroup(replacing: .appInfo) { MenuEntries(items: app.count > 0 ? app[0] : []) }
        CommandGroup(replacing: .appSettings) { MenuEntries(items: app.count > 1 ? app[1] : []) }
        CommandGroup(after: .appTermination) { MenuEntries(items: app.dropFirst(2).flatMap { $0 }) }
        CommandGroup(replacing: .newItem) { MenuEntries(items: model.menus["file"]?.items ?? []) }
        CommandGroup(before: .toolbar) { MenuEntries(items: model.menus["view"]?.items ?? []) }
        CommandGroup(before: .windowList) {
            MenuEntries(items: model.menus["window"]?.items ?? [])
            Divider()
        }
        // Help: the core's items (Keyboard Shortcuts) in place of the system's Help item, which has no Help Book to
        // open; the system's search stays.
        CommandGroup(replacing: .help) { MenuEntries(items: model.menus["help"]?.items ?? []) }
    }
}

/// A menu of the app's own between View and Window (Mail's Mailbox and Message, Calendar's Event, Contacts' Card),
/// by its key in the core's menus.
struct CoreMenu: Commands {
    let model: ClientModel
    let key: String

    var body: some Commands {
        CommandMenu(model.menus[key]?.title ?? "") { MenuEntries(items: model.menus[key]?.items ?? []) }
    }
}

/// File in its place, after the app's menu (HIG, The menu bar: the system's menus in the system's order). SwiftUI
/// shows no File menu of its own for a `Window` scene, so the core's File is a menu of the app's own, which SwiftUI puts
/// after View; it is moved once the menu bar is made and again whenever SwiftUI adds to it (docs/design/mac-revamp.md,
/// "The menus").
@MainActor
enum MenuOrder {
    private static var watching: NSObjectProtocol?
    private static var due = false

    /// SwiftUI adds the File menu only once the core's words for it have come, and after View; it may build the bar
    /// anew, so an item added to any menu has the bar's order looked at, once for all of them when the run loop turns.
    static func keepFileInPlace() {
        place()
        guard watching == nil else { return }
        watching = NotificationCenter.default.addObserver(forName: NSMenu.didAddItemNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated {
                guard !due else { return }
                due = true
                DispatchQueue.main.async {
                    due = false
                    place()
                }
            }
        }
    }

    /// The File menu moved to just after the app's menu, where it is in every Mac app.
    static func place() {
        guard let bar = NSApp.mainMenu, bar.items.count > 2 else { return }
        let title = ClientModel.shared.menus["file"]?.title ?? "File"
        guard let at = bar.items.firstIndex(where: { $0.title == title || $0.submenu?.title == title }), at > 1 else { return }
        let file = bar.items[at]
        bar.removeItem(at: at)
        bar.insertItem(file, at: 1)
    }
}

/// The Dock menu, the core's `dock` menu.
@MainActor
func dockMenu(_ model: ClientModel) -> NSMenu {
    let menu = NSMenu()
    // Each item's own state, not AppKit's guess from its target.
    menu.autoenablesItems = false
    for item in model.menus["dock"]?.items ?? [] {
        if item.separator {
            menu.addItem(.separator())
            continue
        }
        let entry = NSMenuItem(title: item.title, action: #selector(DockTarget.chosen(_:)), keyEquivalent: "")
        entry.target = DockTarget.shared
        entry.representedObject = DockItem(item: item)
        entry.isEnabled = item.command == nil || item.served
        menu.addItem(entry)
    }
    return menu
}

private final class DockItem: NSObject {
    let item: MenuItem
    init(item: MenuItem) { self.item = item }
}

@MainActor
private final class DockTarget: NSObject {
    static let shared = DockTarget()

    @objc func chosen(_ sender: NSMenuItem) {
        guard let chosen = sender.representedObject as? DockItem else { return }
        ClientModel.shared.choose(chosen.item)
    }
}

/// The app's life (docs/design/mac.md, "The Dock and the app's life"): closing the last window does not quit it; a
/// click on its Dock icon with no window opens one; the Dock menu is the core's.
@MainActor
class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    func applicationDidFinishLaunching(_ notification: Notification) { MenuOrder.keepFileInPlace() }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        // Opened for Go To from anywhere there is no `openWindow` yet: the system opens the main window itself, and
        // `present` would ask for this very reopen again.
        if !hasVisibleWindows, ClientModel.shared.openWindow != nil { ClientModel.shared.present() }
        return true
    }

    func applicationDockMenu(_ sender: NSApplication) -> NSMenu? { dockMenu(ClientModel.shared) }

    /// A link or a file opened with this app (Finder, a web page, Open With): taken to what the app does with it.
    func application(_ application: NSApplication, open urls: [URL]) {
        // Opened from another app's Share menu or link with this app behind it: the composer comes forward.
        NSApp.activate()
        Outside.shared.take(urls)
    }

    /// The file promises a drag left on the drag pasteboard go before the app quits: AppKit resolves every promise
    /// still there as it terminates, and a file promise no app asked for waits for ever (seen on test VM 2, 10G2: the
    /// app routed to quit never ended).
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        NSPasteboard(name: .drag).clearContents()
        CeraDrag.shared.writing = []
        return .terminateNow
    }

    /// The files a drag out staged (`CeraDrag.staging`) go with the app.
    func applicationWillTerminate(_ notification: Notification) { CeraDrag.clearStaging() }
}
#endif

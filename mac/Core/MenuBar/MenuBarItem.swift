// The menu bar item (docs/design/mac.md, 3.5; mac-process-model.md, 6, "The menu bar item"; redesigned as a panel,
// docs/design/mac-revamp.md, "The menu bar item redesigned", D-0064): in the core process, so it is there with every app
// quit. It draws what the core says (cera_core::remote::menu_bar and menu_panel, through the bridge's `MenuBarView`):
// the panel's parts, their order, words and colours, the icon's state, the tooltip and, where the person asked, the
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

/// The scene: a panel under the icon (D-0064; docs/design/mac-revamp.md, "The menu bar item redesigned"), as modern
/// calendar apps' items are, in the menu bar while the core says it is shown (Settings, General: Show in Menu Bar).
struct MenuBarItem: Scene {
    var body: some Scene {
        // Read here, so a change of what the core says draws the scene again.
        let shown = MenuBarModel.shared.view?.shown ?? true
        // Never written back: SwiftUI writes the state it is in while the core's word comes (the launch argument's,
        // Settings'), which is never the person's choice. A Command-drag out of the bar is the system's own, kept by it.
        MenuBarExtra(isInserted: Binding(get: { shown }, set: { _ in })) {
            MenuBarPanel()
        } label: {
            MenuBarLabel()
        }
        .menuBarExtraStyle(.window)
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

/// The panel: every part, word, colour and order the core's (`MenuPanel`); a part chosen hands its key back and the
/// panel closes, as a menu closes on a choice.
private struct MenuBarPanel: View {
    @State private var window: NSWindow?

    var body: some View {
        Group {
            if let panel = MenuBarModel.shared.view?.panel {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(Array(panel.alerts.enumerated()), id: \.offset) { _, alert in AlertRow(alert: alert, choose: choose) }
                    if let next = panel.next { NextBox(next: next, choose: choose) }
                    ForEach(panel.days, id: \.heading) { day in DaySection(day: day, choose: choose) }
                    if panel.invitations != nil || panel.notUpdated != nil {
                        VStack(alignment: .leading, spacing: 2) {
                            if let invitations = panel.invitations {
                                PanelRowButton(action: { choose(invitations.key) }) {
                                    Label(invitations.words, systemImage: "tray").frame(maxWidth: .infinity, alignment: .leading)
                                }
                            }
                            if let words = panel.notUpdated {
                                Text(words).font(.caption).foregroundStyle(.secondary).padding(.horizontal, 8)
                            }
                        }
                    }
                    if let mail = panel.mail { InboxSection(inbox: mail, choose: choose) }
                    if !panel.new.isEmpty { NewRow(buttons: panel.new, choose: choose) }
                    Divider()
                    Foot(apps: panel.apps, more: panel.more, choose: choose)
                }
            } else {
                Text("Starting Cera…").foregroundStyle(.secondary).frame(maxWidth: .infinity)
            }
        }
        .padding(12)
        .frame(width: 340)
        .background(WindowReader(window: $window))
    }

    /// A part chosen: handed to the core by its key, and the panel closed.
    private func choose(_ key: String) {
        window?.close()
        CoreDelegate.shared?.chooseMenuItem(key)
    }
}

/// The window the panel is in, to close it on a choice (a `MenuBarExtra` in its window style stays open otherwise).
private struct WindowReader: NSViewRepresentable {
    @Binding var window: NSWindow?

    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        DispatchQueue.main.async {
            window = view.window
            // The panel's window opens as the key window with itself as first responder, where Tab reaches no control:
            // its content first, so Tab moves through the panel's controls with keyboard navigation on (FF, test VM 2).
            if let shown = view.window { shown.makeFirstResponder(shown.contentView) }
        }
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {
        if window !== view.window { DispatchQueue.main.async { window = view.window } }
    }
}

/// A row that does one thing: the system's plain button, lit as a menu's row is while the pointer is over it.
private struct PanelRowButton<Content: View>: View {
    let action: () -> Void
    @ViewBuilder let content: Content
    @State private var hovered = false

    var body: some View {
        Button(action: action) {
            content
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(hovered ? Color.primary.opacity(0.08) : .clear))
        .onHover { hovered = $0 }
    }
}

/// A part's heading, as a sidebar's section is headed.
private struct Heading: View {
    let words: String
    var trailing: String = ""

    var body: some View {
        HStack {
            Text(words).font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
            Spacer()
            if !trailing.isEmpty { Text(trailing).font(.subheadline).foregroundStyle(.secondary) }
        }
        .padding(.horizontal, 8)
        .accessibilityAddTraits(.isHeader)
    }
}

private struct AlertRow: View {
    let alert: PanelAlert
    let choose: (String) -> Void

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: symbol).foregroundStyle(alert.kind == .offline ? Color.secondary : Color.orange)
            Text(alert.words).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 4)
            if let button = alert.button, let key = alert.key {
                Button(button) { choose(key) }.controlSize(.small)
            }
        }
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(.quaternary.opacity(0.5)))
    }

    private var symbol: String {
        switch alert.kind {
        case .signIn: "exclamationmark.triangle.fill"
        case .offline: "wifi.slash"
        case .update: "arrow.down.circle.fill"
        }
    }
}

/// A meeting's Join: the accent's filled button from ten minutes before, a bordered one before that (the core says).
private struct JoinButton: View {
    let join: PanelJoin
    var small = false
    let choose: (String) -> Void

    var body: some View {
        if join.prominent {
            Button { choose(join.key) } label: { Label(join.title, systemImage: "video.fill") }
                .buttonStyle(.borderedProminent)
                .controlSize(small ? .small : .regular)
        } else {
            Button { choose(join.key) } label: { Label(join.title, systemImage: "video") }
                .buttonStyle(.bordered)
                .controlSize(small ? .small : .regular)
        }
    }
}

/// The next event's box: its calendar's colour along its edge, the title, when and where, and Join.
private struct NextBox: View {
    let next: PanelNext
    let choose: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Heading(words: next.heading)
            VStack(alignment: .leading, spacing: 8) {
                Button { choose(next.key) } label: {
                    HStack(alignment: .top, spacing: 10) {
                        RoundedRectangle(cornerRadius: 2).fill(hexColour(next.colour)).frame(width: 4)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(next.title).font(.headline).lineLimit(2)
                            Text(next.when).font(.subheadline).foregroundStyle(.secondary)
                            if let place = next.place {
                                Text(place).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                            }
                        }
                        Spacer(minLength: 0)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(next.spoken)
                if let join = next.join {
                    JoinButton(join: join, choose: choose).frame(maxWidth: .infinity, alignment: .trailing)
                }
            }
            .padding(10)
            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(.quaternary.opacity(0.5)))
        }
    }
}

private struct DaySection: View {
    let day: PanelDay
    let choose: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Heading(words: day.heading)
            ForEach(day.events, id: \.key) { event in
                HStack(spacing: 6) {
                    PanelRowButton(action: { choose(event.key) }) {
                        HStack(spacing: 8) {
                            Circle().fill(hexColour(event.colour)).frame(width: 8, height: 8)
                            Text(event.time).monospacedDigit().foregroundStyle(.secondary).frame(width: 52, alignment: .leading)
                            Text(event.title).lineLimit(1)
                            Spacer(minLength: 0)
                        }
                    }
                    .accessibilityLabel(event.spoken)
                    if let join = event.join { JoinButton(join: join, small: true, choose: choose) }
                }
            }
        }
    }
}

private struct InboxSection: View {
    let inbox: PanelInbox
    let choose: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            PanelRowButton(action: { choose(inbox.key) }) {
                HStack {
                    Label(inbox.heading, systemImage: "tray")
                    Spacer()
                    if !inbox.count.isEmpty { Text(inbox.count).foregroundStyle(.secondary) }
                }
                .font(.body.weight(.semibold))
            }
            ForEach(inbox.messages, id: \.key) { message in
                PanelRowButton(action: { choose(message.key) }) {
                    HStack(alignment: .top, spacing: 8) {
                        // The account's tint, with two accounts or more (D-0038).
                        Circle().fill(message.account == nil ? Color.clear : hexColour(message.tint)).frame(width: 8, height: 8).padding(.top, 5)
                        VStack(alignment: .leading, spacing: 1) {
                            HStack {
                                Text(message.from).fontWeight(.semibold).lineLimit(1)
                                Spacer()
                                Text(message.time).font(.subheadline).foregroundStyle(.secondary)
                            }
                            HStack(spacing: 6) {
                                Text(message.subject).foregroundStyle(.secondary).lineLimit(1)
                                if let account = message.account {
                                    Spacer(minLength: 4)
                                    Text(account).font(.subheadline).foregroundStyle(.tertiary).lineLimit(1).truncationMode(.middle)
                                        .frame(maxWidth: 130, alignment: .trailing)
                                }
                            }
                        }
                    }
                }
                .help(message.account.map { "\(message.subject), \($0)" } ?? message.subject)
                .accessibilityLabel(message.spoken)
            }
        }
    }
}

/// New Message, New Event and New Contact: one row of buttons of one width, each its symbol over its words.
private struct NewRow: View {
    let buttons: [PanelButton]
    let choose: (String) -> Void

    var body: some View {
        HStack(spacing: 8) {
            ForEach(buttons, id: \.key) { button in
                Button { choose(button.key) } label: {
                    VStack(spacing: 4) {
                        Image(systemName: panelSymbol(button.symbol)).font(.title3)
                        Text(button.title).font(.caption).lineLimit(1)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 6)
                }
                .buttonStyle(.bordered)
            }
        }
    }
}

/// The apps at the leading end, each its own icon; Settings… and Quit Cera in a menu at the trailing end.
private struct Foot: View {
    let apps: [PanelButton]
    let more: [PanelButton]
    let choose: (String) -> Void

    var body: some View {
        HStack(spacing: 4) {
            ForEach(apps, id: \.key) { app in
                Button { choose(app.key) } label: { AppIcon(symbol: app.symbol).frame(width: 24, height: 24) }
                    .buttonStyle(.borderless)
                    .help(app.title)
                    .accessibilityLabel(app.title)
            }
            Spacer()
            Menu {
                ForEach(Array(more.enumerated()), id: \.offset) { at, button in
                    // Quit Cera apart, last (the menus' rule).
                    if button.symbol == .quit, at > 0 { Divider() }
                    Button(button.title) { choose(button.key) }
                }
            } label: {
                Image(systemName: "ellipsis.circle")
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .accessibilityLabel(more.map(\.title).joined(separator: ", "))
        }
    }
}

/// An app's own icon, from the tree the core is in.
private struct AppIcon: View {
    let symbol: PanelSymbol

    var body: some View {
        if let kind, let tree = CoreDelegate.shared?.tree {
            Image(nsImage: NSWorkspace.shared.icon(forFile: tree.bundleURL(of: kind).path))
                .resizable()
                .aspectRatio(contentMode: .fit)
        } else {
            Image(systemName: panelSymbol(symbol))
        }
    }

    private var kind: Kind? {
        switch symbol {
        case .mail: .mail
        case .calendar: .calendar
        case .contacts: .contacts
        default: nil
        }
    }
}

/// The system symbol a button is drawn with.
private func panelSymbol(_ symbol: PanelSymbol) -> String {
    switch symbol {
    case .newMessage: "square.and.pencil"
    case .newEvent: "calendar.badge.plus"
    case .newContact: "person.crop.circle.badge.plus"
    case .mail: "envelope"
    case .calendar: "calendar"
    case .contacts: "person.crop.circle"
    case .settings: "gearshape"
    case .quit: "power"
    }
}

/// A colour as the core says it (`#rrggbb`), the accent colour where there is none.
private func hexColour(_ hex: String?) -> Color {
    guard let hex, hex.hasPrefix("#"), hex.count == 7, let value = UInt32(hex.dropFirst(), radix: 16) else { return .accentColor }
    return Color(red: Double((value >> 16) & 0xFF) / 255, green: Double((value >> 8) & 0xFF) / 255, blue: Double(value & 0xFF) / 255)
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
        case .link(let url, let app):
            CoreDelegate.open(Routed(href: url, app: app, meeting: false))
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

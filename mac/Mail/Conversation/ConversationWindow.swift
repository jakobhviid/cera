// The conversation's toolbar, and a conversation in a window of its own (docs/design/mac.md, 3.1; Open in New Window,
// Return or a double click on a row). The toolbar's groups and their order are the core's (`mac_menus`, its
// `toolbar` row): Reply, Reply All, Forward; Archive, Trash; Move To, Label As, Snooze, each dimmed until its command
// is served or as the list's selection says. The toolbar is customizable (View, Customize Toolbar…, D-0067): the three
// groups are its default, and the core offers Star, Mark as Unread, Move to Spam, Print and the steps to the previous
// and next message of the list (a viewer has no steps). The answers open a composer on the conversation's newest message.
#if CERA_MAIL
import CeraClientBridge
import SwiftUI

struct ConversationToolbar: CustomizableToolbarContent {
    let model: ClientModel
    /// In a conversation's own window: its commands act on its row, not on the list's selection.
    var viewer: ConversationModel?

    var body: some CustomizableToolbarContent {
        // A viewer has no list to step in: the core's `viewer-toolbar` rows leave the stepping arrows out.
        let row = viewer == nil ? "toolbar" : "viewer-toolbar"
        let defaults = groups(model.menus[row]?.items ?? [])
        // What Customize Toolbar… offers besides (D-0067), the core's too: each group one item, a group of two a verb
        // and its opposite.
        let offered = groups(model.menus[row + "-offered"]?.items ?? [])
        // A default item's opposite, where the core pairs one with it (`toolbar-opposites`: Move to Spam and Not Spam),
        // drawn as one item showing the one that applies, as an offered pair is.
        let opposites = groups(model.menus["toolbar-opposites"]?.items ?? [])
        // The default's commands one item each, the person's to move and take out, a fixed space before each group
        // after the first.
        let commands = defaults.enumerated().flatMap { at, group in
            group.enumerated().map { place, item in (item: item, spaced: at > 0 && place == 0) }
        }
        // At the toolbar's trailing end, beside the search field, as Mail has them (the primary action's place is the
        // leading edge on the Mac); each group a capsule of its own (HIG, Toolbars: three at most).
        ToolbarSpacer(.flexible)
        ForEach(commands, id: \.item.title) { entry in
            if entry.spaced { ToolbarSpacer(.fixed) }
            ToolbarItem(id: Self.identifier([entry.item]), placement: .automatic, showsByDefault: true) {
                ToolbarCommand(group: opposites.first { $0.first?.command == entry.item.command } ?? [entry.item], viewer: viewer)
            }
        }
        ForEach(Array(offered.enumerated()), id: \.offset) { _, group in
            ToolbarItem(id: Self.identifier(group), placement: .automatic, showsByDefault: false) {
                ToolbarCommand(group: group, viewer: viewer)
            }
        }
    }

    /// An item keeps the name of its (first) command, so a person's arrangement outlives a change of words.
    fileprivate static func identifier(_ group: [MenuItem]) -> String { "cera.mail.\(group.first?.command ?? "item")" }
}

/// One toolbar item: the core's command, or of a verb and its opposite the one that applies, dimmed until the core has
/// said or as the selection says.
private struct ToolbarCommand: View {
    let group: [MenuItem]
    let viewer: ConversationModel?

    var body: some View {
        let standing: [(item: MenuItem, stands: (shown: Bool, enabled: Bool)?)] = group.map { item in
            (item, viewer.map { $0.standing(item) } ?? MenuServing.stands?(item))
        }
        // The one that applies; the first, dimmed, where none is shown yet.
        let chosen = standing.first { $0.stands?.shown != false } ?? standing[0]
        Button { choose(chosen.item) } label: {
            Label(chosen.item.title, systemImage: Self.symbol(chosen.item.command))
        }
        .help(chosen.item.title)
        .disabled(!(chosen.stands?.enabled ?? chosen.item.served))
    }

    private func choose(_ item: MenuItem) {
        guard let viewer else {
            ClientModel.shared.choose(item)
            return
        }
        guard let command = item.command else { return }
        if ConversationModel.answers.contains(command) {
            if let target = viewer.replyTarget { viewer.answer(command, to: target) }
        } else if ConversationCommands.choose(command) {
            // The viewer's own: its tools (Print), or a command on its row.
        } else if item.served {
            viewer.run(command, onRow: viewer.key)
        }
    }

    /// The Mac's symbol for the core's command.
    private static func symbol(_ command: String?) -> String {
        switch command {
        case "reply": "arrowshape.turn.up.left"
        case "reply-all": "arrowshape.turn.up.left.2"
        case "forward": "arrowshape.turn.up.right"
        case "archive": "archivebox"
        case "trash": "trash"
        case "move-to": "folder"
        case "label-as": "tag"
        case "snooze": "clock"
        case "star": "star"
        case "unstar": "star.slash"
        case "mark-unread": "envelope.badge"
        case "mark-read": "envelope.open"
        case "spam": "xmark.bin"
        case "not-spam": "arrow.uturn.backward"
        case "print": "printer"
        case "previous-message": "chevron.up"
        case "next-message": "chevron.down"
        default: "questionmark"
        }
    }
}

/// Makes the toolbar of the window this sits in customizable (View, Customize Toolbar…, D-0067). SwiftUI builds the
/// window's toolbar from `toolbar(id:)` with every item and its place, but leaves the toolbar's own flag off on this
/// system (seen on test VM 2: its palette opens, with the offered items, once the flag is set), so the flag is set when the
/// window has its toolbar and each time it comes forward, and the arrangement is kept by the system under the id.
///
/// The flag is set only on a toolbar that has its identifier: while a window opens, SwiftUI may first give it a toolbar
/// with none and put the one from `toolbar(id:)` in its place a moment later, and AppKit refuses customization of a
/// toolbar with no identifier by raising "Customizable toolbars require unique toolbarIdentifiers", which ended Cera Mail
/// at launch now and then (MN5, test VM 2). The window's `toolbar` is watched, so the one with the identifier is enabled
/// when it comes, whenever that is.
struct CustomizableToolbar: NSViewRepresentable {
    func makeNSView(context: Context) -> NSView { Watcher() }
    func updateNSView(_ view: NSView, context: Context) {}

    /// Whether AppKit lets this toolbar be customized: only one with an identifier of its own.
    @MainActor static func canCustomize(_ toolbar: NSToolbar) -> Bool { !toolbar.identifier.isEmpty }

    final class Watcher: NSView {
        nonisolated(unsafe) private var observer: NSObjectProtocol?
        nonisolated(unsafe) private var watch: NSKeyValueObservation?

        override func viewDidMoveToWindow() {
            if let observer { NotificationCenter.default.removeObserver(observer) }
            watch = nil
            guard let window else { return }
            enable(window)
            observer = NotificationCenter.default.addObserver(forName: NSWindow.didBecomeKeyNotification, object: window, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { if let self, let window = self.window { self.enable(window) } }
            }
            watch = window.observe(\.toolbar, options: [.new]) { [weak self] window, _ in
                DispatchQueue.main.async { if let self, self.window === window { self.enable(window) } }
            }
        }

        deinit { if let observer { NotificationCenter.default.removeObserver(observer) } }

        /// SwiftUI fills the toolbar a moment after the window has it.
        @MainActor private func enable(_ window: NSWindow) {
            for delay in [0.0, 0.5] {
                DispatchQueue.main.asyncAfter(deadline: .now() + delay) {
                    guard let toolbar = window.toolbar, !toolbar.allowsUserCustomization,
                          CustomizableToolbar.canCustomize(toolbar) else { return }
                    toolbar.allowsUserCustomization = true
                    toolbar.autosavesConfiguration = true
                }
            }
        }
    }
}

/// A conversation in a window of its own, by its mailbox row's key: closed with the window.
struct ConversationWindow: View {
    @State private var model: ConversationModel

    init(key: String) {
        let model = ConversationModel(key: key, viewer: true)
        model.home = UUID().uuidString
        _model = State(initialValue: model)
    }

    var body: some View {
        ConversationView(model: model)
            .frame(minWidth: 480, minHeight: 360)
            .navigationTitle(model.head?.title ?? "")
            .toolbar(id: "cera.mail.viewer") { ConversationToolbar(model: ClientModel.shared, viewer: model) }
            .background(CustomizableToolbar())
            .onAppear { model.start() }
            .onDisappear {
                model.stop()
                // Its inline reply goes with the window, the draft kept.
                Composers.shared.closeCards(home: model.home)
            }
    }
}
#endif

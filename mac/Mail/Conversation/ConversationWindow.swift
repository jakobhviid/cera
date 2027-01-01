// The conversation's toolbar, and a conversation in a window of its own (docs/design/mac.md, 3.1; Open in New Window,
// Return or a double click on a row). The toolbar's groups and their order are the core's (`mac_menus`, its
// `toolbar` row): Reply, Reply All, Forward; Archive, Trash; Move To, Label As, Snooze, each dimmed until its command
// is served or as the list's selection says; the arrows step to the previous and the next message of the list (a
// viewer's own row leaves them out). The answers open a composer on the conversation's newest message.
#if CERA_MAIL
import CeraClientBridge
import SwiftUI

struct ConversationToolbar: ToolbarContent {
    let model: ClientModel
    /// In a conversation's own window: its commands act on its row, not on the list's selection.
    var viewer: ConversationModel?

    var body: some ToolbarContent {
        // A viewer has no list to step in: the core's `viewer-toolbar` row leaves the stepping arrows out.
        let items = model.menus[viewer == nil ? "toolbar" : "viewer-toolbar"]?.items ?? []
        // At the toolbar's trailing end, beside the search field, as Mail has them (the primary action's place is the
        // leading edge on the Mac); each group a capsule of its own (HIG, Toolbars: three at most).
        ToolbarSpacer(.flexible)
        ForEach(Array(groups(items).enumerated()), id: \.offset) { at, group in
            if at > 0 { ToolbarSpacer(.fixed) }
            ToolbarItemGroup(placement: .automatic) {
                ForEach(group, id: \.title) { item in
                    let stands = viewer.map { $0.standing(item) } ?? MenuServing.stands?(item)
                    Button { choose(item) } label: {
                        Label(item.title, systemImage: Self.symbol(item.command))
                    }
                    .help(item.title)
                    .disabled(!(stands?.enabled ?? item.served))
                }
            }
        }
    }

    private func choose(_ item: MenuItem) {
        guard let viewer else {
            ClientModel.shared.choose(item)
            return
        }
        guard let command = item.command else { return }
        if ConversationModel.answers.contains(command) {
            if let target = viewer.replyTarget { viewer.answer(command, to: target) }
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
        case "previous-message": "chevron.up"
        case "next-message": "chevron.down"
        default: "questionmark"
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
            .toolbar { ConversationToolbar(model: ClientModel.shared, viewer: model) }
            .onAppear { model.start() }
            .onDisappear {
                model.stop()
                // Its inline reply goes with the window, the draft kept.
                Composers.shared.closeCards(home: model.home)
            }
    }
}
#endif

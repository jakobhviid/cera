// Cera Mail's window (docs/design/mac.md, 3.1): three columns, the sidebar of places, the list of the one chosen
// titled by the list's head, and the conversation of the row selected (mac/Mail/Conversation/) with its toolbar.
// While no account is in Cera, the sign-in's page in its place. Every row and word is the core's (MailModel).
#if CERA_MAIL
import CeraClientBridge
import SwiftUI
import UniformTypeIdentifiers

struct MailWindow: View {
    let model: ClientModel
    /// This window's own model: the places, list, selection and conversation it shows (a New Viewer Window has its own).
    @State private var mail: MailModel
    @Environment(\.controlActiveState) private var active
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismissWindow) private var dismissWindow
    @Environment(\.openSettings) private var openSettings

    /// `primary`: the main window, whose place is kept; else a New Viewer Window.
    init(model: ClientModel, primary: Bool) {
        self.model = model
        _mail = State(initialValue: MailModel(primary: primary))
    }

    var body: some View {
        Connected(model: model) {
            if let accounts = model.accounts {
                if accounts.isEmpty {
                    SignInView(model: model, own: false).frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    split(accounts)
                }
            } else {
                Waiting(words: "")
            }
        }
        .frame(minWidth: 640, minHeight: 420)
        .onAppear {
            let open = openWindow
            let dismiss = dismissWindow
            model.openWindow = { open(id: $0) }
            model.dismissWindow = { dismiss(id: $0) }
            let settings = openSettings
            model.openSettings = { settings() }
            mail.openViewer = { open(id: "conversation", value: $0) }
            SearchField.register()
            model.start()
        }
        .background(WindowCatcher { mail.attach($0) })
        .onDisappear { mail.close() }
    }

    private func split(_ accounts: [AccountRow]) -> some View {
        NavigationSplitView {
            Sidebar(mail: mail, accounts: accounts)
                .navigationSplitViewColumnWidth(min: 180, ideal: 220, max: 320)
        } content: {
            VStack(spacing: 0) {
                if let said = model.said { SaidLine(model: model, words: said) }
                if let bar = mail.searching?.bar { SearchScopeBar(bar: bar) }
                MailList(mail: mail)
            }
            .navigationSplitViewColumnWidth(min: 280, ideal: 360, max: 520)
            .navigationTitle(mail.searching?.title ?? mail.head?.title ?? "")
            .navigationSubtitle(mail.searching?.subtitle ?? mail.head?.words ?? "")
            // A search's results keep the search's order: the filter and sort menu is the places' (`remote::search`).
            .toolbar { if mail.searching == nil { ToolbarItem(placement: .automatic) { FilterButton(mail: mail) } } }
        } detail: {
            Group {
                if let draft = mail.paneDraft {
                    PaneDraftView(draft: draft, home: mail.home).id("\(draft.account)/\(draft.id)")
                } else if mail.selected.count > 1, let several = mail.selection?.several {
                    SeveralSelectedPane(mail: mail, several: several)
                } else if let conversation = mail.conversation {
                    ConversationView(model: conversation).id(conversation.key)
                } else if let none = model.pages["no-message"] {
                    Text(none.title ?? "").font(.title3).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            // What a drag of Cera's items over an inline reply would do, or why not.
            .overlay(alignment: .bottom) { DragHintLine() }
            .toolbar {
                ConversationToolbar(model: model)
                SearchToolbarItem()
                ToolbarItem(placement: .primaryAction) { PersonPaneButton(pane: mail.pane) }
            }
        }
        // The search field's suggestions, under it at the window's trailing end: in the window in front, the field being
        // one for the app.
        .overlay(alignment: .topTrailing) { if active == .key { SearchSuggestions(model: FindModel.shared) } }
        .onAppear { mail.open() }
        // The person pane (mac/Mail/Conversation/PersonPane.swift): where four panes fit, beside the conversation.
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { mail.pane.width = $0 }
        .inspector(isPresented: Binding(get: { mail.pane.showing }, set: { mail.pane.open = $0 })) {
            PersonPaneView(pane: mail.pane, conversation: mail.conversation)
                .inspectorColumnWidth(CGFloat(mail.pane.place.width))
        }
        // A place the core carries is taken by the window in front (else the main window), never by two.
        .onChange(of: model.place, initial: true) { _, place in
            guard let place, MailWindows.taker.map({ $0 === mail }) ?? true, mail.take(place) else { return }
            model.place = nil
        }
    }
}

/// The sidebar: the places as the core lists them, each under the row it names as its parent, with its count and its
/// context menu; an account's problem beside its name; an account Proton signed out, with Sign In…; at its foot what
/// the last act did, the window's one notice and the Next event row.
private struct Sidebar: View {
    let mail: MailModel
    let accounts: [AccountRow]
    @State private var actions = PlaceActions.shared

    var body: some View {
        // While results show, the highlight is the search's scope: none for All Mailboxes.
        List(selection: Binding<String?>(get: { mail.searching.map(\.highlight) ?? mail.place }, set: { open($0) })) {
            // Favorites, a section of its own that shows open; the places and the accounts' folders under them.
            if let heading = mail.places.first(where: { $0.kind == favorites }) {
                let pinned = mail.places.filter { $0.parent == favorites }
                Section {
                    ForEach(Array(pinned.enumerated()), id: \.element.key) { at, row in
                        PlaceLine(place: row, problem: nil, actions: actions)
                            .tag(row.key)
                            // A place dragged onto the upper half pins above it, onto the lower half below it; a
                            // favorite dragged the same way is reordered: the core's one rule (`Favorites::place_at`),
                            // local, asking Proton nothing.
                            .modifier(FavoriteDrop(index: at) { key, index in
                                actions.perform(.favoriteAt(at: UInt32(index)), on: key)
                            })
                    }
                } header: {
                    Text(heading.name)
                        .help(heading.tip ?? "")
                        // The heading is a place to drop on too: the first where none is pinned yet.
                        .onDrop(of: [PlaceDrag.type], isTargeted: nil) { providers in
                            pin(providers, at: 0)
                            return true
                        }
                }
            }
            OutlineGroup(PlaceNode.tree(mail.places.filter(listed)), children: \.children) { node in
                PlaceLine(place: node.place, problem: problem(of: node.place), actions: actions)
                    .tag(node.place.key)
            }
            ForEach(accounts.filter(\.signedOut), id: \.key) { account in
                SignedOutLine(account: account)
            }
        }
        .listStyle(.sidebar)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: 0) {
                PlaceFoot(actions: actions)
                FlightsFoot()
                if let notice = ClientModel.shared.pages["notice"] { NoticeLine(page: notice) }
                if let next = mail.places.first(where: { $0.kind == nextEvent }) { NextEventRow(row: next) }
            }
        }
        // The place shown and its account's heading, whose menus the Mailbox menu's commands are (mac/Mail/Viewer/MailPlaces.swift).
        .task(id: "\(mail.place)|\(mail.places.first { $0.key == mail.place }?.count ?? 0)|\(actions.generation)") {
            for key in actions.keysForMenu(in: mail) { await actions.load(key) }
        }
        // The sheets are the app's one (`PlaceActions`): the window in front shows them.
        .sheet(item: Binding(get: { MailWindows.front === mail ? actions.naming : nil }, set: { actions.naming = $0 })) { sheet in
            NameSheetView(sheet: sheet, actions: actions)
        }
        .sheet(item: Binding(get: { MailWindows.front === mail ? actions.picking : nil }, set: { actions.picking = $0 })) { sheet in
            ParentSheetView(sheet: sheet, actions: actions)
        }
    }

    /// A place dragged into Favorites at the line `index`: the core pins it there, or refuses with its words.
    private func pin(_ providers: [NSItemProvider], at index: Int) {
        let actions = actions
        PlaceDrag.first(providers) { key in actions.perform(.favoriteAt(at: UInt32(index)), on: key) }
    }

    /// The row chosen: its list, or the one a favorite opens; the Favorites heading is no place. While results show, a
    /// place narrows the search to it, unless a token names the place (then it ends the search).
    private func open(_ key: String?) {
        guard let key, let row = mail.places.first(where: { $0.key == key }), row.kind != favorites else { return }
        if mail.searching?.narrows == true {
            FindModel.shared.scope(place: row.opens ?? key, narrow: true)
            return
        }
        mail.show(row.opens ?? key)
    }

    /// The rows of the outline: all but the Next event row, which is the foot's, and Favorites, a section above it.
    private func listed(_ row: PlaceRow) -> Bool {
        row.kind != nextEvent && row.kind != favorites && row.parent != favorites
    }

    private var nextEvent: String { "next-event" }
    private var favorites: String { "favorites" }

    /// The notice of the account whose section `place` is, where it is a problem.
    private func problem(of place: PlaceRow) -> NoticeRow? {
        guard place.kind == "account", let account = place.account,
              case .open(let notice)? = accounts.first(where: { $0.key == account })?.standing else { return nil }
        return notice
    }
}

private extension AccountRow {
    var signedOut: Bool { if case .signedOut = standing { true } else { false } }
}

/// A sidebar row and the rows under it, in the core's order.
private struct PlaceNode: Identifiable {
    let place: PlaceRow
    let children: [PlaceNode]?
    var id: String { place.key }

    static func tree(_ rows: [PlaceRow]) -> [PlaceNode] {
        let under = Dictionary(grouping: rows.filter { $0.parent != nil }, by: { $0.parent ?? "" })
        func node(_ row: PlaceRow) -> PlaceNode {
            let children = (under[row.key] ?? []).map(node)
            return PlaceNode(place: row, children: children.isEmpty ? nil : children)
        }
        return rows.filter { $0.parent == nil }.map(node)
    }
}

private struct PlaceLine: View {
    let place: PlaceRow
    let problem: NoticeRow?
    let actions: PlaceActions
    /// A place may be dragged up into Favorites, and a favorite within them.
    var draggable = true

    var body: some View {
        Label {
            HStack(spacing: 4) {
                Text(place.name)
                if let problem { ProblemMark(notice: problem) }
            }
        } icon: {
            Image(systemName: symbol).foregroundStyle(colour ?? .accentColor)
        }
        .badge(place.count > 0 ? Text("\(place.count)") : nil)
        .accessibilityElement(children: .combine)
        // The menu is an `NSMenu` (its Colour submenu shows swatches), the entries the core's.
        .overlay { PlaceMenuCatcher(key: place.key, actions: actions) }
        .modifier(PlaceDragSource(key: place.key, on: draggable))
        // Mail's rows dropped here move, label or star (mac/Mail/Viewer/MailDrops.swift).
        .modifier(RowsDrop(key: place.key, actions: actions))
        // The menu is the core's, asked as the row shows and again when the row or an act changes what it can do.
        .task(id: "\(place.key)|\(place.count)|\(place.colour ?? "")|\(place.favorite ?? 0)|\(actions.generation)") {
            await actions.load(place.key)
        }
    }

    /// The Mac's symbol for the core's kind of place.
    private var symbol: String {
        switch place.kind {
        case "inbox": "tray"
        case "snoozed": "clock"
        case "scheduled": "calendar.badge.clock"
        case "drafts": "doc"
        case "outbox": "tray.and.arrow.up"
        case "sent": "paperplane"
        case "starred": "star"
        case "archive": "archivebox"
        case "spam": "xmark.bin"
        case "trash": "trash"
        case "all-mail": "envelope"
        case "label": "tag"
        case "account": "person.crop.circle"
        case "favorites": "star.fill"
        default: "folder"
        }
    }

    private var colour: Color? { place.colour.flatMap(Color.init(hex:)) }
}

/// A favorite's row as a drop target: the line shows above or below it, and the drop says at which position of the
/// favorites the place goes.
private struct FavoriteDrop: ViewModifier {
    let index: Int
    let then: @MainActor (String, Int) -> Void
    @State private var edge: Edge?
    @State private var height: CGFloat = 32

    func body(content: Content) -> some View {
        content
            .background(GeometryReader { proxy in Color.clear.onAppear { height = proxy.size.height } })
            .overlay(alignment: edge == .top ? .top : .bottom) {
                if edge != nil { Rectangle().fill(Color.accentColor).frame(height: 2) }
            }
            .onDrop(of: [PlaceDrag.type], delegate: Delegate(index: index, height: height, edge: $edge, then: then))
    }

    private struct Delegate: DropDelegate {
        let index: Int
        let height: CGFloat
        @Binding var edge: Edge?
        let then: @MainActor (String, Int) -> Void

        func dropUpdated(info: DropInfo) -> DropProposal? {
            edge = info.location.y < height / 2 ? .top : .bottom
            return DropProposal(operation: .move)
        }

        func dropExited(info: DropInfo) { edge = nil }

        func performDrop(info: DropInfo) -> Bool {
            let at = info.location.y < height / 2 ? index : index + 1
            edge = nil
            let then = then
            PlaceDrag.first(info.itemProviders(for: [PlaceDrag.type])) { key in then(key, at) }
            return true
        }
    }
}

/// Makes a place draggable: up into Favorites, or within them.
private struct PlaceDragSource: ViewModifier {
    let key: String
    let on: Bool

    @ViewBuilder
    func body(content: Content) -> some View {
        if on { content.onDrag { PlaceDrag.provider(key) } } else { content }
    }
}

/// An account Proton signed out, its words and the key that signs it in again.
private struct SignedOutLine: View {
    let account: AccountRow

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "key").foregroundStyle(.secondary).accessibilityHidden(true)
            if case .signedOut(let words) = account.standing {
                Text(words).lineLimit(2).foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
        }
        .contentShape(Rectangle())
        .onTapGesture { ClientModel.shared.perform("sign-in-again", account: account.key) }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
    }
}

/// Tells its model which window it is in.
private struct WindowCatcher: NSViewRepresentable {
    let found: @MainActor (NSWindow) -> Void

    func makeNSView(context: Context) -> Catcher { Catcher(found: found) }
    func updateNSView(_ view: Catcher, context: Context) {}

    final class Catcher: NSView {
        let found: @MainActor (NSWindow) -> Void

        init(found: @escaping @MainActor (NSWindow) -> Void) {
            self.found = found
            super.init(frame: .zero)
        }

        required init?(coder: NSCoder) { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window else { return }
            let found = found
            DispatchQueue.main.async { MainActor.assumeIsolated { found(window) } }
        }

        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }
}

extension Color {
    /// A colour the core writes as `#rrggbb`.
    init?(hex: String) {
        guard hex.hasPrefix("#"), hex.count == 7, let value = UInt32(hex.dropFirst(), radix: 16) else { return nil }
        self.init(red: Double((value >> 16) & 0xFF) / 255, green: Double((value >> 8) & 0xFF) / 255,
                  blue: Double(value & 0xFF) / 255)
    }
}
#endif

/// The pane for several rows selected: how many, in the core's words, and the actions for all of them, each as the
/// core words it for these rows (`cera_core::mail_window::several_selected`); a button runs the command on the rows
/// selected, as the menu's item does.
private struct SeveralSelectedPane: View {
    let mail: MailModel
    let several: SeveralSelected

    var body: some View {
        VStack(spacing: 14) {
            Text(several.title).font(.title3).foregroundStyle(.secondary)
            VStack(spacing: 6) {
                ForEach(Array(several.actions.enumerated()), id: \.offset) { _, action in
                    if let command = action.command {
                        Button(action.title) { mail.run(command, on: mail.selected) }
                            .disabled(!action.served)
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

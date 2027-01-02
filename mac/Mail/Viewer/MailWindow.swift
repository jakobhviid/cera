// Cera Mail's window (docs/design/mac.md, 3.1): three columns, the sidebar of places, the list of the one chosen
// titled by the list's head, and the conversation of the row selected (mac/Mail/Conversation/) with its toolbar.
// While no account is in Cera, the sign-in's page in its place. Every row and word is the core's (MailModel).
#if CERA_MAIL
import AppKit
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
        .background(CustomizableToolbar())
        .onDisappear { mail.close() }
    }

    private func split(_ accounts: [AccountRow]) -> some View {
        NavigationSplitView {
            Sidebar(mail: mail, accounts: accounts)
                .navigationSplitViewColumnWidth(min: 180, ideal: 220, max: 320)
                .area("sidebar", order: 0)
        } content: {
            VStack(spacing: 0) {
                if let said = model.said { SaidLine(model: model, words: said) }
                if let bar = mail.searching?.bar { SearchScopeBar(bar: bar, model: mail.find) }
                MailList(mail: mail)
                    // The list's states over its empty table: the system's empty view, the spinner after a moment
                    // (mac/Shared/States/).
                    .overlay { ListState(mail: mail) }
            }
            .area("list", order: 1)
            .navigationSplitViewColumnWidth(min: 280, ideal: 360, max: 520)
            .navigationTitle(mail.searching?.title ?? mail.head?.title ?? "")
            .navigationSubtitle(mail.searching?.subtitle ?? mail.head?.words ?? "")
            // Over the list, as Mail has them: its filter and sort menu (dimmed over a search's results, which keep the
            // search's order: `remote::search`), and New Message. Never an item shown in one state and not in another:
            // every Mail window's toolbar has the one identifier, so AppKit keeps them a family and takes an item out of
            // each at the same place, and a window whose items differ then throws (NSToolbar's `_itemAtIndex:`, a crash
            // with two windows, one searching).
            .toolbar {
                ToolbarItemGroup(placement: .automatic) {
                    FilterButton(mail: mail)
                    NewMessageButton(model: model)
                }
            }
        } detail: {
            Group {
                if let draft = mail.paneDraft {
                    PaneDraftView(draft: draft, home: mail.home).id("\(draft.account)/\(draft.id)")
                } else if mail.selected.count > 1, let several = mail.selection?.several {
                    SeveralSelectedPane(mail: mail, several: several)
                } else if let conversation = mail.conversation {
                    ConversationView(model: conversation).id(conversation.key)
                } else if let none = model.pages["no-message"] {
                    EmptyState(title: none.title ?? "", symbol: "envelope", words: none.title == nil ? nil : none.words)
                }
            }
            .area("conversation", order: 2)
            // What a drag of Cera's items over an inline reply would do, or why not.
            .overlay(alignment: .bottom) { DragHintLine() }
            // Customizable (View, Customize Toolbar…, D-0067): the conversation's groups, the search field and the
            // pane's button; what the person arranges is kept by the system under the id.
            .toolbar(id: "cera.mail.window") {
                ConversationToolbar(model: model)
                ToolbarSpacer(.fixed)
                SearchToolbarItem(model: mail.find)
                ToolbarItem(id: "cera.mail.inspector", placement: .automatic, showsByDefault: true) {
                    PersonPaneButton(pane: mail.pane)
                }
            }
        }
        // The search field's suggestions, under it at the window's trailing end: the window's own field's, shown while the
        // window is in front (a click elsewhere closes them).
        .overlay(alignment: .topTrailing) { if active == .key { SearchSuggestions(model: mail.find) } }
        .onAppear { mail.open() }
        // The person pane (mac/Mail/Conversation/PersonPane.swift): where four panes fit, beside the conversation.
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { mail.pane.width = $0 }
        .inspector(isPresented: Binding(get: { mail.pane.showing }, set: { mail.pane.open = $0 })) {
            PersonPaneView(pane: mail.pane, conversation: mail.conversation)
                .inspectorColumnWidth(CGFloat(mail.pane.place.width))
                .area("person", order: 3)
        }
        // A place the core carries is taken by the window in front (else the main window), never by two.
        .onChange(of: model.place, initial: true) { _, place in
            guard let place, MailWindows.taker.map({ $0 === mail }) ?? true, mail.take(place) else { return }
            model.place = nil
        }
    }
}

/// The sidebar in the order the core gives (DESIGN.md, "The sidebar"; docs/design/mac-revamp.md, "Cera Mail"): the merged
/// places with no heading, the places the person hid folded under a More row at their end (it reads Less while open);
/// Pinned, drawn while something is pinned and during a drag of a place; then each account a section headed by its
/// label, its folders and labels under it, a folder opening by its disclosure. Every row, its count and its context menu are the core's; an account's problem beside its
/// name; an account Proton signed out, with Sign In…; at its foot what the last act did, the window's one notice and the
/// Next event row. A closed folder or section opens after a moment of Mail's rows held over it (spring-loading).
private struct Sidebar: View {
    let mail: MailModel
    let accounts: [AccountRow]
    /// The window's own sidebar acts (`MailModel.placeActions`).
    private var actions: PlaceActions { mail.placeActions }
    @State private var dragging = PlaceDragging.shared
    /// Which sections and folders are open, by key: a section open until closed, a folder closed until opened.
    @State private var open: [String: Bool] = [:]

    var body: some View {
        // While results show, the highlight is the search's scope: none for All Mailboxes.
        List(selection: Binding<String?>(get: { mail.searching.map(\.highlight) ?? mail.place }, set: { choose($0) })) {
            // The merged places, with no heading: the core's rows in its order, More folding the hidden ones.
            let tree = PlaceNode.tree(mail.places.filter(listed))
            let merged = tree.filter { $0.place.kind != "account" }
            if !merged.isEmpty {
                Section {
                    ForEach(merged) { node in
                        if node.place.kind == more {
                            MoreLine(place: node.place, actions: actions)
                        } else {
                            PlaceTree(node: node, open: $open, actions: actions, spring: spring)
                        }
                    }
                }
            }
            // Pinned, after them: drawn while something is pinned, and while a place is dragged, when it is also the
            // target that pins the first (the core's heading carries its hint then).
            if let heading = mail.places.first(where: { $0.kind == favorites }) {
                let pinned = mail.places.filter { $0.parent == favorites }
                if !pinned.isEmpty || dragging.active {
                    Section {
                        ForEach(Array(pinned.enumerated()), id: \.element.key) { at, row in
                            PlaceLine(place: row, problem: nil, actions: actions)
                                .tag(row.key)
                                // A place dragged onto the upper half pins above it, onto the lower half below it; a
                                // pinned row dragged the same way is reordered: the core's one rule
                                // (`Favorites::place_at`), local, asking Proton nothing.
                                .modifier(FavoriteDrop(index: at) { key, index in
                                    actions.perform(.favoriteAt(at: UInt32(index)), on: key)
                                })
                        }
                        if pinned.isEmpty, let hint = heading.tip {
                            Text(hint)
                                .foregroundStyle(.secondary)
                                .onDrop(of: [PlaceDrag.type], isTargeted: nil) { providers in
                                    pin(providers, at: 0)
                                    return true
                                }
                        }
                    } header: {
                        Text(heading.name)
                            // The heading is a place to drop on too: the first where none is pinned yet.
                            .onDrop(of: [PlaceDrag.type], isTargeted: nil) { providers in
                                pin(providers, at: 0)
                                return true
                            }
                    }
                }
            }
            // Each account's section: its label as the heading, its folders and labels under it.
            ForEach(tree.filter { $0.place.kind == "account" }) { section in
                Section(isExpanded: binding(section.place.key, opened: true)) {
                    ForEach(section.children ?? []) { node in PlaceTree(node: node, open: $open, actions: actions, spring: spring) }
                } header: {
                    AccountHeading(place: section.place, problem: problem(of: section.place), open: open[section.place.key] ?? true,
                                   actions: actions) { self.spring(section.place.key) }
                }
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
        // The sheets are the window's own (`MailModel.placeActions`): shown in the window whose row's menu asked.
        .sheet(item: Binding(get: { actions.naming }, set: { actions.naming = $0 })) { sheet in
            NameSheetView(sheet: sheet, actions: actions)
        }
        .sheet(item: Binding(get: { actions.picking }, set: { actions.picking = $0 })) { sheet in
            ParentSheetView(sheet: sheet, actions: actions)
        }
    }

    /// Whether the section or folder `key` is open, `opened` until the person says otherwise.
    private func binding(_ key: String, opened: Bool) -> Binding<Bool> {
        Binding(get: { open[key] ?? opened }, set: { open[key] = $0 })
    }

    /// Spring-loading: Mail's rows held over a closed folder or section open it.
    private func spring(_ key: String) {
        let opened = key.hasPrefix("account:")
        guard !(open[key] ?? opened) else { return }
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            open[key] = true
        } else {
            withAnimation { open[key] = true }
        }
    }

    /// A place dragged into Pinned at the line `index`: the core pins it there, or refuses with its words.
    private func pin(_ providers: [NSItemProvider], at index: Int) {
        let actions = actions
        PlaceDrag.first(providers) { key in actions.perform(.favoriteAt(at: UInt32(index)), on: key) }
    }

    /// The row chosen: its list, or the one a pinned row opens; the headings and More are no place. While results show,
    /// a place narrows the search to it, unless a token names the place (then it ends the search).
    private func choose(_ key: String?) {
        guard let key, let row = mail.places.first(where: { $0.key == key }),
              row.kind != favorites, row.kind != more, row.kind != "account" else { return }
        if mail.searching?.narrows == true {
            mail.find.scope(place: row.opens ?? key, narrow: true)
            return
        }
        mail.show(row.opens ?? key)
    }

    /// The rows of the outline: all but the Next event row, which is the foot's, and Pinned's heading and rows, which
    /// are a section of their own.
    private func listed(_ row: PlaceRow) -> Bool {
        row.kind != nextEvent && row.kind != favorites && row.parent != favorites
    }

    private var nextEvent: String { "next-event" }
    private var favorites: String { "favorites" }
    private var more: String { "more" }

    /// The notice of the account whose section `place` is, where it is a problem.
    private func problem(of place: PlaceRow) -> NoticeRow? {
        guard place.kind == "account", let account = place.account,
              case .open(let notice)? = accounts.first(where: { $0.key == account })?.standing else { return nil }
        return notice
    }
}

/// The More row at the end of the merged places: a click opens the places the person hid where they are, and it then
/// reads Less. Its words and whether it is open are the core's (`PlaceRow.name`, `.open`); a drag of Mail's rows held
/// over it opens it after the system's spring-loading delay.
private struct MoreLine: View {
    let place: PlaceRow
    let actions: PlaceActions

    var body: some View {
        Label(place.name, systemImage: "ellipsis.circle")
            .contentShape(Rectangle())
            .onTapGesture { actions.perform(.more(open: !(place.open ?? false)), on: place.key) }
            .springLoaded { if place.open != true { actions.perform(.more(open: true), on: place.key) } }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
    }
}

/// A place and, where it has them, the places under it behind its disclosure.
private struct PlaceTree: View {
    let node: PlaceNode
    @Binding var open: [String: Bool]
    let actions: PlaceActions
    let spring: (String) -> Void

    var body: some View {
        if let children = node.children {
            DisclosureGroup(isExpanded: Binding(get: { open[node.place.key] ?? false }, set: { open[node.place.key] = $0 })) {
                ForEach(children) { child in PlaceTree(node: child, open: $open, actions: actions, spring: spring) }
            } label: {
                PlaceLine(place: node.place, problem: nil, actions: actions) { spring(node.place.key) }
                    .tag(node.place.key)
            }
        } else {
            PlaceLine(place: node.place, problem: nil, actions: actions).tag(node.place.key)
        }
    }
}

/// An account's section heading: its label, drawn as the system draws a sidebar's section titles, its problem beside
/// it, and its folders' unread count while it is closed. Its menu is the core's (New Folder…, New Label…), and Mail's
/// rows dropped on it go where the core says.
private struct AccountHeading: View {
    let place: PlaceRow
    let problem: NoticeRow?
    let open: Bool
    let actions: PlaceActions
    let spring: () -> Void

    var body: some View {
        HStack(spacing: 4) {
            Text(place.name)
            if let problem { ProblemMark(notice: problem) }
            Spacer(minLength: 4)
            if !open, place.count > 0 { Text("\(place.count)").monospacedDigit().foregroundStyle(.secondary) }
        }
        .contentShape(Rectangle())
        .overlay { PlaceMenuCatcher(key: place.key, actions: actions) }
        .modifier(RowsDrop(key: place.key, actions: actions, spring: spring))
        .task(id: "\(place.key)|\(place.count)|\(actions.generation)") { await actions.load(place.key) }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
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
    /// What Mail's rows held over it do after a moment: a closed folder opens.
    var spring: (() -> Void)? = nil
    /// A place may be dragged up into Pinned, and a pinned row within it.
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
        .modifier(RowsDrop(key: place.key, actions: actions, spring: spring))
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
        case "favorites": "pin"
        default: "folder"
        }
    }

    private var colour: Color? { place.colour.flatMap(Color.init(hex:)) }
}

/// A pinned row as a drop target: the line shows above or below it, and the drop says at which position of the pinned
/// rows the place goes.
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

/// Makes a place draggable: up into Pinned, or within it.
private struct PlaceDragSource: ViewModifier {
    let key: String
    let on: Bool

    @ViewBuilder
    func body(content: Content) -> some View {
        if on {
            content.onDrag {
                PlaceDragging.shared.begin()
                return PlaceDrag.provider(key)
            }
        } else {
            content
        }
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

/// The pane for several rows selected: how many, in the core's words, as the system's empty view, and the actions for
/// all of them under it, each as the core words it for these rows (`cera_core::mail_window::several_selected`), buttons
/// of one width in a column; a button runs the command on the rows selected, as the menu's item does.
private struct SeveralSelectedPane: View {
    let mail: MailModel
    let several: SeveralSelected

    var body: some View {
        ContentUnavailableView {
            Label(several.title, systemImage: "envelope.stack")
        } actions: {
            VStack(spacing: 6) {
                ForEach(Array(several.actions.enumerated()), id: \.offset) { _, action in
                    if let command = action.command {
                        Button { mail.run(command, on: mail.selected) } label: {
                            Text(action.title).frame(maxWidth: .infinity)
                        }
                        .disabled(!action.served)
                    }
                }
            }
            .fixedSize(horizontal: true, vertical: false)
            .controlSize(.large)
        }
    }
}

/// New Message over the list, as Mail has it at the top of its list (HIG, Toolbars), its title and key the core's; files
/// dropped on it start a message with them attached, as a drop on the Dock icon does.
private struct NewMessageButton: View {
    let model: ClientModel
    @State private var targeted = false

    var body: some View {
        let item = model.menus["file"]?.items.first { $0.command == "new-message" }
        let title = item?.title ?? ""
        Button { _ = Composers.shared.choose("new-message") } label: {
            Label(title, systemImage: "square.and.pencil")
        }
        .help([title, item?.key].compactMap { $0 }.joined(separator: " "))
        .disabled(model.client == nil)
        .dropDestination(for: URL.self) { urls, _ in
            let files = urls.filter(\.isFileURL)
            guard !files.isEmpty else { return false }
            Composers.shared.open(.new(to: [], subject: ""), files: files)
            return true
        } isTargeted: { targeted = $0 }
        .background {
            if targeted { Capsule().stroke(Color.accentColor, lineWidth: 2) }
        }
    }
}

/// The list's state where it has no rows to show: the system's empty view with the core's words and offers (No Results'
/// Search All Mailboxes), or the spinner after a moment while the first rows are awaited (mac/Shared/States/).
private struct ListState: View {
    let mail: MailModel

    var body: some View {
        if let note = mail.emptyNote {
            switch note.kind {
            case "loading":
                LoadingState()
            case "empty", "held":
                ContentUnavailableView {
                    Label(note.title ?? "", systemImage: mail.searching == nil ? "tray" : "magnifyingglass")
                } description: {
                    if let words = note.words { Text(words) }
                } actions: {
                    ForEach(Array(note.offers.enumerated()), id: \.offset) { _, offer in
                        let button = Button(offer.title) { mail.choose(offer) }
                        if offer.suggested { button.buttonStyle(.borderedProminent) } else { button }
                    }
                }
            default:
                EmptyView()
            }
        }
    }
}

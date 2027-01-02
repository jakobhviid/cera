// Cera Contacts' window (docs/design/mac-revamp.md, "Cera Contacts"): the sidebar, the list and the card, as Contacts.app
// on macOS 27 has them. The title is the place shown (the window's name, not drawn in the toolbar); the list column has
// its own top with the search field and the + menu; the card turns into its form in place. Every word, every row and
// every menu is the core's (View::ContactsSidebar, View::Contacts, View::Card, ContactsRequest::Words and ::Menu); this
// file draws them. The areas are the sidebar, the list and the card, and the window opens with the focus in the list.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

struct ContactsWindow: View {
    let model: ClientModel
    @Bindable var contacts = ContactsModel.shared
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismissWindow) private var dismissWindow
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        Connected(model: model) {
            if let accounts = model.accounts {
                if accounts.isEmpty {
                    SignInView(model: model, own: false).frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    VStack(spacing: 0) {
                        if let said = model.said { SaidLine(model: model, words: said) }
                        if let notice = model.pages["signed-out"] ?? model.pages["notice"] { NoticeLine(page: notice) }
                        ContactsSplit(contacts: contacts)
                        if let said = contacts.said {
                            Text(said).font(.callout).padding(8).frame(maxWidth: .infinity).background(.bar)
                                .accessibilityAddTraits(.updatesFrequently)
                        }
                    }
                }
            } else {
                Waiting(words: "")
            }
        }
        .frame(minWidth: 760, minHeight: 440)
        .onAppear {
            let open = openWindow
            let dismiss = dismissWindow
            model.openWindow = { open(id: $0) }
            model.dismissWindow = { dismiss(id: $0) }
            let settings = openSettings
            model.openSettings = { settings() }
            model.start()
            contacts.start()
            contacts.take(model.place)
        }
        .onChange(of: model.place) { _, route in contacts.take(route) }
    }
}

/// Which sheet is open, for `.sheet(item:)`: the group's name and colour (the contact's form is in place).
private enum Marker: Identifiable {
    case group
    var id: Self { self }
}

private struct ContactsSplit: View {
    @Bindable var contacts: ContactsModel

    /// The window's title: the place shown, as the sidebar names it.
    private var title: String {
        contacts.sidebar.first { $0.key == contacts.place }?.name ?? contacts.word(\.window)
    }

    var body: some View {
        NavigationSplitView(columnVisibility: Binding(
            get: { contacts.sidebarShown ? .all : .doubleColumn },
            set: { contacts.sidebarShown = $0 != .doubleColumn })
        ) {
            ContactsSidebar(contacts: contacts)
                .navigationSplitViewColumnWidth(min: 170, ideal: 200, max: 280)
        } content: {
            ContactsList(contacts: contacts)
                .navigationSplitViewColumnWidth(min: 240, ideal: 280, max: 420)
        } detail: {
            ContactCardView(contacts: contacts)
                .area("card", order: 2)
        }
        .navigationTitle(title)
        .toolbar(removing: .title)
        .task {
            // The window opens with the focus in the list.
            try? await Task.sleep(for: .milliseconds(300))
            Areas.shared.focus("list", in: NSApp.keyWindow)
        }
        .sheet(item: Binding(get: { contacts.groupEditor.map { _ in Marker.group } }, set: { if $0 == nil { contacts.groupEditor = nil } })) { _ in
            GroupSheet(contacts: contacts)
        }
        .sheet(isPresented: Binding(get: { contacts.importing != nil }, set: { if !$0 { contacts.cancelImport() } })) {
            ImportSheetView(contacts: contacts).interactiveDismissDisabled(contacts.importing?.running == true)
        }
        .sheet(isPresented: Binding(get: { contacts.duplicates != nil }, set: { if !$0 { contacts.duplicates = nil } })) {
            DuplicatesSheetView(contacts: contacts)
        }
        .sheet(isPresented: Binding(get: { contacts.sharing != nil }, set: { if !$0 { contacts.sharing = nil } })) {
            ShareSheetView(contacts: contacts)
        }
        .sheet(isPresented: Binding(get: { contacts.choosingGroup != nil }, set: { if !$0 { contacts.choosingGroup = nil } })) {
            GroupChoiceSheetView(contacts: contacts)
        }
        .modifier(ContactsAlerts(contacts: contacts))
    }
}

/// The window's dialogs: what the core says in one, and the question it asks before it does something. Also put on a
/// sheet that can lead to one, since a view that presents a sheet cannot present an alert as well.
struct ContactsAlerts: ViewModifier {
    @Bindable var contacts: ContactsModel

    func body(content: Content) -> some View {
        content
            .alert(contacts.notice?.title ?? "", isPresented: Binding(get: { contacts.notice != nil }, set: { if !$0 { contacts.notice = nil } }),
                   presenting: contacts.notice) { _ in
                Button(contacts.word(\.ok)) {}
            } message: { note in
                Text(note.words)
            }
            .alert(contacts.asking?.question.title ?? "", isPresented: Binding(get: { contacts.asking != nil }, set: { if !$0 { contacts.asking = nil } }), presenting: contacts.asking) { asking in
                Button(asking.question.confirm, role: asking.question.destructive ? .destructive : nil) { asking.yes() }
                Button(asking.question.cancel, role: .cancel) { asking.no() }
            } message: { asking in
                Text(asking.question.words)
            }
    }
}

private struct ContactsSidebar: View {
    @Bindable var contacts: ContactsModel

    /// The lines in the sections the headings make: All Contacts first, then each heading with what is under it.
    private var sections: [(heading: SidebarRow?, lines: [SidebarRow])] {
        var found: [(heading: SidebarRow?, lines: [SidebarRow])] = []
        for line in contacts.sidebar {
            switch line.kind {
            case "all": found.append((nil, [line]))
            case "heading", "account": found.append((line, []))
            case "copies": continue
            default:
                if found.isEmpty { found.append((nil, [])) }
                found[found.count - 1].lines.append(line)
            }
        }
        return found
    }

    var body: some View {
        List(selection: Binding(get: { contacts.place }, set: { contacts.place = $0 ?? "all" })) {
            ForEach(Array(sections.enumerated()), id: \.offset) { _, section in
                if let heading = section.heading {
                    Section {
                        lines(section.lines)
                    } header: {
                        Text(heading.name).dropTarget(contacts, key: heading.kind == "account" ? heading.key : nil)
                    }
                } else {
                    lines(section.lines)
                }
            }
        }
        .listStyle(.sidebar)
        .area("sidebar", order: 0)
        .safeAreaInset(edge: .bottom) {
            // While copies are on: the dim line at the foot, which opens Settings at Copy Contacts To.
            if let copies = contacts.sidebar.first(where: { $0.kind == "copies" }) {
                Button { contacts.openSettings(copies) } label: {
                    Text(copies.name).font(.caption).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading)
                }
                .buttonStyle(.plain)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
            }
        }
    }

    @ViewBuilder
    private func lines(_ lines: [SidebarRow]) -> some View {
        ForEach(lines, id: \.key) { line in
            switch line.kind {
            case "all":
                Label(line.name, systemImage: "person.crop.circle").tag(line.key)
            case "group":
                HStack {
                    Label {
                        Text(line.name)
                    } icon: {
                        Image(systemName: "person.2").foregroundStyle(colour(line.colour))
                    }
                    Spacer()
                    if let count = line.count { Text("\(count)").foregroundStyle(.secondary).monospacedDigit() }
                }
                .tag(line.key)
                .dropTarget(contacts, key: line.key)
                .contextMenu {
                    CommandsMenu(contacts: contacts, commands: line.menu) { command in
                        // The group under the pointer is shown first, so the command acts on it.
                        contacts.place = line.key
                        _ = contacts.menuCommand(command)
                    }
                }
            case "new-group":
                Button { contacts.newGroup(account: line.account) } label: { Label(line.name, systemImage: "plus") }
                    .buttonStyle(.borderless)
                    .selectionDisabled()
            case "only-in":
                Label(line.name, systemImage: "person.crop.circle.badge.questionmark").tag(line.key)
            case "note":
                // Wrapped, not cut: the sidebar's rows keep to one line otherwise.
                Text(line.name).font(.caption).foregroundStyle(.secondary).lineLimit(nil)
                    .fixedSize(horizontal: false, vertical: true).selectionDisabled()
            default:
                Text(line.name).selectionDisabled()
            }
        }
    }

    private func colour(_ hex: String?) -> Color {
        guard let hex, hex.hasPrefix("#"), let value = UInt32(hex.dropFirst(), radix: 16) else { return .secondary }
        return Color(red: Double((value >> 16) & 0xFF) / 255, green: Double((value >> 8) & 0xFF) / 255,
                     blue: Double(value & 0xFF) / 255)
    }
}

private struct ContactsList: View {
    @Bindable var contacts: ContactsModel

    /// The rows under their letter headings, as the core gave them (each row says its heading).
    private var sections: [(heading: String, rows: [ContactRow])] {
        var found: [(heading: String, rows: [ContactRow])] = []
        for row in contacts.rows {
            if found.last?.heading == row.heading { found[found.count - 1].rows.append(row) } else { found.append((row.heading, [row])) }
        }
        return found
    }

    var body: some View {
        VStack(spacing: 0) {
            ListTop(contacts: contacts)
            if let notice = contacts.rows.first(where: { $0.kind == "only-in" }) {
                ListNotice(kind: nil, words: notice.title, acts: [
                    (contacts.word(\.bringIn), false, { contacts.onlyIn(delete: false) }),
                    (contacts.word(\.deleteOwn), true, { contacts.onlyIn(delete: true) }),
                ], actsOff: contacts.selectedKeys.isEmpty)
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                Divider()
            }
            rowsView
        }
        .area("list", order: 1)
    }

    @ViewBuilder
    private var rowsView: some View {
        if contacts.rows.count == 1, let note = contacts.rows.first, note.kind == "note" {
            EmptyState(title: note.title, symbol: "person.crop.circle", words: note.detail)
        } else {
            List(selection: $contacts.selection) {
                ForEach(sections, id: \.heading) { section in
                    Section(section.heading) {
                        ForEach(section.rows, id: \.key) { row in
                            if row.kind == "duplicates" {
                                // The banner atop All Contacts, as a notice in the list's first section.
                                Button { contacts.lookForDuplicates() } label: {
                                    ListNotice(kind: nil, words: row.title)
                                }
                                .buttonStyle(.plain)
                                .selectionDisabled()
                                .accessibilityLabel(row.spoken)
                            } else if row.kind == "only-in" {
                                EmptyView()
                            } else {
                            ContactLine(row: row, picture: contacts.pictures[row.key])
                                .onAppear { contacts.wantPictures([row.key]) }
                                .tag(row.key)
                                .onDrag { contacts.dragProvider(row.key) } preview: { contacts.dragCard(row.key) }
                                .contextMenu {
                                    CommandsMenu(contacts: contacts, commands: contacts.menu(of: row)) { command in
                                        contacts.rowCommand(command, row: row.key)
                                    }
                                }
                            }
                        }
                    }
                }
            }
            .listStyle(.inset)
            // Each row tall enough for its picture and its two lines: without it the list kept the one-line height it
            // measured first, and the rows overlapped with their second line hidden (seen on test VM 2 with 10G). The
            // account's label is at the end of the name's line, so a row is never taller for it.
            .environment(\.defaultMinListRowHeight, 38)
            .onDrop(of: ContactsModel.listDrops, delegate: ContactsListDrop(contacts: contacts))
            .overlay(alignment: .bottom) { DragHintLine() }
        }
    }
}

/// The list column's own top, as Contacts.app's: the search field and the + menu (New Contact, New Group…).
private struct ListTop: View {
    @Bindable var contacts: ContactsModel

    var body: some View {
        HStack(spacing: 8) {
            SearchField(text: $contacts.find, prompt: contacts.word(\.search))
            Menu {
                Button(contacts.word(\.newContact)) { contacts.newContact() }
                Button(contacts.word(\.newGroup)) { contacts.newGroup(account: nil) }
            } label: {
                Image(systemName: "plus")
            }
            .menuStyle(.button)
            .menuIndicator(.hidden)
            .buttonStyle(.bordered)
            .buttonBorderShape(.circle)
            .fixedSize()
            .help(contacts.word(\.add))
            .accessibilityLabel(contacts.word(\.add))
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
    }
}

/// The system's search field, in the list column's top.
private struct SearchField: NSViewRepresentable {
    @Binding var text: String
    let prompt: String

    func makeNSView(context: Context) -> NSSearchField {
        let field = NSSearchField()
        field.delegate = context.coordinator
        field.sendsSearchStringImmediately = true
        // Find Contacts (⌘F) puts the focus here.
        ContactsModel.shared.focusSearch = { [weak field] in field?.window?.makeFirstResponder(field) }
        return field
    }

    func updateNSView(_ field: NSSearchField, context: Context) {
        context.coordinator.text = $text
        if field.stringValue != text { field.stringValue = text }
        field.placeholderString = prompt
        field.setAccessibilityLabel(prompt)
    }

    func makeCoordinator() -> Coordinator { Coordinator(text: $text) }

    @MainActor
    final class Coordinator: NSObject, NSSearchFieldDelegate {
        var text: Binding<String>
        init(text: Binding<String>) { self.text = text }

        func controlTextDidChange(_ note: Notification) {
            guard let field = note.object as? NSSearchField else { return }
            text.wrappedValue = field.stringValue
        }
    }
}

/// A context menu of the core's: its commands by name in order, a separator for each empty name, each titled as the
/// core says (`ContactsWords.commands`); what does not apply is not there, and no key is shown.
private struct CommandsMenu: View {
    let contacts: ContactsModel
    let commands: [String]
    let run: (String) -> Void

    var body: some View {
        ForEach(Array(commands.enumerated()), id: \.offset) { _, command in
            if command.isEmpty {
                Divider()
            } else {
                Button(contacts.titles[command] ?? command, role: command.hasPrefix("delete") ? .destructive : nil) { run(command) }
            }
        }
    }
}

extension View {
    /// A sidebar row that takes Cera's contacts dropped on it (an account's heading, a group), as the core says:
    /// outlined while the drop would do something, its words in the passing line.
    @ViewBuilder
    fileprivate func dropTarget(_ contacts: ContactsModel, key: String?) -> some View {
        if let key {
            modifier(SidebarDrop(contacts: contacts, key: key))
        } else {
            self
        }
    }
}

private struct SidebarDrop: ViewModifier {
    let contacts: ContactsModel
    let key: String
    @State private var targeted = false

    func body(content: Content) -> some View {
        content
            .background(RoundedRectangle(cornerRadius: 5).strokeBorder(.tint, lineWidth: 2).opacity(targeted ? 1 : 0))
            .onDrop(of: [.ceraItems], delegate: CeraItemsDrop(onto: .contacts(key: key), copies: true, targeted: $targeted) { carried, modifier in
                contacts.dropped(carried, onto: key, modifier: modifier)
            })
    }
}

private struct ContactLine: View {
    let row: ContactRow
    let picture: NSImage?

    var body: some View {
        HStack {
            Avatar(picture: picture, initials: row.initials ?? "").padding(.vertical, 3)
            VStack(alignment: .leading, spacing: 1) {
                // The account's label, with two accounts or more and not bound, is a short dim one at the end of the
                // name's line, as Mail's rows have it, never a line of its own (D-0072): the name has priority for the
                // width, the label gets what is left, at most 14 characters, cut at its end.
                HStack(spacing: 6) {
                    Text(row.title).lineLimit(1).layoutPriority(1)
                    Spacer(minLength: 0)
                    if let whose = row.whose {
                        Text(whose).font(.caption).foregroundStyle(.tertiary).lineLimit(1).truncationMode(.tail)
                            .frame(maxWidth: 90, alignment: .trailing)
                    }
                }
                if let detail = row.detail { Text(detail).font(.caption).foregroundStyle(.secondary).lineLimit(1) }
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(row.spoken)
    }
}

/// A contact's picture where the store holds one, else the initials the core chose, in a circle.
private struct Avatar: View {
    let picture: NSImage?
    let initials: String

    var body: some View {
        Group {
            if let picture {
                Image(nsImage: picture).resizable().scaledToFill()
            } else {
                ZStack {
                    Circle().fill(.quaternary)
                    Text(initials).font(.caption.weight(.medium)).foregroundStyle(.secondary)
                }
            }
        }
        .frame(width: 28, height: 28)
        .clipShape(Circle())
        .accessibilityHidden(true)
    }
}
#endif

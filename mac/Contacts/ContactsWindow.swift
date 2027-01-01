// Cera Contacts' window (docs/design/mac.md, 3.4): the sidebar, the list and the card, as Contacts.app has them. Every
// word and every row is the core's (View::ContactsSidebar, View::Contacts, View::Card); this file draws them.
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

/// Which sheet is open, for `.sheet(item:)`.
private enum Marker: Identifiable {
    case form, group
    var id: Self { self }
}

private struct ContactsSplit: View {
    @Bindable var contacts: ContactsModel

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
        }
        .navigationTitle("Contacts")
        .searchable(text: $contacts.find, placement: .toolbar, prompt: "Search")
        .toolbar {
            ToolbarItem { Button { contacts.newContact() } label: { Label("New Contact", systemImage: "plus") } }
        }
        .sheet(item: Binding(get: { contacts.editor.map { _ in Marker.form } }, set: { if $0 == nil { contacts.editor = nil } })) { _ in
            ContactFormSheet(contacts: contacts)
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
                Button("OK") {}
            } message: { note in
                Text(note.words)
            }
            .alert(contacts.asking?.question.title ?? "", isPresented: Binding(get: { contacts.asking != nil }, set: { if !$0 { contacts.asking = nil } }), presenting: contacts.asking) { asking in
                Button(asking.question.confirm, role: .destructive) { asking.yes() }
                Button(asking.question.cancel, role: .cancel) {}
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
                    Section(heading.name) { lines(section.lines) }
                } else {
                    lines(section.lines)
                }
            }
        }
        .listStyle(.sidebar)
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
                .contextMenu {
                    Button("Rename…") { contacts.renameGroup(line.key) }
                    Divider()
                    Button("Delete Group…", role: .destructive) { contacts.deleteGroup(line.key) }
                }
            case "new-group":
                Button { contacts.newGroup(account: line.account) } label: { Label(line.name, systemImage: "plus") }
                    .buttonStyle(.borderless)
                    .selectionDisabled()
            case "note":
                Text(line.name).font(.caption).foregroundStyle(.secondary).selectionDisabled()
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
        if contacts.rows.count == 1, let note = contacts.rows.first, note.kind == "note" {
            ContentUnavailableView {
                Label(note.title, systemImage: "person.crop.circle")
            } description: {
                if let words = note.detail { Text(words) }
            }
        } else {
            List(selection: $contacts.selection) {
                ForEach(sections, id: \.heading) { section in
                    Section(section.heading) {
                        ForEach(section.rows, id: \.key) { row in
                            if row.kind == "duplicates" {
                                Button { contacts.lookForDuplicates() } label: {
                                    Label(row.title, systemImage: "person.2.badge.gearshape").foregroundStyle(.tint)
                                }
                                .buttonStyle(.plain)
                                .selectionDisabled()
                                .accessibilityLabel(row.spoken)
                            } else {
                            ContactLine(row: row, picture: contacts.pictures[row.key])
                                .onAppear { contacts.wantPictures([row.key]) }
                                .tag(row.key)
                                .onDrag { contacts.dragProvider(row.key) } preview: { contacts.dragCard(row.key) }
                                .contextMenu {
                                    Button("Edit Contact") { contacts.selection = [row.key]; contacts.editContact() }
                                    Divider()
                                    Button("Delete Contact…", role: .destructive) { contacts.selection = [row.key]; contacts.deleteSelected() }
                                }
                            }
                        }
                    }
                }
            }
            .listStyle(.inset)
            // Each row tall enough for its picture and both its lines: without it the list kept the one-line height it
            // measured first, and the rows overlapped with their second line hidden (seen on test VM 2 with 10G).
            .environment(\.defaultMinListRowHeight, 38)
            .onDrop(of: ContactsModel.listDrops, delegate: ContactsListDrop(contacts: contacts))
            .overlay(alignment: .bottom) { DragHintLine() }
        }
    }
}

private struct ContactLine: View {
    let row: ContactRow
    let picture: NSImage?

    var body: some View {
        HStack {
            Avatar(picture: picture, initials: row.initials ?? "")
                .padding(.vertical, 3)
            VStack(alignment: .leading, spacing: 1) {
                Text(row.title).lineLimit(1)
                if let detail = row.detail { Text(detail).font(.caption).foregroundStyle(.secondary).lineLimit(1) }
            }
            Spacer()
            if let whose = row.whose { Text(whose).font(.caption).foregroundStyle(.secondary) }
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

// The card (docs/design/mac-revamp.md, "Cera Contacts"; docs/design/contact-card.md): as Contacts.app's on macOS 27, the
// picture centred, the name and its work line, round action buttons, then the fields in rounded boxes with the kind over
// the value, each section a box under its heading, and Edit at the top trailing corner, which turns the card into its
// form in place. Where the card's own width allows, the person's history (Recent Mail, Upcoming Events, Recent Events,
// Files From Them, Often Interacting With, Also at Their Organisation) is a second column beside the fields, else under
// them. The rows, their sections and every word are the core's (cera_core::contacts::page, ::window, ::person_lists,
// View::Card); this draws them.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

struct ContactCardView: View {
    let contacts: ContactsModel
    /// The card's own width, for one column or two.
    @State private var width: CGFloat = 0

    /// From this width of the card's pane the history is a column beside the fields (docs/design/contact-card.md), the
    /// whole as wide as `wide` at most; one column is as wide as `narrow`.
    private static let twoColumns: CGFloat = 720
    private static let wide: CGFloat = 1040
    private static let narrow: CGFloat = 520

    var body: some View {
        if contacts.editor != nil {
            ContactFormView(contacts: contacts)
        } else if contacts.selection.count > 1 {
            EmptyState(title: contacts.selectedWords, symbol: "person.2")
        } else if contacts.selection.isEmpty {
            EmptyState(title: contacts.word(\.noContactSelected), symbol: "person.crop.circle")
        } else if let gone = contacts.card.first(where: { $0.kind == "gone" }) {
            ContentUnavailableView {
                Label(gone.label, systemImage: "person.crop.circle.badge.xmark")
            } description: {
                Text(gone.value)
            }
        } else if contacts.card.isEmpty {
            Color.clear
        } else {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    ForEach(contacts.card.filter { $0.kind == "notice" }, id: \.key) { row in CardNotice(contacts: contacts, row: row) }
                    if let head = contacts.card.first(where: { $0.kind == "head" }) {
                        CardHead(row: head)
                        CardActions(contacts: contacts, rows: contacts.card.filter { $0.kind == "action" })
                    }
                    if twoColumns {
                        HStack(alignment: .top, spacing: 24) {
                            fields.frame(maxWidth: .infinity, alignment: .topLeading)
                            history.frame(maxWidth: .infinity, alignment: .topLeading)
                        }
                    } else {
                        fields
                        history
                    }
                    ForEach(contacts.card.filter { $0.kind == "signed" }, id: \.key) { row in
                        Label(row.value, systemImage: "checkmark.seal")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .help(row.detail ?? "")
                            .frame(maxWidth: .infinity)
                    }
                }
                .padding(24)
                .frame(maxWidth: twoColumns ? Self.wide : Self.narrow)
                .frame(maxWidth: .infinity)
            }
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
            .overlay(alignment: .topTrailing) {
                // Edit, at the card's top trailing corner as Contacts.app has it: the card becomes its form in place.
                if contacts.card.contains(where: { $0.kind == "head" }) {
                    Button(contacts.word(\.edit)) { contacts.editContact() }.padding(12)
                }
            }
        }
    }

    /// Two columns: the card's pane is wide enough and the card has a history (My Card has none).
    private var twoColumns: Bool { width >= Self.twoColumns && !lists.isEmpty }

    /// The person's fields: each section of lines, the groups, the notes, then Encryption.
    @ViewBuilder private var fields: some View {
        VStack(alignment: .leading, spacing: 18) {
            ForEach(sections, id: \.title) { section in
                CardSection(contacts: contacts, title: section.title, rows: section.rows)
            }
            if !encryption.isEmpty { EncryptionSection(contacts: contacts, rows: encryption) }
        }
    }

    /// The person's history, each section in the core's order.
    @ViewBuilder private var history: some View {
        VStack(alignment: .leading, spacing: 18) {
            ForEach(lists, id: \.title) { list in
                if list.rows.contains(where: { $0.kind == "often-with" }) {
                    OftenWithSection(contacts: contacts, title: list.title, rows: list.rows)
                } else {
                    PersonListSection(contacts: contacts, title: list.title, rows: list.rows)
                }
            }
        }
    }

    /// The Encryption section's rows: each address, its keys, its switches and its scheme.
    private var encryption: [CardRow] {
        contacts.card.filter { ["encryption", "key", "remove-key", "switch", "scheme", "choice", "import-key"].contains($0.kind) }
    }

    /// The history's sections, each with the rows the core gave it (its lines, or the words it says when it has none, Show
    /// All Mail, the people of Often Interacting With, Also at Their Organisation's line).
    private var lists: [(title: String, rows: [CardRow])] {
        var found: [(title: String, rows: [CardRow])] = []
        let kinds = ["recent-mail", "upcoming-event", "recent-event", "file", "list-empty", "list-act", "often-with", "organisation"]
        for row in contacts.card where kinds.contains(row.kind) {
            if let at = found.firstIndex(where: { $0.title == row.section }) { found[at].rows.append(row) } else { found.append((row.section, [row])) }
        }
        return found
    }

    /// The card's sections in the order the core gave them: the lines of one section, then the groups, the notes.
    private var sections: [(title: String, rows: [CardRow])] {
        var found: [(title: String, rows: [CardRow])] = []
        for row in contacts.card where ["line", "group", "add-group", "join-group", "notes"].contains(row.kind) {
            if let at = found.firstIndex(where: { $0.title == row.section }) { found[at].rows.append(row) } else { found.append((row.section, [row])) }
        }
        return found
    }
}

/// The Encryption section: an address a block, as the web app's settings for an address say them. Which rows there are,
/// what each says and what is on or dimmed are the core's; this draws them and sends what is changed.
private struct EncryptionSection: View {
    let contacts: ContactsModel
    let rows: [CardRow]

    /// The rows an address has, in order, each block starting at its `encryption` row.
    private var blocks: [[CardRow]] {
        var found: [[CardRow]] = []
        for row in rows {
            if row.kind == "encryption" || found.isEmpty { found.append([row]) } else { found[found.count - 1].append(row) }
        }
        return found
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(rows.first?.section ?? "").font(.headline)
            VStack(spacing: 0) {
                ForEach(Array(blocks.enumerated()), id: \.offset) { at, block in
                    if at > 0 { Divider() }
                    EncryptionBlock(contacts: contacts, rows: block)
                }
            }
            .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 8))
        }
    }
}

private struct EncryptionBlock: View {
    let contacts: ContactsModel
    let rows: [CardRow]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let head = rows.first(where: { $0.kind == "encryption" }) {
                HStack(alignment: .top, spacing: 8) {
                    Image(systemName: head.on == true ? "lock.fill" : "lock.open").foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(head.value).textSelection(.enabled)
                        if let words = head.detail { Text(words).font(.caption).foregroundStyle(.secondary) }
                    }
                }
            }
            ForEach(rows.filter { !["encryption", "choice"].contains($0.kind) }, id: \.key) { row in
                switch row.kind {
                case "key":
                    VStack(alignment: .leading, spacing: 1) {
                        Text(row.label).font(.caption).foregroundStyle(.secondary)
                        Text(row.value).font(.system(.caption, design: .monospaced)).textSelection(.enabled)
                        if let why = row.detail { Text(why).font(.caption).foregroundStyle(.orange) }
                    }
                case "remove-key":
                    Button(row.label, role: .destructive) { contacts.encryptionAct("remove-key", row) }
                        .buttonStyle(.borderless).controlSize(.small)
                case "switch":
                    VStack(alignment: .leading, spacing: 1) {
                        Toggle(row.label, isOn: Binding(get: { row.on ?? false },
                                                        set: { contacts.encryptionAct(row.acts.first ?? "", row, on: $0) }))
                            .disabled(row.dimmed)
                        if let words = row.detail { Text(words).font(.caption).foregroundStyle(.secondary) }
                    }
                case "scheme":
                    Picker(row.label, selection: Binding(
                        get: { rows.first { $0.kind == "choice" && $0.on == true }?.key ?? "" },
                        set: { chosen in
                            if let choice = rows.first(where: { $0.key == chosen }), let act = choice.acts.first {
                                contacts.encryptionAct(act, choice)
                            }
                        })) {
                        ForEach(rows.filter { $0.kind == "choice" }, id: \.key) { Text($0.label).tag($0.key) }
                    }
                case "import-key":
                    Button(row.label) { contacts.encryptionAct("import-key", row) }.buttonStyle(.borderless)
                default: EmptyView()
                }
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Recent Mail or Upcoming Events: a line opens its window where the core's route says; the words of each line, their order
/// and the words of an empty list are the core's (`cera_core::person_lists`), as GNOME's card and person pane read them.
private struct PersonListSection: View {
    let contacts: ContactsModel
    let title: String
    let rows: [CardRow]

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.headline)
            VStack(spacing: 0) {
                ForEach(Array(rows.enumerated()), id: \.element.key) { at, row in
                    if at > 0 { Divider() }
                    switch row.kind {
                    case "list-empty":
                        Text(row.value).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading).padding(10)
                    case "list-act":
                        Button(row.label) { contacts.act(row.acts.first ?? "", row) }
                            .buttonStyle(.borderless)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(10)
                    default:
                        Button { contacts.act(row.acts.first ?? "open-route", row) } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(row.value).fontWeight(row.on == true ? .semibold : .regular).lineLimit(1)
                                    if let detail = row.detail { Text(detail).font(.caption).foregroundStyle(.secondary).lineLimit(1) }
                                }
                                Spacer()
                                Image(systemName: "chevron.right").foregroundStyle(.tertiary).accessibilityHidden(true)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .padding(10)
                        .accessibilityElement(children: .combine)
                    }
                }
            }
            .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 8))
        }
    }
}

/// Often Interacting With: one line of the people the core named, in its order and with its words between them, each
/// name a link to where the core's route opens (a contact's card, or Cera Mail's search for an address).
private struct OftenWithSection: View {
    let contacts: ContactsModel
    let title: String
    let rows: [CardRow]

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.headline)
            Text(line)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(10)
                .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 8))
                .environment(\.openURL, OpenURLAction { url in
                    if let at = Int(url.host() ?? ""), at < rows.count { contacts.act("open-route", rows[at]) }
                    return .handled
                })
                .accessibilityLabel(rows.first?.label ?? "")
        }
    }

    /// The names as links (cera-person://N, N the row's place), each followed by what the core put after it.
    private var line: AttributedString {
        var text = AttributedString()
        for (at, row) in rows.enumerated() {
            var name = AttributedString(row.value)
            name.link = URL(string: "cera-person://\(at)")
            text += name
            text += AttributedString(row.detail ?? "")
        }
        return text
    }
}

private struct CardNotice: View {
    let contacts: ContactsModel
    let row: CardRow

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: "exclamationmark.triangle").foregroundStyle(.secondary).accessibilityHidden(true)
            Text(row.value).frame(maxWidth: .infinity, alignment: .leading)
            if row.acts.contains("try-again") {
                Button(contacts.word(\.tryAgain)) { contacts.act("try-again", row) }.controlSize(.small)
            }
        }
        .padding(10)
        .background(.quaternary, in: RoundedRectangle(cornerRadius: 8))
    }
}

private struct CardHead: View {
    let row: CardRow

    var body: some View {
        VStack(spacing: 6) {
            picture
                .frame(width: 96, height: 96)
                .clipShape(Circle())
                .accessibilityHidden(true)
            Text(row.value).font(.title).multilineTextAlignment(.center).textSelection(.enabled)
            if let work = row.detail { Text(work).foregroundStyle(.secondary).multilineTextAlignment(.center) }
            if let whose = row.whose { Text(whose).font(.caption).foregroundStyle(.secondary) }
        }
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder
    private var picture: some View {
        if let encoded = row.picture, let data = Data(base64Encoded: encoded), let image = NSImage(data: data) {
            Image(nsImage: image).resizable().scaledToFill()
        } else {
            ZStack {
                Circle().fill(.quaternary)
                Text(row.initials ?? "").font(.system(size: 36, weight: .medium)).foregroundStyle(.secondary)
            }
        }
    }
}

/// The card's own actions, round buttons as Contacts.app's under the name: those the Mac does now, in the core's order,
/// each named by the core's title (its tooltip, what VoiceOver says, and the word under it).
private struct CardActions: View {
    let contacts: ContactsModel
    let rows: [CardRow]

    var body: some View {
        HStack(alignment: .top, spacing: 18) {
            ForEach(rows, id: \.key) { row in
                let act = row.acts.first ?? ""
                Button { contacts.act(act, row) } label: {
                    VStack(spacing: 4) {
                        Image(systemName: Self.symbol(act))
                            .font(.system(size: 15, weight: .medium))
                            .frame(width: 36, height: 36)
                            .background(Circle().fill(row.dimmed ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.tint.opacity(0.15))))
                        Text(row.label).font(.caption2).lineLimit(1)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundStyle(row.dimmed ? AnyShapeStyle(.tertiary) : AnyShapeStyle(.tint))
                .disabled(row.dimmed)
                .help(row.label)
                .accessibilityLabel(row.label)
            }
        }
        .frame(maxWidth: .infinity)
    }

    /// The system's symbol for a card act, as Contacts.app draws its buttons.
    static func symbol(_ act: String) -> String {
        switch act {
        case "new-message": "envelope.fill"
        case "show-mail": "tray.full.fill"
        case "new-event-with": "calendar.badge.plus"
        case "copy-address": "doc.on.doc.fill"
        default: "circle"
        }
    }
}

private struct CardSection: View {
    let contacts: ContactsModel
    let title: String
    let rows: [CardRow]

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.headline)
            VStack(spacing: 0) {
                ForEach(Array(rows.enumerated()), id: \.element.key) { at, row in
                    if at > 0 { Divider() }
                    switch row.kind {
                    case "notes": Text(row.value).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding(10)
                    case "add-group": AddToGroup(contacts: contacts, row: row, groups: rows.filter { $0.kind == "join-group" })
                    case "join-group": EmptyView()
                    default: CardLine(contacts: contacts, row: row)
                    }
                }
            }
            .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 8))
        }
    }
}

private struct CardLine: View {
    let contacts: ContactsModel
    let row: CardRow

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            VStack(alignment: .leading, spacing: 1) {
                Text(row.label).font(.caption).foregroundStyle(.secondary)
                if row.picture != nil, let encoded = row.picture, let data = Data(base64Encoded: encoded), let image = NSImage(data: data) {
                    Image(nsImage: image).resizable().scaledToFit().frame(height: 48)
                } else {
                    Text(row.value).textSelection(.enabled)
                }
            }
            Spacer()
            ForEach(Array(row.acts.enumerated()).filter { ["copy", "new-message", "open-link", "leave-group"].contains($0.element) }, id: \.element) { at, act in
                let help = at < row.helps.count ? row.helps[at] : ""
                Button { contacts.act(act, row) } label: { Image(systemName: icon(act)) }
                    .buttonStyle(.borderless)
                    .help(help)
                    .accessibilityLabel(help)
            }
        }
        .padding(10)
    }

    private func icon(_ act: String) -> String {
        switch act {
        case "copy": "doc.on.doc"
        case "new-message": "square.and.pencil"
        case "leave-group": "minus.circle"
        default: "arrow.up.right.square"
        }
    }
}

private struct AddToGroup: View {
    let contacts: ContactsModel
    let row: CardRow
    let groups: [CardRow]

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Menu(row.label) {
                ForEach(groups, id: \.key) { group in Button(group.value) { contacts.act("join-group", group) } }
            }
            .disabled(row.dimmed)
            .fixedSize()
            if let reason = row.detail { Text(reason).font(.caption).foregroundStyle(.secondary) }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
#endif

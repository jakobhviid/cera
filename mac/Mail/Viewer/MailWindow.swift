// Cera Mail's window (docs/design/mac.md, 3.1): three columns, the sidebar of places, the list of the one chosen
// titled by the list's head, and the conversation of the row selected (mac/Mail/Conversation/) with its toolbar.
// While no account is in Cera, the sign-in's page in its place. Every row and word is the core's (MailModel).
#if CERA_MAIL
import CeraClientBridge
import SwiftUI

struct MailWindow: View {
    let model: ClientModel
    @State private var mail = MailModel.shared
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismissWindow) private var dismissWindow
    @Environment(\.openSettings) private var openSettings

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
            model.start()
        }
        .onDisappear { mail.close() }
    }

    private func split(_ accounts: [AccountRow]) -> some View {
        NavigationSplitView {
            Sidebar(mail: mail, accounts: accounts)
                .navigationSplitViewColumnWidth(min: 180, ideal: 220, max: 320)
        } content: {
            VStack(spacing: 0) {
                if let said = model.said { SaidLine(model: model, words: said) }
                MailList(mail: mail)
            }
            .navigationSplitViewColumnWidth(min: 280, ideal: 360, max: 520)
            .navigationTitle(mail.head?.title ?? "")
            .navigationSubtitle(mail.head?.words ?? "")
        } detail: {
            Group {
                if let draft = mail.paneDraft {
                    PaneDraftView(draft: draft).id("\(draft.account)/\(draft.id)")
                } else if let conversation = mail.conversation {
                    ConversationView(model: conversation).id(conversation.key)
                } else if let none = model.pages["no-message"] {
                    Text(none.title ?? "").font(.title3).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            // What a drag of Cera's items over an inline reply would do, or why not.
            .overlay(alignment: .bottom) { DragHintLine() }
            .toolbar { ConversationToolbar(model: model) }
        }
        .onAppear { mail.open() }
        .onChange(of: model.place, initial: true) { _, place in
            guard let place, mail.take(place) else { return }
            model.place = nil
        }
    }
}

/// The sidebar: the places as the core lists them, each under the row it names as its parent, with its count; an
/// account Proton signed out, with Sign In…; the window's one notice at its foot.
private struct Sidebar: View {
    let mail: MailModel
    let accounts: [AccountRow]

    var body: some View {
        List(selection: Binding(get: { mail.place }, set: { if let key = $0 { mail.show(key) } })) {
            OutlineGroup(PlaceNode.tree(mail.places), children: \.children) { node in
                PlaceLine(place: node.place).tag(node.place.key)
            }
            ForEach(accounts.filter(\.signedOut), id: \.key) { account in
                SignedOutLine(account: account)
            }
        }
        .listStyle(.sidebar)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: 0) {
                FlightsFoot()
                if let notice = ClientModel.shared.pages["notice"] { NoticeLine(page: notice) }
            }
        }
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

    var body: some View {
        Label {
            Text(place.name)
        } icon: {
            Image(systemName: symbol).foregroundStyle(colour ?? .accentColor)
        }
        .badge(place.count > 0 ? Text("\(place.count)") : nil)
        .accessibilityElement(children: .combine)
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
        default: "folder"
        }
    }

    private var colour: Color? { place.colour.flatMap(Color.init(hex:)) }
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

extension Color {
    /// A colour the core writes as `#rrggbb`.
    init?(hex: String) {
        guard hex.hasPrefix("#"), hex.count == 7, let value = UInt32(hex.dropFirst(), radix: 16) else { return nil }
        self.init(red: Double((value >> 16) & 0xFF) / 255, green: Double((value >> 8) & 0xFF) / 255,
                  blue: Double(value & 0xFF) / 255)
    }
}
#endif

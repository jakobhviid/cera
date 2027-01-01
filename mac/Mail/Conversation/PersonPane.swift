// The person pane beside the conversation (DESIGN.md, "The person pane"): the sender of the conversation shown at full
// height, as an inspector on the window's right, 320 wide, closed until opened with View > Show Person Pane (⌥⌘I) or the
// toolbar's button. It has a place only where four panes fit (1400 points of window and wider, a window of a
// conversation alone has none); narrower, the person popover serves, and a window narrowing closes the pane without
// forgetting that the person left it open. The card and the actions are Go To's person level (`GoTo::OpenPerson`, the
// popover's rows), the key section the lock the message's head already read; the rule of the place, its width and its
// words are the core's (`cera_core::person_pane`, over the client). It reads the stores and asks Proton nothing.
#if CERA_MAIL
import CeraClientBridge
import Observation
import SwiftUI

@MainActor
@Observable
final class PersonPane {
    static let shared = PersonPane()

    private static let kept = "personPaneOpen"

    /// Left open by the person, kept for the next launch; whether it shows also needs the room.
    var open: Bool = UserDefaults.standard.bool(forKey: PersonPane.kept) {
        didSet { UserDefaults.standard.set(open, forKey: Self.kept) }
    }
    /// The Mail window's width in points, as the window last measured it.
    var width: CGFloat = 0
    /// The person's level, a Go To session of its own (the popover has another, so neither closes the other's).
    let person = PersonModel()
    /// The rule and the words of the pane, the core's.
    let place = personPanePlace()

    /// Whom the session is on now: `account/address`, so a message by the same sender asks nothing again.
    private var current: String?
    private var wanted = false

    init() {
        person.ended = { [weak self] in
            // A row did its thing, or the session ended on its own: begun again while the pane still shows the person.
            guard let self, self.wanted else { return }
            let again = self.lastRequest
            self.current = nil
            if let again { self.follow(again.0, again.1) }
        }
    }

    private var lastRequest: (MessageCard, ConversationModel)?

    var fits: Bool { personPaneFits(width: UInt32(max(0, width))) }
    /// Open by the person and with the room.
    var showing: Bool { open && fits }

    /// What View's two items do: Show where it is closed, Hide where it shows, neither where it has no place.
    func stands(_ command: String) -> (shown: Bool, enabled: Bool)? {
        guard fits else { return (false, false) }
        switch command {
        case "show-person-pane": return (!open, true)
        case "hide-person-pane": return (open, true)
        default: return nil
        }
    }

    func choose(_ command: String) -> Bool {
        guard fits else { return true }
        open = command == "show-person-pane"
        return true
    }

    /// The pane shows `card`'s sender (the conversation's message with focus, else the newest), or no one: the core's
    /// person level is asked for when it shows, and dropped when it does not.
    func follow(_ card: MessageCard?, _ conversation: ConversationModel?) {
        guard showing, let card, let conversation,
            let from = card.people.first(where: { $0.role == "from" }), !from.address.isEmpty
        else {
            wanted = false
            lastRequest = nil
            current = nil
            person.drop()
            return
        }
        wanted = true
        lastRequest = (card, conversation)
        let next = "\(card.account)/\(from.address)"
        guard next != current else { return }
        current = next
        person.open(UUID(), name: from.name, address: from.address, account: card.account)
    }

    /// The title of the View item, the core's: the toolbar's button says what the menu says.
    static func title(of command: String) -> String {
        ClientModel.shared.menus.values
            .flatMap(\.items)
            .first { $0.command == command }?.title ?? ""
    }
}

/// The pane: its heading, the card, the key, and the actions.
struct PersonPaneView: View {
    let pane: PersonPane
    let conversation: ConversationModel?

    var body: some View {
        let target = conversation?.target
        VStack(spacing: 0) {
            ScrollView {
                VStack(spacing: 12) {
                    if conversation == nil || target == nil {
                        Text(pane.place.nothing).foregroundStyle(.secondary).multilineTextAlignment(.center)
                            .padding(20)
                    } else if let card = pane.person.head?.card {
                        PersonCardView(card: card)
                        if let target, let lock = conversation?.locks[target.id] { EncryptionSection(lock: lock) }
                        Divider()
                        PersonActions(person: pane.person)
                    } else {
                        ProgressView().controlSize(.small).padding(20)
                    }
                }
                .padding(12)
            }
        }
        .frame(maxHeight: .infinity, alignment: .top)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(pane.place.heading)
        // Follows what the conversation shows: its newest message, or the one last clicked.
        .onChange(of: target?.id, initial: true) { _, _ in pane.follow(target, conversation) }
        .onChange(of: conversation?.key) { _, _ in pane.follow(target, conversation) }
        .onChange(of: pane.showing) { _, _ in pane.follow(target, conversation) }
        .onDisappear { pane.follow(nil, nil) }
    }
}

/// "Encryption": the lock's words and the sender's key, as the message's head says them.
private struct EncryptionSection: View {
    let lock: LockShown

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Divider()
            Text(lock.paneHeading).font(.caption).foregroundStyle(.secondary)
            Text(lock.words)
            if let detail = lock.detail { Text(detail).font(.callout).foregroundStyle(.secondary) }
            if let heading = lock.keyHeading, let print = lock.fingerprint {
                Text(heading).font(.caption).foregroundStyle(.secondary).padding(.top, 4)
                Text(print).font(.system(.callout, design: .monospaced)).textSelection(.enabled)
            }
            if let trusted = lock.trusted { Text(trusted).font(.callout).foregroundStyle(.green) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}

/// The person's actions, the popover's rows in the pane.
private struct PersonActions: View {
    let person: PersonModel

    var body: some View {
        VStack(spacing: 2) {
            ForEach(Array(person.rows.enumerated()), id: \.offset) { index, row in
                GoToRowView(row: row, chosen: false, bare: true)
                    .contentShape(Rectangle())
                    .onTapGesture { person.enter(at: index) }
                    .accessibilityAction { person.enter(at: index) }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(person.head?.placeholder ?? "")
    }
}

/// The toolbar's button for the pane, where the window has room for it.
struct PersonPaneButton: View {
    let pane: PersonPane

    var body: some View {
        if pane.fits {
            let command = pane.open ? "hide-person-pane" : "show-person-pane"
            let title = PersonPane.title(of: command)
            Button { _ = pane.choose(command) } label: { Label(title, systemImage: "sidebar.trailing") }
                .help(title)
        }
    }
}
#endif

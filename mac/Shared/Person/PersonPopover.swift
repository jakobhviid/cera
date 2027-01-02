// The person popover on a name (DESIGN.md, "One person popover everywhere"; docs/design/mac.md, 3.5): a message's
// sender and recipients in Mail, an event's organiser and invitees in Calendar's event popover. A click on the
// name, or Return or Space with it focused (VoiceOver's action too), opens it: the person's card on top (the picture,
// the name in full, the job and organisation, the address with the lock and Proton's badge where mail to it is end to
// end encrypted, the account, the name given aside), then their actions, as GNOME's popover lists them. Its rows are
// Go To's person level, served by the core (`GoTo::OpenPerson`, cera_core::remote, Go To), so the popover, Go To's
// person list and GNOME's popover agree in rows, titles and order, and Return does there what Enter does in Go To.
// Events "›" cannot open a level in a popover: Go To's card takes it, the person's actions behind it, so Escape goes
// back to those (GoToModel.adopt). Nothing here decides; the card asks Proton nothing (the stores only).
#if !CERA_CORE
import AppKit
import CeraClientBridge
import Observation
import SwiftUI

@MainActor
@Observable
final class PersonModel {
    static let shared = PersonModel()

    /// Said when the core ends the session (a row did its thing, it refused, it closed): the person pane, which holds a
    /// person's card open for as long as it shows, begins it again.
    var ended: (() -> Void)?

    /// The name whose popover shows, by the name's own id: one popover at a time.
    private(set) var showing: UUID?
    /// The person's level as the core listed it: their card, and their actions.
    private(set) var head: GoToHead?
    private(set) var rows: [GoToRow] = []
    /// The highlighted row: Return and Space do it.
    var selected: Int?

    private var card: GoToCard?
    /// A level handed to Go To's card: the session is its now, so closing the popover sends nothing.
    private var handedOver = false

    /// The popover of `address`, met as `name` in the account `account` (or the account of the event `event`, an
    /// occurrence's key), on the name `anchor`.
    func open(_ anchor: UUID, name: String, address: String, account: String?, event: String? = nil) {
        guard let client = ClientModel.shared.client, !address.isEmpty else { return }
        if card == nil { card = client.goTo(listener: PersonReceiver(model: self)) }
        head = nil
        rows = []
        selected = nil
        handedOver = false
        showing = anchor
        card?.openPerson(here: here, name: name, address: address, account: account, event: event)
    }

    /// The popover of `anchor` closed (Escape, a click outside): the core forgets its level.
    func dismissed(_ anchor: UUID) {
        guard showing == anchor else { return }
        showing = nil
        if !handedOver { card?.close() }
    }

    func move(by step: Int) {
        let enabled = rows.indices.filter { !rows[$0].held }
        guard !enabled.isEmpty else { return }
        guard let selected, let at = enabled.firstIndex(of: selected) else {
            self.selected = step > 0 ? enabled.first : enabled.last
            return
        }
        self.selected = enabled[max(0, min(enabled.count - 1, at + step))]
    }

    /// Return, Space or a click on a row: the core does the row's one thing, as Enter on it in Go To.
    func enter(at index: Int? = nil) {
        let at = index ?? selected ?? 0
        guard rows.indices.contains(at), !rows[at].held else { return }
        card?.enter(at: UInt32(at), shownFor: "")
    }

    // MARK: What the core says

    func listed(_ level: GoToHead, rows: [GoToRow]) {
        guard showing != nil else { return }
        if level.depth > 0 {
            // Events "›": a popover holds no level, so Go To's card takes it, the person's actions behind it.
            handedOver = true
            showing = nil
            GoToModel.shared.adopt(level, rows: rows)
            return
        }
        head = level
        self.rows = rows
        selected = rows.firstIndex { !$0.held }
    }

    func done(_ then: GoToDone?) {
        showing = nil
        GoToModel.shared.done(then)
        ended?()
    }

    func closed() {
        showing = nil
        ended?()
    }

    func refused(_ words: String) {
        showing = nil
        ClientModel.shared.say(words)
        ended?()
    }

    /// The core's session is dropped, nothing shows: the pane's, when it is closed or shows no one.
    func drop() {
        card?.close()
        card = nil
        showing = nil
        head = nil
        rows = []
        selected = nil
    }

    private var here: String {
        switch ClientModel.shared.tree.kind {
        case .calendar: "calendar"
        case .contacts: "contacts"
        default: "mail"
        }
    }
}

/// What cera-client tells the popover's model, taken to the main actor in the order it came.
final class PersonReceiver: GoToListener {
    /// The model it tells: the popover's, or the person pane's own.
    let model: PersonModel

    init(model: PersonModel) { self.model = model }

    func listed(level: GoToHead, text: String, rows: [GoToRow]) {
        let model = model
        onMain { model.listed(level, rows: rows) }
    }

    func done(then: GoToDone?) {
        let model = model
        onMain { model.done(then) }
    }

    func closed() {
        let model = model
        onMain { model.closed() }
    }

    func refused(words: String) {
        let model = model
        onMain { model.refused(words) }
    }
}

/// A name that opens the person's popover: `label` drawn as it is, a click, or Return or Space with it focused, opening
/// the popover under it. Its tooltip, and VoiceOver's hint after the label's own words, are the core's ("Actions for
/// Anna Berg, anna@…").
struct PersonName<Label: View>: View {
    let name: String
    let address: String
    var account: String?
    var event: String?
    @ViewBuilder let label: () -> Label
    @State private var anchor = UUID()

    var body: some View {
        let model = PersonModel.shared
        let said = personActionsWords(shown: name, address: address)
        Button { model.open(anchor, name: name, address: address, account: account, event: event) } label: { label() }
            .buttonStyle(.plain)
            .help(said)
            .accessibilityHint(said)
            .popover(
                isPresented: Binding(get: { model.showing == anchor }, set: { if !$0 { model.dismissed(anchor) } }),
                arrowEdge: .bottom
            ) {
                PersonPopoverView(model: model)
            }
    }
}

/// Several people on one line ("to Anna Berg, Bob and 4 more"): a menu of each by name, the one chosen opening their
/// popover under the line.
struct PeopleMenu: View {
    let line: String
    let people: [Person]
    var account: String?
    @State private var anchor = UUID()

    var body: some View {
        let model = PersonModel.shared
        Menu {
            ForEach(Array(people.enumerated()), id: \.offset) { _, person in
                Button(person.name.isEmpty ? person.address : person.name) {
                    model.open(anchor, name: person.name, address: person.address, account: account)
                }
            }
        } label: {
            Text(line).font(.callout).foregroundStyle(.secondary).lineLimit(2)
        }
        // A plain button's label, with no inset, so the line stands at the head's leading edge under the subject.
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .fixedSize(horizontal: false, vertical: true)
        .popover(
            isPresented: Binding(get: { model.showing == anchor }, set: { if !$0 { model.dismissed(anchor) } }),
            arrowEdge: .bottom
        ) {
            PersonPopoverView(model: model)
        }
    }
}

/// The popover's content: the person's card, then their actions; the arrows move the highlight, Return or Space does
/// it, Escape closes (the popover's own).
struct PersonPopoverView: View {
    let model: PersonModel
    @FocusState private var focused: Bool

    var body: some View {
        VStack(spacing: 8) {
            if let card = model.head?.card {
                PersonCardView(card: card)
            } else {
                ProgressView().controlSize(.small).padding(20)
            }
            if !model.rows.isEmpty {
                Divider()
                VStack(spacing: 2) {
                    ForEach(Array(model.rows.enumerated()), id: \.offset) { index, row in
                        GoToRowView(row: row, chosen: index == model.selected, bare: true)
                            .contentShape(Rectangle())
                            .onTapGesture {
                                model.selected = index
                                model.enter(at: index)
                            }
                            .accessibilityAction {
                                model.selected = index
                                model.enter(at: index)
                            }
                    }
                }
                .accessibilityElement(children: .contain)
                .accessibilityLabel(model.head?.placeholder ?? "")
            }
        }
        .padding(10)
        .frame(width: 320)
        .focusable()
        .focusEffectDisabled()
        .focused($focused)
        .onKeyPress(keys: [.upArrow, .downArrow, .return, .space], phases: [.down, .repeat]) { press in
            switch press.key {
            case .upArrow: model.move(by: -1)
            case .downArrow: model.move(by: 1)
            default: model.enter()
            }
            return .handled
        }
        .onAppear { focused = true }
        .onChange(of: model.selected) { _, _ in
            if let at = model.selected, model.rows.indices.contains(at) {
                AccessibilityNotification.Announcement(model.rows[at].spoken).post()
            }
        }
    }
}

/// The person card, the same at the top of the popover and of Go To's person level: every line the core's.
struct PersonCardView: View {
    let card: PersonCard

    var body: some View {
        VStack(spacing: 3) {
            picture.padding(.bottom, 4)
            Text(card.name).font(.title3.weight(.semibold)).multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
            if let title = card.title { Text(title).multilineTextAlignment(.center) }
            if let organization = card.organization {
                Text(organization).foregroundStyle(.secondary).multilineTextAlignment(.center)
            }
            if card.address != nil || card.encrypted != nil || card.proton != nil {
                HStack(spacing: 6) {
                    if let encrypted = card.encrypted {
                        Image(systemName: "lock.fill").foregroundStyle(.secondary).help(encrypted)
                    }
                    if let address = card.address {
                        Text(address).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                    }
                    if let proton = card.proton {
                        Text(proton).font(.caption).padding(.horizontal, 6).padding(.vertical, 1)
                            .background(Capsule().fill(.quaternary))
                            .help(card.protonSaid ?? "")
                    }
                }
                .padding(.top, 2)
            }
            if let account = card.account { Text(account).font(.caption).foregroundStyle(.secondary) }
            if let given = card.given { Text(given).font(.caption).foregroundStyle(.secondary) }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 6)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(card.spoken)
    }

    @ViewBuilder private var picture: some View {
        if let base64 = card.picture, let data = Data(base64Encoded: base64), let image = NSImage(data: data) {
            Image(nsImage: image).resizable().scaledToFill().frame(width: 64, height: 64).clipShape(Circle())
                .accessibilityHidden(true)
        } else {
            Text(card.initials)
                .font(.title2.weight(.semibold))
                .foregroundStyle(.white)
                .frame(width: 64, height: 64)
                .background(Circle().fill(.tint))
                .accessibilityHidden(true)
        }
    }
}
#endif

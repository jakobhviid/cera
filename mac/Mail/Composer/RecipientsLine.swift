// A recipient field of the composer (docs/design/mac.md, 3.2): the field's tokens as the core words them (the name,
// the lock or the problem, the tooltip, what VoiceOver says), and the text being typed, which the core turns into
// tokens at a comma or a semicolon and answers with the list under the field, Go To's rules (DESIGN.md, "What Go To is
// for, and its rules"): the first row highlighted, ↑ and ↓ move, Return takes it, Escape closes the list. ⌫ at the
// field's start gives the last token back to edit. A token's menu is the core's (Edit, Copy Address, Show Contact, Move to, Remove); a click
// on a person's token opens the person popover (mac/Shared/Person/). Contacts dragged from Cera Contacts become tokens.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import SwiftUI

struct RecipientsLine: View {
    @Bindable var model: ComposerModel
    let field: RecipientField
    @FocusState private var focused: Bool
    @State private var highlighted = 0
    @State private var targeted = false

    private var rows: [RecipientRow] { model.rows[field] ?? [] }

    private var text: Binding<String> {
        Binding(get: { model.typing[field] ?? "" }, set: { typed in
            guard typed != (model.typing[field] ?? "") else { return }
            highlighted = 0
            model.type(field, typed)
        })
    }

    var body: some View {
        Flow(spacing: 4) {
            ForEach(Array(model.tokens(field).enumerated()), id: \.offset) { at, token in
                // A person's token opens their popover (a click, Return or Space), in the account writing; a group's
                // has none (DESIGN.md, "One person popover everywhere").
                if let email = token.email {
                    PersonName(name: token.title, address: email, account: model.state?.account) { Token(token: token) }
                        .contextMenu { menu(token, at: at) }
                        // A token dragged to another field moves, with ⌥ copies (ComposerDrops.swift).
                        .dragSource { model.dragToken(field, at: at, token) }
                } else {
                    Token(token: token)
                        .contextMenu { menu(token, at: at) }
                        .dragSource { model.dragToken(field, at: at, token) }
                }
            }
            TextField("", text: text)
                .textFieldStyle(.plain)
                .frame(minWidth: 120)
                .focused($focused)
                .accessibilityLabel(label)
                .onSubmit { submit() }
                .onKeyPress(.downArrow) { move(1) }
                .onKeyPress(.upArrow) { move(-1) }
                .onKeyPress(.escape) {
                    guard !rows.isEmpty else { return .ignored }
                    model.closeList(field)
                    return .handled
                }
                .onKeyPress(.delete) {
                    let tokens = model.tokens(field)
                    guard (model.typing[field] ?? "").isEmpty, !tokens.isEmpty else { return .ignored }
                    model.remove(field, at: tokens.count - 1, edit: true)
                    return .handled
                }
                .onChange(of: focused) { _, now in if !now { model.finish(field) } }
                .onChange(of: model.blurring) { _, _ in focused = false }
                .onChange(of: model.focusingTo, initial: true) { _, now in
                    if now > 0, field == .to { focused = true }
                }
        }
        .overlay(alignment: .topLeading) {
            if focused, !rows.isEmpty { list.offset(y: 26) }
        }
        // Contacts dragged from Cera Contacts become the field's tokens, and a token dragged from another field moves here
        // (⌥ copies): what each does is the core's (ComposerDrops.swift).
        .onDrop(of: [.ceraItems], delegate: CeraItemsDrop(onto: model.tokenField(field), targeted: $targeted) { carried, modifier in
            model.droppedOnField(field, carried: carried, modifier: modifier)
        })
        .overlay { if targeted { RoundedRectangle(cornerRadius: 4).stroke(Color.accentColor, lineWidth: 2) } }
    }

    private var label: String {
        switch field {
        case .to: "To"
        case .cc: "Cc"
        case .bcc: "Bcc"
        }
    }

    private func submit() {
        if rows.isEmpty {
            model.finish(field)
        } else {
            model.take(field, at: min(highlighted, rows.count - 1))
        }
        highlighted = 0
    }

    private func move(_ by: Int) -> KeyPress.Result {
        guard !rows.isEmpty else { return .ignored }
        highlighted = max(0, min(rows.count - 1, highlighted + by))
        return .handled
    }

    private var list: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(rows.enumerated()), id: \.offset) { at, row in
                VStack(alignment: .leading, spacing: 1) {
                    Text(row.title).lineLimit(1)
                    if let detail = row.detail {
                        Text(detail).font(.caption).foregroundStyle(at == highlighted ? .white.opacity(0.85) : .secondary)
                            .lineLimit(1)
                    }
                }
                .foregroundStyle(at == highlighted ? .white : .primary)
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(at == highlighted ? Color.accentColor : .clear, in: RoundedRectangle(cornerRadius: 5))
                .contentShape(Rectangle())
                .onTapGesture { model.take(field, at: at) }
                .accessibilityLabel(row.spoken)
                .accessibilityAddTraits(at == highlighted ? [.isButton, .isSelected] : .isButton)
            }
        }
        .padding(4)
        .frame(width: 320)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 8))
        .shadow(radius: 6, y: 2)
    }

    /// The token's menu as the core words and orders it: sections divided by a line.
    @ViewBuilder
    private func menu(_ token: RecipientToken, at: Int) -> some View {
        let sections = Dictionary(grouping: token.menu, by: \.section).sorted { $0.key < $1.key }
        ForEach(sections, id: \.key) { section, offers in
            if section != sections.first?.key { Divider() }
            ForEach(Array(offers.enumerated()), id: \.offset) { _, offer in
                Button(offer.words, role: offer.act == "remove" ? .destructive : nil) { act(offer, token, at: at) }
            }
        }
    }

    private func act(_ offer: ComposerOffer, _ token: RecipientToken, at: Int) {
        switch offer.act {
        case "copy":
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(token.copy, forType: .string)
        case "edit": model.remove(field, at: at, edit: true)
        case "show-contact": model.showContact(field, at: at)
        case "move-to":
            let to: RecipientField? = switch offer.target { case "To": .to; case "Cc": .cc; case "Bcc": .bcc; default: nil }
            if let to { model.move(field, at: at, to: to) }
        case "remove": model.remove(field, at: at, edit: false)
        default: break
        }
    }
}

/// One token: its name with the lock or the problem the core says, its tooltip, what VoiceOver reads.
private struct Token: View {
    let token: RecipientToken

    var body: some View {
        HStack(spacing: 3) {
            if let symbol { Image(systemName: symbol).imageScale(.small).foregroundStyle(colour) }
            Text(token.title).lineLimit(1)
        }
        .padding(.horizontal, 7)
        .padding(.vertical, 2)
        .background(Capsule().fill(fill))
        .help(token.tip)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(token.spoken)
    }

    private var symbol: String? {
        switch token.look {
        case "lock": "lock.fill"
        case "warning": "exclamationmark.triangle.fill"
        case "error": "xmark.octagon.fill"
        case "checking": "ellipsis"
        default: nil
        }
    }

    private var colour: Color {
        switch token.look {
        case "lock": .blue
        case "warning": .orange
        case "error": .red
        default: .secondary
        }
    }

    private var fill: Color {
        switch token.look {
        case "warning": .orange.opacity(0.18)
        case "error": .red.opacity(0.18)
        default: Color.accentColor.opacity(0.15)
        }
    }
}

/// Views laid out in rows, wrapping where a row is full.
struct Flow: Layout {
    var spacing: CGFloat = 4

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        var x: CGFloat = 0
        var y: CGFloat = 0
        var line: CGFloat = 0
        var widest: CGFloat = 0
        for view in subviews {
            let size = view.sizeThatFits(.unspecified)
            if x > 0, x + size.width > width {
                y += line + spacing
                x = 0
                line = 0
            }
            x += size.width + spacing
            line = max(line, size.height)
            widest = max(widest, x)
        }
        return CGSize(width: proposal.width ?? widest, height: y + line)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX
        var y = bounds.minY
        var line: CGFloat = 0
        for (at, view) in subviews.enumerated() {
            var size = view.sizeThatFits(.unspecified)
            if x > bounds.minX, x + size.width > bounds.maxX {
                y += line + spacing
                x = bounds.minX
                line = 0
            }
            // The text being typed takes what is left of its row.
            if at == subviews.count - 1 { size.width = max(size.width, bounds.maxX - x) }
            view.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(width: size.width, height: size.height))
            x += size.width + spacing
            line = max(line, size.height)
        }
    }
}
#endif

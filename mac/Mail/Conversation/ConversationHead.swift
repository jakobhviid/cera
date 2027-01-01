// What a message's head carries beside its words (DESIGN.md, "The conversation"): the lock with its popover and Trust
// This Key, the Proton badge, the shield with its number and popover, the switcher of the message's background, and the
// two lines the window draws over its page: the address of the link under the pointer, and what the last tool said at
// the foot. Every word, glyph name and tone is the core's (`cera_core::lock`, `cera_core::privacy`); the symbols and
// colours are the Mac's, and nothing here decides.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import SwiftUI

/// The marks at the right of a head: badge, shield and lock, what Proton knows of the message, always drawn once the
/// core has said them.
struct HeadMarks: View {
    let model: ConversationModel
    let card: MessageCard

    var body: some View {
        HStack(spacing: 4) {
            if let badge = model.locks[card.id]?.badge {
                Text(badge.title)
                    .font(.caption.weight(.semibold))
                    .padding(.horizontal, 6).padding(.vertical, 1)
                    .background(Color.purple.opacity(0.18), in: Capsule())
                    .foregroundStyle(Color.purple)
                    .help(badge.said)
                    .accessibilityLabel(badge.said)
            }
            if let shield = model.shields[card.id] { ShieldMark(model: model, card: card, shield: shield) }
            if let lock = model.locks[card.id] { LockMark(model: model, card: card, lock: lock) }
        }
    }
}

/// The lock: its glyph in Proton's tone, its words on hover, and the popover under it.
private struct LockMark: View {
    let model: ConversationModel
    let card: MessageCard
    let lock: LockShown
    @State private var shown = false

    var body: some View {
        Button { shown.toggle() } label: {
            Image(systemName: Self.symbol(lock.glyph)).foregroundStyle(Self.tone(lock.tone))
        }
        .buttonStyle(.borderless)
        .help(lock.words)
        .accessibilityLabel(lock.spoken)
        .popover(isPresented: $shown, arrowEdge: .bottom) {
            VStack(alignment: .leading, spacing: 8) {
                Label { Text(lock.words).font(.headline) } icon: {
                    Image(systemName: Self.symbol(lock.glyph)).foregroundStyle(Self.tone(lock.tone))
                }
                if let detail = lock.detail { Text(detail).foregroundStyle(.secondary) }
                if let heading = lock.keyHeading, let print = lock.fingerprint {
                    Divider()
                    Text(heading).font(.caption).foregroundStyle(.secondary)
                    Text(print).font(.system(.callout, design: .monospaced)).textSelection(.enabled)
                }
                if let trusted = lock.trusted { Label(trusted, systemImage: "checkmark.circle").foregroundStyle(.green) }
                if let trust = lock.trust { Button(trust) { model.trust(card.id) } }
            }
            .padding(14)
            .frame(width: 300, alignment: .leading)
        }
    }

    /// The Mac's symbol for the core's glyph.
    static func symbol(_ glyph: String) -> String {
        switch glyph {
        case "closed-tick": "lock.shield.fill"
        case "closed-pen": "lock.doc.fill"
        case "closed-warning": "lock.trianglebadge.exclamationmark.fill"
        case "open-pen": "signature"
        case "open-tick": "checkmark.seal"
        case "open-warning": "exclamationmark.triangle"
        default: "lock.fill"
        }
    }

    static func tone(_ tone: String) -> Color {
        switch tone {
        case "green": .green
        case "blue": .blue
        default: .secondary
        }
    }
}

/// The shield: filled while Block Email Trackers is on, its number beside it, and the popover of what was done.
private struct ShieldMark: View {
    let model: ConversationModel
    let card: MessageCard
    let shield: ShieldShown
    @State private var shown = false

    var body: some View {
        Button { shown.toggle() } label: {
            HStack(spacing: 2) {
                Image(systemName: shield.filled ? "shield.fill" : "shield")
                if !shield.count.isEmpty { Text(shield.count).font(.caption).monospacedDigit() }
            }
            .foregroundStyle(shield.accent ? Color.accentColor : Color.secondary)
        }
        .buttonStyle(.borderless)
        .help(shield.title)
        .accessibilityLabel(shield.spoken)
        .onChange(of: model.shieldAsked) { _, asked in
            if asked == card.id {
                shown = true
                model.shieldAsked = nil
            }
        }
        .popover(isPresented: $shown, arrowEdge: .bottom) {
            VStack(alignment: .leading, spacing: 8) {
                Text(shield.title).font(.headline)
                if let words = shield.description { Text(words).foregroundStyle(.secondary) }
                if let group = shield.trackers { ShieldGroupView(group: group) }
                if let group = shield.links { ShieldGroupView(group: group) }
                if let turnOn = shield.turnOn {
                    // The setting lives in Settings; the Mac's Settings does not open at a row, so it opens as it is.
                    Button(turnOn) {
                        shown = false
                        ClientModel.shared.showSettings()
                    }
                }
            }
            .padding(14)
            .frame(width: 340, alignment: .leading)
        }
    }
}

/// A row of the shield's popover that unfolds: each tracker with its pictures' addresses, each link as it opens now.
private struct ShieldGroupView: View {
    let group: ShieldGroup

    var body: some View {
        DisclosureGroup(group.title) {
            VStack(alignment: .leading, spacing: 8) {
                ForEach(Array(group.rows.enumerated()), id: \.offset) { _, row in
                    HStack(alignment: .top) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(row.title).lineLimit(2).truncationMode(.middle)
                            Text(row.detail).font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
                        }
                        Spacer(minLength: 4)
                        if let copy = row.copy {
                            Button {
                                NSPasteboard.general.clearContents()
                                NSPasteboard.general.setString(copy, forType: .string)
                            } label: { Image(systemName: "doc.on.doc") }
                            .buttonStyle(.borderless)
                            .help(row.copyTip ?? "")
                            .accessibilityLabel(row.copyTip ?? "")
                        }
                    }
                }
            }
            .padding(.top, 4)
        }
    }
}

/// The background switcher of a message whose body shows, among the head's tools (ConversationView.swift).
struct HeadBackground: View {
    let model: ConversationModel
    let card: MessageCard

    var body: some View {
        if model.open.contains(card.id), model.bodies[card.id]?.shown != nil, let choices = model.backgrounds {
            BackgroundSwitcher(model: model, card: card, choices: choices, current: model.bodies[card.id]?.showing.background ?? "")
        }
    }
}

/// Message Background: the choices the core gives (standard, light, dark), the one shown marked; the sender's is kept.
private struct BackgroundSwitcher: View {
    let model: ConversationModel
    let card: MessageCard
    let choices: Backgrounds
    let current: String

    var body: some View {
        Menu {
            ForEach(choices.choices, id: \.key) { choice in
                Button { model.background(choice.key, of: card) } label: {
                    if choice.key == shownKey {
                        Label(choice.title, systemImage: "checkmark")
                    } else {
                        Text(choice.title)
                    }
                }
            }
        } label: {
            Image(systemName: shownKey == "dark" ? "moon" : shownKey == "light" ? "sun.max" : "circle.lefthalf.filled")
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .help(choices.tooltip)
        .accessibilityLabel(choices.tooltip)
    }

    /// The background the body shows as the core answered it (its own key), else what was asked for.
    private var shownKey: String { model.bodies[card.id]?.shown?.background ?? current }
}

/// The address under the pointer, drawn as Safari's status bubble at the window's lower left.
struct HoverBubble: View {
    let address: String

    var body: some View {
        Text(address)
            .font(.caption)
            .lineLimit(1)
            .truncationMode(.middle)
            .padding(.horizontal, 8).padding(.vertical, 3)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 6))
            .overlay(RoundedRectangle(cornerRadius: 6).stroke(.separator))
            .padding(8)
            .frame(maxWidth: 520, alignment: .leading)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// What the last tool said, one line at the foot with an Undo where the core has one.
struct FootLine: View {
    let foot: ConversationModel.Foot
    let dismiss: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Text(foot.words)
            if let (title, act) = foot.undo {
                Button(title) {
                    act()
                    dismiss()
                }
                .buttonStyle(.link)
            }
        }
        .padding(.horizontal, 12).padding(.vertical, 6)
        .background(.regularMaterial, in: Capsule())
        .overlay(Capsule().stroke(.separator))
        .padding(10)
        .accessibilityElement(children: .combine)
    }
}
#endif

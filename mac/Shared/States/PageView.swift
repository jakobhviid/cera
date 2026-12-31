// Empty, loading, offline and error states (docs/design/mac.md, 3.9): a page of the core's (or of cera-client's while
// there is no core) drawn in a window's place, the one notice over its content, and the connection's states around
// it. The words and the offers are the Rust's; the symbol for each kind of page and the look are the Mac's.
#if !CERA_CORE
import CeraClientBridge
import SwiftUI

/// The system's symbol for a kind of page or notice (`Page::kind`).
func symbol(of kind: String?) -> String {
    switch kind {
    case "sign-in": "person.crop.circle.badge.plus"
    case "signed-out": "key"
    case "waiting": "hourglass"
    case "ended": "clock.badge.xmark"
    case "already": "person.crop.circle.badge.checkmark"
    case "held", "stopped": "exclamationmark.triangle"
    case "keychain": "lock"
    case "move": "folder.badge.questionmark"
    case "offline": "icloud.slash"
    case "proton-waiting": "clock"
    case "unavailable": "exclamationmark.icloud"
    case "version-refused": "arrow.down.app"
    case "auto-reply": "arrowshape.turn.up.left"
    case "update": "arrow.down.circle"
    default: "info.circle"
    }
}

/// A page in a window's place: `ContentUnavailableView`, its offers under it.
struct PageView: View {
    let page: Page

    var body: some View {
        ContentUnavailableView {
            Label(page.title ?? page.words, systemImage: symbol(of: page.kind))
        } description: {
            if page.title != nil { Text(page.words) }
        } actions: {
            OffersView(offers: page.offers)
        }
    }
}

/// A page's offers as buttons: the suggested one the default, a destructive one so marked.
struct OffersView: View {
    let offers: [Offer]

    var body: some View {
        HStack {
            ForEach(Array(offers.enumerated()), id: \.offset) { _, offer in
                let button = Button(offer.title, role: offer.destructive ? .destructive : nil) {
                    ClientModel.shared.choose(offer)
                }
                if offer.suggested {
                    button.buttonStyle(.borderedProminent).keyboardShortcut(.defaultAction)
                } else {
                    button
                }
            }
        }
    }
}

/// The window's one notice, over its content (DESIGN.md, "States", "One banner, said once").
struct NoticeLine: View {
    let page: Page

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: symbol(of: page.kind)).foregroundStyle(.secondary)
            Text(page.words).frame(maxWidth: .infinity, alignment: .leading)
            ForEach(Array(page.offers.enumerated()), id: \.offset) { _, offer in
                Button(offer.title) { ClientModel.shared.choose(offer) }.controlSize(.small)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(.bar)
        .accessibilityElement(children: .combine)
    }
}

/// Words beside a small spinner, centred: Starting Cera…, and Cera restarting for an update.
struct Waiting: View {
    let words: String

    var body: some View {
        HStack(spacing: 8) {
            ProgressView().controlSize(.small)
            Text(words).foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// A window's content while the core serves it, and the connection's states in its place (mac-process-model.md, 5):
/// Starting Cera… until the core answers, Reconnecting… over what was last drawn, the core's page while it holds,
/// cera-client's where the core did not start or would not talk, and Move to Applications.
struct Connected<Content: View>: View {
    let model: ClientModel
    @ViewBuilder var content: Content

    var body: some View {
        switch model.connection {
        case nil: Waiting(words: "")
        case .starting(let words): Waiting(words: words)
        case .restarting(let words): Waiting(words: words)
        case .connected:
            content
        case .reconnecting(let words):
            content
                .disabled(true)
                .overlay(alignment: .top) {
                    HStack(spacing: 8) {
                        ProgressView().controlSize(.small)
                        Text(words)
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(.regularMaterial, in: Capsule())
                    .padding(.top, 8)
                }
        case .holding(let page), .stopped(let page), .moving(let page):
            PageView(page: page)
        }
    }
}

extension View {
    /// While this shows, an event or a contact is being edited in the app: a restart for an update waits until it is
    /// closed (`ClientModel.editor`, the core's `update_restart`).
    func editingHoldsRestart(_ holds: Bool = true) -> some View {
        onAppear { if holds { ClientModel.shared.editor(open: true) } }
            .onDisappear { if holds { ClientModel.shared.editor(open: false) } }
    }
}

#endif

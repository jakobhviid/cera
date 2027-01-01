// The states a pane shows (DESIGN.md, "States"; docs/design/mac.md, 3.9; docs/design/mac-revamp.md, "States"; HIG,
// Loading): show what is there at once, say what is awaited, never block. Empty panes, a pane waiting for its first
// rows, one item that failed, and a notice in a list's first section. Every word and offer is the core's; the symbol for
// each kind and the look are the Mac's. For FM1 (Mail) and FM2 (Calendar, Contacts) to use in their windows.
#if !CERA_CORE
import CeraClientBridge
import SwiftUI

/// An empty pane: the system's `ContentUnavailableView` with the core's title ("No Mail", "No Message Selected"), its
/// words under it (the mailbox's counts) and its offers ("Search All Mailboxes", "New Contact…").
struct EmptyState: View {
    let title: String
    let symbol: String
    var words: String?
    var offers: [Offer] = []

    var body: some View {
        ContentUnavailableView {
            Label(title, systemImage: symbol)
        } description: {
            if let words, !words.isEmpty { Text(words) }
        } actions: {
            if !offers.isEmpty { OffersView(offers: offers) }
        }
    }
}

/// A pane waiting for its first rows, with nothing of them on this computer yet: a small spinner and the core's words,
/// centred, shown only after a moment, so an answer from the store never flashes one. Never a full-window spinner or
/// rows that pretend to be content.
struct LoadingState: View {
    var words = ""
    @State private var shown = false

    var body: some View {
        ZStack {
            if shown { Waiting(words: words) }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task {
            try? await Task.sleep(for: .milliseconds(300))
            shown = true
        }
        .accessibilityElement(children: .combine)
    }
}

/// The foot of a list while more rows load as it is scrolled.
struct LoadingRow: View {
    var words = ""

    var body: some View {
        HStack(spacing: 6) {
            Spacer()
            ProgressView().controlSize(.small)
            if !words.isEmpty { Text(words).foregroundStyle(.secondary) }
            Spacer()
        }
        .padding(.vertical, 6)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(words)
    }
}

/// One item that failed, in its row or its popover: the core's reason, and beside it what may be done (Retry, Edit,
/// Delete; Try Again, Undo Change), the core's offers or the window's acts with the core's words.
struct FailedLine: View {
    let words: String
    let acts: [(title: String, destructive: Bool, act: () -> Void)]

    init(words: String, offers: [Offer]) {
        self.words = words
        acts = offers.map { offer in (offer.title, offer.destructive, { ClientModel.shared.choose(offer) }) }
    }

    init(words: String, acts: [(title: String, destructive: Bool, act: () -> Void)]) {
        self.words = words
        self.acts = acts
    }

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.circle").foregroundStyle(.secondary).accessibilityHidden(true)
            Text(words).font(.subheadline).frame(maxWidth: .infinity, alignment: .leading)
            ForEach(Array(acts.enumerated()), id: \.offset) { _, act in
                Button(act.title, role: act.destructive ? .destructive : nil, action: act.act).controlSize(.small)
            }
        }
        .accessibilityElement(children: .contain)
    }
}

/// A notice as a row in a list's first section, as Mail shows its tips: the symbol of its kind, one line and its small
/// buttons. The request guard's "Proton asked Cera to wait. Trying again at 14:05" is one with no button; every word is
/// the core's (`cera_core::states`), never repeated attempts in the person's face.
struct ListNotice: View {
    let kind: String?
    let words: String
    var offers: [Offer] = []
    /// The window's own acts with the core's words (Contacts' "Only in Work": Bring In, Delete…), off while `actsOff`
    /// (nothing chosen for them).
    var acts: [(title: String, destructive: Bool, act: () -> Void)] = []
    var actsOff = false

    init(kind: String?, words: String, offers: [Offer] = []) {
        self.kind = kind
        self.words = words
        self.offers = offers
    }

    init(kind: String?, words: String, acts: [(title: String, destructive: Bool, act: () -> Void)], actsOff: Bool = false) {
        self.kind = kind
        self.words = words
        self.acts = acts
        self.actsOff = actsOff
    }

    init(page: Page) {
        self.init(kind: page.kind, words: page.words, offers: page.offers)
    }

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: symbol(of: kind)).foregroundStyle(.secondary).accessibilityHidden(true)
            Text(words).font(.subheadline).frame(maxWidth: .infinity, alignment: .leading)
            ForEach(Array(offers.enumerated()), id: \.offset) { _, offer in
                Button(offer.title) { ClientModel.shared.choose(offer) }.controlSize(.small)
            }
            ForEach(Array(acts.enumerated()), id: \.offset) { _, act in
                Button(act.title, role: act.destructive ? .destructive : nil, action: act.act).controlSize(.small).disabled(actsOff)
            }
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: acts.isEmpty ? .combine : .contain)
    }
}
#endif

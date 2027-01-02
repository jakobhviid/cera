// The conversation as the core says it (View::Conversation; docs/design/mac.md, 3.1, "The conversation"): one page the
// width of the pane that scrolls as one, as Apple Mail's (D-0156, M3), a body no wider than the core's column at the
// person's text size, its notes (loading, failed with Try Again,
// deleted elsewhere with the way out, the messages left out where it is read), the row that opens the folded unread,
// and each message with a rule under it: its head, the notices above its body each one line with its button, the
// body, the quote's button and the files. Every word, button and order is the core's; a click on a head opens or
// folds its message.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import QuickLook
import SwiftUI

struct ConversationView: View {
    let model: ConversationModel
    @Environment(\.controlActiveState) private var active

    var body: some View {
        ScrollView {
            let reply = Composers.shared.inlineReply(for: model.replyKey)
            let top = ClientModel.shared.switchOn("newest-first") ?? true
            // The widest a body grows at the person's text size, the core's sum (GNOME's clamp).
            let column = CGFloat(messageColumnWidth(percentage: Int32(model.zoom)).widest)
            VStack(alignment: .leading, spacing: 0) {
                // The inline reply is at the newest end: above the messages, or at the foot with the oldest first.
                if let reply, top { InlineReply(model: reply).id(reply.key.token).padding(14) }
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(shown(model.listed, hiding: reply), id: \.key) { row in
                        switch row.kind {
                        case "message": if let card = row.message { MessageCardView(model: model, card: card, column: column) }
                        case "more": MoreUnreadRow(model: model, row: row)
                        case "loading": ProgressView().frame(maxWidth: .infinity).padding(40)
                        default: ConversationNote(model: model, row: row)
                        }
                    }
                }
                if let reply, !top { InlineReply(model: reply).id(reply.key.token).padding(14) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .overlay(alignment: .bottomLeading) {
            if let address = model.hover { HoverBubble(address: address) }
        }
        .overlay(alignment: .bottom) {
            if let foot = model.foot { FootLine(foot: foot) { model.foot = nil }.id(foot.id) }
        }
        .quickLookPreview(Binding(get: { model.preview }, set: { model.preview = $0 }))
        .background(WindowSeen { model.window(seen: $0) })
        .onChange(of: active, initial: true) { _, now in front(now == .key) }
        .onDisappear { front(false) }
        .accessibilityLabel(model.head?.title ?? "")
    }

    /// The rows, without the message that is the inline reply's own draft (the card shows it, not a second message).
    private func shown(_ rows: [ReadingRow], hiding reply: ComposerModel?) -> [ReadingRow] {
        guard let draft = reply?.state?.draft else { return rows }
        return rows.filter { !($0.message?.draft == true && $0.message?.id == draft) }
    }

    /// The conversation in the key window is the one in front: new mail in it does not notify.
    private func front(_ inFront: Bool) {
        guard let client = ClientModel.shared.client else { return }
        if inFront {
            ConversationModel.front = model
            client.front(conversation: model.key)
        } else if ConversationModel.inFront == model.key {
            client.front(conversation: nil)
        }
        if !inFront, ConversationModel.front === model { ConversationModel.front = nil }
        if inFront { ConversationModel.inFront = model.key } else if ConversationModel.inFront == model.key {
            ConversationModel.inFront = nil
        }
    }
}

/// Tells whether the window this view is in shows on the screen: not hidden, minimised or covered.
private struct WindowSeen: NSViewRepresentable {
    let changed: (Bool) -> Void

    func makeNSView(context: Context) -> NSView { Watcher(changed) }
    func updateNSView(_ view: NSView, context: Context) {}

    final class Watcher: NSView {
        private let changed: (Bool) -> Void
        nonisolated(unsafe) private var observer: NSObjectProtocol?

        init(_ changed: @escaping (Bool) -> Void) {
            self.changed = changed
            super.init(frame: .zero)
        }

        required init?(coder: NSCoder) { nil }

        override func viewDidMoveToWindow() {
            observer.map(NotificationCenter.default.removeObserver)
            observer = nil
            guard let window else {
                changed(false)
                return
            }
            changed(window.occlusionState.contains(.visible))
            observer = NotificationCenter.default.addObserver(
                forName: NSWindow.didChangeOcclusionStateNotification, object: window, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated {
                    guard let self, let window = self.window else { return }
                    self.changed(window.occlusionState.contains(.visible))
                }
            }
        }

        deinit { observer.map(NotificationCenter.default.removeObserver) }
    }
}

extension ConversationModel {
    /// The conversation last said to be in front, so a window going behind clears only its own.
    @MainActor static var inFront: String?
}

/// A note: its title, its words and its buttons, the core's.
private struct ConversationNote: View {
    let model: ConversationModel
    let row: ReadingRow

    var body: some View {
        let page = row.kind == "failed" || (row.kind == "gone" && row.title != nil)
        VStack(alignment: page ? .center : .leading, spacing: 8) {
            if let title = row.title { Text(title).font(page ? .title2 : .headline) }
            if let words = row.words { Text(words).foregroundStyle(.secondary) }
            HStack {
                ForEach(row.offers, id: \.title) { offer in
                    Button(offer.title) { model.choose(offer, of: row) }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: page ? .center : .leading)
        .padding(page ? 40 : 8)
        .accessibilityElement(children: .contain)
    }
}

/// "25 more unread messages": opens the folded unread.
private struct MoreUnreadRow: View {
    let model: ConversationModel
    let row: ReadingRow

    var body: some View {
        ForEach(row.offers, id: \.title) { offer in
            Button { model.choose(offer, of: row) } label: {
                Text(offer.title).frame(maxWidth: .infinity)
            }
            .buttonStyle(.bordered)
            .accessibilityHint(row.spoken ?? "")
        }
    }
}

/// A message as Apple Mail draws it: on the window's own ground, the width of the pane, its head, a rule, its body while
/// open, and a rule under it to the next (D-0156, M3). The account's tint, where several accounts show, is a bar 3 wide
/// at its head's leading edge, as GNOME's, and colours no text (DESIGN.md, "Accounts").
private struct MessageCardView: View {
    let model: ConversationModel
    let card: MessageCard
    /// The widest the body's column grows (the core's `message_column_width`); the head and the rules take the pane.
    let column: CGFloat
    @State private var height: CGFloat = 60
    /// The pointer is over the card: its head's tools show.
    @State private var hovering = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            MessageHead(model: model, card: card, tools: hovering || model.focus == card.id)
                .overlay(alignment: .leading) {
                    if let tint = card.tint.flatMap(Color.init(hex:)) {
                        Rectangle().fill(tint).frame(width: 3).offset(x: -20).accessibilityHidden(true)
                    }
                }
            if model.open.contains(card.id) {
                Divider()
                VStack(alignment: .leading, spacing: 10) {
                    if let invitation = model.invitations[card.id] {
                        InvitationView(model: model, account: card.account, shown: invitation)
                    }
                    if let body = model.bodies[card.id] {
                        if let failed = body.failed {
                            HStack {
                                Text(failed.words).foregroundStyle(.secondary)
                                if failed.retry {
                                    Button(card.tryAgain) { model.load(card.id, showing: body.showing) }
                                }
                            }
                        } else if let shown = body.shown {
                            Notices(model: model, card: card, lines: shown.lines)
                            ConversationBody(model: model, card: card, body: body, height: $height)
                                .frame(height: height)
                            if let quote = shown.quote {
                                Button(quote.title) { model.choose(quote, on: card) }.buttonStyle(.link)
                            }
                            if !shown.files.isEmpty { FilesStrip(model: model, card: card, shown: shown) }
                        } else {
                            ProgressView().controlSize(.small).frame(maxWidth: .infinity, minHeight: 40)
                        }
                    }
                }
                .frame(maxWidth: column, alignment: .leading)
            }
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 14)
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .overlay(alignment: .bottom) { Divider() }
    }
}

/// A head: the sender's picture and name, the address, the recipients and the time, the account's label where
/// several show; its own answers and its menu. A click on it opens or folds the card.
private struct MessageHead: View {
    let model: ConversationModel
    let card: MessageCard
    /// The pointer is over the card or it holds the focus: its answers, its background switcher and its menu show;
    /// otherwise they are hidden by their opacity, so nothing moves and VoiceOver still reads them.
    var tools = true

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Initials(letters: card.initials)
            // Apple Mail's head: the sender, bold, over the subject, over the recipients in the dim colour; the account's
            // label and the time at the trailing end of the first line.
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    if card.unread { Circle().fill(Color.accentColor).frame(width: 7, height: 7).accessibilityHidden(true) }
                    // The sender's name opens their person popover (mac/Shared/Person/).
                    if let from = card.people.first(where: { $0.role == "from" }) {
                        PersonName(name: from.name, address: from.address, account: card.account) {
                            HStack(spacing: 6) {
                                Text(card.sender).font(.headline)
                                if let address = card.address { Text(address).foregroundStyle(.secondary).lineLimit(1) }
                            }
                        }
                    } else {
                        Text(card.sender).font(.headline)
                        if let address = card.address { Text(address).foregroundStyle(.secondary).lineLimit(1) }
                    }
                    Spacer(minLength: 8)
                    if card.starred { Image(systemName: "star.fill").foregroundStyle(.yellow).accessibilityHidden(true) }
                    if let label = card.accountLabel { Text(label).font(.callout).foregroundStyle(.secondary).lineLimit(1) }
                    Text(card.time).font(.callout).foregroundStyle(.secondary).monospacedDigit()
                }
                Text(card.subject).lineLimit(2)
                if !card.recipients.isEmpty {
                    // Each recipient's popover, chosen by name from the line.
                    let recipients = card.people.filter { $0.role != "from" }
                    if recipients.isEmpty {
                        Text(card.recipients).font(.callout).foregroundStyle(.secondary)
                    } else {
                        PeopleMenu(line: card.recipients, people: recipients, account: card.account)
                    }
                }
            }
            .contentShape(Rectangle())
            .onTapGesture {
                model.focus = card.id
                model.toggle(card.id)
            }
            // The message out to another app as an `.eml`, to a composer as an attachment (ConversationDrags.swift).
            .onDrag { model.headProvider(card) }
            HeadMarks(model: model, card: card)
            HStack(alignment: .top, spacing: 4) {
                HeadBackground(model: model, card: card)
                Answers(model: model, card: card)
                headMenu
            }
            .opacity(tools ? 1 : 0)
            .animation(NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? nil : .easeOut(duration: 0.12), value: tools)
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(card.spoken)
        .accessibilityAddTraits(.isButton)
    }

    /// The message's own menu, the core's: Print, Save as File, Show Original and the rest.
    private var headMenu: some View {
        Menu {
            ForEach(Array(card.menu.enumerated()), id: \.offset) { _, item in
                if item.separator {
                    Divider()
                } else {
                    Button(item.title) { model.choose(item, on: card) }.disabled(!item.served)
                }
            }
        } label: {
            Image(systemName: "ellipsis")
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .accessibilityLabel(card.subject)
    }
}

/// A message's own Reply, Reply All and Forward, each opening a composer on it; Reply All saying why where no one
/// else is on it.
private struct Answers: View {
    let model: ConversationModel
    let card: MessageCard

    var body: some View {
        HStack(spacing: 2) {
            ForEach(card.answers, id: \.title) { item in
                let all = item.command == "reply-all"
                Button { model.choose(item, on: card) } label: { Image(systemName: Self.symbol(item.command)) }
                    .buttonStyle(.borderless)
                    .disabled(!item.served || (all && card.replyAllOff != nil))
                    .help(all ? card.replyAllOff ?? item.title : item.title)
                    .accessibilityLabel(item.title)
            }
        }
    }

    private static func symbol(_ command: String?) -> String {
        switch command {
        case "reply": "arrowshape.turn.up.left"
        case "reply-all": "arrowshape.turn.up.left.2"
        default: "arrowshape.turn.up.right"
        }
    }
}

/// The notices above a body, each one line with its buttons (never a banner).
private struct Notices: View {
    let model: ConversationModel
    let card: MessageCard
    let lines: [NoticeShown]

    var body: some View {
        ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
            HStack(spacing: 8) {
                Image(systemName: "info.circle").foregroundStyle(.secondary).accessibilityHidden(true)
                Text(line.words).font(.callout)
                Spacer(minLength: 0)
                ForEach(line.offers, id: \.title) { offer in
                    Button(offer.title) { model.choose(offer, on: card) }.controlSize(.small)
                }
            }
            .accessibilityElement(children: .contain)
        }
    }
}

/// The files of a message, a card each: a click or Space is Quick Look, its menu Open and Save; Save All… for several.
private struct FilesStrip: View {
    let model: ConversationModel
    let card: MessageCard
    let shown: BodyShown

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                if let title = shown.filesTitle { Text(title).font(.callout).foregroundStyle(.secondary) }
                Spacer()
                if let saveAll = shown.saveAll { Button(saveAll) { model.saveAll(card, shown.files) }.controlSize(.small) }
            }
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    ForEach(shown.files, id: \.id) { file in
                        Button { model.look(at: card, file) } label: {
                            HStack(spacing: 6) {
                                Image(nsImage: model.thumbnails["\(card.id)-\(file.id)"]
                                    ?? NSWorkspace.shared.icon(for: .init(mimeType: file.mime) ?? .data))
                                    .resizable().scaledToFit().frame(width: 28, height: 28)
                                    .clipShape(RoundedRectangle(cornerRadius: 3))
                                VStack(alignment: .leading) {
                                    Text(file.name).lineLimit(1)
                                    Text(file.size).font(.caption).foregroundStyle(.secondary)
                                }
                            }
                            .padding(6)
                            .background(.background, in: RoundedRectangle(cornerRadius: 6))
                        }
                        .buttonStyle(.plain)
                        .focusable()
                        // Space on a selected card is Quick Look, as in Apple Mail.
                        .onKeyPress(.space) { model.look(at: card, file); return .handled }
                        .onDrag { model.fileProvider(card, file) }
                        .help(file.tooltip)
                        .accessibilityLabel(file.spoken)
                        .contextMenu {
                            Button(file.open) { model.openFile(card, file) }
                            Button(file.save) { model.save(card, file) }
                        }
                    }
                }
            }
        }
    }
}

/// The sender's initials in a circle.
private struct Initials: View {
    let letters: String

    var body: some View {
        Text(letters)
            .font(.title3.weight(.medium))
            .frame(width: 40, height: 40)
            .background(Color.accentColor.opacity(0.18), in: Circle())
            .accessibilityHidden(true)
    }
}
#endif

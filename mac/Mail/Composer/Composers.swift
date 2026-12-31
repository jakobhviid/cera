// Cera Mail's composers (docs/design/mac.md, 3.2): a window each, opened on a new message, a reply or a draft, its
// session in the core process (`cera_core::remote::composer`), which holds the draft and says every word of it. This
// file keeps the windows' models by their key, opens a window for a route the core carries (New Message, Reply, a
// draft taken back by Undo), and shows at the foot of every Mail window's sidebar what is on its way, with Undo.
#if CERA_MAIL
import CeraClientBridge
import SwiftUI

/// What a composer window opens on, and its own token, so two New Message windows are two windows.
struct ComposerKey: Codable, Hashable {
    enum How: Codable, Hashable {
        /// A new message, from `account` where one is named (Email Attendees… writes from the event's account).
        case new(to: [String], subject: String, account: String? = nil)
        /// A `mailto:` link opened from outside, as the system gave it: the core reads it.
        case link(String)
        case reply(account: String, id: UInt64, how: String)
        case draft(account: String, id: UInt64)
    }

    var token = UUID()
    let how: How

    /// A forward, whose fields start open at To.
    var forward: Bool {
        if case .reply(_, _, let how) = how { how == "forward" } else { false }
    }

    var opening: ComposerOpening {
        switch how {
        case .new(let to, let subject, let account): .new(account: account, to: to, subject: subject)
        case .link(let link): .link(link: link)
        case .reply(let account, let id, let how): .reply(account: account, id: id, how: how)
        case .draft(let account, let id): .draft(account: account, id: id)
        }
    }
}

@MainActor
@Observable
final class Composers {
    static let shared = Composers()

    /// What is on its way and the drafts just discarded or kept, as the core last said them, newest last.
    private(set) var flights: [Flight] = []
    /// Opens a composer window: SwiftUI's `openWindow(id:value:)`, given by the Mail window.
    var openWindow: ((ComposerKey) -> Void)?
    private(set) var models: [UUID: ComposerModel] = [:]
    /// The tokens whose composer is gone.
    private var finished: Set<UUID> = []
    private var listening = false
    /// The inline replies being written, by their conversation's identity (`ConversationModel.identity`): one each,
    /// kept while another conversation shows.
    private(set) var replies: [String: UUID] = [:]
    /// The draft the reading pane is on under Drafts, and the composer the pane has for it once the selection has
    /// rested on it.
    private(set) var paneTarget: PaneDraft?
    private(set) var pane: ComposerModel?
    private var settling: Task<Void, Never>?

    /// Every Mail window's foot follows the flights from the first window on.
    func follow() {
        guard !listening, let client = ClientModel.shared.client else { return }
        listening = true
        client.listenFlights(listener: FlightsHeard())
    }

    /// A composer window for `how`.
    func open(_ how: ComposerKey.How) {
        ClientModel.shared.note("a composer opens")
        openWindow?(ComposerKey(how: how))
    }

    /// A route the core carried that opens a composer; false for any other.
    func take(_ route: Route) -> Bool {
        switch route {
        case .newMessage: open(.new(to: [], subject: ""))
        case .newMessageTo(let account, let to, let subject): open(.new(to: to, subject: subject, account: account))
        case .reply(let account, let id): open(.reply(account: account, id: id, how: "reply"))
        case .openDraft(let account, let id): openDraft(account: account, id: id)
        default: return false
        }
        return true
    }

    // MARK: Inline replies

    /// Reply, Reply All or Forward to the message `id`, in the conversation `conversation` of the Mail window: its
    /// inline reply, begun, or the one already begun taking the focus (one reply per conversation); in a window of its
    /// own where Reply in a New Window is on (the core's `reply_in_window`) or the conversation is a window's.
    func reply(_ how: String, account: String, id: UInt64, in conversation: ConversationModel) {
        if conversation.viewer || ClientModel.shared.switchOn("reply-in-window") == true {
            open(.reply(account: account, id: id, how: how))
            return
        }
        if let kept = inlineReply(for: conversation.identity) {
            kept.focus()
            return
        }
        ClientModel.shared.note("an inline reply opens")
        let key = ComposerKey(how: .reply(account: account, id: id, how: how))
        let model = ComposerModel(key: key, host: .inline(conversation: conversation.identity))
        models[key.token] = model
        replies[conversation.identity] = key.token
        model.open()
        model.focus()
    }

    /// The inline reply being written in the conversation `identity`, if there is one.
    func inlineReply(for identity: String) -> ComposerModel? {
        replies[identity].flatMap { models[$0] }
    }

    // MARK: Drafts

    /// The draft `id` of `account`, for writing: the composer that has it already comes forward (a window raised, a
    /// reply focused, the pane's moved to a window), never a second one.
    func openDraft(account: String, id: UInt64) {
        guard let model = writing(account, id) else {
            open(.draft(account: account, id: id))
            return
        }
        if model === pane {
            model.popOut()
        } else if model.host == .window {
            openWindow?(model.key)
        } else {
            model.focus()
        }
    }

    /// The composer writing the draft `id` of `account`: a window's, an inline reply's, the pane's.
    func writing(_ account: String, _ id: UInt64) -> ComposerModel? {
        models.values.first { model in
            if case .draft(let held, let draft) = model.key.how, held == account, draft == id { return true }
            return model.state?.account == account && model.state?.draft == id
        }
    }

    /// What the pane under Drafts is on: nothing, or the draft that a row selected is; the composer opens once the
    /// selection has rested on it, and takes no focus from the list.
    struct PaneDraft: Equatable {
        let account: String
        let id: UInt64
    }

    func pane(on draft: PaneDraft?) {
        guard draft != paneTarget else { return }
        paneTarget = draft
        leavePane()
        settle()
    }

    private func settle() {
        settling?.cancel()
        guard let target = paneTarget, pane == nil, writing(target.account, target.id) == nil else { return }
        settling = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(350))
            guard !Task.isCancelled, let self, paneTarget == target, pane == nil,
                  writing(target.account, target.id) == nil else { return }
            let key = ComposerKey(how: .draft(account: target.account, id: target.id))
            let model = ComposerModel(key: key, host: .pane)
            models[key.token] = model
            pane = model
            model.open()
        }
    }

    /// The draft in the pane left (another row, nothing selected): saved if it changed, with nothing said.
    private func leavePane() {
        guard let model = pane else { return }
        pane = nil
        model.closed(quiet: true)
    }

    /// Every composer in a card closed, the Mail window going: their drafts kept.
    func closeCards() {
        settling?.cancel()
        paneTarget = nil
        leavePane()
        for model in models.values where model.host != .window { model.closed() }
        replies = [:]
    }

    // MARK: Pop Out and going

    /// A card's composer moved to a window of its own, everything in it kept: the window shows the same model, and
    /// the session is not opened again.
    func popOut(_ model: ComposerModel) {
        if pane === model { pane = nil }
        replies = replies.filter { $0.value != model.key.token }
        model.movedToWindow()
        ClientModel.shared.note("a composer popped out")
        openWindow?(model.key)
    }

    /// A card's composer is gone (sent, scheduled, discarded, or it would not open).
    func hostedGone(_ model: ComposerModel) {
        gone(model.key.token)
    }

    func model(for key: ComposerKey) -> ComposerModel {
        if let model = models[key.token] { return model }
        let model = ComposerModel(key: key)
        // A window redrawn as it closes asks again: it gets a dead model, which is not kept (it would stand for a
        // draft that is written no longer).
        if finished.contains(key.token) {
            model.retire()
            return model
        }
        models[key.token] = model
        return model
    }

    func model(_ token: UUID) -> ComposerModel? { models[token] }

    func gone(_ token: UUID) {
        let was = models[token]
        models[token] = nil
        finished.insert(token)
        replies = replies.filter { $0.value != token }
        if pane?.key.token == token { pane = nil }
        // A draft written in a window and closed: the pane under Drafts shows it again.
        if was?.host == .window { settle() }
    }

    /// The commands of the menus a composer does (New Message; Reply, Reply All and Forward on a message selected in
    /// the list, or on the newest message of the conversation shown): on, where the selection says.
    private static let composing = ["new-message", "reply", "reply-all", "forward"]

    func stands(_ item: MenuItem) -> (shown: Bool, enabled: Bool)? {
        guard let command = item.command, Self.composing.contains(command) else { return nil }
        if command == "new-message" { return (true, ClientModel.shared.client != nil) }
        return (true, replying(command) != nil)
    }

    func choose(_ command: String) -> Bool {
        guard Self.composing.contains(command) else { return false }
        if command == "new-message" {
            open(.new(to: [], subject: ""))
            return true
        }
        guard let answered = replying(command) else { return false }
        if let shown = MailModel.shared.conversation {
            reply(command, account: answered.account, id: answered.id, in: shown)
        } else {
            open(.reply(account: answered.account, id: answered.id, how: command))
        }
        return true
    }

    /// The message that `command` answers, where the core says it is on for the one row selected: that message's row,
    /// or the newest message of the conversation shown for it (as GNOME's header bar's Reply).
    private func replying(_ command: String) -> (account: String, id: UInt64)? {
        let mail = MailModel.shared
        guard mail.selection?.on.contains(command) == true, mail.selected.count == 1,
              let line = mail.messages.first(where: { $0.key == mail.selected[0] }) else { return nil }
        guard line.conversation else { return (line.account, line.id) }
        guard let shown = mail.conversation, shown.key == line.key, shown.answers(command),
              let target = shown.replyTarget else { return nil }
        return (target.account, target.id)
    }

    /// The newest flight's Undo, for ⌘Z in the Mail window.
    var undoable: Flight? { flights.last(where: { $0.offers.contains(where: { $0.act == "undo" }) }) }

    fileprivate func told(_ flights: [Flight]) { self.flights = flights }

    /// An offer of a flight: Undo, Open Draft, Retry, Dismiss, each the core's.
    func act(_ flight: Flight, _ act: String) {
        guard let client = ClientModel.shared.client else { return }
        ClientModel.shared.note("asked: \(act) on a message on its way")
        Task {
            if case .refused(let words) = await client.composer(request: .flight(key: flight.key, act: act)) {
                ClientModel.shared.note("\(act): \(words)")
                ClientModel.shared.say(words)
            }
        }
    }
}

private final class FlightsHeard: FlightsListener {
    func flights(flights: [Flight]) { onMain { Composers.shared.told(flights) } }
}

/// The reading pane under Drafts for the draft selected (docs/design/mac.md, 3.2): written in the inline reply's card
/// where it is, once the selection has rested on it; where another composer has it already (a window of its own, an
/// inline reply), the core's page says so, with the way to the window.
struct PaneDraftView: View {
    let draft: Composers.PaneDraft
    @State private var composers = Composers.shared

    var body: some View {
        if let pane = composers.pane {
            ScrollView { InlineReply(model: pane).padding(14) }
        } else if let writing = composers.writing(draft.account, draft.id) {
            let inReply = writing.host != .window && writing.host != .pane
            let page = ClientModel.shared.pages[inReply ? "draft-in-reply" : "draft-in-window"]
            VStack(spacing: 10) {
                Image(systemName: "square.and.pencil").font(.largeTitle).foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                if let subject = writing.state?.title { Text(subject).font(.title3) }
                Text(page?.words ?? "").foregroundStyle(.secondary)
                ForEach(page?.offers ?? [], id: \.title) { offer in
                    Button(offer.title) { composers.openDraft(account: draft.account, id: draft.id) }
                        .buttonStyle(.borderedProminent)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .accessibilityElement(children: .contain)
        } else {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

/// Opens composer windows from the window it is on (SwiftUI gives `openWindow` to views only).
struct ComposerOpener: ViewModifier {
    @Environment(\.openWindow) private var openWindow

    func body(content: Content) -> some View {
        content.onAppear {
            let open = openWindow
            Composers.shared.openWindow = { open(id: "composer", value: $0) }
            Composers.shared.follow()
            // A `mailto:` link opened with this app: a composer filled in by the core's reading of it, for the person
            // to send or throw away. One a launch, as GNOME's: the first.
            Outside.shared.handler = { urls in
                guard let link = urls.first(where: { $0.scheme?.lowercased() == "mailto" }) else { return }
                Composers.shared.open(.link(link.absoluteString))
            }
        }
    }
}

extension View {
    func composerOpener() -> some View { modifier(ComposerOpener()) }
}

/// The foot of a Mail window's sidebar: each message on its way, scheduled, not sent, and each draft just discarded
/// or kept, in the core's words, with its offers; ⌘Z takes the newest Undo.
struct FlightsFoot: View {
    @State private var composers = Composers.shared

    var body: some View {
        if !composers.flights.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                ForEach(composers.flights, id: \.key) { flight in
                    HStack(spacing: 6) {
                        if flight.problem {
                            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                                .accessibilityHidden(true)
                        }
                        Text(flight.words).lineLimit(2).font(.callout)
                        Spacer(minLength: 4)
                        ForEach(flight.offers, id: \.act) { offer in
                            let button = Button(offer.title) { composers.act(flight, offer.act) }
                                .buttonStyle(.link)
                            if offer.act == "undo", composers.undoable?.key == flight.key {
                                button.keyboardShortcut("z", modifiers: .command)
                            } else {
                                button
                            }
                        }
                    }
                    .accessibilityElement(children: .contain)
                }
            }
            .padding(10)
            .background(.bar)
        }
    }
}
#endif

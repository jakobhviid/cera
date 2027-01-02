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
        /// What another app shared (the Share menu, Services): the core makes the message of it
        /// (`cera_core::outside::share`); nothing is sent.
        case share(title: String, text: String, link: String)
    }

    var token = UUID()
    let how: How

    /// A forward, whose fields start open at To.
    var forward: Bool {
        if case .reply(_, _, let how) = how { how == "forward" || how == "forward-as-attachment" } else { false }
    }

    var opening: ComposerOpening {
        switch how {
        case .new(let to, let subject, let account): .new(account: account, to: to, subject: subject)
        case .link(let link): .link(link: link)
        case .reply(let account, let id, let how): .reply(account: account, id: id, how: how)
        case .draft(let account, let id): .draft(account: account, id: id)
        case .share(let title, let text, let link): .share(title: title, text: text, link: link)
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
    /// The inline replies being written, by their window and conversation (`ConversationModel.replyKey`): one each,
    /// kept while another conversation shows.
    private(set) var replies: [String: UUID] = [:]

    /// What a Mail window's reading pane is on under Drafts: the draft, and the composer the pane has for it once the
    /// selection has rested on it. One for each window (`MailModel.home`).
    struct Pane {
        var target: PaneDraft?
        var model: ComposerModel?
        var settling: Task<Void, Never>?
    }

    private(set) var panes: [String: Pane] = [:]

    /// The composer the pane of the window `home` has.
    func pane(in home: String) -> ComposerModel? { panes[home]?.model }

    /// Every Mail window's foot follows the flights from the first window on.
    func follow() {
        guard !listening, let client = ClientModel.shared.client else { return }
        listening = true
        client.listenFlights(listener: FlightsHeard())
    }

    /// A composer window for `how`, with `files` attached once it has opened (files dropped on New Message).
    func open(_ how: ComposerKey.How, files: [URL] = []) {
        ClientModel.shared.note("a composer opens")
        let key = ComposerKey(how: how)
        if !files.isEmpty { model(for: key).waitingFiles = files }
        openWindow?(key)
        // What another app handed over (a link, the Share menu, Services), and a composer asked for while the app is
        // not the active one (Go To from anywhere, the menu bar item's New Message), opens with this app behind the one
        // in front: the new composer is put in front of it, since macOS lets no app bring itself forward there.
        switch how {
        case .link, .share: comeForward()
        default: if !NSApp.isActive { comeForward() }
        }
    }

    /// The newest composer window in front of the windows of other apps, once it exists.
    private func comeForward() {
        for delay in [0.3, 0.8] {
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) {
                let composer = NSApp.windows.last { $0.isVisible && ($0.identifier?.rawValue.hasPrefix("composer") ?? false) }
                composer?.orderFrontRegardless()
                composer?.makeKey()
            }
        }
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
        if ClientModel.shared.switchOn("reply-in-window") == true {
            open(.reply(account: account, id: id, how: how))
            return
        }
        if let kept = inlineReply(for: conversation.replyKey) {
            kept.focus()
            return
        }
        ClientModel.shared.note("an inline reply opens")
        let key = ComposerKey(how: .reply(account: account, id: id, how: how))
        let model = ComposerModel(key: key, host: .inline(conversation: conversation.replyKey))
        models[key.token] = model
        replies[conversation.replyKey] = key.token
        model.open()
        model.focus()
    }

    /// The inline reply being written in the conversation `replyKey` names (its window and its identity), if there is
    /// one.
    func inlineReply(for replyKey: String) -> ComposerModel? {
        replies[replyKey].flatMap { models[$0] }
    }

    // MARK: Drafts

    /// The draft `id` of `account`, for writing: the composer that has it already comes forward (a window raised, a
    /// reply focused, the pane's moved to a window), never a second one.
    func openDraft(account: String, id: UInt64) {
        guard let model = writing(account, id) else {
            open(.draft(account: account, id: id))
            return
        }
        if panes.values.contains(where: { $0.model === model }) {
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

    func pane(on draft: PaneDraft?, home: String) {
        guard draft != panes[home]?.target else { return }
        panes[home, default: Pane()].target = draft
        leavePane(home)
        settle(home)
    }

    private func settle(_ home: String) {
        panes[home]?.settling?.cancel()
        guard let target = panes[home]?.target, panes[home]?.model == nil, writing(target.account, target.id) == nil else {
            return
        }
        panes[home]?.settling = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(350))
            guard !Task.isCancelled, let self, panes[home]?.target == target, panes[home]?.model == nil,
                  writing(target.account, target.id) == nil else { return }
            let key = ComposerKey(how: .draft(account: target.account, id: target.id))
            let model = ComposerModel(key: key, host: .pane)
            models[key.token] = model
            panes[home]?.model = model
            model.open()
        }
    }

    /// The draft in the window `home`'s pane left (another row, nothing selected): saved if it changed, with nothing
    /// said.
    private func leavePane(_ home: String) {
        guard let model = panes[home]?.model else { return }
        panes[home]?.model = nil
        model.closed(quiet: true)
    }

    /// Every composer in a card of the window `home` closed, the window going: their drafts kept.
    func closeCards(home: String) {
        panes[home]?.settling?.cancel()
        panes[home]?.target = nil
        leavePane(home)
        panes[home] = nil
        let mine = replies.filter { $0.key.hasPrefix(home + "|") }
        for token in mine.values { models[token]?.closed() }
        replies = replies.filter { !$0.key.hasPrefix(home + "|") }
    }

    // MARK: Pop Out and going

    /// A card's composer moved to a window of its own, everything in it kept: the window shows the same model, and
    /// the session is not opened again.
    func popOut(_ model: ComposerModel) {
        for home in panes.keys where panes[home]?.model === model { panes[home]?.model = nil }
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
        for home in panes.keys where panes[home]?.model?.key.token == token { panes[home]?.model = nil }
        // A draft written in a window and closed: the pane under Drafts shows it again.
        if was?.host == .window { for home in panes.keys { settle(home) } }
    }

    /// The commands of the menus a composer does (New Message; Reply, Reply All, Forward and Forward as Attachment on
    /// a message selected in the list, or on the message of the conversation shown that the replies answer): on, where
    /// the selection says.
    private static let composing = ["new-message"] + ConversationModel.answers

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
        if let shown = MailWindows.front?.conversation {
            reply(command, account: answered.account, id: answered.id, in: shown)
        } else {
            open(.reply(account: answered.account, id: answered.id, how: command))
        }
        return true
    }

    /// The message that `command` answers, where the core says it is on for the one row selected: that message's row,
    /// or the newest message of the conversation shown for it (as GNOME's header bar's Reply).
    private func replying(_ command: String) -> (account: String, id: UInt64)? {
        guard let mail = MailWindows.front else { return nil }
        // A message the search found, opened with no row selected: the conversation says what it takes.
        if mail.selected.isEmpty, let shown = mail.conversation, shown.found {
            guard shown.selection?.on.contains(command) == true, shown.answers(command), let target = shown.replyTarget
            else { return nil }
            return (target.account, target.id)
        }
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
    /// The window whose pane it is (`MailModel.home`).
    let home: String
    @State private var composers = Composers.shared

    var body: some View {
        if let pane = composers.pane(in: home) {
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
                if let shared = urls.lazy.compactMap(ShareLink.read).first {
                    ClientModel.shared.note("a share: title \(shared.title.count), text \(shared.text.count), link \(shared.link.count) characters")
                    Composers.shared.open(.share(title: shared.title, text: shared.text, link: shared.link))
                    return
                }
                guard let link = urls.first(where: { $0.scheme?.lowercased() == "mailto" }) else { return }
                Composers.shared.open(.link(link.absoluteString))
            }
        }
    }
}

extension View {
    func composerOpener() -> some View { modifier(ComposerOpener()) }
}

/// A composer alone (`Needs.composer`, the core's word from `cera_core::one_list::needs`): the Mail window is left as
/// it was, hidden where it was not open, so only the composer comes forward (DESIGN.md, "Go To from anywhere").
extension ClientModel {
    /// Opens the composer `route` names. Once any Mail window has appeared in this run the composer opens by itself;
    /// before that (this app just opened for it) the main window the system opens at launch carries the route, and is
    /// closed again once the composer is up.
    func composerAlone(_ route: Route) {
        if Composers.shared.openWindow != nil {
            // The app that sent the route yielded its activation (`show`): the composer is the window in front.
            NSApp.activate()
            _ = Composers.shared.take(route)
            return
        }
        hideMailOnceComposerIsUp = true
        place = route
        present()
    }

    /// A composer opened for a route: the main window that was opened only for it goes again.
    func composerOpened() {
        guard hideMailOnceComposerIsUp else { return }
        hideMailOnceComposerIsUp = false
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) {
            MailWindows.primary?.window?.close()
        }
    }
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

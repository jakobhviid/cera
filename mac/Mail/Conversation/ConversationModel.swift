// One conversation read (docs/design/mac.md, 3.1, "The conversation"; DESIGN.md, "The conversation"): beside Mail's
// list, or in a window of its own. Its rows are the core's (View::Conversation, `cera_core::remote::conversation`):
// the head, the notes, the row of the folded unread and each message's card, with every word, button and order. This
// model asks the core for what a card shows (its body, pictures, files, a link's judgement), says which bodies show
// so the core marks them read, and draws nothing; a body never reaches the network (ConversationBody.swift).
#if CERA_MAIL
import AppKit
import CeraClientBridge
import Observation
import QuickLookThumbnailing

@MainActor
@Observable
final class ConversationModel {
    /// The mailbox row it reads (`MessageLine.key`): `<account>/<place>/c<id>` or `m<id>` for a message alone.
    let key: String
    /// In a window of its own (the gone page's way out is Close, not Back to the List).
    let viewer: Bool
    /// Every message shown, those left out where it is read too (the left-out line's Show Messages).
    private(set) var whole = false
    private(set) var rows: [ReadingRow] = []
    /// The messages whose bodies are open, by ID: those the core opens with it, then the person's.
    private(set) var open: Set<UInt64> = []
    /// Each open message's body as the core last gave it.
    private(set) var bodies: [UInt64: Body] = [:]
    /// The files fetched for Quick Look and Open, kept until the conversation closes.
    /// The file Quick Look shows: a copy of Cera's own in `previewFolder`, gone when the panel closes.
    var preview: URL? {
        didSet {
            if preview == nil, let folder = previewFolder {
                try? FileManager.default.removeItem(at: folder)
                previewFolder = nil
            }
        }
    }
    private var previewFolder: URL?
    /// Each message's calendar card, or the line an attendee's answer says, as the core last gave it (10G3).
    private(set) var invitations: [UInt64: InvitationShown] = [:]
    /// The messages whose calendar part was asked for: once, when the conversation first shows the message.
    private var invitationsAsked: Set<UInt64> = []
    /// The words of an answer taken back, said when its wait ends.
    private var tookBack: [UInt64: String] = [:]
    /// The person's message text size in percent, as the head row says it (`zoom-in` and `zoom-out` change it in every
    /// window), and the switcher of a message's background.
    private(set) var zoom = 100
    private(set) var backgrounds: Backgrounds?
    /// Each message's lock with its popover and badge, and its shield, as the core last said them; read once the body
    /// shows, so a folded message fetches nothing.
    var locks: [UInt64: LockShown] = [:]
    var shields: [UInt64: ShieldShown] = [:]
    var locksAsked: Set<UInt64> = []
    var following: [UInt64: Task<Void, Never>] = [:]
    /// What the last tool said, a line at the conversation's foot with an Undo where the core has one.
    var foot: Foot?
    /// The address of the link the pointer is over, drawn as Safari's status bubble.
    var hover: String?
    /// The message last clicked: the keys and menus act on it, else on the newest.
    var focus: UInt64?
    /// The message whose shield popover was asked for (the card menu's Show Trackers and Cleaned Links).
    var shieldAsked: UInt64?
    /// A file's thumbnail once its file has been fetched (by Quick Look, Open or Save, never for the card alone: a card
    /// asks Proton nothing, as GNOME's does not), by `<message>-<file>`.
    var thumbnails: [String: NSImage] = [:]
    /// The window shows (not hidden, minimised or covered): a body drawn in a window that does not show is not read.
    private var seen = true
    /// The bodies drawn now, by message.
    private var drawn: Set<UInt64> = []

    /// A line at the conversation's foot: the core's words, and what Undo does.
    struct Foot: Identifiable {
        let id = UUID()
        let words: String
        let undo: (String, () -> Void)?
    }

    var view: OpenView?
    private var listening: ConversationListening?
    /// The core's first cards have opened what they open; after, a card opens only by the person.
    private var seeded = false
    private var files: URL?

    /// A message's calendar card as it shows now: the core's card, the answer held with its words and number (the card
    /// stays while Undo may take it back), and what the core said where the answer was taken back or refused.
    struct InvitationShown {
        var card: InvitationCard?
        var line: String?
        var held: (said: String, hold: UInt64)?
        var said: String?
        /// The answer to choose again where Proton did not take it.
        var retry: String?
        /// Reply with a Note's field as the core last counted it: "12/128", and whether Send may go.
        var note: (count: String, ready: Bool)?
    }

    /// A body: the core's words and files above and under it, its HTML, and how it was asked for.
    struct Body {
        var shown: BodyShown?
        var html = ""
        var showing: BodyShowing
        /// Not shown: the core's words, and whether Try Again may help.
        var failed: (words: String, retry: Bool)?
        /// Counts each body asked for, so the web view loads the newest.
        var generation = 0
    }

    init(key: String, viewer: Bool) {
        self.key = key
        self.viewer = viewer
    }

    /// Opened in a Mail window's pane from the search's suggestions, no row of the list selected: it acts as a viewer
    /// does, on its own row, asking the core what its message can have done to it (DESIGN.md, "Search"; MD).
    var found = false
    /// The menus, the toolbar and the keys act on this conversation's own row, with no list to select in.
    var actsOnItsRow: Bool { viewer || found }

    /// In a window of its own, or found by the search: what its one message can have done to it, as the core last said
    /// (`Select` on its view). The Message menu and the toolbar follow it. None until the core has said, and in a Mail
    /// window's pane with a row selected, whose selection is the list's.
    private(set) var selection: Selection?
    /// What the selection was last asked for: the messages' marks, so it is asked again when one changes.
    private var selectionFor = ""

    /// The window it is shown in (a Mail window's, or the conversation window's own): its inline reply is kept by it
    /// and the conversation, so a conversation shown in two windows has a reply in each.
    var home = ""
    /// Lets go of the conversation in a Mail window's pane (Back to the List): set by the window's model.
    var leave: (() -> Void)?

    /// What the inline reply of this conversation in this window is kept by (`Composers.replies`).
    var replyKey: String { home + "|" + identity }

    /// The conversation or message it is, whatever place it is read in (`<account>/c<id>`): what its inline reply is
    /// kept by, so the reply is there when the same conversation is opened again from another place.
    var identity: String {
        let parts = key.split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count >= 3, let last = parts.last else { return key }
        return parts.dropLast(2).joined(separator: "/") + "/" + last
    }

    var cards: [MessageCard] { rows.compactMap(\.message) }
    /// The message a reply answers: the newest that is not a draft (a reply is never to a draft, GNOME's rule), in
    /// the order the core read the conversation in.
    var replyTarget: MessageCard? {
        // The message with focus when it is one a reply may answer, else the newest that is not a draft.
        if let focus, let card = cards.first(where: { $0.id == focus }), !card.draft { return card }
        let newestFirst = ClientModel.shared.switchOn("newest-first") ?? true
        return (newestFirst ? cards : cards.reversed()).first(where: { !$0.draft })
    }
    /// The newest message, as the core marks it: what Show Headers on the list's row reads.
    var newest: MessageCard? { cards.first(where: \.newest) }
    /// What an agent's `get_state` reads of it: its subject and how many messages, open and unread.
    var shows: [String: String] {
        ["conversation": head?.title ?? "", "conversation messages": "\(cards.count)",
         "open": "\(open.count)", "unread": "\(cards.filter(\.unread).count)"]
    }
    var head: ReadingRow? { rows.first { $0.kind == "head" } }
    /// The rows under the head, in the core's order.
    var listed: [ReadingRow] { rows.filter { $0.kind != "head" } }

    /// Opens the view; again with `whole` for the left-out line's Show or Hide Messages.
    func start(whole: Bool = false) {
        guard let client = ClientModel.shared.client else { return }
        stop()
        self.whole = whole
        let listening = ConversationListening(model: self)
        self.listening = listening
        view = client.openConversation(key: key, whole: whole, listener: listening)
    }

    /// The conversation closed: nothing shows, nothing is kept.
    func stop() {
        for task in following.values { task.cancel() }
        following = [:]
        locks = [:]
        shields = [:]
        locksAsked = []
        foot = nil
        hover = nil
        for id in open { view?.showing(message: id, shown: false) }
        view?.close()
        view = nil
        selection = nil
        selectionFor = ""
        rows = []
        open = []
        bodies = [:]
        invitations = [:]
        invitationsAsked = []
        tookBack = [:]
        seeded = false
        preview = nil
        if let folder = previewFolder { try? FileManager.default.removeItem(at: folder) }
        previewFolder = nil
        if let files { try? FileManager.default.removeItem(at: files) }
        files = nil
    }

    // MARK: What the core says

    fileprivate func told(selection: Selection) { self.selection = selection }

    /// A viewer asks the core again what its message can have done to it when a mark of its messages changed (read,
    /// starred, a draft gone, the conversation deleted): the core reads the store, asks Proton nothing.
    private func askSelection() {
        guard actsOnItsRow, let view else { return }
        let marks = cards.map { "\($0.id)\($0.unread)\($0.starred)\($0.draft)" }.joined(separator: ",")
            + "|" + rows.map(\.kind).joined(separator: ",")
        guard marks != selectionFor else { return }
        selectionFor = marks
        view.select(rows: [key])
    }

    fileprivate func told(_ rows: [ReadingRow]) {
        defer { askSelection() }
        self.rows = rows
        if let head = rows.first(where: { $0.kind == "head" }) {
            if let zoom = head.zoom { self.zoom = Int(zoom) }
            backgrounds = head.backgrounds
        }
        let ids = Set(cards.map(\.id))
        for gone in open.subtracting(ids) {
            open.remove(gone)
            bodies[gone] = nil
        }
        for gone in Set(invitations.keys).subtracting(ids) { invitations[gone] = nil }
        guard !seeded, !cards.isEmpty else { return }
        seeded = true
        for card in cards where card.opens { unfold(card.id) }
    }

    // MARK: The calendar card

    /// The calendar part of message `id`, asked for the first time the conversation shows it (the SDK reads the
    /// invitation, or puts an attendee's answer into the person's event); shown again, the card stays as it was read.
    private func readInvitation(_ id: UInt64) {
        guard let view, invitationsAsked.insert(id).inserted else { return }
        Task {
            let reply = await view.reading(ask: .invitation(message: id, afresh: true))
            guard self.view != nil, case .invitation(let card, let line) = reply.answer, card != nil || line != nil else {
                return
            }
            self.invitations[id] = InvitationShown(card: card, line: line)
        }
    }

    /// An answer chosen on the card of `id` (`accept`, `maybe`, `decline`): shown at once and held for the account's Undo
    /// Send delay, then sent by the core; its end puts the card as it then stands.
    func answer(_ act: String, on id: UInt64, note: String? = nil) {
        guard let view, invitations[id]?.card != nil else { return }
        invitations[id]?.said = nil
        invitations[id]?.retry = nil
        invitations[id]?.note = nil
        Task {
            let reply = await view.reading(
                ask: note.map { .invitationAnswerNoted(message: id, answer: act, note: $0) }
                    ?? .invitationAnswer(message: id, answer: act))
            switch reply.answer {
            case .invitationHeld(let said, _, let hold, let card):
                self.invitations[id] = InvitationShown(card: card, held: (said, hold))
                let ended = await view.reading(ask: .invitationSettle(message: id, hold: hold))
                // A later answer took its place: it owns the card now.
                guard self.invitations[id]?.held?.hold == hold else { return }
                guard case .invitationSettled(let outcome, let card, let said) = ended.answer else {
                    self.invitations[id]?.held = nil
                    return
                }
                if outcome == .replaced { return }
                self.invitations[id] = InvitationShown(
                    card: card, said: outcome == .undone ? self.tookBack[id] : said,
                    retry: outcome == .refused ? act : nil)
                self.tookBack[id] = nil
            case .invitation(let card, _):
                if let card { self.invitations[id]?.card = card }
            case .refused(let words, let retry):
                self.invitations[id]?.said = words
                self.invitations[id]?.retry = retry ? act : nil
            default:
                break
            }
        }
    }

    /// Reply with a Note's field as typed on the card of `id`: the core counts it and says whether Send may go with the
    /// answer chosen (`answer`, none yet). The store only.
    func noteTyped(_ text: String, answer: String?, on id: UInt64) {
        guard let view, invitations[id]?.card != nil else { return }
        Task {
            let reply = await view.reading(ask: .invitationNote(message: id, note: text, answer: answer))
            if case .invitationNote(let count, let ready) = reply.answer { self.invitations[id]?.note = (count, ready) }
        }
    }

    /// Undo on the answer held on the card of `id`, inside its wait: nothing is sent.
    func undo(_ id: UInt64) {
        guard let view, let hold = invitations[id]?.held?.hold else { return }
        Task {
            let reply = await view.reading(ask: .invitationUndo(message: id, hold: hold))
            switch reply.answer {
            case .done(let said): if let said { self.tookBack[id] = said }
            case .refused(let words, _): ClientModel.shared.say(words)
            default: break
            }
        }
    }

    /// Remove from Calendar on a cancelled invitation: taken out with no one told, the card saying so.
    func remove(_ id: UInt64) {
        guard let view else { return }
        Task {
            let reply = await view.reading(ask: .invitationRemove(message: id))
            switch reply.answer {
            case .invitation(let card, _): if let card { self.invitations[id] = InvitationShown(card: card) }
            case .refused(let words, _): self.invitations[id]?.said = words
            default: break
            }
        }
    }

    /// Show in Calendar: Cera Calendar at the event, its card open.
    func show(_ card: InvitationCard) {
        guard let route = card.showRoute else { return }
        ClientModel.shared.show(.calendar, route: route)
    }

    /// Join on the card's meeting line, by the core's one route for meeting links.
    func join(_ card: InvitationCard, account: String) {
        guard let href = card.meet?.href else { return }
        ClientModel.shared.openLink(href, account: account)
    }

    // MARK: The bodies

    /// The card `id` opened by a click on its head, or folded again.
    func toggle(_ id: UInt64) {
        if open.contains(id) {
            open.remove(id)
            view?.showing(message: id, shown: false)
        } else {
            unfold(id)
        }
    }

    /// The card `id` opened, its body asked for.
    func unfold(_ id: UInt64) {
        guard !open.contains(id) else { return }
        open.insert(id)
        load(id, showing: BodyShowing(
            quote: false, remote: nil, embedded: nil, background: "", linkLight: nil, linkDark: nil))
        readInvitation(id)
    }

    /// The body of `id` asked for as `showing` says, with the window's link colours; the core fetches four at a time.
    func load(_ id: UInt64, showing: BodyShowing) {
        var asked = showing
        asked.linkLight = Self.hex(NSColor.linkColor, in: .aqua)
        asked.linkDark = Self.hex(NSColor.linkColor, in: .darkAqua)
        let generation = (bodies[id]?.generation ?? 0) + 1
        var body = bodies[id] ?? Body(showing: asked)
        body.showing = asked
        body.generation = generation
        body.failed = nil
        bodies[id] = body
        guard let view else { return }
        Task {
            let reply = await view.reading(ask: .body(message: id, showing: asked))
            guard self.open.contains(id), self.bodies[id]?.generation == generation else { return }
            switch reply.answer {
            case .body(let shown):
                self.bodies[id]?.shown = shown
                self.bodies[id]?.html = String(decoding: reply.tail, as: UTF8.self)
                self.readLock(id)
                self.followShield(id)
            case .refused(let words, let retry):
                self.bodies[id]?.failed = (words, retry)
            default:
                break
            }
        }
    }

    /// A body is drawn on the screen, or stopped being: the core marks it read once it has shown for Mark Messages as
    /// Read's delay, if it still shows then.
    func shows(_ id: UInt64, _ shown: Bool) {
        if shown { drawn.insert(id) } else { drawn.remove(id) }
        view?.showing(message: id, shown: shown && open.contains(id) && seen)
    }

    /// The window was hidden, minimised or covered, or shows again: what it drew counts as unseen meanwhile, so a message
    /// is not marked read in a window no one looks at (GNOME's pane stops showing its body the same way).
    func window(seen now: Bool) {
        guard now != seen else { return }
        seen = now
        for id in drawn where open.contains(id) { view?.showing(message: id, shown: now) }
    }

    /// A picture the body `id` asks for, through the core (and Proton's proxy for one from the web).
    func picture(_ id: UInt64, url: String) async -> (Data, String)? {
        guard let view else { return nil }
        let reply = await view.reading(ask: .picture(message: id, url: url))
        if case .picture(let mime, _) = reply.answer { return (reply.tail, mime) }
        return nil
    }

    // MARK: The buttons

    /// A note's button: Try Again, the way out, Show or Hide Messages, the folded unread opened.
    func choose(_ offer: Offer, of row: ReadingRow) {
        switch offer.act {
        case "try-again": start(whole: whole)
        case "whole": start(whole: true)
        case "in-place": start(whole: false)
        case "unfold":
            for card in cards where row.unfolds.contains(card.key) { unfold(card.id) }
        case "back":
            if viewer { NSApp.keyWindow?.performClose(nil) } else { leave?() }
        default:
            if let command = offer.command { ClientModel.shared.command(command) }
        }
    }

    /// A notice's or the quote's button on the body of `card`: the body asked again another way, the core's command on
    /// the message, or what the core asks first.
    func choose(_ offer: BodyOffer, on card: MessageCard) {
        if let showing = offer.showing {
            load(card.id, showing: showing)
            return
        }
        if let command = offer.command {
            run(command, on: card)
            return
        }
        switch offer.act {
        case "edit-scheduled":
            if let question = offer.asks, !ClientModel.shared.confirm(question) { return }
            ask(.editScheduled(message: card.id))
        case "unsubscribe":
            ask(.unsubscribe(message: card.id))
        case "send-read-receipt":
            // Sent only on this press (D-0058); the body asked again so its notice says it is sent.
            ask(.readReceipt(message: card.id)) { [weak self] in
                guard let self, let showing = self.bodies[card.id]?.showing else { return }
                self.load(card.id, showing: showing)
            }
        case "trackers":
            shieldAsked = card.id
        default:
            break
        }
    }

    /// An item of a card's own menu or its answers: the core's command on that message alone, or a tool the window does.
    func choose(_ item: MenuItem, on card: MessageCard) {
        guard item.served else { return }
        // Delete Forever… asks the core's question first, of this message.
        if let question = item.confirm, !ClientModel.shared.confirm(question) { return }
        if let command = item.command, answer(command, to: card) { return }
        if let act = item.act {
            switch act {
            case "show-headers": text(of: card, original: false)
            case "show-original": text(of: card, original: true)
            case "save-as-file": saveAsFile(card)
            case "print": print(card)
            case "light-or-dark": lightOrDark(card)
            case "trackers": shieldAsked = card.id
            default: break
            }
            return
        }
        if let command = item.command { run(command, on: card) }
    }

    /// New Event from Message… on `card`: the new event's card in Cera Calendar, begun from the message by the core.
    func newEvent(from card: MessageCard) {
        ClientModel.shared.show(.calendar, route: .newEventFromMessage(account: card.account, id: card.id))
    }

    /// Reply, Reply All, Forward or Forward as Attachment of `card` in the conversation's reply (10C; D-0067: Forward as
    /// Attachment opens as Forward does, in the conversation, or in a window where Reply in a New Window is on); false
    /// for any other command, and for Reply All where no one else is on it.
    @discardableResult
    func answer(_ command: String, to card: MessageCard) -> Bool {
        guard Self.answers.contains(command), !card.draft, command != "reply-all" || card.replyAllOff == nil else {
            return false
        }
        Composers.shared.reply(command, account: card.account, id: card.id, in: self)
        return true
    }

    /// The conversation's own answers, on its message with focus, else its newest (GNOME's header bar's Reply).
    static let answers = ["reply", "reply-all", "forward", forwardAsAttachment]
    /// Forward as Attachment: a new message with the message attached, opened as Forward is.
    static let forwardAsAttachment = "forward-as-attachment"

    /// Whether the conversation's newest message takes `command` (one of [`answers`]).
    func answers(_ command: String) -> Bool {
        // One reply per conversation: Reply again goes to the one begun.
        if Composers.shared.inlineReply(for: replyKey) != nil { return true }
        guard let target = replyTarget else { return false }
        return command != "reply-all" || target.replyAllOff == nil
    }

    /// How a viewer's menu or toolbar item stands: as the core's selection for its one message says (on, dimmed, or
    /// left out for the other way of a verb that turns), dimmed until the core has said; the answers also need a
    /// message a reply may answer.
    func standing(_ item: MenuItem) -> (shown: Bool, enabled: Bool)? {
        guard let command = item.command else { return nil }
        guard let selection else { return (true, false) }
        if selection.hidden.contains(command) { return (false, false) }
        guard selection.on.contains(command) else { return (true, false) }
        if Self.answers.contains(command) { return (true, answers(command)) }
        return (true, item.served)
    }

    /// The core's command on the message of `card` alone, by its key.
    func run(_ name: String, on card: MessageCard) { run(name, onRow: card.key) }

    /// The core's command on a mailbox row by its key: a message's, or the conversation's own (its window's toolbar).
    /// A viewer's Delete Forever… asks the core's question first.
    func run(_ name: String, onRow key: String) {
        if viewer, key == self.key, let question = selection?.question(name), !ClientModel.shared.confirm(question) { return }
        if ["move-to", "label-as", "snooze"].contains(name) {
            // Go To's card with the core's picker, on this row alone, named in its title.
            GoToModel.shared.openPicker(name, rows: [key], view: nil)
            return
        }
        guard let client = ClientModel.shared.client else { return }
        ClientModel.shared.note("asked: \(name) on a message")
        let command = Command(
            name: name, account: nil, ids: [], threads: false, place: nil, rows: [key], view: nil, to: nil)
        Task {
            switch await client.command(command: command) {
            case .done: ClientModel.shared.note("done: \(name)")
            case .refused(let words), .lost(let words): ClientModel.shared.say(words)
            }
        }
    }

    /// The person inspector's Recent Mail and Upcoming Events for `address`, met on the message `message`: the core's
    /// rows, read from the stores; none where the core could not say.
    func personLists(message: UInt64, address: String) async -> [CardRow] {
        guard let view else { return [] }
        let reply = await view.reading(ask: .personLists(message: message, address: address))
        if case .personLists(let rows) = reply.answer { return rows }
        return []
    }

    /// Show Headers or Show Original: the core's text, in a window of its own.
    func text(of card: MessageCard, original: Bool) {
        guard let view else { return }
        Task {
            let reply = await view.reading(ask: .text(message: card.id, original: original))
            switch reply.answer {
            case .text(let title): TextWindow.show(title: title, text: String(decoding: reply.tail, as: UTF8.self))
            case .refused(let words, _): ClientModel.shared.say(words)
            default: break
            }
        }
    }

    /// Asks the core something of a message and says its answer: done with its words, or refused.
    private func ask(_ asking: ReadingAsk, then done: @escaping @MainActor () -> Void = {}) {
        guard let view else { return }
        Task {
            let reply = await view.reading(ask: asking)
            switch reply.answer {
            case .done(let said):
                if let said { ClientModel.shared.say(said) }
                done()
            case .refused(let words, _): ClientModel.shared.say(words)
            default: break
            }
        }
    }

    // MARK: Links

    /// A link clicked in the body of `id`: opened at once, or asked first in the core's words, or refused.
    func link(_ id: UInt64, href: String) {
        guard let view else { return }
        Task {
            let reply = await view.reading(ask: .link(message: id, href: href))
            guard case .link(let opening) = reply.answer else {
                if case .refused(let words, _) = reply.answer { ClientModel.shared.say(words) }
                return
            }
            switch opening {
            case .open(let href, let failed):
                if let url = URL(string: href), !NSWorkspace.shared.open(url) { ClientModel.shared.say(failed) }
            case .openWith(let href, let app, _):
                ClientModel.shared.openWith(href, app: app)
            case .ask(let href, let title, let words, let before, let host, let after, let cancel, let copy, let open):
                LinkQuestion.ask(
                    href: href, title: title, words: words, address: (before, host, after),
                    cancel: cancel, copy: copy, open: open)
            case .refused(let href, let words, let copy):
                LinkQuestion.refused(href: href, words: words, copy: copy)
            case .meeting(let account, let href):
                ClientModel.shared.openMeeting(href, account: account)
            }
        }
    }

    // MARK: Files

    /// The file `file` of the message `id`, fetched from the core and kept for this conversation: its place on disk,
    /// and what the core asks before it is opened.
    /// With `preview` it is Quick Look's: a file over the core's preview size is refused in its words, and the bytes
    /// go to a folder of their own that is removed when the panel closes (`preview`), not the conversation's.
    func file(_ id: UInt64, _ file: UInt64, preview: Bool = false) async -> (URL, Question?)? {
        guard let view else { return nil }
        let reply = await view.reading(ask: preview ? .preview(message: id, file: file) : .file(message: id, file: file))
        switch reply.answer {
        case .file(let name, _, let asks):
            let folder: URL
            if preview {
                if let old = previewFolder { try? FileManager.default.removeItem(at: old) }
                folder = FileManager.default.temporaryDirectory
                    .appendingPathComponent("previews", isDirectory: true)
                    .appendingPathComponent(UUID().uuidString, isDirectory: true)
                previewFolder = folder
            } else {
                folder = files ?? FileManager.default.temporaryDirectory
                    .appendingPathComponent("attachments", isDirectory: true)
                    .appendingPathComponent(UUID().uuidString, isDirectory: true)
                files = folder
            }
            let place = folder.appendingPathComponent("\(id)-\(file)", isDirectory: true)
            do {
                try FileManager.default.createDirectory(at: place, withIntermediateDirectories: true)
                let url = place.appendingPathComponent(name)
                try reply.tail.write(to: url, options: .atomic)
                thumbnail(of: url, key: "\(id)-\(file)")
                return (url, asks)
            } catch {
                ClientModel.shared.say(error.localizedDescription)
                return nil
            }
        case .refused(let words, _):
            ClientModel.shared.say(words)
            return nil
        default:
            return nil
        }
    }

    /// The file's picture on its card once it is on disk: the system's thumbnail of it, drawn in place of the kind's icon.
    private func thumbnail(of url: URL, key: String) {
        let request = QLThumbnailGenerator.Request(
            fileAt: url, size: CGSize(width: 48, height: 48), scale: NSScreen.main?.backingScaleFactor ?? 2,
            representationTypes: .thumbnail)
        Task {
            if let made = try? await QLThumbnailGenerator.shared.generateBestRepresentation(for: request) {
                self.thumbnails[key] = made.nsImage
            }
        }
    }

    /// Quick Look on a file: fetched, then shown in the system's preview.
    func look(at card: MessageCard, _ file: FileCard) {
        Task {
            guard let (url, _) = await self.file(card.id, file.id, preview: true) else { return }
            preview = url
        }
    }

    /// Open: fetched, asked first where it runs when opened, then opened in the app the Mac gives it.
    func openFile(_ card: MessageCard, _ file: FileCard) {
        Task {
            guard let (url, asks) = await self.file(card.id, file.id) else { return }
            if let asks, !ClientModel.shared.confirm(asks) { return }
            NSWorkspace.shared.open(url)
        }
    }

    /// Save…: the file where the person chooses.
    func save(_ card: MessageCard, _ file: FileCard) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = file.name
        guard panel.runModal() == .OK, let target = panel.url else { return }
        Task {
            guard let (url, _) = await self.file(card.id, file.id) else { return }
            Self.copy(url, to: target)
        }
    }

    /// Save All…: every file of the message into a folder the person chooses.
    func saveAll(_ card: MessageCard, _ files: [FileCard]) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        guard panel.runModal() == .OK, let folder = panel.url else { return }
        Task {
            for file in files {
                guard let (url, _) = await self.file(card.id, file.id) else { return }
                Self.copy(url, to: folder.appendingPathComponent(url.lastPathComponent))
            }
        }
    }

    private static func copy(_ url: URL, to target: URL) {
        do {
            if FileManager.default.fileExists(atPath: target.path) { try FileManager.default.removeItem(at: target) }
            try FileManager.default.copyItem(at: url, to: target)
        } catch {
            ClientModel.shared.say(error.localizedDescription)
        }
    }

    /// A colour as `#rrggbb` in the appearance `name`, for the core to put on a body drawn on the window.
    private static func hex(_ colour: NSColor, in name: NSAppearance.Name) -> String? {
        var written: String?
        NSAppearance(named: name)?.performAsCurrentDrawingAppearance {
            guard let rgb = colour.usingColorSpace(.sRGB) else { return }
            written = String(
                format: "#%02x%02x%02x", Int(rgb.redComponent * 255), Int(rgb.greenComponent * 255),
                Int(rgb.blueComponent * 255))
        }
        return written
    }
}

/// What cera-client says of a conversation's view, taken to the main actor in the order it came.
private final class ConversationListening: ViewListener, @unchecked Sendable {
    private weak var model: ConversationModel?

    @MainActor init(model: ConversationModel) { self.model = model }

    func rows(rows: ViewRows) {
        guard case .conversation(let rows) = rows else { return }
        onMain { [weak self] in self?.model?.told(rows) }
    }

    func selected(selection: Selection) { onMain { [weak self] in self?.model?.told(selection: selection) } }
    func follow(key: String, select: Bool) {}
}
#endif

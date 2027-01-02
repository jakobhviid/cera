// One composer window's model (docs/design/mac.md, 3.2): its session in the core process, which holds the draft and
// decides everything about it (when Send is allowed and why not, the questions before a send, the save's state, the
// tokens and their words, the schedule's and expiry's choices, the list markers), as `ComposerState` says it whole.
// The text view holds the live text; each keystroke is only counted by the core, which asks for the document at its
// save pace (`ComposerListener.wants`), on Send and on closing. Nothing here decides.
//
// The model outlives its view: in a window of its own, as the inline reply in its conversation's pane (kept while
// another conversation shows), or as a draft edited in the pane under Drafts. Pop Out hands the open session from the
// card to a window, which shows the same model and does not open it again.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import Observation

@MainActor
@Observable
final class ComposerModel {
    let key: ComposerKey
    /// The core's session, once open.
    private(set) var composer: UInt64?
    /// How the composer stands, as the core last said it.
    private(set) var state: ComposerState?
    /// Why it did not open, where it did not.
    private(set) var refusal: String?
    /// Sent, scheduled, discarded or closed: the window goes, and says nothing more to the core.
    private(set) var gone = false
    var subject = ""
    /// Each field's text being typed, and the list under it (Go To's rules: the first highlighted, Return takes it).
    var typing: [RecipientField: String] = [:]
    var rows: [RecipientField: [RecipientRow]] = [:]
    /// Bcc shown (⌥⌘B), or with a token in it.
    var bccShown = false
    /// The time dialog open (Schedule Send's or Expiration's Custom…), and what the core says of the time chosen.
    var picking: TimePicking?
    /// Insert ▸ Free Times… open: the core's week, and the words its marks make (nothing marked says nothing).
    var freeWeek: FreeWeek?
    var freeWords = ""
    var freeAllowed = false
    /// The next text the core inserts goes after a space where the caret follows a word (Free Times' words).
    private var spacedInsert = false
    var pickedWords = ""
    var pickedAllowed = false
    /// The password's sheet open, and what Set would do.
    var passwordShown = false
    var passwordWords = ""
    var passwordAllowed = false

    /// Where it is shown: a window of its own, the inline reply of the conversation `conversation` (its identity,
    /// `ConversationModel.identity`), or the draft the reading pane shows under Drafts.
    enum Host: Equatable {
        case window
        case inline(conversation: String)
        case pane
    }

    private(set) var host: Host = .window
    /// Counted up to give the text the focus (Reply again, a reply begun).
    private(set) var focusing = 0
    /// Counted up to give To the focus (a new message in a window begun with no one to write to).
    private(set) var focusingTo = 0
    /// Counted up when a token drag begins: the recipient fields give up the focus, since a field being edited takes a
    /// dropped token as typed words, never as the token the core makes of it (RecipientsLine.swift).
    private(set) var blurring = 0
    /// How tall the text is to be in a card: what it holds, between a few lines and what the pane can spare.
    private(set) var bodyHeight: CGFloat = 120
    /// The focus is in the card (its text or a field): its keys act only then, since the list is in the same window.
    var cardFocused = false
    /// The fields shown whole (a click on the folded line, a forward's start): the card's, which folds them to one
    /// line, "To Anna Berg", with Pop Out beside it.
    var unfolded = false

    /// The text view, kept with the model so its text outlives a redraw.
    @ObservationIgnored let text = BodyText()
    /// The window, to close when the core says the composer is gone.
    @ObservationIgnored weak var window: NSWindow?
    @ObservationIgnored private var opening = false
    /// Closed before the core had opened it: closes as soon as it has (and whether quietly).
    @ObservationIgnored private var closeWhenOpen: Bool?

    init(key: ComposerKey, host: Host = .window) {
        self.key = key
        self.host = host
        unfolded = key.forward
        text.typed = { [weak self] in self?.typed() }
        text.listsChanged = { [weak self] in self?.markLists() }
        text.resized = { [weak self] in self?.measure() }
        text.needsPicture = { [weak self] cid in self?.readPicture(cid) }
        text.findLinks = { [weak self] word, found in
            guard let self, let client = self.client else { return }
            Task {
                if case .links(let links) = await client.composer(request: .links(text: word)) { found(links) }
            }
        }
        // Escape, with nothing of the composer's own open: what it does is the core's (`window::escape`).
        text.escaped = { [weak self] in self?.escape() }
        text.linksChanged = { [weak self] in self?.followMentions() }
        text.mention.rows = { [weak self] query, done in self?.mentionRows(query, done) }
        text.mention.kept = { [weak self] words, link, done in self?.mentionKept(words, link, done) ?? done(nil) }
    }

    /// The people an @mention offers for `query`, the core's rows from the store (nothing asked of Proton).
    private func mentionRows(_ query: String, _ done: @escaping ([MentionRow]) -> Void) {
        guard let client, let composer, !gone else { return }
        Task {
            if case .mentioning(let rows) = await client.composer(request: .mention(composer: composer, query: query)) {
                done(rows)
            }
        }
    }

    /// What Backspace at the end of the linked `words` leaves of them, the core's answer: none where the link is no
    /// mention, so Backspace is the text's own.
    private func mentionKept(_ words: String, _ link: String, _ done: @escaping (UInt32?) -> Void) {
        guard let client, !gone else { return done(nil) }
        Task {
            if case .kept(let units) = await client.composer(request: .backspace(text: words, link: link)) {
                done(units)
            } else {
                done(nil)
            }
        }
    }

    /// The text's links changed: To follows the mentions among them, the core's rule (a person newly mentioned put in
    /// To, one no longer mentioned whom a mention put there taken out).
    private func followMentions() {
        guard let composer, !gone else { return }
        ask(.mentions(composer: composer, written: written()))
    }

    /// A picture of the text, from the core's copy of the draft (nothing asked of Proton): drawn when it arrives.
    private func readPicture(_ cid: String) {
        guard let client, let composer else {
            // Not open yet: asked again once the text is shown (`show` runs after `composer` is set).
            return
        }
        Task {
            let picture = await client.composerPicture(composer: composer, cid: cid)
            guard !picture.data.isEmpty else { return }
            text.draw(Data(picture.data), cid: cid, most: CGFloat(picture.most))
        }
    }

    private func measure() {
        let height = min(max(text.contentHeight, 120), 420)
        if abs(height - bodyHeight) > 0.5 { bodyHeight = height }
    }

    private var client: AppClient? { ClientModel.shared.client }

    // MARK: Opening and closing

    /// Files to attach as soon as the composer has opened (dropped on the Mail window's New Message).
    var waitingFiles: [URL] = []

    func open() {
        guard composer == nil, refusal == nil, !opening, !gone, let client else { return }
        opening = true
        let listener = ComposerHeard(token: key.token)
        let opening = key.opening
        Task {
            let answer = await client.openComposer(how: opening, listener: listener)
            self.opening = false
            switch answer {
            case .opened(let composer, let state, let lines):
                self.composer = composer
                self.state = state
                self.subject = state.subject
                self.text.show(lines, plain: state.plain)
                ClientModel.shared.note("a composer opened")
                // A window takes the focus as Mail's does: To where there is no one to write to yet, else the text. A card
                // never does (the inline reply asks for it itself), and the pane's draft never.
                if host == .window {
                    if tokens(.to).isEmpty { focusingTo += 1 } else { focus() }
                }
                // Files dropped on New Message, attached once there is a message to attach them to.
                if !waitingFiles.isEmpty {
                    let files = waitingFiles
                    waitingFiles = []
                    attach(files, inline: false)
                }
                if let quiet = closeWhenOpen {
                    closeWhenOpen = nil
                    closed(quiet: quiet)
                }
            case .refused(let words):
                refusal = words
                // A card has no place to say it: the words go to the window's line, and the card goes.
                if host != .window {
                    ClientModel.shared.say(words)
                    Composers.shared.hostedGone(self)
                }
            default:
                refusal = "The message could not be opened."
                if host != .window {
                    ClientModel.shared.say(refusal ?? "")
                    Composers.shared.hostedGone(self)
                }
            }
        }
    }

    /// The window closed (⌘W, its close button), or the card was left (the Mail window closed, another draft chosen):
    /// the draft kept, or thrown away when nothing is written. `quiet` for a draft of the pane left for another row,
    /// which is still in Drafts and says nothing at the sidebar's foot.
    func closed(quiet: Bool = false) {
        defer { Composers.shared.gone(key.token) }
        if composer == nil, opening {
            // Not open yet: it closes the moment it is.
            closeWhenOpen = quiet
            return
        }
        guard !gone, let composer, let client else { return }
        gone = true
        let written = written()
        Task { _ = await client.composer(request: .close(composer: composer, written: written, quiet: quiet)) }
    }

    private func leave() {
        gone = true
        switch host {
        // The window found by its reader, or else the one the text view is in.
        case .window: (window ?? text.window)?.close()
        case .inline, .pane: Composers.shared.hostedGone(self)
        }
    }

    // MARK: In a card

    /// Pop Out (⌃D, Open in Window): the open session moves to a window of its own, everything in it kept, and the
    /// window does not open it again.
    func popOut() {
        guard host != .window, !gone else { return }
        // What was typed since the last save goes with it: the window shows the same text view.
        saveNow()
        Composers.shared.popOut(self)
    }

    /// A model for a window that closed: nothing to open, nothing to say to the core.
    func retire() { gone = true }

    /// Hands the model to a window (`Composers.popOut`).
    func movedToWindow() {
        host = .window
        unfolded = true
    }

    /// Escape, with nothing of the composer's own open (a list, a sheet): the core says what it does (D-0066,
    /// `window::escape`). A window closes as its close button does, a new message with nothing written thrown away with
    /// it; a reply in the conversation with nothing written closes and leaves no draft; one with something written is
    /// left, its draft saved, the focus going to the conversation.
    func escape() {
        guard let composer, !gone else { return }
        ask(.escape(composer: composer, inWindow: host == .window, written: written())) { [weak self] answer in
            guard let self, case .escaped(let how) = answer, !self.gone else { return }
            switch how {
            case "close": (self.window ?? self.text.window)?.close()
            case "close-reply": self.closeReply()
            default: self.leaveCard()
            }
        }
    }

    /// A reply with nothing written, closed by Escape: the draft is thrown away (at Proton too where it was saved), and
    /// the focus goes where leaving gives it.
    private func closeReply() {
        let window = text.window ?? self.window
        ClientModel.shared.note("closed an empty inline reply with Escape")
        closed(quiet: true)
        Self.focusList(in: window)
    }

    /// Escape in the card: the draft saved and kept, the focus given back to the conversation below.
    func leaveCard() {
        guard host != .window, !gone else { return }
        saveNow()
        ClientModel.shared.note("left an inline reply with Escape")
        Self.focusList(in: text.window ?? window)
    }

    /// The focus goes to the list beside the conversation: the keys of Mail's window act again.
    private static func focusList(in window: NSWindow?) {
        guard let window else { return }
        if let list = list(in: window.contentView), window.makeFirstResponder(list) { return }
        window.makeFirstResponder(nil)
    }

    /// The first table in `view`, which is the message list.
    private static func list(in view: NSView?) -> NSTableView? {
        guard let view else { return nil }
        if let table = view as? NSTableView, !(table is NSOutlineView) { return table }
        for sub in view.subviews {
            if let found = list(in: sub) { return found }
        }
        return nil
    }

    /// The text takes the focus once it is in a window (Reply begun, Reply again).
    func focus() { focusing += 1 }

    /// The recipient fields give up the focus (a token drag begins).
    func blurFields() { blurring += 1 }

    // MARK: What the core says

    fileprivate func told(_ state: ComposerState) {
        guard !gone else { return }
        self.state = state
        if state.fields.contains(where: { $0.field == .bcc && !$0.tokens.isEmpty }) { bccShown = true }
    }

    /// The save pace asks for the document.
    fileprivate func wants() {
        guard !gone, let composer else { return }
        ask(.save(composer: composer, written: written()))
    }

    fileprivate func lost() {
        guard !gone else { return }
        refusal = "The connection to Cera's core process ended: this message is in Drafts as last saved."
        composer = nil
    }

    // MARK: The text

    /// What is written: the subject and the text view's lines.
    func written() -> Written { Written(subject: subject, lines: text.lines()) }

    /// A keystroke in the text or the subject: counted by the core's save pace.
    func typed() {
        guard let composer, !gone else { return }
        client?.composerTyped(composer: composer)
    }

    /// The lists changed: their markers, the core's count, said again.
    private func markLists() {
        guard let client else { return }
        let lines = text.lines()
        guard lines.contains(where: { $0.kind == "item" }) else { return }
        Task {
            if case .markers(let markers) = await client.composer(request: .markers(lines: lines)) {
                text.mark(markers)
            }
        }
    }

    /// Link… (⌘K): the address the core makes of what was typed, put on the selected text.
    func link(_ typed: String) {
        guard let client else { return }
        Task {
            if case .link(let address) = await client.composer(request: .link(typed: typed)), let address {
                text.link(address)
            } else {
                ClientModel.shared.say("That is not a web or mail address.")
            }
        }
    }

    // MARK: Asking the core

    /// Asks the session, and does what the answer says: the window gone, the text replaced, a question asked, a time
    /// dialog opened, a refusal said; `then` gets what is left.
    private func ask(_ request: ComposerRequest, tail: Data? = nil, then: ((ComposerAnswer) -> Void)? = nil,
                     again: (() -> Void)? = nil) {
        guard let client else { return }
        Task {
            let answer = if let tail {
                await client.composerFiles(request: request, tail: tail)
            } else {
                await client.composer(request: request)
            }
            switch answer {
            case .gone: leave()
            case .body(let lines): text.show(lines, plain: state?.plain ?? false)
            case .insert(let runs):
                text.insert(runs, spaced: spacedInsert)
                spacedInsert = false
            case .refused(let words): ClientModel.shared.say(words)
            case .picking(let picking):
                pickedWords = ""
                pickedAllowed = true
                self.picking = picking
                pick(picking.suggested)
            case .asked(let question, let other, let otherAct):
                switch answerAsked(question, other: other) {
                case .confirm: again?()
                case .other: if otherAct == "password" { openPassword() }
                case .cancel: break
                }
            default: then?(answer)
            }
        }
    }

    private enum Asked { case confirm, other, cancel }

    /// The core's question, its confirm the default, with its third way where it has one.
    private func answerAsked(_ question: Question, other: String?) -> Asked {
        let alert = NSAlert()
        alert.messageText = question.title
        alert.informativeText = question.words
        alert.addButton(withTitle: question.confirm)
        alert.buttons[0].hasDestructiveAction = question.destructive
        alert.addButton(withTitle: question.cancel)
        if let other { alert.addButton(withTitle: other) }
        switch alert.runModal() {
        case .alertFirstButtonReturn: return .confirm
        case .alertThirdButtonReturn: return .other
        default: return .cancel
        }
    }

    // MARK: Recipients

    func type(_ field: RecipientField, _ typed: String) {
        guard let composer else { return }
        typing[field] = typed
        ask(.type(composer: composer, field: field, text: typed)) { [weak self] answer in
            self?.typedAnswer(field, typed, answer)
        }
    }

    private func typedAnswer(_ field: RecipientField, _ asked: String, _ answer: ComposerAnswer) {
        guard case .typed(let kept, let rows) = answer else { return }
        // Newer text typed meanwhile keeps its own answer.
        if typing[field] == asked, let kept { typing[field] = kept }
        if typing[field] == asked || kept != nil { self.rows[field] = rows }
    }

    /// Return, or a click, on row `at` of the list under the field.
    func take(_ field: RecipientField, at: Int) {
        guard let composer else { return }
        let typed = typing[field] ?? ""
        ask(.take(composer: composer, field: field, text: typed, at: UInt32(at))) { [weak self] answer in
            self?.typing[field] = ""
            self?.rows[field] = []
            self?.typedAnswer(field, "", answer)
        }
    }

    /// The field left, or Return with no list: an address typed becomes a token.
    func finish(_ field: RecipientField) {
        guard let composer, let typed = typing[field], !typed.isEmpty else {
            rows[field] = []
            return
        }
        ask(.finish(composer: composer, field: field, text: typed)) { [weak self] answer in
            self?.rows[field] = []
            if case .typed(let kept, _) = answer { self?.typing[field] = kept ?? "" }
        }
    }

    func closeList(_ field: RecipientField) { rows[field] = [] }

    /// The token `at` taken off; `edit` gives its address back to edit (⌫ at the field's start).
    func remove(_ field: RecipientField, at: Int, edit: Bool) {
        guard let composer else { return }
        ask(.remove(composer: composer, field: field, at: UInt32(at), edit: edit)) { [weak self] answer in
            if case .typed(let given, _) = answer, let given { self?.typing[field] = given }
        }
    }

    func move(_ field: RecipientField, at: Int, to: RecipientField) {
        guard let composer else { return }
        if to == .bcc { bccShown = true }
        ask(.move(composer: composer, field: field, at: UInt32(at), to: to))
    }

    /// Show Contact: Contacts' window at the person's card, routed by the core.
    func showContact(_ field: RecipientField, at: Int) {
        guard let composer else { return }
        ask(.showContact(composer: composer, field: field, at: UInt32(at)))
    }

    func tokens(_ field: RecipientField) -> [RecipientToken] {
        state?.fields.first(where: { $0.field == field })?.tokens ?? []
    }

    // MARK: From, Send and the rest

    func from(_ sender: SenderRow) {
        guard let composer else { return }
        ask(.from(composer: composer, account: sender.account, email: sender.email, written: written()))
    }

    /// Send (⌘Return, ⇧⌘D), or Schedule Send's choice `schedule`; asked again `anyway` once the question before a send
    /// without expiration is answered Send Anyway.
    func send(schedule: String? = nil, anyway: Bool = false) {
        guard let composer else { return }
        ClientModel.shared.note(schedule == nil ? "asked: send" : "asked: schedule send")
        ask(.send(composer: composer, schedule: schedule, written: written(), anyway: anyway),
            again: { [weak self] in self?.send(schedule: schedule, anyway: true) })
    }

    func discard() {
        guard let composer else { return }
        ClientModel.shared.note("asked: discard a draft")
        ask(.discard(composer: composer, written: written()))
    }

    func saveNow() { wants() }

    func format(plain: Bool, anyway: Bool = false) {
        guard let composer, state?.plain != plain || anyway else { return }
        ask(.format(composer: composer, plain: plain, written: written(), anyway: anyway),
            again: { [weak self] in self?.format(plain: plain, anyway: true) })
    }

    func publicKey(_ on: Bool) {
        guard let composer else { return }
        ask(.publicKey(composer: composer, on: on))
    }

    /// Request Read Receipt, on or off: the draft's flag, which its next save carries.
    func readReceipt(_ on: Bool) {
        guard let composer else { return }
        ask(.readReceipt(composer: composer, on: on))
    }

    /// One of the core's offers (the composer's menu, Schedule Send's, Expiration's), by its act.
    func choose(_ offer: ComposerOffer) {
        switch offer.act {
        case "schedule": send(schedule: offer.target)
        case "expire": if let target = offer.target { expire(target) }
        case "remove-expiry": removeExpiry()
        case "format": format(plain: offer.target == "plain")
        case "public-key": publicKey(!offer.checked)
        case "read-receipt": readReceipt(!offer.checked)
        case "password": openPassword()
        case "booking-link": if let target = offer.target { insertBooking(target) }
        case "free-times": openFreeTimes()
        case "delete-draft": discard()
        default: ClientModel.shared.note("an act this build does not know: \(offer.act)")
        }
    }

    /// Insert ▸ Booking Link: the core's line, put in the text where the caret is.
    func insertBooking(_ page: String) {
        guard let composer else { return }
        ask(.bookingLink(composer: composer, page: page))
        text.window?.makeFirstResponder(text)
    }

    // MARK: Free Times

    /// Insert ▸ Free Times…: the core's week, read from the store with no request.
    func openFreeTimes() {
        guard let composer else { return }
        freeWords = ""
        freeAllowed = false
        ask(.freeTimes(composer: composer)) { [weak self] answer in
            if case .week(let week) = answer { self?.freeWeek = week }
        }
    }

    /// The marks changed: the core says what they offer, and whether Insert may go.
    func freeMarked(_ marked: [[Bool]]) {
        guard let composer else { return }
        ask(.freeTimesWords(composer: composer, marked: marked, insert: false)) { [weak self] answer in
            if case .said(let words, let allowed) = answer {
                self?.freeWords = words
                self?.freeAllowed = allowed
            }
        }
    }

    /// Insert: the core's words, put in the text where the caret is.
    func insertFree(_ marked: [[Bool]]) {
        guard let composer else { return }
        freeWeek = nil
        spacedInsert = true
        ask(.freeTimesWords(composer: composer, marked: marked, insert: true))
        text.window?.makeFirstResponder(text)
    }

    // MARK: Expiration and the time dialog

    func expire(_ key: String) {
        guard let composer else { return }
        ask(.expire(composer: composer, key: key))
    }

    func removeExpiry() {
        guard let composer else { return }
        ask(.removeExpiry(composer: composer))
    }

    /// A time chosen in the dialog: what it means, and whether it may be accepted.
    func pick(_ at: UInt64) {
        guard let composer, let picking else { return }
        ask(.pick(composer: composer, purpose: picking.purpose, at: at)) { [weak self] answer in
            if case .said(let words, let allowed) = answer {
                self?.pickedWords = words
                self?.pickedAllowed = allowed
            }
        }
    }

    func picked(_ at: UInt64, anyway: Bool = false) {
        guard let composer, let purpose = picking?.purpose else { return }
        picking = nil
        ask(.picked(composer: composer, purpose: purpose, at: at, written: written(), anyway: anyway),
            again: { [weak self] in
                guard let self else { return }
                self.picking = TimePicking(purpose: purpose, heading: "", accept: "", suggested: at)
                self.picked(at, anyway: true)
            })
    }

    // MARK: Password

    func openPassword() {
        passwordShown = true
        checkPassword("", "", hint: "")
    }

    func checkPassword(_ password: String, _ again: String, hint: String) {
        guard let composer else { return }
        ask(.password(composer: composer, password: password, again: again, hint: hint, set: false)) { [weak self] answer in
            if case .said(let words, let allowed) = answer {
                self?.passwordWords = words
                self?.passwordAllowed = allowed
            }
        }
    }

    func setPassword(_ password: String, _ again: String, hint: String) {
        guard let composer else { return }
        ask(.password(composer: composer, password: password, again: again, hint: hint, set: true)) { [weak self] answer in
            switch answer {
            case .done: self?.passwordShown = false
            case .said(let words, let allowed):
                self?.passwordWords = words
                self?.passwordAllowed = allowed
            default: break
            }
        }
    }

    func removePassword() {
        guard let composer else { return }
        passwordShown = false
        ask(.removePassword(composer: composer))
    }

    // MARK: Files

    /// Attach Files… (⇧⌘A): the files chosen, read and handed to the core in one request.
    func chooseFiles() {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        let chosen: ([URL]) -> Void = { [weak self] urls in self?.attach(urls, inline: false) }
        if let window = window ?? text.window {
            panel.beginSheetModal(for: window) { response in
                if response == .OK { chosen(panel.urls) }
            }
        } else if panel.runModal() == .OK {
            chosen(panel.urls)
        }
    }

    /// Files dropped or pasted, or chosen: their bytes in the request's tail, one after another; `inline` puts a
    /// single picture in the text.
    func attach(_ urls: [URL], inline: Bool) {
        guard let composer, !urls.isEmpty else { return }
        var names: [String] = []
        var sizes: [UInt64] = []
        var tail = Data()
        for url in urls {
            guard let data = try? Data(contentsOf: url) else {
                ClientModel.shared.say("\(url.lastPathComponent) could not be read.")
                continue
            }
            names.append(url.lastPathComponent)
            sizes.append(UInt64(data.count))
            tail.append(data)
        }
        guard !names.isEmpty else { return }
        ask(.attach(composer: composer, names: names, sizes: sizes, inline: inline && names.count == 1), tail: tail)
    }

    /// Files the core made for a drop of Cera's items (a message's `.eml`, an event's `.ics`): `names` and `sizes` of
    /// `tail`, one after another, attached as dropped files are.
    func attach(names: [String], sizes: [UInt64], tail: Data) {
        guard let composer, !names.isEmpty else { return }
        ask(.attach(composer: composer, names: names, sizes: sizes, inline: false), tail: tail)
    }

    func detach(_ file: ComposerFile) {
        guard let composer else { return }
        ask(.detach(composer: composer, file: file.id))
    }

    func retry(_ file: ComposerFile) {
        guard let composer else { return }
        ask(.retry(composer: composer, file: file.id))
    }
}

/// What cera-client says of one composer, taken to the main actor in the order it came.
private final class ComposerHeard: ComposerListener {
    let token: UUID
    init(token: UUID) { self.token = token }

    func state(state: ComposerState) { onMain { [token] in Composers.shared.model(token)?.told(state) } }
    func wants() { onMain { [token] in Composers.shared.model(token)?.wants() } }
    func lost() { onMain { [token] in Composers.shared.model(token)?.lost() } }
}
#endif

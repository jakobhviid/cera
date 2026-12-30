// One composer window's model (docs/design/mac.md, 3.2): its session in the core process, which holds the draft and
// decides everything about it (when Send is allowed and why not, the questions before a send, the save's state, the
// tokens and their words, the schedule's and expiry's choices, the list markers), as `ComposerState` says it whole.
// The text view holds the live text; each keystroke is only counted by the core, which asks for the document at its
// save pace (`ComposerListener.wants`), on Send and on closing. Nothing here decides.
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
    var pickedWords = ""
    var pickedAllowed = false
    /// The password's sheet open, and what Set would do.
    var passwordShown = false
    var passwordWords = ""
    var passwordAllowed = false

    /// The text view, kept with the model so its text outlives a redraw.
    @ObservationIgnored let text = BodyText()
    /// The window, to close when the core says the composer is gone.
    @ObservationIgnored weak var window: NSWindow?

    init(key: ComposerKey) {
        self.key = key
        text.typed = { [weak self] in self?.typed() }
        text.listsChanged = { [weak self] in self?.markLists() }
    }

    private var client: AppClient? { ClientModel.shared.client }

    // MARK: Opening and closing

    func open() {
        guard composer == nil, refusal == nil, let client else { return }
        let listener = ComposerHeard(token: key.token)
        let opening = key.opening
        Task {
            let answer = await client.openComposer(how: opening, listener: listener)
            switch answer {
            case .opened(let composer, let state, let lines):
                self.composer = composer
                self.state = state
                self.subject = state.subject
                self.text.show(lines, plain: state.plain)
                ClientModel.shared.note("a composer opened")
            case .refused(let words):
                refusal = words
            default:
                refusal = "The message could not be opened."
            }
        }
    }

    /// The window closed (⌘W, its close button): the draft kept, or thrown away when nothing is written.
    func closed() {
        defer { Composers.shared.gone(key.token) }
        guard !gone, let composer, let client else { return }
        gone = true
        let written = written()
        Task { _ = await client.composer(request: .close(composer: composer, written: written)) }
    }

    private func leave() {
        gone = true
        window?.close()
    }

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
            case .insert(let runs): text.insert(runs)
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

    /// One of the core's offers (the composer's menu, Schedule Send's, Expiration's), by its act.
    func choose(_ offer: ComposerOffer) {
        switch offer.act {
        case "schedule": send(schedule: offer.target)
        case "expire": if let target = offer.target { expire(target) }
        case "remove-expiry": removeExpiry()
        case "format": format(plain: offer.target == "plain")
        case "public-key": publicKey(!offer.checked)
        case "password": openPassword()
        case "delete-draft": discard()
        default: ClientModel.shared.note("an act this build does not know: \(offer.act)")
        }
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
        if let window {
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

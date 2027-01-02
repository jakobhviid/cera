// The Contacts app's model (docs/design/mac.md, 3.4): the core's three views for its window, the sidebar, the list and
// the card, each opened with a listener of its own, so a row set is known for the view it came from. What each says,
// its words and its order are the core's (cera_core::contacts::sidebar, ::page, remote::contacts); this model keeps
// the rows, which place, word and order the person chose, and the selection. Nothing here decides.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import Observation
import SwiftUI

@MainActor
@Observable
final class ContactsModel {
    static let shared = ContactsModel()

    /// The sidebar's lines, in order, as the core last said them.
    private(set) var sidebar: [SidebarRow] = []
    /// The list's rows, in order, under their letters; one note row where none is shown.
    private(set) var rows: [ContactRow] = []
    /// The card of the contact selected, from its rows' first until the next view's.
    private(set) var card: [CardRow] = []
    /// Which place the list shows: `all`, or a group's key (a sidebar row's key).
    var place = "all" {
        didSet { if place != oldValue { openList() } }
    }
    /// What is typed in the search field.
    var find = "" {
        didSet { if find != oldValue { openList() } }
    }
    var order: ListOrder = .firstName {
        didSet { if order != oldValue { openList() } }
    }
    var style: NameStyle = .firstLast {
        didSet { if style != oldValue { openList() } }
    }
    /// The keys of the contacts selected.
    var selection: Set<String> = [] {
        didSet {
            guard selection != oldValue else { return }
            openCard()
            askMenu()
        }
    }
    /// The words of the window's own controls, and the context menus' titles by command (the core's).
    private(set) var words: ContactsWords?
    private(set) var titles: [String: String] = [:]
    /// The rows' context menu with several selected, and what the card's place says of them (the core's).
    private(set) var selectionMenu: [String] = []
    private(set) var selectedWords = ""
    /// The window's sidebar is shown. It opens as the core says (`openAtFirst` of the All Contacts row: collapsed with
    /// one account or bound ones, D-0076) until the person shows or hides it.
    var sidebarShown = true {
        didSet { if !placingSidebar { sidebarChosen = true } }
    }
    @ObservationIgnored private var sidebarChosen = false
    @ObservationIgnored private var placingSidebar = false
    /// The contact's form, open as a sheet; and the group's.
    var editor: Editor?
    var groupEditor: GroupEditor?
    /// The account a new contact is made in, as the form's picker has it.
    var editorAccount = "" {
        didSet { if editor != nil, editor?.contact == nil { editor?.accountChosen = editorAccount } }
    }
    /// A question the core asked before it did something, and what asking again with its yes does.
    var asking: Asking?
    /// What the core said of a change, shown a moment in the window's foot.
    private(set) var said: String?
    /// Undo has something to take back (the core's last word on it).
    var canUndo = false
    /// The sheets and dialogs of ContactsTransfer.swift: an import, the duplicates, a card's code, the groups to
    /// choose from, and a small thing the core says in a dialog.
    var importing: ImportSheet?
    var duplicates: DuplicatesSheet?
    var sharing: ShareSheet?
    var choosingGroup: GroupsSheet?
    var notice: Note?
    /// The pictures the store holds of the contacts listed, and the keys already asked about.
    var pictures: [String: NSImage] = [:]
    var askedPictures: Set<String> = []

    private var sidebarView: OpenView?
    private var listView: OpenView?
    private var cardView: OpenView?
    private var listGeneration = 0
    private var cardGeneration = 0
    /// The contact whose card is open.
    private var cardKey: String?
    private var started = false

    /// Puts the focus in the list column's search field (Find Contacts).
    @ObservationIgnored var focusSearch: () -> Void = {}

    /// A word of the window's own controls.
    func word(_ path: KeyPath<ContactsWords, String>) -> String { words?[keyPath: path] ?? "" }
    func formWord(_ path: KeyPath<ContactsFormWords, String>) -> String { words?.form[keyPath: path] ?? "" }

    /// What the person is shown of the contacts, for the window's own words.
    var selected: ContactRow? {
        guard selection.count == 1, let key = selection.first else { return nil }
        return rows.first { $0.key == key && $0.kind == "contact" }
    }

    /// What the core carried to this window (`ClientModel.place`): a new contact, or a place by its sidebar key. Taken, so
    /// it is not done twice; any other route is not this window's.
    func take(_ route: Route?) {
        guard let route else { return }
        switch route {
        case .newContact: newContact()
        case .addToContacts(let name, let address, let account): addToContacts(name: name, address: address, account: account)
        case .showContact(let card, let edit): show(card: card, edit: edit)
        case .addAddressTo(let card, let address): addAddress(address, to: card)
        case .showPlace(let key): place = key
        default: return
        }
        ClientModel.shared.place = nil
    }

    /// Starts the views once the connection is the core's: the sidebar and the list.
    func start() {
        guard !started else { return }
        started = true
        ClientModel.shared.windowCommand = { [weak self] command in self?.menuCommand(command) ?? false }
        GoToModel.contactsFacts = { ContactsModel.shared.facts }
        sidebarView = ClientModel.shared.open(.contactsSidebar, listener: ContactsListener(kind: .sidebar, generation: 0))
        openList()
        askWords()
    }

    /// The window's words, asked again while the connection to the core is still being made (the core's refusal with
    /// `retry`, or no client yet), as when Contacts is the first app to start the core; only the core is asked.
    private func askWords(tries: Int = 40) {
        Task { @MainActor in
            let answer = await ClientModel.shared.client?.contacts(request: .words)
            switch answer {
            case .words(let words):
                self.words = words
                titles = Dictionary(words.commands.compactMap { item in item.command.map { ($0, item.title) } }, uniquingKeysWith: { first, _ in first })
            case .refused(_, let retry) where !retry:
                return
            default:
                guard tries > 1 else { return }
                try? await Task.sleep(for: .milliseconds(250))
                askWords(tries: tries - 1)
            }
        }
    }

    /// The rows' menu for several selected, asked as the selection changes (one row's is on the row).
    private func askMenu() {
        let keys = selectedKeys
        guard keys.count > 1 else {
            selectionMenu = []
            selectedWords = ""
            return
        }
        ask(.menu(keys: keys)) { [self] answer in
            guard case .menu(let menu, let words) = answer, selectedKeys == keys else { return }
            selectionMenu = menu
            selectedWords = words
        }
    }

    /// The menu of the row `key`: the selection's where the row is among several selected, else its own.
    func menu(of row: ContactRow) -> [String] {
        selection.count > 1 && selection.contains(row.key) ? selectionMenu : row.menu
    }

    /// A command of a row's menu: the row is chosen first where it is not among the selection (as a right click on
    /// GNOME's row selects it), so the command acts on what its menu was made for.
    func rowCommand(_ command: String, row: String) {
        if !selection.contains(row) { selection = [row] }
        _ = menuCommand(command)
    }

    func restart() {
        started = false
        sidebarView?.close()
        listView?.close()
        cardView?.close()
        sidebarView = nil
        listView = nil
        cardView = nil
        cardKey = nil
        start()
    }

    private func openList() {
        guard started else { return }
        listView?.close()
        listGeneration += 1
        listView = ClientModel.shared.open(
            .contacts(place: place, find: find, order: order, style: style),
            listener: ContactsListener(kind: .list, generation: listGeneration))
    }

    private func openCard() {
        cardView?.close()
        cardView = nil
        guard selection.count == 1, let key = selection.first else {
            cardKey = nil
            card = []
            return
        }
        if key != cardKey { card = [] }
        cardKey = key
        cardGeneration += 1
        cardView = ClientModel.shared.open(.card(key: key), listener: ContactsListener(kind: .card, generation: cardGeneration))
    }

    /// Try Again on a card that could not be read: the card is opened anew, the person's own request.
    func tryAgain() {
        guard cardKey != nil else { return }
        openCard()
    }

    // MARK: Changes: every one is the core's, answered in its words

    /// A question to the person: its words from the core, and what is done when it is answered yes.
    struct Asking: Identifiable {
        let id = UUID()
        let question: Question
        let yes: () -> Void
        /// What its no does (most do nothing).
        var no: () -> Void = {}
    }

    func ask(_ request: ContactsRequest, then handle: @escaping (ContactsAnswer) -> Void) {
        Task { @MainActor in
            guard let client = ClientModel.shared.client else { return }
            handle(await client.contacts(request: request))
        }
    }

    func say(_ words: String) {
        said = words
        let heard = words
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(6))
            if said == heard { said = nil }
        }
    }

    /// What every change's answer comes to, but a form's: words said, a question asked, a refusal told.
    func answered(_ answer: ContactsAnswer, again: @escaping () -> Void = {}) {
        switch answer {
        case .done(let words, let key, let undo):
            canUndo = undo
            say(words)
            // A contact made is shown once the list has it.
            if let key { selectWhenListed = key }
        case .refused(let words, _):
            say(words)
        case .unchanged: break
        default: break
        }
    }

    /// The key of a contact made, selected when the list has it.
    private var selectWhenListed: String? {
        didSet { selectIfListed() }
    }

    private func selectIfListed() {
        guard let key = selectWhenListed, rows.contains(where: { $0.key == key }) else { return }
        selectWhenListed = nil
        place = "all"
        selection = [key]
    }

    func newContact() {
        guard editor == nil else { return }
        // The account of the group shown, else of the card shown: the core says which is first.
        ask(.form(key: nil, account: place == "all" ? selected?.account : sidebar.first { $0.key == place }?.account)) { [self] answer in
            openForm(answer)
        }
    }

    /// A person's Show Contact or Edit Contact in Go To: their card selected in All Contacts, and its form where
    /// `edit` (the form is the core's for the key, so it needs no row listed yet).
    func show(card: String, edit: Bool) {
        place = "all"
        find = ""
        selection = [card]
        guard edit, editor == nil else { return }
        ask(.form(key: card, account: nil)) { [self] answer in openForm(answer) }
    }

    /// Add to Existing Contact…: the contact shown, in its editor with `address` as one more email, as the core makes the
    /// form; where it has the address already, the core's words say so.
    func addAddress(_ address: String, to card: String) {
        show(card: card, edit: false)
        guard editor == nil else { return }
        ask(.addAddress(key: card, address: address)) { [self] answer in openForm(answer) }
    }

    func editContact() {
        guard editor == nil, let key = selected?.key else { return }
        ask(.form(key: key, account: nil)) { [self] answer in openForm(answer) }
    }

    func openForm(_ answer: ContactsAnswer) {
        switch answer {
        case .form(let account, let id, let title, let form, let accounts, _, let paste):
            editorAccount = account
            editor = Editor(title: title, account: account, contact: id, shown: form, typed: form, accounts: accounts,
                            paste: paste)
        case .refused(let words, _): say(words)
        default: break
        }
    }

    func cancelEditing() { editor = nil }

    /// "Only in Work"'s Bring In or Delete… of the contacts selected there: the core's question first for Delete….
    func onlyIn(delete: Bool) {
        let keys = selectedKeys
        guard !keys.isEmpty else { return }
        ask(.onlyIn(keys: keys, delete: delete, asked: false)) { [self] answer in
            switch answer {
            case .ask(let question):
                asking = Asking(question: question) { [self] in
                    ask(.onlyIn(keys: keys, delete: delete, asked: true)) { [self] done in answered(done) }
                }
            default: answered(answer)
            }
        }
    }

    /// Cera's contacts `carried` dropped on the sidebar's row `key` (an account's heading or a group): joined or copied,
    /// as the core says.
    func dropped(_ carried: [String], onto key: String, modifier: DragModifier) {
        guard editor == nil else { return }
        ask(.onto(carried: carried, onto: key, modifier: modifier)) { [self] answer in answered(answer) }
    }

    /// The sidebar's foot line while copies are on: Settings at Copy Contacts To, where the core says.
    func openSettings(_ row: SidebarRow) {
        guard let target = row.settings else { return }
        ClientModel.shared.showSettings(at: target)
    }

    func save() {
        guard var open = editor, !open.saving else { return }
        open.saving = true
        open.problem = nil
        editor = open
        let account = open.contact == nil ? (open.accountChosen ?? open.account) : open.account
        ask(.save(account: account, id: open.contact, shown: open.shown, typed: open.typed)) { [self] answer in
            switch answer {
            case .refused(let words, _):
                editor?.problem = words
                editor?.saving = false
            case .unchanged:
                editor = nil
            default:
                editor = nil
                answered(answer)
            }
        }
    }

    func deleteSelected() {
        let keys = rows.filter { selection.contains($0.key) && $0.kind == "contact" }.map(\.key)
        guard !keys.isEmpty else { return }
        ask(.delete(keys: keys, asked: false, style: style)) { [self] answer in
            switch answer {
            case .ask(let question):
                asking = Asking(question: question) { [self] in
                    ask(.delete(keys: keys, asked: true, style: style)) { [self] done in answered(done) }
                }
            default: answered(answer)
            }
        }
    }

    func setGroup(_ group: String, member: Bool) {
        guard let key = selected?.key else { return }
        ask(.setGroup(key: key, group: group, member: member)) { [self] answer in answered(answer) }
    }

    func newGroup(account: String?) {
        ask(.groupForm(group: nil, account: account)) { [self] answer in openGroupForm(answer, group: nil) }
    }

    func renameGroup(_ group: String) {
        ask(.groupForm(group: group, account: nil)) { [self] answer in openGroupForm(answer, group: group) }
    }

    private func openGroupForm(_ answer: ContactsAnswer, group: String?) {
        switch answer {
        case .groupForm(let account, let title, let name, let color, let colours):
            groupEditor = GroupEditor(title: title, account: account, group: group, name: name, color: color, colours: colours)
        case .refused(let words, _): say(words)
        default: break
        }
    }

    func saveGroup() {
        guard let open = groupEditor else { return }
        ask(.saveGroup(group: open.group, account: open.group == nil ? open.account : nil, name: open.name, color: open.color)) { [self] answer in
            switch answer {
            case .refused(let words, _): groupEditor?.problem = words
            case .done(_, let key, _):
                groupEditor = nil
                answered(answer)
                if let key { place = key }
            default: groupEditor = nil
            }
        }
    }

    func deleteGroup(_ group: String) {
        ask(.deleteGroup(group: group, asked: false)) { [self] answer in
            switch answer {
            case .ask(let question):
                asking = Asking(question: question) { [self] in
                    ask(.deleteGroup(group: group, asked: true)) { [self] done in
                        if case .done = done { place = "all" }
                        answered(done)
                    }
                }
            default: answered(answer)
            }
        }
    }

    func undo(anyway: Bool = false) {
        ask(.undo(anyway: anyway)) { [self] answer in
            switch answer {
            case .ask(let question):
                asking = Asking(question: question) { [self] in undo(anyway: true) }
            default: answered(answer)
            }
        }
    }

    // MARK: What the core says

    fileprivate func told(_ rows: ViewRows, kind: ContactsListener.Kind, generation: Int) {
        switch (kind, rows) {
        case (.sidebar, .contactsSidebar(let rows)):
            sidebar = rows
            // The window's own first sight of the sidebar, until the person chooses (the core's rule, D-0076).
            if !sidebarChosen, let open = rows.first(where: { $0.kind == "all" })?.openAtFirst, open != sidebarShown {
                placingSidebar = true
                sidebarShown = open
                placingSidebar = false
            }
            // The group chosen is gone (deleted elsewhere): All Contacts.
            if place != "all", !rows.contains(where: { $0.key == place }) { place = "all" }
        case (.list, .contacts(let rows)) where generation == listGeneration:
            self.rows = rows
            forgetPictures()
            wantPictures(rows.prefix(60).filter { $0.kind == "contact" }.map(\.key))
            selectIfListed()
            // What is selected stays selected where it is still listed.
            let kept = selection.filter { key in rows.contains { $0.key == key && $0.kind == "contact" } }
            if kept != selection { selection = kept }
        case (.card, .card(let rows)) where generation == cardGeneration:
            card = rows
        default: break
        }
    }

    // MARK: What the person does

    func menuCommand(_ name: String) -> Bool {
        switch name {
        case "new-contact": newContact()
        case "new-contact-from-clipboard": newContactFromClipboard()
        case "edit-contact": editContact()
        case "delete-contacts": deleteSelected()
        case "new-group": newGroup(account: nil)
        case "rename-group": if place != "all" { renameGroup(place) }
        case "delete-group": if place != "all" { deleteGroup(place) }
        case "add-to-group": addSelectedToGroup()
        case "merge-contacts": mergeSelected()
        case "look-for-duplicates": lookForDuplicates()
        case "import-contacts": importContacts()
        case "export-contacts": exportContacts()
        case "share-contact": shareSelected()
        case "new-message-to": newMessageToSelected()
        case "new-event-with": newEventWithSelected()
        case "copy-address": copyAddress()
        case "show-mail-with": showMailOfSelected()
        case "undo": undo()
        case "sidebar": sidebarShown.toggle()
        case "find-contacts": focusSearch()
        case "sort-first-name": order = .firstName
        case "sort-surname": order = .surname
        case "names-first-last": style = .firstLast
        case "names-last-first": style = .lastFirst
        default: return false
        }
        return true
    }

    /// What a button of the card does: the core's name for the act, the Mac's way of doing it.
    func act(_ act: String, _ row: CardRow) {
        switch act {
        case "copy", "copy-address":
            let text = act == "copy-address" ? firstAddress : row.value
            guard !text.isEmpty else { return }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
        case "open-link":
            if let link = row.link, let url = URL(string: link) { NSWorkspace.shared.open(url) }
        case "new-message":
            newMessageToSelected(row.kind == "line" ? row.value : firstAddress)
        case "new-event-with":
            newEventWithSelected()
        case "open-route":
            // A line of Recent Mail or Upcoming Events: the window that shows it, at the message or the event, as the
            // core's route says.
            guard let route = row.route else { return }
            switch route {
            case .message, .found, .search: ClientModel.shared.show(.mail, route: route)
            case .event: ClientModel.shared.show(.calendar, route: route)
            // Someone in Often Interacting With who is a contact: their card, here.
            case .showContact(let card, _): show(card: card, edit: false)
            default: ClientModel.shared.note("a line opens a route this build does not know: \(route)")
            }
        case "show-mail":
            // Show Mail, Show All Mail: Cera Mail's search for the person, the route the core put on the row.
            if let route = row.route { ClientModel.shared.show(.mail, route: route) }
        case "find-contacts":
            // Also at Their Organisation: the list searched for the core's words ("@acme.example"), over All Contacts.
            place = "all"
            find = row.link ?? ""
        case "try-again": tryAgain()
        case "join-group": if let group = row.group { setGroup(group, member: true) }
        case "leave-group": if let group = row.group { setGroup(group, member: false) }
        default: ClientModel.shared.note("a card act this build does not know: \(act)")
        }
    }
}

/// What cera-client tells the model for one view, taken to the main actor in the order it came.
final class ContactsListener: ViewListener {
    enum Kind { case sidebar, list, card }

    let kind: Kind
    let generation: Int

    init(kind: Kind, generation: Int) {
        self.kind = kind
        self.generation = generation
    }

    func rows(rows: ViewRows) {
        let (kind, generation) = (self.kind, self.generation)
        onMain { ContactsModel.shared.told(rows, kind: kind, generation: generation) }
    }

    /// A mailbox's (Cera Mail's list): none here.
    func selected(selection: Selection) {}
    func follow(key: String, select: Bool) {}
}
#endif

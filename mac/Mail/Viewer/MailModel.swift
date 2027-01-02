// Cera Mail's window as the core says it (docs/design/mac.md, 3.1): the sidebar's places (View::Places), the list of
// the place chosen (View::Mailbox, `cera_core::remote::mailbox`), and what the rows selected can have done to them
// (Selected), each kept here as the core last said it. Every row, word, order, command on or off, and the row to
// select once rows leave is the core's; this model holds the selection, sends it, and draws nothing.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import Observation

/// Every Mail window on the screen, each with a `MailModel` of its own (the Mail window and any New Viewer Window): the
/// one in front takes the menus' commands, a route the core carries, and the search's hooks; the first, the main
/// window, is the one whose place is kept (DESIGN.md, "Viewer windows": another Mail window is not kept).
@MainActor
enum MailWindows {
    private(set) static var all: [MailModel] = [] { didSet { Seen.shared.changes += 1 } }
    /// The Mail window last in front.
    static weak var front: MailModel? { didSet { Seen.shared.changes += 1 } }

    /// Counts each change to the windows and the one in front, for what is drawn from them to follow: the menus were
    /// drawn before the first window took the front and never again, so New Viewer Window stayed dimmed (W22P1).
    @MainActor
    @Observable
    final class Seen {
        static let shared = Seen()
        var changes = 0
    }

    /// The scene a New Viewer Window opens (MailApp.swift).
    static let viewerID = "mail-viewer"

    static var primary: MailModel? { all.first(where: \.primary) }

    /// Who takes what the core carries to "the" Mail window: the one in front, else the main window, else the first.
    static var taker: MailModel? {
        if let front, all.contains(where: { $0 === front }) { return front }
        return primary ?? all.first
    }

    static func add(_ model: MailModel) {
        if !all.contains(where: { $0 === model }) { all.append(model) }
        if front == nil { front = model }
    }

    static func remove(_ model: MailModel) {
        all.removeAll { $0 === model }
        if front === model { front = primary ?? all.first }
    }
}

@MainActor
@Observable
final class MailModel {
    /// Whether this is the main window (its place is kept), not a New Viewer Window.
    let primary: Bool
    /// What the window's own things (its drafts in the pane, its conversations' inline replies) are kept by.
    let home = UUID().uuidString
    /// The person pane of this window.
    @ObservationIgnored let pane = PersonPane()
    /// The window it is in, once it has one.
    @ObservationIgnored private(set) weak var window: NSWindow?
    @ObservationIgnored private var keyObserver: NSObjectProtocol?

    /// The window's own search field (mac/Mail/Viewer/SearchField.swift): what it searches, lists and opens stays in
    /// this window, whichever window is in front when the core answers (MV).
    @ObservationIgnored let find = FindModel()
    /// The window's own sidebar acts: its row menus' dialogs show in this window, and what was done at its foot (MV).
    @ObservationIgnored let placeActions = PlaceActions()

    init(primary: Bool = true) {
        self.primary = primary
        find.hooks = MailSearchHooks(
            place: { [weak self] in self?.place },
            show: { [weak self] in self?.showSearch($0) },
            open: { [weak self] in self?.openFound($0) },
            end: { [weak self] in self?.endSearch(at: $0) },
            focusList: { [weak self] in SearchField.focusList(in: self?.window) })
    }

    /// The sidebar's rows, in the core's order: merged places, each account's row under them, the accounts'
    /// sections with their folders and labels.
    private(set) var places: [PlaceRow] = []
    /// The sidebar row whose list is open (`PlaceRow.key`).
    private(set) var place = "all:inbox"
    /// The list's rows: its head, notes and messages.
    private(set) var rows: [MailRow] = []
    /// The rows selected, by key, in the list's order.
    private(set) var selected: [String] = []
    /// What the selection can have done to it; none until the core has said, or while no list is open.
    private(set) var selection: Selection?
    /// How many selections the core has said, for a menu that waits for the next.
    private(set) var said = 0
    /// The commands the core's selections name, for the menus to dim while no list is open.
    private var named: Set<String> = []
    /// A row the core said to select after rows left, for the list to take.
    var follow: (key: String, select: Bool)?
    /// The conversation of the one row selected, beside the list (mac/Mail/Conversation/); none for none or several.
    private(set) var conversation: ConversationModel?
    /// The draft the pane writes in under Drafts: the one message row selected there (docs/design/mac.md, 3.2).
    private(set) var paneDraft: Composers.PaneDraft?
    /// Opens the row `key`'s conversation in a window of its own: set by the window, which has SwiftUI's openWindow.
    var openViewer: ((String) -> Void)?
    /// Pops the list header's filter and sort menu (Filter and Sort…, ⌘L): set by the header's button.
    var popFilter: (() -> Void)?
    /// The pictures of the rows' senders, as the core's rules give them (mac/Mail/Viewer/SenderPictures.swift).
    let senders = SenderPictures()
    /// Every result of a search, listed in place of the place's (mac/Mail/Viewer/SearchField.swift); none while a
    /// place shows. `place` stays the place the results replaced.
    private(set) var searching: SearchListing?

    private var placesView: OpenView?
    private var list: OpenView?
    private var listening: Listening?

    var messages: [MessageLine] {
        rows.compactMap { if case .message(let line) = $0 { line } else { nil } }
    }

    /// The note that stands for the whole list while it has no rows: empty, held, or waiting for its first rows. Drawn
    /// over the list as the shared states (MailWindow.swift's `ListState`), never as a row.
    var emptyNote: NoteLine? {
        rows.lazy.compactMap { if case .note(let note) = $0, MailModel.wholeList.contains(note.kind) { note } else { nil } }.first
    }

    /// The kinds of note that stand for the whole list.
    nonisolated static let wholeList: Set<String> = ["empty", "held", "loading"]

    /// An offer of the list's empty page: No Results' Search All Mailboxes (the same search over every mailbox, the
    /// window's own), else the core's.
    func choose(_ offer: Offer) {
        if offer.act == "search-all-mailboxes" {
            find.scope(place: nil, narrow: false)
        } else {
            ClientModel.shared.choose(offer)
        }
    }

    var head: NoteLine? {
        rows.lazy.compactMap { if case .note(let note) = $0, note.kind == "head" { note } else { nil } }.first
    }

    /// The commands on the list as a whole, not on its rows: its filter and order, the steps between rows.
    private static let onTheList: Set<String> = [
        "show-unread", "show-starred", "show-attachments", "show-to-me", "clear-filter", "sort-date", "sort-sender",
        "sort-subject", "sort-size", "sort-unread", "filter-unread", "filter-starred", "filter-attachments",
        "filter-to-me", "filter-account", "sort-reversed", "next-message", "previous-message", "next-unread",
        "previous-unread",
    ]

    /// The window this model is in: it takes the front when the window becomes key, and joins the other Mail windows'
    /// tabs where the system says "Prefer tabs" (every Mail window names the one tabbing group).
    func attach(_ window: NSWindow) {
        guard self.window !== window else { return }
        self.window = window
        if let keyObserver { NotificationCenter.default.removeObserver(keyObserver) }
        keyObserver = NotificationCenter.default.addObserver(
            forName: NSWindow.didBecomeKeyNotification, object: window, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { if let self { MailWindows.front = self } }
            }
        window.tabbingIdentifier = "cera-mail"
        window.tabbingMode = .automatic
        // A window opens with the focus in its list (DESIGN.md, "Moving between the areas"), once SwiftUI has laid it out,
        // unless something in it has taken the focus already.
        Task { @MainActor [weak window] in
            try? await Task.sleep(for: .milliseconds(400))
            guard let window, window.firstResponder === window || window.firstResponder == nil else { return }
            Areas.shared.focus("list", in: window)
        }
        // A window opened while the system prefers tabs goes into the main window's tabs, once SwiftUI has set the
        // window up.
        guard !primary else { return }
        Task { @MainActor [weak window] in
            try? await Task.sleep(for: .milliseconds(300))
            guard let window, let main = MailWindows.primary?.window, main !== window else { return }
            guard NSWindow.userTabbingPreference == .always, main.isVisible, window.tabbedWindows == nil else { return }
            main.tabbingIdentifier = "cera-mail"
            main.tabbingMode = .automatic
            main.addTabbedWindow(window, ordered: .above)
            window.makeKeyAndOrderFront(nil)
        }
    }

    /// The window opened: the places and the list of the place it shows.
    func open() {
        MailWindows.add(self)
        guard let client = ClientModel.shared.client else { return }
        let listening = self.listening ?? Listening(model: self)
        self.listening = listening
        GoToModel.mailView = { MailWindows.front?.list?.wire() }
        if placesView == nil { placesView = client.open(what: .places, listener: listening) }
        if list == nil { show(place) }
    }

    /// The window closed: nothing kept open for it.
    func close() {
        MailWindows.remove(self)
        if let keyObserver { NotificationCenter.default.removeObserver(keyObserver) }
        keyObserver = nil
        placesView?.close()
        placesView = nil
        list?.close()
        list = nil
        rows = []
        selected = []
        selection = nil
        read([])
        // The cards written in (inline replies, a draft of the pane) are closed, their drafts kept.
        Composers.shared.closeCards(home: home)
    }

    /// The list of the sidebar row `key`, its selection empty.
    func show(_ key: String) {
        guard let client = ClientModel.shared.client, let listening else { return }
        if key == place, list != nil, searching == nil { return }
        // A place chosen ends a search (Go To's "Go to Inbox", a place a token named).
        if searching != nil {
            searching = nil
            find.ended()
        }
        list?.close()
        place = key
        restoredRow = nil
        rows = []
        selected = []
        selection = nil
        read([])
        list = client.openMailbox(place: key, listener: listening)
    }

    /// A place carried here (`ClientModel.place`): Go To's place, the Inbox, a message's notification.
    func take(_ route: Route) -> Bool {
        if Composers.shared.take(route) {
            ClientModel.shared.composerOpened()
            return true
        }
        switch route {
        case .showPlace(let key):
            show(key)
        case .inbox:
            show("all:inbox")
        case .search(let query):
            find.search(query)
        case .found(let key):
            openFound(key)
        case .showRow(let key):
            // A place restored (cera_core::windows): the conversation beside the list, and its row selected once the
            // list shows it.
            openFound(key)
            restoredRow = key
            selectRestored()
        case .message(let account, let id):
            show("all:inbox")
            follow = nil
            pendingMessage = (account, id)
            takePending()
        default:
            return false
        }
        return true
    }

    private var pendingMessage: (account: String, id: UInt64)?

    /// The row of the conversation a restored place shows (`Route.showRow`), for the list's row to be selected once the
    /// list has it. Let go of as the list first shows its messages, or when the person chooses or the place changes.
    private var restoredRow: String?

    /// The restored conversation's row, selected where the list shows it (as GNOME selects the message where its list
    /// has it): the conversation is open already, so choosing its row changes nothing beside it but the row.
    private func selectRestored() {
        guard let key = restoredRow, !messages.isEmpty else { return }
        restoredRow = nil
        guard messages.contains(where: { $0.key == key }) else { return }
        select([key])
        follow = (key, true)
    }

    private func takePending() {
        guard let (account, id) = pendingMessage,
              let line = messages.first(where: { $0.account == account && $0.id == id }) else { return }
        pendingMessage = nil
        follow = (line.key, true)
    }

    /// The rows `keys` selected in the list: said to the core, which answers with what they can have done.
    func select(_ keys: [String]) {
        guard keys != selected else { return }
        restoredRow = nil
        selected = keys
        // A row of the list chosen: the list's selection acts again, not the message the search found.
        if !keys.isEmpty { conversation?.found = false }
        list?.select(rows: keys)
        read(keys)
    }

    /// The conversation of the one row selected opened beside the list, read as GNOME's pane reads it; none with none
    /// or several selected.
    private func read(_ keys: [String]) {
        let key = keys.count == 1 ? keys[0] : nil
        // A draft under Drafts is written in the pane, in the card of an inline reply, where it is selected.
        let draft = key.flatMap(draftRow)
        paneDraft = draft
        Composers.shared.pane(on: draft, home: home)
        guard draft == nil else {
            conversation?.stop()
            conversation = nil
            return
        }
        guard conversation?.key != key else { return }
        conversation?.stop()
        conversation = key.map(shownConversation)
        conversation?.start()
    }

    /// The draft a row of Drafts is: a message (Drafts lists single messages), not a conversation.
    private func draftRow(_ key: String) -> Composers.PaneDraft? {
        guard places.first(where: { $0.key == place })?.kind == "drafts",
              let line = messages.first(where: { $0.key == key }), !line.conversation else { return nil }
        return Composers.PaneDraft(account: line.account, id: line.id)
    }

    /// The commands the window does itself on the row selected: its conversation in a window of its own (a draft's in
    /// its composer), and the newest message's headers and original.
    private func own(_ name: String, on keys: [String]) -> Bool {
        switch name {
        case "open-in-window":
            guard let key = keys.first else { return true }
            if let draft = paneDraft {
                Composers.shared.openDraft(account: draft.account, id: draft.id)
            } else if let shown = conversation, shown.key == key, shown.cards.count == 1, let draft = shown.cards.first,
                      draft.draft {
                Composers.shared.openDraft(account: draft.account, id: draft.id)
            } else {
                openViewer?(key)
            }
        case "show-headers", "show-original":
            guard let conversation, let newest = conversation.newest else { return true }
            conversation.text(of: newest, original: name == "show-original")
        case "move-to", "label-as", "snooze":
            // Go To's card with the core's picker, on these rows (GNOME's hover buttons and menus open the same).
            GoToModel.shared.openPicker(name, rows: keys, view: list?.wire())
        case "new-event-from-message":
            // On the conversation's newest message, as Reply answers it (GNOME's `with_mail::from_mail_window`).
            guard let conversation, let newest = conversation.newest else { return true }
            conversation.newEvent(from: newest)
        default:
            return false
        }
        return true
    }

    // MARK: Search (mac/Mail/Viewer/SearchField.swift)

    /// Every result of the search `listing` in place of the list, as a place's list is: selected, triaged, scrolled.
    func showSearch(_ listing: SearchListing) {
        guard let client = ClientModel.shared.client, let listening else { return }
        list?.close()
        rows = []
        selected = []
        selection = nil
        read([])
        searching = listing
        list = client.openSearch(query: listing.query, scope: listing.scope, listener: listening)
    }

    /// The search ended: the last place chosen (`key`), else the one the results replaced.
    func endSearch(at key: String?) {
        guard searching != nil else { return }
        searching = nil
        list?.close()
        list = nil
        show(key ?? place)
    }

    /// A message the search found, opened in the pane in its conversation at it, the list's selection let go.
    func openFound(_ key: String) {
        select([])
        paneDraft = nil
        conversation?.stop()
        conversation = shownConversation(key)
        // Acting on its own row, as a viewer does, while the list has none selected; the focus goes to it, as GNOME's
        // does (a reply or a key then acts on it).
        conversation?.found = true
        conversation?.start()
        DispatchQueue.main.async { [weak self] in Areas.shared.focus("conversation", in: self?.window) }
    }

    /// The conversation of the row `key` for this window's pane: its inline reply is this window's, and Back to the
    /// List lets go of the selection.
    private func shownConversation(_ key: String) -> ConversationModel {
        let shown = ConversationModel(key: key, viewer: false)
        shown.home = home
        shown.leave = { [weak self] in self?.select([]) }
        return shown
    }

    /// The list was scrolled to its end: the core's next page, where there is one.
    func more() { list?.more() }

    /// A command on rows: the selection's (a menu, a key), or one row's (a swipe, a hover button), by their keys.
    func run(_ name: String, on keys: [String]) {
        if name == "filter" {
            popFilter?()
            return
        }
        if Self.onTheList.contains(name) {
            onList(name, to: nil)
            return
        }
        guard let client = ClientModel.shared.client, !keys.isEmpty, !own(name, on: keys) else { return }
        // Delete Forever… asks the core's question first, for the rows selected.
        if keys == selected, let question = selection?.question(name), !ClientModel.shared.confirm(question) { return }
        ClientModel.shared.note("asked: \(name) on \(keys.count)")
        let command = Command(
            name: name, account: nil, ids: [], threads: false, place: nil, rows: keys, view: list?.wire(), to: nil)
        Task {
            switch await client.command(command: command) {
            case .done: ClientModel.shared.note("done: \(name)")
            case .refused(let words), .lost(let words):
                ClientModel.shared.note("\(name): \(words)")
                ClientModel.shared.say(words)
            }
        }
    }

    /// A command on the list itself: its filter or order changed (kept by the core for this mailbox, the list made
    /// anew), or a step to the row before or after (the core says which, as a follow). `to` names an account for the
    /// account choices of the filter menu.
    func onList(_ name: String, to: String?) {
        guard let client = ClientModel.shared.client, let view = list?.wire() else { return }
        let command = Command(name: name, account: nil, ids: [], threads: false, place: nil, rows: [], view: view, to: to)
        Task {
            switch await client.command(command: command) {
            case .done: break
            case .refused(let words), .lost(let words): ClientModel.shared.say(words)
            }
        }
    }

    // MARK: What the core says

    fileprivate func told(_ rows: ViewRows) {
        switch rows {
        case .places(let rows):
            places = rows
            // The place shown left the sidebar (a folder deleted): the Inbox, where the window opens.
            if !rows.isEmpty, !rows.contains(where: { $0.key == place }), place != "all:inbox" { show("all:inbox") }
        case .mailbox(let rows):
            let chosen = Set(selected)
            let before = messages.filter { chosen.contains($0.key) }
            let oldHead = head
            self.rows = rows
            selectRestored()
            // The list's filter or order changed: what the menus may do (Show Unread Only, Sort by Sender) is said again.
            if head?.menu != oldHead?.menu, selection != nil { list?.select(rows: selected) }
            let listed = Set(messages.map(\.key))
            let kept = selected.filter(listed.contains)
            if kept != selected {
                select(kept)
            } else if selection == nil || messages.filter({ chosen.contains($0.key) }) != before {
                // The list's first rows (the commands of no selection, for the menus to dim), or a row selected
                // changed (read, starred): what it can have done now is the core's to say again.
                list?.select(rows: selected)
            }
            takePending()
        default: break
        }
    }

    fileprivate func told(_ selection: Selection) {
        self.selection = selection
        named.formUnion(selection.on + selection.off + selection.hidden)
        said += 1
    }

    fileprivate func told(follow key: String, select: Bool) { follow = (key, select) }

    // MARK: What an agent sees

    /// What the window shows, for `get_state` (mac/Shared/Looking/): the list's title, its messages and the rows
    /// selected; nothing of a place of an account the agent does not see.
    func shows(seen: [String]) -> [String: String] {
        guard let head else { return [:] }
        let parts = place.split(separator: ":", maxSplits: 2).map(String.init)
        let whose: String? = switch parts.first {
        case "place", "account": parts.count > 1 ? parts[1] : nil
        case "all": parts.count > 2 ? parts[2] : nil
        default: nil
        }
        if let whose, !seen.contains(whose) { return [:] }
        var shown = ["place": head.title ?? "", "messages": "\(messages.count)", "selected": "\(selected.count)"]
        if let conversation { shown.merge(conversation.shows) { _, new in new } }
        return shown
    }

    // MARK: The menus

    /// How the menu item `item` stands with this window's selection: left out (the other way of a verb that turns),
    /// on or dimmed as the core said; an item the selection does not name as the core's menus say it.
    func stands(_ item: MenuItem) -> (shown: Bool, enabled: Bool)? {
        guard let command = item.command else { return nil }
        // A second whole Mail window: the window's own, on as soon as the app can open one.
        if command == "new-viewer-window" { return (true, ClientModel.shared.client != nil) }
        if let own = placeActions.stands(item, in: self) { return own }
        guard let selection else { return named.contains(command) ? (true, false) : nil }
        if selection.hidden.contains(command) { return (false, false) }
        if selection.on.contains(command) { return (true, item.served) }
        if selection.off.contains(command) { return (true, false) }
        return nil
    }

    /// A menu's command chosen: the selection's, on its rows, where the selection names it.
    func choose(_ command: String) -> Bool {
        if command == "new-viewer-window" {
            ClientModel.shared.openWindow?(MailWindows.viewerID)
            return true
        }
        if placeActions.choose(command, in: self) { return true }
        guard let selection, selection.on.contains(command) else { return false }
        run(command, on: selected)
        return true
    }
}

extension Selection {
    /// What the command `name` asks before it is sent on the rows selected, as the core words it (Delete Forever…).
    func question(_ name: String) -> Question? {
        (menu + (several?.actions ?? [])).first { $0.command == name && $0.confirm != nil }?.confirm
    }
}

/// What cera-client says of the window's views, taken to the main actor in the order it came.
private final class Listening: ViewListener, @unchecked Sendable {
    /// The window's model, which the window keeps: what the core says after the window went has nowhere to go.
    private weak var model: MailModel?

    @MainActor init(model: MailModel) { self.model = model }

    func rows(rows: ViewRows) { onMain { [model] in model?.told(rows) } }
    func selected(selection: Selection) { onMain { [model] in model?.told(selection) } }
    func follow(key: String, select: Bool) { onMain { [model] in model?.told(follow: key, select: select) } }
}
#endif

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
        didSet { if selection != oldValue { openCard() } }
    }
    /// The window's sidebar is shown.
    var sidebarShown = true

    private var sidebarView: OpenView?
    private var listView: OpenView?
    private var cardView: OpenView?
    private var listGeneration = 0
    private var cardGeneration = 0
    /// The contact whose card is open.
    private var cardKey: String?
    private var started = false

    /// What the person is shown of the contacts, for the window's own words.
    var selected: ContactRow? {
        guard selection.count == 1, let key = selection.first else { return nil }
        return rows.first { $0.key == key && $0.kind == "contact" }
    }

    /// Starts the views once the connection is the core's: the sidebar and the list.
    func start() {
        guard !started else { return }
        started = true
        ClientModel.shared.windowCommand = { [weak self] command in self?.menuCommand(command) ?? false }
        sidebarView = ClientModel.shared.open(.contactsSidebar, listener: ContactsListener(kind: .sidebar, generation: 0))
        openList()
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

    // MARK: What the core says

    fileprivate func told(_ rows: ViewRows, kind: ContactsListener.Kind, generation: Int) {
        switch (kind, rows) {
        case (.sidebar, .contactsSidebar(let rows)):
            sidebar = rows
            // The group chosen is gone (deleted elsewhere): All Contacts.
            if place != "all", !rows.contains(where: { $0.key == place }) { place = "all" }
        case (.list, .contacts(let rows)) where generation == listGeneration:
            self.rows = rows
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
        case "sidebar": sidebarShown.toggle()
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
            let text = act == "copy-address" ? (card.first { $0.kind == "line" && $0.section == "Email" }?.value ?? "") : row.value
            guard !text.isEmpty else { return }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
        case "open-link":
            if let link = row.link, let url = URL(string: link) { NSWorkspace.shared.open(url) }
        case "new-message":
            let address = row.kind == "line" ? row.value : (card.first { $0.kind == "line" && $0.section == "Email" }?.value ?? "")
            if !address.isEmpty, let url = URL(string: "mailto:" + address) { NSWorkspace.shared.open(url) }
        case "try-again": tryAgain()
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
}
#endif
